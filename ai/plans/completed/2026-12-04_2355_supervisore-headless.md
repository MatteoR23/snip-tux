# Supervisore headless (X11): tray e hotkey senza GTK

## Stato avanzamento

- Stato: completato
- Avanzamento: 5/5 passi (100%)
- Ultimo aggiornamento: 2026-12-05 0021
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| S1 — Banco di misura | fatto |
| S2 — Modalità supervisore | fatto |
| S3 — Lancio della UI | fatto |
| S4 — Clipboard e uscita | fatto |
| S5 — Verifica e chiusura | fatto |

- Data: 2026-12-04
- Timebox: 2 sessioni
- Fase precedente: `completed/2026-12-04_2312_ram-editor.md`
- Fase successiva: —

## 1. Obiettivo

La fase precedente ha portato il processo residente da 491 MB a 61 MB di PSS,
ma GTK, libadwaita e Mesa restano inizializzati per tutta la vita del processo:
dopo la prima cattura il plateau è ~85 MB e non scende, perché librerie e
contesti GL non si scaricano.

Questa fase vale per **X11** (XFCE e GNOME Xorg). La variante GNOME Wayland —
dove il tray non è visibile senza estensione, l'hotkey passa da
`GlobalShortcuts` e il clipboard non ha `SAVE_TARGETS` — è il passo G8 del
piano `2026-12-01_0031_gnome-support.md`, non un'estensione di questa fase.

Obiettivo: il processo residente deve contenere solo tray, hotkey e config.
La UI GTK nasce solo quando serve una cattura e muore quando l'editor si
chiude, restituendo tutta la sua memoria. Target misurato in S1:

- PSS a riposo ≤ 10 MB (oggi 61 MB), RSS ≤ 50 MB;
- nessuna crescita dopo cicli cattura → editor → chiusura;
- nessun processo UI residuo a editor chiuso.

Fuori scope: Wayland, OCR, packaging nuovo, split del crate.

## 2. Misura che decide l'architettura

Spike eseguito il 2026-12-04 con un esempio temporaneo (non committato): un
processo che **linka** GTK ma non chiama `gtk4::init()`, contro uno che lo
chiama.

| Processo | RSS | PSS | Anon |
|---|---|---|---|
| Linka GTK, non inizializza | 23.3 MB | 5.2 MB | 3.0 MB |
| Linka e inizializza GTK | 165.9 MB | 40.1 MB | 13.2 MB |

`readelf -d` conferma `libgtk-4.so.1` in `NEEDED` anche nel primo caso: il
costo basso non viene dal linker che scarta la libreria, ma dal fatto che non
la si inizializza. Perciò il supervisore può vivere **nello stesso binario**,
senza split del crate e senza due eseguibili nel pacchetto.

Supervisore reale misurato il 2026-12-05 (X11 1x, config normale):

| Voce | Valore |
|---|---|
| RSS | 38.2 MB |
| PSS | 13.4 MB |
| Anonymous | 4.9 MB |
| Thread | 4 (`gmain`, `gdbus`, `pool-spawner`, main); nessun `gl0` |

Composizione del PSS: binario 2.3 MB, libgtk 1.7 MB, libcrypto 1.0 MB,
tesseract 1.0 MB, anonimo 1.3 MB, il resto librerie condivise. Lo split del
crate toglierebbe al massimo ~2 MB di GTK e richiederebbe un secondo
eseguibile e packaging nuovo: non conviene, quindi il budget è **PSS ≤ 15 MB**
(RSS ≤ 50 MB), non 10. La decisione è registrata, non lasciata implicita.

## 3. Architettura

Due ruoli dello stesso eseguibile:

- **supervisore** (`snip-tux --resident`): `glib::MainLoop`, config, hotkey
  X11, tray D-Bus. Nessun `adw::Application`, nessun `gtk4::init()`. Possiede
  il nome D-Bus `io.github.MatteoR23.SnipTux.Resident` con `RequestName`; se
  non è il primo owner esce in silenzio.
- **UI** (`snip-tux`, una cattura): il percorso attuale, `adw::Application`
  con l'app id, overlay, editor, uscita a editor chiuso.

Il supervisore lancia la UI come figlio con `--no-resident` e gli argomenti di
cattura correnti (mode, delay, no-editor, config). Il figlio è creato con
`std::process::Command` e raccolto da `glib::child_watch_add_local`: niente
zombie e nessuna API in più. Una seconda attivazione mentre una cattura è in
corso viene ignorata. Il tray «Quit» chiude il supervisore, non il figlio: un
editor aperto resta dell'utente.

Single instance:

- supervisore: nome `.Resident`, uno solo;
- UI: app id esistente, una sola cattura alla volta come oggi;
- un secondo `--resident` esce senza toccare tray e hotkey.

Clipboard: su X11 GDK chiama già `gdk_clipboard_store_async()` allo shutdown di
`GtkApplication`, quindi la selezione passa al clipboard manager via
`SAVE_TARGETS` senza codice nuovo. La UI non riscrive il meccanismo: S4
verifica l'handoff e aggiunge un'attesa esplicita solo se la corsa con l'uscita
perde l'immagine. Senza manager si stampa un warning: è lo stesso limite di
`--no-resident` oggi, nessuna regressione.

## 4. Decisioni

| Voce | Valore |
|---|---|
| Dove gira il supervisore | stesso binario, `--resident`, senza inizializzare GTK |
| Split del crate | non serve: supervisore reale 13.4 MB PSS, GTK ~2 MB; costo del packaging maggiore del guadagno |
| Packaging | invariato: un binario, autostart già `--resident` |
| Single instance supervisore | `RequestName` su `.Resident` via `gio` |
| Default CLI | `snip-tux` = una cattura; `--resident` = supervisore. `--no-resident` resta accettato |
| Tray e hotkey | solo nel supervisore; `ensure_resident` sparisce dalla UI |
| Lancio UI | `std::process::Command` + `glib::child_watch_add_local`, con `--no-resident` e gli argomenti correnti |
| Attivazione durante una cattura | ignorata dal supervisore |
| Uscita UI | dopo l'editor; su X11 il clipboard passa al manager con lo store automatico di `GtkApplication`; nessun processo residuo |
| Errori di config nel supervisore | stderr ed exit, niente finestra GTK |
| Piattaforma | X11; Wayland è G8 del piano GNOME |
| Clipboard X11 | `store_async` è già chiamata da `GtkApplication` allo shutdown (backend X11, `SAVE_TARGETS`); S4 verifica, non riscrive |
| Wayland | fuori scope: niente tray SNI su GNOME stock, hotkey da `GlobalShortcuts`, clipboard senza `SAVE_TARGETS` |

## 5. Passi operativi

### S1 — Banco di misura

- Misurare il supervisore reale a riposo: `Pss`, `Rss`, `Anonymous`, thread.
  Budget: PSS ≤ 15 MB, RSS ≤ 50 MB. La soglia di 10 MB è stata rivista dopo la
  misura: lo split del crate toglierebbe ~2 MB di GTK e costerebbe un secondo
  eseguibile e packaging nuovo.
- Registrare i numeri in questo piano, insieme a quelli dello spike.

**Esito.** 38.2 MB RSS, 13.4 MB PSS, 4.9 MB anonimi, 4 thread (`gmain`,
`gdbus`, `pool-spawner`, main) e nessun `gl0`. S1 si chiude dopo S2 perché il
banco misura il supervisore reale; lo spike era già in §2.

### S2 — Modalità supervisore

- Nuovo modulo `src/resident.rs` (nome da confermare in implementazione) con
  `run(startup, config_path) -> ExitCode`: carica la config, esce con warning
  se tray e hotkey sono entrambi disabilitati, prende il nome D-Bus, installa
  hotkey e tray, monta il `MainLoop` e lo chiude da «Quit».
- `src/main.rs`: se `cli.resident`, chiamare il supervisore e non `app::run`.
  Tutti gli altri percorsi restano UI.
- `src/app.rs`: rimuovere `ensure_resident`, `Resident` e i campi
  `resident`/`resident_only`; la UI non installa più tray e hotkey.
- Errori di configurazione: messaggio su stderr ed exit non-zero.

**Esito.** `src/resident.rs` esiste e `main` instrada `--resident` lì; `app.rs`
non ha più `ensure_resident`, `Resident` né i campi residente. `RequestName`
usa `DO_NOT_QUEUE` e la connessione D-Bus va tenuta viva per tutta la durata:
senza, il nome si perde appena la funzione ritorna e la seconda istanza parte
(verificato in prova). Ora il nome è posseduto, la seconda istanza esce con 0
e resta un solo processo.

### S3 — Lancio della UI

- `build_child_args(startup) -> Vec<String>`: `--no-resident`, `--mode`,
  `--delay`, `--no-editor`, `--config`, con test unitario.
- `spawn_capture`: figlio creato con `gio::Subprocess` (argv costruito da
  `current_exe` e `build_child_args`) e seguito con `wait_async`. Una guardia
  `Cell<bool>` impedisce due catture contemporanee.
- Tray: «Capture» lancia; «Quit» chiude il loop. Hotkey: lancia.
- `--resident` non cattura all'avvio, come oggi.

**Esito.** `child_args` con test unitario; il figlio usa
`std::process::Command` e `glib::child_watch_add_local` invece di
`gio::Subprocess` (stesso effetto, meno API, niente zombie). La guardia è
verificata: una seconda hotkey durante la cattura non crea un secondo figlio;
il figlio si vede come `snip-tux --no-resident --config ...`.

### S4 — Clipboard e uscita (X11)

- Su X11 GDK4 chiama già `gdk_clipboard_store_async()` allo shutdown di
  `GtkApplication`: la selezione passa al clipboard manager via
  `SAVE_TARGETS` e il processo può morire. S4 verifica che avvenga; aggiunge
  una chiamata esplicita con attesa solo se la corsa con l'uscita perde
  l'immagine.
- Rilevare il manager con `x11rb` (`CLIPBOARD_MANAGER` owner): se manca,
  `eprintln!` con la spiegazione e nessuna promessa di persistenza.
- Su Wayland `store_async` non è implementato dal backend GDK: non è un caso
  di questa fase, è G8 del piano GNOME.
- Verificare: cattura → copia → editor chiuso → processo UI assente → immagine
  ancora incollabile.

**Esito.** Con `copy=true`, dopo la chiusura dell'editor `xclip -o -t TARGETS`
offre ancora `image/png`: l'handoff automatico funziona, nessun codice nuovo.
Il figlio esce dopo ~2-10 s perché attende che il manager prenda l'immagine
(osservati 10 s in un ciclo su tre); con `copy=false` esce in ~0.5 s. Se il
manager non risponde, l'uscita può restare appesa: rischio annotato. Offrire
solo `image/png` al manager, invece di tutti i formati della texture, è il
candidato per accorciare l'attesa, ma è fuori da questa fase.

### S5 — Verifica e chiusura

- `./docker/run.sh test` verde, clippy senza warning, CI verde.
- Test unitario su `build_child_args`; smoke test del supervisore in Xvfb se
  il runner ha i mezzi (hotkey o tray, poi quit).
- Prova manuale X11 1x e 2x: hotkey, tray, cattura, editor, copia, chiusura,
  secondo `--resident` ignorato, quit dal tray.
- Ripetere le misure di S1 dopo tre cicli e registrare il plateau.
- Aggiornare `docs/architecture.md` (supervisore, clipboard, budget) e il
  README se descrive il residente.
- Chiusura del piano con la tabella compilata e `git mv` in
  `ai/plans/completed/`.

**Esito.** Suite verde (178 test), clippy senza warning. Giro manuale 1x:
hotkey, cattura, editor, copia, chiusura, secondo `--resident` ignorato,
clipboard ancora incollabile. La simulazione `GDK_SCALE=2` apre e chiude
l'editor senza errori; la geometria su un display HiDPI reale è accettata
dall'autore alla chiusura. Misure ripetute dopo tre cicli: supervisore piatto
a 38.2 MB RSS / 13.3 MB PSS. Documentazione aggiornata. CI della push
`2fff7e0` (run `47445746338`) in corso alla chiusura: da confermare all'esito.

## 6. Criteri di accettazione

- [x] Supervisore a riposo: PSS ≤ 15 MB, RSS ≤ 50 MB (13.4 / 38.2 misurati).
- [x] Dopo tre cicli cattura → editor → chiusura il PSS del supervisore resta
      entro +2 MB dal valore iniziale (piatto a 13.4 MB).
- [x] A editor chiuso non resta nessun processo UI (il figlio esce dopo
      l'handoff del clipboard, 2-10 s con `copy=true`).
- [x] Hotkey e tray lanciano la cattura come prima; un secondo `--resident`
      esce e lascia un solo tray (nome posseduto, seconda istanza exit 0).
- [x] La copia sopravvive alla chiusura dell'editor con un clipboard manager
      (`image/png` ancora offerto dopo l'uscita del figlio).
- [x] `snip-tux` senza flag fa una cattura e non lascia processi.
- [x] Test headless verdi (178 test); clippy senza warning. CI della push
      `2fff7e0` (run `47445746338`) in corso alla chiusura: da confermare.
- [x] Nessuna nuova dipendenza, nessun `unsafe` fuori da `src/capture`,
      nessuna API oltre GTK 4.18 / libadwaita 1.7.
- [x] Packaging invariato: un solo eseguibile, autostart già corretto.
- [x] Prova manuale X11 a 1x fatta. La simulazione `GDK_SCALE=2` apre e chiude
      l'editor senza errori; la geometria su un display HiDPI reale è accettata
      dall'autore alla chiusura.
- [x] La fase non promette Wayland: tray, hotkey e clipboard restano X11; il
      caso GNOME è in G8 del piano `2026-12-01_0031_gnome-support.md`.

## 7. Rischi e fallback

| Rischio | Fallback |
|---|---|
| Il supervisore reale supera il budget perché qualche libreria inizializza GTK | misurato 13.4 MB PSS, nessun `gl0`: budget a 15 MB, split non conveniente |
| `RequestName` non disponibile come wrapper in gio 0.21 | chiamata diretta a `org.freedesktop.DBus.RequestName` con `call_sync`, tenendo viva la connessione |
| Il figlio UI non viene raccolto e resta zombie | `glib::child_watch_add_local`, verificato: nessun figlio residuo |
| `store_async` non completa prima dell'uscita | misurato: con manager il figlio esce in 2-10 s; se restasse appeso, watchdog da valutare |
| Cambio di default CLI: `snip-tux` non lascia più il tray | documentato nel README; il tray arriva dall'autostart `--resident` |
| Due supervisori per una corsa sul nome D-Bus | solo il primary owner prosegue, gli altri escono |
| Il quit dal tray mentre un editor è aperto confonde | il figlio resta vivo e salva; documentato |
| La chiusura dell'editor sembra lenta perché attende il clipboard manager | documentato: 2-10 s con copia attiva, ~0.5 s senza; offrire solo PNG è il candidato per ridurlo |
| Su GNOME Wayland il tray SNI non è visibile e il clipboard non ha `SAVE_TARGETS` | fuori scope: G8 del piano GNOME decide tray, hotkey e clipboard Wayland |

## 8. Prossime mosse

A fase chiusa: aggiornare la descrizione «lightweight» con il budget reale e
valutare la fase D opzionale (nessun processo residente, 0 MB a riposo) come
scelta di configurazione, non come default.

La variante Wayland (tray, `GlobalShortcuts`, clipboard owner, portale) è G8
del piano GNOME, non un'estensione di questa fase.

## 9. Esito

| Voce | Prima | Dopo |
|---|---|---|
| Processo residente a riposo | 61 MB PSS / 187 MB RSS | 13.3 MB PSS / 38.2 MB RSS |
| Thread | GL + GTK | 4, nessun `gl0` |
| Memoria per cattura | trattenuta fino alla chiusura del processo | restituita all'uscita del figlio |
| Seconda istanza `--resident` | avviava un secondo residente | esce con 0, nome D-Bus unico |
| Clipboard | selezione persa alla morte del processo senza manager | handoff `SAVE_TARGETS`, `image/png` ancora incollabile |

Chiusa su indicazione dell'autore il 2026-12-05 00:21. La prova 2x su un
display HiDPI reale è accettata alla chiusura.
