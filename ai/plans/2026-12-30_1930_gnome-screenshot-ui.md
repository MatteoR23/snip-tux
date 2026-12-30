# UI screenshot nativa GNOME su Wayland

## Stato avanzamento

- Stato: in corso
- Avanzamento: 3/4 passi (75%)
- Ultimo aggiornamento: 2026-12-30 1932
- In corso: S4 — verifica reale GNOME, PSS e chiusura
- Bloccato da: serve la verifica manuale della UI GNOME interattiva e del Flatpak
- Prossima azione: provare la UI nativa GNOME sul binario installato e riportare l'esito

| Passo | Stato |
|---|---|
| S1 — Richiesta interattiva e decodifica PNG | fatto |
| S2 — Integrazione flusso app, cancellazione e cleanup | fatto |
| S3 — Test, documentazione e verifica Flatpak | fatto |
| S4 — Verifica reale GNOME, PSS e chiusura | in corso |

- Data: 2026-12-30
- Timebox: 1 sessione
- Fase precedente: overlay GNOME per-monitor (completata)
- Fase successiva: —

## Obiettivo

Su GNOME Wayland l’overlay di Snip Tux non può attraversare i monitor e il
portale Screenshot non-interattivo mostra per forza la flash di GNOME Shell
(`flash=true` fisso in `xdg-desktop-portal-gnome`). L’autore ha scelto
l’opzione 2: su GNOME Wayland la selezione viene delegata alla UI nativa di
GNOME tramite `org.freedesktop.portal.Screenshot` con `interactive: true`.

La UI nativa GNOME copre tutti i monitor, gestisce area/schermo/finestra e
DPI/rotazioni, non usa la flash del portale e funziona anche dentro Flatpak
senza nuove dipendenze o permessi. Il PNG già ritagliato viene importato
direttamente nell’editor di Snip Tux; l’overlay congelato e la barra modalità
non vengono mostrati su GNOME Wayland.

Non cambiano:

- X11: cattura XShm + canvas override-redirect + EWMH, come oggi;
- KDE/wlroots: portale Screenshot + overlay per-monitor/layer-shell come oggi;
- editor, annotazioni, OCR, export, clipboard, configurazione e packaging.

## Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Piattaforma | Usare la UI nativa solo su GNOME Wayland (`is_wayland_session()` e desktop GNOME); su GNOME Xorg resta il backend X11 | Isola il comportamento nuovo e non tocca X11 né KDE/wlroots |
| Chiamata al portale | `Screenshot(parent_window="", options={interactive: true, modal: true, handle_token})`; niente finestra parent temporanea in questo percorso | GNOME reindirizza `interactive=true` a `InteractiveScreenshot`; il controllo permessi del frontend è saltato perché la UI di sistema è il consenso |
| Risultato | Leggere l’URI PNG restituito dal portale, decodificarlo in `RgbaImage` e creare direttamente il `Document` (scala 1) senza passare da `overlay::select` | La UI GNOME restituisce già l’immagine ritagliata; non servono frame desktop né selezione Snip Tux |
| Annullamento | Se l’utente chiude la UI GNOME (risposta 1/2 o success=false del backend), trattare come cancellazione pulita: `Ok(None)`, chiusura dell’app senza dialog d’errore | Coerente con il comportamento richiesto: rifiuto/annullamento chiude e il prossimo avvio ripropone la UI (nessun permesso persistente) |
| Modalità | `--rect`, `--window`, `--fullscreen`, freeform e modalità da config non controllano la UI GNOME: è GNOME a offrire area/schermo/finestra; `--no-editor`, `--delay`, config e salvataggio/editor restano attivi | Il portale interattivo v2 non ha un parametro per preselezionare il target; documentare il limite |
| File salvato da GNOME | Dopo aver letto il PNG, rimuovere il file creato dalla UI GNOME (best effort, solo URI locale) per evitare una copia doppia in `~/Pictures/Screenshots` | La UI nativa salva sempre in Pictures e copia negli appunti; Snip Tux gestisce già editor/copia/salvataggio |
| Permessi | Il flusso interattivo non usa il PermissionStore; il reset del permesso negato e il dialog Allow/Deny restano solo per il percorso non-interattivo (KDE/wlroots/fallback) | La UI di GNOME è già consenso; niente stato “no” persistente da dover resettare |
| Flatpak | Nessun nuovo permission o dipendenza: il portale `org.freedesktop.portal.Screenshot` interattivo è già disponibile nel sandbox e il PNG in `xdg-pictures` è leggibile | Deve funzionare dentro Flatpak senza `--talk-name` né PipeWire |
| Fallback | Se `interactive=true` fallisce per errore del backend (non annullamento), mostrare errore chiaro; non tornare silenziosamente alla flash del portale | Evita di nascondere regressioni GNOME |

## Precondizioni

- `./docker/run.sh test` verde sul commit di partenza.
- Ok esplicito dell’autore al piano.
- Sessione GNOME Wayland reale con due monitor per la verifica manuale (host
  Fedora 45 dell’autore) e Flatpak locale installato per il test sandbox.
- L’host deve poter leggere/scrivere `~/Pictures/Screenshots` (manifest Flatpak
  ha già `--filesystem=xdg-pictures`).
- Restano validi i vincoli: nessuna dipendenza nuova, API floor GTK 4.18 /
  libadwaita 1.7, X11 non deve regredire.

## Passi operativi

### S1 — Richiesta interattiva e decodifica PNG

- In `src/capture/portal.rs`:
  - esporre una funzione/percorso per la cattura interattiva GNOME che:
    - costruisca i parametri `(sa{sv})` con `interactive: true`, `modal: true`,
      `handle_token` e `parent_window=""`;
    - invii `org.freedesktop.portal.Screenshot.Screenshot`;
    - gestisca la risposta `Response`: codice 0 + `uri`, codice 1/2 o
      `uri` assente come annullamento pulito;
    - legga il PNG con `read_uri`, lo decodifichi in `RgbaImage` e validi che
      non sia vuoto;
    - restituisca l’immagine o un esito di cancellazione tipizzato;
  - non creare la finestra parent Wayland in questo percorso;
  - non passare dal `frames_from_png` / slicing multi-monitor per GNOME
    interattivo.
- Aggiungere una funzione pura per riconoscere il target GNOME Wayland (test su
  `XDG_CURRENT_DESKTOP`/`XDG_SESSION_TYPE` senza mutare l'ambiente globale nei
  test) e test unitari sui parametri D-Bus `interactive=true` e sul parsing
  della risposta.
- Test unitari di decodifica PNG interattivo (immagine valida, vuota/corrotta,
  annullamento).

### S2 — Integrazione flusso app, cancellazione e cleanup

- In `src/app.rs::capture`:
  - su GNOME Wayland usare il nuovo percorso interattivo prima di
    `capture::connect()` / `overlay::select`;
  - su successo creare `Document::new(image)` (o `Composition` con scala 1) e
    restituirlo a `finish` come oggi, così editor, `--no-editor`, copia,
    autosave e OCR funzionano senza duplicare codice;
  - su cancellazione restituire `Ok(None)` così `begin_capture` chiude l’app
    senza finestra d’errore;
  - su errore reale mostrare l’errore con il percorso esistente;
  - rispettare `--delay` prima di aprire la UI GNOME; ignorare sul percorso
    GNOME le modalità di selezione (documentato).
- Cleanup best effort del file PNG creato da GNOME dopo la lettura:
  - eliminare solo se l’URI è locale e il file esiste; loggare a debug in caso
    di fallimento; non bloccare la cattura se il cleanup fallisce.
- Aggiornare eventuali test di `app` per il nuovo esito diretto e verificare
  che X11/KDE continuino a passare da `overlay::select`.

### S3 — Test, documentazione e verifica Flatpak

- Test headless:
  - `cargo test --locked --all-features`: tutti i test esistenti + nuovi test
    su parametri interattivi, risposta/cancellazione, decodifica, cleanup;
  - `./docker/run.sh test` (fmt, clippy, asset, Xvfb/tray/clipboard) per
    verificare che X11 e il percorso condiviso non regrediscano.
- Documentazione:
  - `docs/platform-support.md`: GNOME Wayland ora usa UI screenshot nativa
    (`interactive: true`) con selezione multi-monitor delegata a GNOME; niente
    overlay Snip Tux su GNOME; restano i limiti su KDE/wlroots; aggiornare la
    matrice e le note su flash/permessi;
  - `docs/faq.md`: spiegare che su GNOME si usa la UI di sistema, che
    `--rect`/`--window`/`--fullscreen`/freeform non controllano quella UI, che
    annullare chiude l’app e che al riavvio la UI viene riproposta;
  - `docs/architecture.md`, `docs/comparison.md`, `README.md`: aggiornare la
    descrizione del backend GNOME e dei limiti;
  - `packaging/flatpak/README.md`: verificare che non servano nuovi permessi.
- Flatpak:
  - ricostruire/localizzare il Flatpak con il nuovo sorgente (manifest
    invariato salvo eventuale nota) e verificare che il percorso interattivo
    apra la UI GNOME e importi il PNG nel sandbox senza errori di permessi.

### S4 — Verifica reale GNOME, PSS e chiusura

- Test manuale GNOME Wayland dual-monitor (host Fedora 45):
  - avvio `snip-tux`: si apre la UI nativa GNOME, senza flash del portale
    Screenshot e senza dialog Allow/Deny;
  - selezione area/schermo/finestra anche a cavallo o su un solo monitor;
  - conferma: l’editor si apre con l’immagine ritagliata corretta; nessun
    overlay Snip Tux;
  - chiusura/annullamento della UI: l’app termina senza errore e al successivo
    avvio la UI GNOME ricompare;
  - verificare che il file doppio creato da GNOME in `~/Pictures/Screenshots`
    venga rimosso (se non disattivato dal lockdown) e che il clipboard/editor
    funzionino;
  - verificare `--no-editor` e `--delay` sul percorso GNOME.
- Test Flatpak reale su GNOME Wayland: stesso flusso dentro il sandbox.
- Misurare PSS prima/dopo con il protocollo di
  `ai/plans/completed/2026-12-04_2312_ram-editor.md` sul percorso GNOME
  interattivo (baseline: cattura portal non-interattiva con overlay) e
  registrare i numeri; nessuna regressione non giustificata.
- Verificare X11 (`test-x11` e suite) e, se disponibile, KDE/wlroots: nessuna
  regressione.
- Aggiornare stato, esito e deviazioni; spostare il piano in
  `ai/plans/completed/` con `git mv` nel commit di chiusura.

## Criteri di accettazione

- [ ] Su GNOME Wayland la cattura usa il portale Screenshot con
      `interactive: true` e apre la UI nativa GNOME su tutti i monitor, senza
      flash del portale Screenshot.
- [ ] La selezione/annullamento della UI GNOME viene gestita correttamente:
      conferma apre l’editor con il PNG corretto; annullamento chiude l’app
      senza errore e il riavvio ripropone la UI.
- [ ] `--rect`, `--window`, `--fullscreen`, freeform e mode da config sono
      documentati come non applicabili alla UI GNOME; `--delay`/`--no-editor`
      funzionano.
- [ ] Il file PNG creato da GNOME viene letto e rimosso best effort senza
      rompere il flusso se il cleanup fallisce.
- [ ] Il percorso GNOME non crea la finestra parent Wayland temporanea e non
      dipende dal PermissionStore; il percorso non-interattivo resta invariato.
- [ ] X11 e KDE/wlroots non regrediscono; `./docker/run.sh test` e i test
      Python/Flatpak sono verdi; nessuna dipendenza nuova.
- [ ] Il Flatpak locale funziona con la UI GNOME interattiva senza nuovi
      permessi.
- [ ] PSS misurato e registrato.
- [ ] Piano aggiornato e spostato in `ai/plans/completed/` nel commit di
      chiusura.

## Esito parziale (2026-12-30 1932)

- **S1 — fatto.** `src/capture/portal.rs` aggiunge
  `PortalSource::capture_interactive()` / `capture_interactive()`: chiamata
  `Screenshot` con `interactive: true`, `modal: true`, `parent_window=""`,
  nessuna finestra parent e nessun PermissionStore; risposta 0 con URI →
  decodifica PNG; risposta 1/2 o URI assente → cancellazione pulita; cleanup
  best effort del file locale creato da GNOME. Riconoscimento GNOME Wayland
  isolato con test puro.
- **S2 — fatto.** `app.rs::capture` instrada GNOME Wayland direttamente a
  `Document::new(image)` senza overlay; cancellazione → `Ok(None)` e chiusura
  pulita; errori reali passano da `show_error`. X11 e KDE/wlroots restano sul
  percorso esistente.
- **S3 — fatto (test automatici e documentazione).** 213 test Rust verdi,
  clippy pulito, `./docker/run.sh test` verde (fmt, clippy, test, asset, Xvfb,
  tray, clipboard). Aggiornati `docs/platform-support.md`, `docs/faq.md`,
  `docs/architecture.md`, `docs/comparison.md`, `README.md` e
  `packaging/flatpak/README.md`; il manifest Flatpak non richiede nuovi
  permessi. RPM ricompilato e reinstallato.
- **S4 — in corso.** Manca la prova manuale interattiva sulla UI GNOME reale
  (selezione/annullamento, multi-monitor, file in Pictures, Flatpak reale) e la
  misura PSS sul nuovo percorso; non dichiaro verificato ciò che non ho potuto
  automatizzare senza interagire con la UI.

## Rischi e fallback

| Rischio | Fallback |
|---|---|
| GNOME UI salva sempre una copia in `~/Pictures/Screenshots` e copia negli appunti | Rimuovere il file appena creato dopo la lettura (best effort); la clipboard viene gestita dal flusso Snip Tux; documentare l’eventuale residuo se il lockdown impedisce il salvataggio |
| L’URI restituito non è leggibile nel sandbox Flatpak | Il manifest ha già `--filesystem=xdg-pictures`; verificare con test Flatpak reale; se GNOME scrive fuori, usare il file chooser/portal documenti o segnalare l’errore |
| La UI GNOME non rispetta i flag di modalità di Snip Tux | Documentare che su GNOME la modalità è scelta nella UI di sistema; non tentare di forzarla |
| La UI GNOME cambia API/comportamento tra versioni | Usare solo il contratto pubblico del portale (`interactive=true`, `Response` con `uri`); test manuale per versione GNOME supportata |
| L’annullamento della UI arriva come codice 2 (errore generico) | Trattare codice 1/2 senza `uri` come cancellazione nel percorso interattivo; testare chiusura e riavvio |
| Regressione X11/KDE cambiando il branch in `app.rs::capture` | Il branch GNOME è isolato; eseguire `test-x11` e suite completa, più smoke test KDE se disponibile |

## Riferimenti

- XDG Desktop Portal, Screenshot (`interactive`):
  <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Screenshot.html>
- xdg-desktop-portal-gnome, `screenshot.c` (`InteractiveScreenshot`):
  <https://github.com/GNOME/xdg-desktop-portal-gnome/>
- GNOME Shell `org.gnome.Shell.Screenshot.InteractiveScreenshot`:
  <https://gitlab.gnome.org/GNOME/gnome-shell/>
- Piano precedente: `ai/plans/completed/2026-12-30_1912_gnome-overlay-per-monitor.md`
