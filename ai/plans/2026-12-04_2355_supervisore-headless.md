# Supervisore headless (X11): tray e hotkey senza GTK

## Stato avanzamento

- Stato: pronto
- Avanzamento: 0/5 passi (0%)
- Ultimo aggiornamento: 2026-12-05 0006
- In corso: —
- Bloccato da: —
- Prossima azione: attendere l'ok dell'autore, poi S1

| Passo | Stato |
|---|---|
| S1 — Banco di misura | da fare |
| S2 — Modalità supervisore | da fare |
| S3 — Lancio della UI | da fare |
| S4 — Clipboard e uscita | da fare |
| S5 — Verifica e chiusura | da fare |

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
senza split del crate e senza due eseguibili nel pacchetto. Se il supervisore
reale dovesse superare il budget (S1), il fallback è lo split, che richiede
una decisione sul packaging e non si fa in questa fase.

## 3. Architettura

Due ruoli dello stesso eseguibile:

- **supervisore** (`snip-tux --resident`): `glib::MainLoop`, config, hotkey
  X11, tray D-Bus. Nessun `adw::Application`, nessun `gtk4::init()`. Possiede
  il nome D-Bus `io.github.MatteoR23.SnipTux.Resident` con `RequestName`; se
  non è il primo owner esce in silenzio.
- **UI** (`snip-tux`, una cattura): il percorso attuale, `adw::Application`
  con l'app id, overlay, editor, uscita a editor chiuso.

Il supervisore lancia la UI come figlio con `--no-resident` e gli argomenti di
cattura correnti (mode, delay, no-editor, config). `gio::Subprocess` con
`wait_async` tiene traccia del figlio e lo raccoglie; una seconda attivazione
mentre una cattura è in corso viene ignorata. Il tray «Quit» chiude il
supervisore, non il figlio: un editor aperto resta dell'utente.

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
| Split del crate | non serve: spike 5.2 MB PSS; si rivaluta solo se S1 sfora |
| Packaging | invariato: un binario, autostart già `--resident` |
| Single instance supervisore | `RequestName` su `.Resident` via `gio` |
| Default CLI | `snip-tux` = una cattura; `--resident` = supervisore. `--no-resident` resta accettato |
| Tray e hotkey | solo nel supervisore; `ensure_resident` sparisce dalla UI |
| Lancio UI | `gio::Subprocess` con `--no-resident` e gli argomenti correnti |
| Attivazione durante una cattura | ignorata dal supervisore |
| Uscita UI | dopo l'editor; su X11 il clipboard passa al manager con lo store automatico di `GtkApplication`; nessun processo residuo |
| Errori di config nel supervisore | stderr ed exit, niente finestra GTK |
| Piattaforma | X11; Wayland è G8 del piano GNOME |
| Clipboard X11 | `store_async` è già chiamata da `GtkApplication` allo shutdown (backend X11, `SAVE_TARGETS`); S4 verifica, non riscrive |
| Wayland | fuori scope: niente tray SNI su GNOME stock, hotkey da `GlobalShortcuts`, clipboard senza `SAVE_TARGETS` |

## 5. Passi operativi

### S1 — Banco di misura

- Misurare il supervisore reale a riposo: `Pss`, `Rss`, `Anonymous`, thread.
  Budget: PSS ≤ 10 MB, RSS ≤ 50 MB. Se sfora, fermarsi e valutare lo split.
- Registrare i numeri in questo piano, insieme a quelli dello spike.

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

### S3 — Lancio della UI

- `build_child_args(startup) -> Vec<String>`: `--no-resident`, `--mode`,
  `--delay`, `--no-editor`, `--config`, con test unitario.
- `spawn_capture`: figlio creato con `gio::Subprocess` (argv costruito da
  `current_exe` e `build_child_args`) e seguito con `wait_async`. Una guardia
  `Cell<bool>` impedisce due catture contemporanee.
- Tray: «Capture» lancia; «Quit» chiude il loop. Hotkey: lancia.
- `--resident` non cattura all'avvio, come oggi.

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

## 6. Criteri di accettazione

- [ ] Supervisore a riposo: PSS ≤ 10 MB, RSS ≤ 50 MB.
- [ ] Dopo tre cicli cattura → editor → chiusura il PSS del supervisore resta
      entro +2 MB dal valore iniziale.
- [ ] A editor chiuso non resta nessun processo UI.
- [ ] Hotkey e tray lanciano la cattura come prima; un secondo `--resident`
      esce e lascia un solo tray.
- [ ] La copia sopravvive alla chiusura dell'editor con un clipboard manager;
      senza, il warning è chiaro.
- [ ] `snip-tux` senza flag fa una cattura e non lascia processi.
- [ ] Test headless verdi; clippy senza warning; CI verde.
- [ ] Nessuna nuova dipendenza, nessun `unsafe` fuori da `src/capture`,
      nessuna API oltre GTK 4.18 / libadwaita 1.7.
- [ ] Packaging invariato: un solo eseguibile, autostart già corretto.
- [ ] Prova manuale X11 1x e 2x registrata nel piano.
- [ ] La fase non promette Wayland: tray, hotkey e clipboard restano X11; il
      caso GNOME è in G8 del piano `2026-12-01_0031_gnome-support.md`.

## 7. Rischi e fallback

| Rischio | Fallback |
|---|---|
| Il supervisore reale supera il budget perché qualche libreria inizializza GTK | split del crate; richiede una decisione sul packaging, si chiede all'autore |
| `RequestName` non disponibile come wrapper in gio 0.21 | chiamata diretta a `org.freedesktop.DBus.RequestName` con `call_sync` |
| Il figlio UI non viene raccolto e resta zombie | `gio::Subprocess::wait_async`; in alternativa `glib::child_watch_add_local` |
| `store_async` non completa prima dell'uscita | attendere il callback con un timeout breve; se manca il manager, il warning copre il caso |
| Cambio di default CLI: `snip-tux` non lascia più il tray | documentato nel README; il tray arriva dall'autostart `--resident` |
| Due supervisori per una corsa sul nome D-Bus | solo il primary owner prosegue, gli altri escono |
| Il quit dal tray mentre un editor è aperto confonde | il figlio resta vivo e salva; documentato |
| Su GNOME Wayland il tray SNI non è visibile e il clipboard non ha `SAVE_TARGETS` | fuori scope: G8 del piano GNOME decide tray, hotkey e clipboard Wayland |

## 8. Prossime mosse

A fase chiusa: aggiornare la descrizione «lightweight» con il budget reale e
valutare la fase D opzionale (nessun processo residente, 0 MB a riposo) come
scelta di configurazione, non come default.

La variante Wayland (tray, `GlobalShortcuts`, clipboard owner, portale) è G8
del piano GNOME, non un'estensione di questa fase.
