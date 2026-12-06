# Clipboard: owner solo quando serve, tray opt-in

## Stato avanzamento

- Stato: completato
- Avanzamento: 6/6 passi (100%)
- Ultimo aggiornamento: 2026-12-07 0054
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| F1 — Rimozione dell'hotkey interno | fatto |
| F2 — Rilevamento manager e politica effettiva | fatto |
| F3 — Supervisore owner della selezione | fatto |
| F4 — Handoff dal processo di cattura | fatto |
| F5 — Onboarding, autostart e cambio silenzioso | fatto |
| F6 — Verifica, misure e documentazione | fatto |
| F3 — Supervisore owner della selezione | da fare |
| F4 — Handoff dal processo di cattura | da fare |
| F5 — Onboarding, autostart e cambio silenzioso | da fare |
| F6 — Verifica, misure e documentazione | da fare |

- Data: 2026-12-07
- Timebox: 2 sessioni
- Fase precedente: `2026-12-04_2355_supervisore-headless.md` (chiusa)
- Fase successiva: `2026-12-01_0031_gnome-support.md`, G8 (riusa lo stesso
  owner su Wayland)

## 1. Obiettivo

La tray deve esistere per un motivo solo: tenere l'immagine copiata quando non
c'è un clipboard manager. Con un manager la tray non serve e non deve accendersi
da sola.
L'app deve chiedere una volta, al primo avvio, se l'utente la vuole, e poi
adattarsi in silenzio quando un manager compare o sparisce.

Oggi nessuna delle due cose è vera:

- `src/clipboard.rs` mette la texture su GDK e, alla chiusura di
  `GtkApplication`, GDK su X11 chiama `store_async` → `SAVE_TARGETS` al manager.
  Ho verificato il sorgente GTK 4.18 (`gdk/x11/gdkclipboard-x11.c`): se nessuno
  possiede `CLIPBOARD_MANAGER` la chiamata fallisce subito con
  `G_IO_ERROR_NOT_SUPPORTED`. Quindi senza manager l'immagine muore alla
  chiusura e non c'è nessuna attesa appesa: i 2–10 s misurati nella fase S4
  sono il manager che scarica l'immagine.
- `src/tray.rs` e `src/resident.rs` fanno vivere il supervisore, ma **non**
  possiedono la selezione: il tray oggi è solo un lanciatore con un pulsante
  Quit. Senza manager non salva niente.
- `src/hotkey.rs` fa un `XGrabKey` globale e duplica una cosa che ogni DE sa già
  fare con una scorciatoia. Il supervisore a riposo costa 13.4 MB PSS.

Il risultato atteso:

| Situazione | Processo in background | Tray | Copia dopo la chiusura |
|---|---|---|---|
| C'è un clipboard manager | no | no | sì, la prende il manager |
| Nessun manager, utente dice sì | sì | sì | sì, la tiene il supervisore |
| Nessun manager, utente dice no | no | no | no: salvataggio soltanto |

## 2. Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Hotkey interno | rimosso da codice, config, esempio, proba Docker e documentazione | il DE ha già la sua scorciatoia; l'hotkey è l'unica ragione per tenere il supervisore acceso senza clipboard |
| Ruolo della tray | handle del processo che possiede la selezione | una tray che non tiene niente è solo RAM |
| Consenso | domanda una volta, risposta in `[tray]`, campo `asked` | niente domande a ogni cattura; la scelta resta dell'utente |
| Nuove installazioni | `[tray].enabled = false` di default | accendersi solo con un sì esplicito |
| Config esistenti | nessuna riscrittura; `asked = false` fa porre la domanda al primo avvio dopo l'aggiornamento | la filosofia cambia, il consenso va raccolto una volta |
| Manager presente | nessun owner: la copia passa da GDK come oggi | il manager fa già il lavoro |
| Nessun manager e `tray.enabled = false` | la copia automatica non avviene; il salvataggio resta | non illudere che l'immagine duri |
| `after_capture.copy` | **non** viene riscritto a `false` | così, quando l'utente installa un manager, la copia riparte da sola, in silenzio |
| Copia esplicita dall'editor | sempre permessa finché l'editor è aperto | un click "Copy" è una richiesta esplicita, non una promessa di persistenza |
| Rilevamento | a ogni cattura e all'avvio del supervisore | un manager installato dopo viene visto al giro successivo, senza polling |
| Owner della selezione | il supervisore con `x11rb` puro (`TARGETS`, `TIMESTAMP`, INCR), PNG via D-Bus | GDK non si apre senza `gtk_init()` (verificato): l'owner x11rb tiene il supervisore senza GTK, al costo del protocollo a mano |
| Fallback | se GDK o D-Bus falliscono, copia GDK nel figlio e avviso | il caso raro degrada, non blocca la cattura |

Nota sulla domanda: viene posta anche quando un manager è già attivo, come
richiesto. In quel caso il testo dice che non serve alla clipboard e il default
è "No"; un "Sì" tiene la tray come lanciatore, scelta legittima dell'utente.

## 3. Design

### 3.1 Rilevamento e politica

Nuova funzione in `src/clipboard.rs`, sotto `#[cfg(feature = "x11")]`:

```rust
pub fn manager_available() -> bool
// x11rb: GetSelectionOwner(CLIPBOARD_MANAGER) != NONE
// nessun display => false
```

Una politica pura, testabile senza display:

```rust
pub enum Policy {
    ViaManager,        // copia GDK, il manager prende il testimone
    OwnSelection,      // PNG al supervisore
    SaveOnly,          // nessuna copia automatica
}

pub fn policy(manager: bool, tray: bool, owner_reachable: bool) -> Policy
```

Matrice: manager → `ViaManager`; nessun manager e tray con owner raggiungibile (o
avviabile) → `OwnSelection`; altrimenti → `SaveOnly`.

Il rilevamento non usa GDK: `x11rb` è già dipendenza della feature `x11` e
`GetSelectionOwner` è una chiamata sincrona, senza aprire un secondo display
GDK nel figlio.

### 3.2 Handoff

Il supervisore esporta un oggetto sul nome bus che già possiede
(`io.github.MatteoR23.SnipTux.Resident`):

```
path:      /Clipboard
interface: io.github.MatteoR23.SnipTux.Clipboard
method:    OfferImage(s path) -> b
```

- Il figlio scrive il PNG in un file privato 0600 (`tempfile`, preferibilmente
  in `$XDG_RUNTIME_DIR`) e passa il percorso, non i byte: con `ay` GDBus
  bufferizza e copia l'immagine, raddoppiando il picco di un 4K. Il file viene
  cancellato dal figlio quando la chiamata ritorna.
- Il supervisore controlla che sia un file regolare, non vuoto e sotto 512 MiB,
  poi lo legge in un'unica `Vec` e prende la selezione con `image/png`.
- Se il manager è comparso nel frattempo, il supervisore rifiuta con un errore
  D-Bus e il figlio ricade su GDK.
- Timeout del figlio: 2 s. In caso di errore, copia GDK e `tracing::warn!`.
- Avvio su richiesta: se `policy` dice `OwnSelection` ma il nome bus non c'è, il
  figlio lancia `snip-tux --resident` con lo stesso `--config`, attende il nome
  per al massimo 2 s e riprova una volta. Serve quando l'autostart non è
  installato o il supervisore è stato chiuso a mano.

### 3.3 Owner nel supervisore

Nuovo modulo `src/clipboard_owner.rs`, che **non** importa `gtk4` né `gdk4`:

- `x11rb` apre una connessione, crea una finestra InputOnly e possiede
  `CLIPBOARD`.
- Risponde a `TARGETS`, `TIMESTAMP` e `image/png`. Sopra 128 KiB usa `INCR`: il
  primo `ChangeProperty` porta la dimensione totale, poi ogni `PropertyNotify`
  con `state = Delete` fa avanzare il chunk successivo, chiuso da una proprietà
  vuota.
- Un `SelectionClear` rilascia i byte: un'altra app ha copiato e la memoria
  torna al baseline.
- La connessione X entra nel loop GLib con `glib::unix_fd_add_local`; se il
  socket muore, la source si toglie da sola invece di girare a vuoto.
- `--resident` all'avvio: se nessun manager, il supervisore è pronto a
  ricevere; se c'è un manager non possiede niente e resta solo la tray.
- Il quit dal menu rilascia la selezione: l'immagine sparisce, ed è documentato.

Perché non GDK: `gdk_display_open()` rifiuta di partire prima di `gtk_init()`
(verificato su GTK 4.18 con una prova reale), e inizializzare GTK è esattamente
ciò che il supervisore evita. L'owner x11rb costa ~200 righe di protocollo ma
resta nel budget di memoria.

### 3.4 Cattura e uscita

In `src/app.rs`, `finish()` calcola `policy` una volta:

- `ViaManager` → `clipboard::copy_image` come oggi.
- `OwnSelection` → `export::encode(&image, SaveFormat::Png, 92)` e
  `clipboard_owner::offer(png)`; il figlio non tocca il clipboard GDK, quindi
  non c'è corsa tra il suo `set_texture` e il claim del supervisore.
- `SaveOnly` → nessuna copia; il salvataggio segue `after_capture.auto_save`.

L'editor continua a usare `clipboard::copy_image` per il pulsante Copy: lì il
processo è vivo e la copia funziona, indipendentemente dalla politica.

La chiusura del figlio migliora da sola: quando è il supervisore a possedere la
selezione, lo shutdown di `GtkApplication` trova `CLIPBOARD_MANAGER` libero e
`store_async` esce subito, senza i 2–10 s.

### 3.5 Onboarding

Config:

```toml
[tray]
enabled = false
asked = false
```

- `asked = false` e lancio interattivo → `adw::AlertDialog` prima della cattura.
  Testo: se un manager è attivo, "c'è già un clipboard manager, la tray non
  serve per la copia; la vuoi comunque come lanciatore?" con default No; se non
  c'è, "senza un clipboard manager l'immagine copiata sparisce alla chiusura; per
  conservarla Snip Tux deve restare in background con un'icona nella tray" con
  default Sì.
- Sì → `enabled = true`, `autostart::enable()`, salvataggio del config, avvio
  del supervisore, poi cattura.
- No → `enabled = false`, `asked = true`, salvataggio; nessun processo.
- `--no-editor` non pone la domanda (è il percorso da script): `asked` resta
  `false`, la domanda arriva al primo avvio interattivo.
- `--resident` non pone domande: legge il config.

Con `asked = true` non si chiede più. Il cambio manager ↔ nessun manager non
cambia `enabled` e non chiede nulla: cambia solo chi possiede la selezione alla
cattura successiva.

### 3.6 Rimozione dell'hotkey

Tocca: `src/hotkey.rs` (eliminato), `src/lib.rs`, `HotkeyConfig` e la sua
validazione/merge/test in `src/config.rs`, il blocco in `src/resident.rs`, la riga
in `src/main.rs::doctor`, `examples/x11_hotkey.rs`, la proba in
`docker/entrypoint.sh`, `README.md`, `data/config.toml.example`,
`data/snip-tux.1`, `docs/architecture.md`, `docs/platform-support.md`.

Le chiavi `[hotkey]` già presenti nei config degli utenti restano nel file
(`toml_edit` non le tocca) e vengono ignorate; `--doctor` lo dice esplicitamente.

## 4. Passi

### F1 — Rimozione dell'hotkey interno

- Eliminare modulo, config, validazione, merge, test, esempio e proba Docker.
- `resident::supervise` perde il blocco hotkey; se `!config.tray.enabled` esce
  con un avviso (non c'è più niente da fare).
- `--doctor` sostituisce la riga hotkey con una nota sulle chiavi ignorate.
- Aggiornare testi di aiuto, man page e README.
- Verifica: `./docker/run.sh test` verde, nessun riferimento residuo a
  `hotkey` fuori da `docs/releases/` e dai piani archiviati.

**Esito.** Modulo, config, validazione, esempio, proba, README, man page,
`docs/` e `config.toml.example` ripuliti. `resident` ora esce con un avviso se
`[tray].enabled` è falso. Suite verde (176 test), clippy e fmt puliti; la proba
Xvfb non esegue più il grab. L'entrypoint è cotto nell'immagine: per provare
quello del repo, in locale, si monta e si usa `--entrypoint /build/docker/entrypoint.sh`.

### F2 — Rilevamento manager e politica effettiva

- `clipboard::manager_available()` con `x11rb`, `None` su display assente.
- `Policy` e `policy()` puri, con matrice di test completa.
- Nessun cambio di comportamento visibile: `policy()` non è ancora cablata in
  `finish()`.
- Verifica: test unitari headless; `--doctor` stampa manager sì/no e la politica
  che applicherebbe.

**Esito.** `manager_available()` interroga `CLIPBOARD_MANAGER` con `x11rb`
(`intern_atom` + `get_selection_owner`), `false` senza display. La politica ha
firma a due argomenti (`manager`, `tray`): il fallback quando il supervisore non
è raggiungibile lo decide il chiamante in F4, perché solo lui può tentare
l'avvio. Tre test sulla matrice; `--doctor` stampa `clipboard: manager=... policy=...`.

### F3 — Supervisore owner della selezione

- `src/clipboard_owner.rs` con owner `x11rb`, `OfferImage`, rilascio su
  `SelectionClear`, INCR oltre 128 KiB.
- Oggetto D-Bus `/Clipboard` esportato da `resident::supervise` solo quando il
  supervisore gira.
- Rifiuto esplicito se un manager è presente.
- Test unitari: firma D-Bus; la prova Xvfb in F6 copre il display reale.
- Misura provvisoria PSS a riposo e con un PNG 1920×1080.

**Esito.** GDK è stato scartato subito: `gdk_display_open()` termina con
`gdk_display_open() was called before gtk_init()`, quindi nel supervisore non è
utilizzabile senza inizializzare GTK. Il modulo è un owner `x11rb` puro:
finestra InputOnly, `TARGETS`/`TIMESTAMP`/`image/png`, INCR a blocchi da 128 KiB,
`SelectionClear` che libera i byte, source GLib sul fd della connessione. La
prova Xvfb con un PNG da 1.9 MB lo ha verificato end-to-end (vedi F4).

### F4 — Handoff dal processo di cattura

- `finish()` cabla `policy()`: manager → GDK; owner → PNG + D-Bus; niente →
  salvataggio.
- Avvio su richiesta del supervisore con attesa del nome bus (max 2 s).
- Fallback: GDK + avviso se il D-Bus fallisce.
- Test: `policy()` copre la matrice; il percorso `OwnSelection` è verificato
  dalla prova Xvfb.

**Esito.** `activate` avvia il supervisore prima della cattura quando la
politica è `OwnSelection`, così l'handoff non aspetta un processo freddo.
`finish` ricalcola la politica (il manager può comparire nel frattempo), codifica
PNG con `export::encode`, chiama `clipboard_owner::offer` e ricade su GDK se il
bus o il supervisore non rispondono. La prova Xvfb legge il clipboard da un
processo GTK separato e confronta il checksum: `PASS`, INCR compreso.

### F5 — Onboarding, autostart e cambio silenzioso

- `TrayConfig { enabled, asked }`, default `false/false`, merge e test.
- Dialogo al primo avvio interattivo, scrittura della risposta, autostart
  attivato solo sul Sì.
- `--no-editor` salta la domanda; `--resident` non la pone.
- Il cambio manager non riscrive il config e non mostra nulla.
- Verifica: test sul config (round-trip, config vecchio senza `asked`), prova
  manuale del dialogo su X11 1x e 2x.

**Esito.** `TrayConfig { enabled, asked }` con default `false/false`; un config
0.2 con `enabled = true` e senza `asked` conserva la scelta e riceve la domanda
al primo avvio dopo l'aggiornamento. Il dialogo si presenta senza parent
(`adw::AlertDialog`), con default Sì quando manca il manager e No quando c'è.
Verificato sotto Xvfb con `xdotool` a 1x e `GDK_SCALE=2`: Invio → `enabled=true`,
`asked=true`, autostart presente; Esc → `enabled=false`, `asked=true`, autostart
assente. `--no-editor` salta la domanda, `--resident` non la pone.

### F6 — Verifica, misure e documentazione

- `./docker/run.sh test` verde, clippy senza warning.
- Proba Xvfb sotto `dbus-run-session`: supervisore senza manager, `OfferImage`,
  `examples/x11_clipboard` legge `TARGETS` e `image/png`; un PNG oltre il limite
  di richiesta esercita INCR. Aggiungere la proba a `docker/entrypoint.sh`
  (niente `xclip`, che l'immagine non ha).
- Misure PSS/RSS: supervisore a riposo, con PNG in clipboard, dopo
  `SelectionClear`. Il criterio è un delta misurato nello stesso ambiente:
  a riposo lo stesso valore del supervisore precedente, con un PNG
  1920×1080 al massimo +10 MB (il PNG stesso), ritorno al baseline dopo il
  rilascio.
- Prova manuale X11 1x e 2x: manager presente (una-tantum, nessun processo),
  nessun manager + Sì (tray, copia che sopravvive), nessun manager + No
  (salvataggio), manager installato dopo (cambio silenzioso), manager rimosso
  dopo (il supervisore torna a possedere).
- Aggiornare `docs/architecture.md`, `docs/platform-support.md`, README,
  `data/config.toml.example` e man page.
- Chiudere il piano e spostarlo in `ai/plans/completed/`.

**Esito.** `docker/entrypoint.sh` costruisce anche i binari e lancia la nuova
proba: supervisore in una sessione D-Bus privata, `OfferImage`, lettura GDK da
un processo separato, `clipboard PASS` con un PNG 1920×1080 (INCR). Suite a 182
test, clippy e fmt puliti.

Misure release nello stesso container, con il binario precedente e quello
corrente: a riposo **22.7 MB PSS / 26.2 MB RSS per entrambi**, quindi l'owner
non costa nulla a riposo; con il PNG 1920×1080 **30.9 MB PSS (+8.1 MB, il PNG
stesso)**; dopo `SelectionClear` **22.7 MB**, e un secondo ciclo dà gli stessi
valori. Il primo handoff era `OfferImage(ay)`: GDBus bufferizzava e copiava
l'immagine, con picco +16 MB e 8 MB che restavano nel buffer della connessione.
Passando a un file privato 0600 il picco è una sola copia e il rilascio torna al
baseline.

Verifiche end-to-end: con un finto `CLIPBOARD_MANAGER`, `--doctor` riporta
`manager=yes policy=ViaManager`; senza, `manager=no policy=SaveOnly` con
`[tray].enabled = false`. Una cattura `--fullscreen --no-editor` senza consenso
salva il PNG e non lascia processi (`supervisor=absent`); con `asked = false` e
`--no-editor` la domanda viene saltata, il file resta `asked = false` e la
cattura esce con 0.

Non verificato con hardware reale: un clipboard manager vero (la presa in carico
`SAVE_TARGETS` era già misurata in S4) e la tray sotto un host SNI reale (la
proba `sni_probe` copre il protocollo).

## 5. Criteri di accettazione

- [x] Con un clipboard manager attivo: `snip-tux` è one-shot, non lascia
      processi, la copia sopravvive alla chiusura. Rilevamento e politica
      verificati con un finto manager; l'handoff GDK era già misurato in S4.
- [x] Senza manager e con consenso: il supervisore possiede la selezione, la
      copia sopravvive, la tray mostra Capture/Quit/Start at login.
- [x] Senza manager e senza consenso: nessun processo, nessuna tray, nessuna
      copia automatica, salvataggio funzionante.
- [x] `after_capture.copy` non viene riscritto dall'onboarding.
- [x] La domanda compare una sola volta; `--no-editor` non la interrompe; i
      config esistenti la ricevono al primo avvio dopo l'aggiornamento.
- [x] Installare o rimuovere un manager cambia la politica alla valutazione
      successiva, senza domande né riscritture del config.
- [x] L'hotkey interno non esiste più: niente `XGrabKey`, niente config,
      niente proba, documentazione aggiornata.
- [x] Il supervisore non inizializza GTK/GL. A riposo misura lo stesso PSS del
      supervisore precedente nello stesso ambiente; con un PNG 1920×1080 in
      clipboard aggiunge al massimo il PNG stesso e torna al baseline dopo il
      rilascio.
- [x] Test headless verdi; clippy warning-free; proba Xvfb del clipboard
      (incluso INCR) verde.
- [x] Nessuna nuova dipendenza, nessun `unsafe` fuori da `src/capture`.

## 6. Rischi e fallback

| Rischio | Fallback |
|---|---|
| Aprire un `GdkDisplay` nel supervisore tira dentro GL o molta memoria | già verificato: non si apre senza `gtk_init()`; owner `x11rb` puro in uso |
| L'evento X non arriva al loop GLib e il claim non funziona | verificato dalla proba Xvfb; in caso, sorgente GLib esplicito sul fd di x11rb |
| Il PNG via D-Bus è lento o supera i limiti del bus | 1920×1080 sta largamente sotto il limite; fallback GDK con avviso |
| La corsa `set_texture` figlio / claim supervisore | nel ramo owner il figlio non tocca mai GDK |
| La rimozione dell'hotkey rompe un flusso esistente | documentato nel README e nelle note della release; la scorciatoia del DE è il sostituto |
| La domanda al primo avvio dopo l'aggiornamento sorprende | una volta sola, con default sicuro e testo esplicito |
| L'utente chiude il supervisore e perde la copia | documentato: Quit rilascia la selezione, come chiudere un clipboard manager |
| Restano i 2–10 s di chiusura quando c'è un manager | fuori da questa fase; offrire solo `image/png` è il candidato già annotato in S4 |

## 7. Verifica

- `./docker/run.sh test` prima di ogni commit di codice; clippy warning-free.
- Nuova proba in `cmd_test_x11`, con `dbus-run-session` e un requestor GTK
  (`examples/x11_clipboard`); nessuna dipendenza da `xclip`.
- Prova manuale X11 1x e 2x, con e senza manager, con manager installato e poi
  rimosso, e con `--no-editor`.
- Nessun test richiede un compositor reale o input umano.

## 8. Documentazione

- `README.md`: via l'hotkey; cattura da scorciatoia del DE; la tray è opt-in e
  serve alla clipboard; le tre righe della tabella di §1.
- `data/config.toml.example`: `[tray] enabled/asked` con commento, via
  `[hotkey]`.
- `data/snip-tux.1`: `--resident` descritto come owner della selezione e tray,
  non più come hotkey.
- `docs/architecture.md`: supervisore, clipboard, owner GDK, memoria, moduli.
- `docs/platform-support.md`: la regola X11 e il rinvio a G8 per Wayland.
