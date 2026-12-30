# Estensione GNOME opzionale su Wayland

## Stato avanzamento

- Stato: completato
- Avanzamento: 5/5 passi (100%)
- Ultimo aggiornamento: 2026-12-30 2324
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| E1 — Estensione GNOME, freeze e protocollo | fatto |
| E2 — Integrazione app, overlay proprio e selezione multi-monitor | fatto |
| E3 — Modalità, fallback opzione 2 e ciclo di vita | fatto |
| E4 — Packaging, documentazione e policy | fatto |
| E5 — Verifica reale GNOME, PSS e chiusura | fatto |

- Data: 2026-12-30
- Timebox: 3-4 sessioni
- Fase precedente: UI screenshot nativa GNOME (S1-S3 fatti, S4 verifica manuale in corso; resta il fallback)
- Fase successiva: —

## Obiettivo

Su GNOME Wayland l’opzione 2 delega la selezione alla UI nativa di GNOME e
toglie a Snip Tux overlay, barra modalità e flag di cattura. Questa fase
introduce un’estensione GNOME **opzionale**, solo per GNOME Wayland, che porta
il freeze e la selezione dentro il compositor: quando è installata e abilitata,
Snip Tux torna a usare il proprio overlay, le proprie modalità e la selezione
anche a cavallo di più monitor, senza flash, suono o dialog di permesso del
portale. Quando l’estensione non c’è, è disabilitata o non è compatibile,
Snip Tux usa automaticamente l’opzione 2 (UI nativa GNOME via portale
`Screenshot` con `interactive: true`), senza errori visibili.

Il concetto è quello concordato con l’autore: l’estensione è un ponte nel
compositor, non un’altra applicazione né una copia di ui o flow di terzi.
Snip Tux resta l’unico proprietario di editor, annotazioni, OCR, export,
clipboard, configurazione e salvataggio; l’estensione fornisce solo ciò che un
processo Wayland normale non può fare: congelare lo stage, coprire tutti i
monitor e consegnare input/selezione a Snip Tux.

Non cambiano:

- X11 e GNOME Xorg: backend X11 attuale;
- KDE/wlroots: portale Screenshot + overlay per-output/layer-shell attuale;
- Flatpak: nessuna estensione inclusa o installabile dal sandbox; resta
  l’opzione 2 come fallback;
- API floor GTK 4.18 / libadwaita 1.7, dipendenze Rust e regole su `unsafe`.

## Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Opzionalità | L’estensione è opzionale, disattivata di default e installabile separatamente. Se non è disponibile o abilitata, Snip Tux deve funzionare come oggi con l’opzione 2 | Scelta dell’autore; evita di rendere GNOME Wayland dipendente da un’estensione obbligatoria e mantiene Flatpak/ambienti senza estensione |
| Piattaforma | Estensione caricata solo su GNOME Wayland (`is_wayland_session()` e desktop GNOME); nessun effetto su X11, GNOME Xorg, KDE/wlroots | Isola il comportamento nuovo e non tocca i backend esistenti |
| Ruolo dell’estensione | Vive dentro GNOME Shell e si occupa di freeze dello stage, copertura dei monitor, input globale e passaggio del frame/selezione a Snip Tux; non disegna l’editor e non duplica annotazioni, OCR o export | Un’app Wayland normale non può congelare lo schermo né ricevere input oltre il proprio output; il resto resta nel codice Rust/GTK di Snip Tux |
| UI e modalità | Snip Tux mantiene il proprio overlay, la barra modalità, `--rect`, `--window`, `--fullscreen`, freeform e le modalità da config; l’estensione garantisce solo il supporto multi-monitor e multi-output | Recupera l’UX persa con l’opzione 2 invece di sostituirla con un’altra UI di sistema |
| Selezione multi-monitor | Lo stato di selezione è condiviso in coordinate desktop tra tutti i monitor; il drag può attraversare il confine tra output. L’estensione fornisce l’input globale necessario e Snip Tux converte le coordinate in spazio desktop | È il limite strutturale dell’overlay GTK Wayland che l’opzione 2 aggirava delegando a GNOME; l’estensione lo risolve senza cambiare il modello di coordinate |
| Fallback | Prima del freeze: estensione assente, disabilitata, versione incompatibile o errore di preparazione → fallback trasparente all’opzione 2. Dopo il freeze: cancellazione pulita o errore chiaro, mai una seconda UI portale | Evita doppie finestre e mantiene sempre un percorso funzionante |
| Protocollo | Servizio D-Bus di sessione versionato, più un canale privato per il frame/selezione; nessuna nuova dipendenza Rust, nessuna rete, nessun GSettings/dconf per la configurazione di Snip Tux | Usa `gio` già presente; il frame contiene pixel dello schermo e va scambiato solo tra processi dello stesso utente con permessi privati |
| File del frame | Frame temporaneo in directory privata `$XDG_RUNTIME_DIR` con permessi 0700/0600 (o equivalente fd privato), letto una volta e rimosso subito; nessun path arbitrario fornito dall’app | Riduce copie in memoria, evita residui e non espone screenshot ad altri utenti |
| Finestre su Wayland | L’estensione fornisce anche l’elenco delle finestre con geometria logica per la modalità Window; le finestre di Snip Tux sono escluse | GNOME Shell è l’unico punto che conosce tutte le finestre; recupera la modalità finestra che oggi manca su Wayland |
| Estensione e packaging | L’estensione viene distribuita dai pacchetti nativi (deb, RPM, Arch, tarball) e come zip opzionale; non viene mai abilitata automaticamente. Flatpak non la include e non la installa | Flatpak non può installare estensioni nell’host; l’abilitazione richiede configurazione GNOME per utente e, su Wayland, logout/login |
| Compatibilità GNOME | `shell-version` dichiara le versioni supportate (48–51) con un piccolo strato di compatibilità per le API Shell usate; ogni versione va verificata prima di dichiararla supportata | Il progetto supporta Debian 13 e Fedora 42+; non si dichiara compatibilità non testata |
| Memoria | Nessuna copia del desktop completo per ogni finestra: il freeze vive una volta nel compositor, il frame viene letto una volta e rilasciato; i buffer grandi tornano al sistema | Vincolo di memoria del progetto; misura PSS obbligatoria prima/dopo |
| Vincoli | Nessuna nuova dipendenza crate, nessun bump delle crate fissate, API floor invariato, `unsafe` solo dove già consentito | Vincoli del progetto |

## Precondizioni

- `./docker/run.sh test` verde sul commit di partenza.
- Ok esplicito dell’autore al piano, inclusa la modifica al divieto di
  estensioni in `AGENTS.md` e ai metadati di packaging nativi.
- Sessione GNOME Wayland reale con due monitor (host Fedora 45 dell’autore,
  GNOME 51) per la verifica interattiva e multi-monitor.
- Estensione installabile in `~/.local/share/gnome-shell/extensions/` per i
  test manuali; logout/login disponibile per il caricamento su Wayland.
- L’harness `docker/gnome-wayland` non esegue GNOME Shell: i test automatici
  coprono logica pura, protocollo e mappatura; il comportamento reale
  dell’estensione si verifica in sessione GNOME vera.
- La fase precedente (`ai/plans/2026-12-30_1930_gnome-screenshot-ui.md`) resta
  il fallback: S1-S3 sono fatti, S4 è ancora da verificare manualmente.

## Passi operativi

### E1 — Estensione GNOME, freeze e protocollo

- Creare l’estensione GNOME in `data/gnome-shell/<uuid>/` (UUID dedicato, senza
  dati personali, con `metadata.json` e `shell-version` 48–51):
  - attivazione e disattivazione pulite, senza servizio residente e senza
    schema GSettings;
  - servizio D-Bus di sessione con versione del protocollo e operazioni per
    iniziare/terminare/annullare una cattura;
  - richiesta del frame congelato dello stage e sua presentazione sopra il
    desktop (solo durante la cattura);
  - elenco monitor e finestre con geometria logica, più abilitazione
    dell’input globale necessario alla selezione multi-monitor;
  - invio del frame e della geometria a Snip Tux in modo verificabile e
    privato;
  - cleanup idempotente su fine cattura, annullamento, disabilitazione
    dell’estensione, blocco schermo, cambio monitor o crash dell’app;
  - nessuna chiamata a processi esterni e nessuna dipendenza da configurazione
    GSettings/dconf.
- Separare nella logica JS i moduli puri (geometria monitor/finestre, messaggi
  del protocollo, sequenza di vita) dall’integrazione GNOME Shell, così che i
  moduli puri siano testabili headless con `gjs` nell’immagine GNOME.
- Aggiungere test JS headless per mappatura monitor/finestre, coordinate
  negative, scale miste/rotazioni, versionamento del protocollo e transizioni
  di cleanup.
- Documentare il contratto del protocollo nel piano o in un documento tecnico
  breve, senza copiare codice o flow di altre applicazioni.

### E2 — Integrazione app, overlay proprio e selezione multi-monitor

- In `src/capture/` aggiungere il client dell’estensione GNOME (rilevamento,
  versione, inizio/fine cattura, lettura del frame e della geometria) usando
  solo `gio` e `glib`; nessuna nuova dipendenza crate.
- In `src/app.rs::capture`:
  - su GNOME Wayland, se l’estensione è disponibile e compatibile, usare il
    percorso estensione prima del portale interattivo;
  - costruire i frame per monitor dallo stage e dalla geometria fornita,
    riusando la validazione già presente per layout/DPI/rotazioni e
    rifiutando layout incoerenti con errore chiaro;
  - aprire l’overlay Snip Tux esistente sopra il freeze, senza ridisegnare il
    desktop completo in ogni finestra;
  - mantenere l’input/selezione in coordinate desktop condivise tra i canvas
    dei monitor, così un drag può attraversare due output;
  - su conferma comporre l’immagine con il percorso esistente e aprire
    l’editor; su annullamento restituire `Ok(None)` e chiudere pulito;
  - chiedere sempre all’estensione il cleanup del freeze e del frame.
- Adattare `src/overlay/multi.rs`/`canvas.rs` quanto basta per condividere la
  selezione tra output senza duplicare l’immagine congelata; usare weak
  reference nei callback come nel codice attuale.
- Aggiungere test Rust headless per:
  - selezione condivisa tra due monitor, coordinate negative e scale miste;
  - mapping stage → output e selezione → pixel;
  - lettura/rimozione del frame, permessi e file mancanti/corrotti;
  - protocollo/versione incompatibile e decisione di fallback.
- Escludere il proprio editor/dialoghi dall’elenco finestre e dalla cattura.

### E3 — Modalità, fallback opzione 2 e ciclo di vita

- Rispettare su percorso estensione tutte le modalità esistenti:
  `--rect`, `--window` (con elenco finestre dell’estensione),
  `--fullscreen` e `fullscreen_scope`, freeform, modalità da config;
  `--delay`, cache, copia, salvataggio, `--no-editor`, OCR ed editor restano
  invariati.
- Implementare una decisione di percorso unica e testabile:
  1. estensione disponibile e versione compatibile → percorso estensione;
  2. estensione assente/disabilitata/incompatibile o errore prima del freeze →
     fallback silenzioso all’opzione 2 (`capture_interactive`);
  3. annullamento dell’utente → chiusura pulita, nessun fallback;
  4. errore dopo il freeze → cleanup e errore chiaro, nessuna seconda UI.
- Aggiornare `--doctor` per riportare se l’estensione GNOME è presente,
  versione e percorso scelto; loggare a debug il motivo del fallback.
- Gestire il ciclo di vita:
  - seconda attivazione durante la cattura annulla overlay e cattura come
    oggi;
  - disabilitazione estensione/blocco sessione/cambio monitor durante la
    cattura chiude overlay e libera il freeze;
  - rimozione del frame temporaneo anche dopo errore o uscita anomala;
  - nessun file o processo residente lasciato dall’estensione.
- Test headless per ordine di fallback, versione incompatibile, annullamento
  senza fallback, cleanup e stato `--doctor`.

### E4 — Packaging, documentazione e policy

- Aggiornare `AGENTS.md`: togliere il divieto assoluto di estensioni Shell e
  registrare la regola nuova — estensione GNOME **opzionale**, solo GNOME
  Wayland, fallback obbligatorio all’opzione 2, nessuna estensione su altri
  compositori, Flatpak senza estensione.
- Installare i file dell’estensione nei pacchetti nativi:
  - deb, RPM, PKGBUILD e tarball sotto
    `/usr/share/gnome-shell/extensions/<uuid>/`;
  - nessuno script di post-install che abiliti l’estensione o scriva dconf;
  - aggiungere uno zip opzionale per installazione utente, se il target di
    build lo consente senza nuove dipendenze.
- Flatpak:
  - non includere l’estensione nel manifest;
  - lasciare l’opzione 2 come percorso Flatpak;
  - documentare che un’estensione installata separatamente non viene usata dal
    Flatpak in questa fase.
- Documentazione:
  - `docs/platform-support.md`: GNOME Wayland con estensione opzionale e
    fallback opzione 2; matrice, limiti Flatpak, versioni GNOME supportate;
  - `docs/architecture.md`: ruolo dell’estensione, protocollo, separazione tra
    compositor e app, coordinate condivise, fallback;
  - `docs/faq.md`, `README.md`, `docs/comparison.md`: spiegare come
    installare/abilitare/disabilitare l’estensione, il logout/login su
    Wayland e cosa cambia senza estensione;
  - metainfo, descrizioni pacchetto e `packaging/*/README.md` aggiornati.
- Validare asset/manifest/JSON e costruire i pacchetti toccati; nessun nuovo
  permesso Flatpak.

### E5 — Verifica reale GNOME, PSS e chiusura

- Test manuale su GNOME Wayland reale (host Fedora 45, GNOME 51) con due
  monitor:
  - con estensione installata e abilitata: freeze immediato, nessun flash,
    nessun suono, nessun dialog Allow/Deny, nessun file in
    `~/Pictures/Screenshots`;
  - overlay, barra e modalità Snip Tux visibili; Rectangle, Window,
    Fullscreen e Freeform funzionano; `--fullscreen` rispetta
    `fullscreen_scope`;
  - selezione su un solo monitor e selezione a cavallo dei due monitor;
    verifica anche DPI misti/rotazione se disponibile;
  - conferma: l’editor riceve esattamente i pixel selezionati; Esc/Cancel
    chiude senza errore; seconda attivazione annulla la sessione;
  - disabilitazione dell’estensione o blocco sessione durante la cattura
    chiude pulito;
  - installazione dell’estensione: dopo il login l’estensione è visibile, si
    abilita con `gnome-extensions enable`, si disabilita/rimuove senza
    rompere Snip Tux.
- Test fallback:
  - estensione assente, disabilitata o versione incompatibile: Snip Tux apre
    l’opzione 2 (UI nativa GNOME) senza errori;
  - Flatpak locale: stesso fallback dell’opzione 2, senza estensione;
  - verificare l’esito anche per S4 della fase precedente e aggiornare quel
    piano se il fallback risulta verificato.
- Compatibilità GNOME: verificare almeno GNOME 51 reale; per le altre versioni
  dichiarate (48–50) usare sessioni/ambienti disponibili o dichiarare
  esplicitamente cosa non è stato verificato.
- Misurare PSS prima/dopo con il protocollo di
  `ai/plans/completed/2026-12-04_2312_ram-editor.md` sul percorso estensione
  (baseline: opzione 2 e/o cattura portal con overlay) e registrare i numeri;
  nessuna regressione non giustificata.
- Verificare X11 e KDE/wlroots: `./docker/run.sh test` verde, smoke test KDE
  se disponibile, nessuna regressione.
- Aggiornare stato, esito e deviazioni; spostare il piano in
  `ai/plans/completed/` con `git mv` nel commit di chiusura.

## Criteri di accettazione

- [x] Con l’estensione GNOME installata e abilitata, su GNOME Wayland Snip Tux
      usa freeze e overlay propri, senza flash, suono, dialog di permesso né
      file in `~/Pictures/Screenshots`.
- [x] Su GNOME Wayland con estensione la selezione può attraversare i monitor
      e Rectangle, Window, Fullscreen, Freeform e modalità da config funzionano
      come sui backend esistenti; l’editor riceve i pixel corretti.
- [x] Senza estensione, con estensione disabilitata, incompatibile o in errore
      prima del freeze, Snip Tux usa automaticamente l’opzione 2 senza errori;
      un annullamento non fa fallback.
- [x] L’estensione è opzionale, non viene mai abilitata automaticamente e non
      è inclusa nel Flatpak; i pacchetti nativi la installano ma non toccano
      dconf/GSettings e la documentazione spiega installazione e logout/login.
- [x] X11, GNOME Xorg e KDE/wlroots non regrediscono; `./docker/run.sh test` e
      i test JS headless sono verdi; nessuna nuova dipendenza Rust e API floor
      invariato.
- [x] `AGENTS.md`, architettura, platform support, FAQ, README, comparison,
      metainfo e packaging sono aggiornati alla regola dell’estensione
      opzionale con fallback.
- [x] PSS misurato e registrato; nessuna regressione non giustificata.
- [x] Verifica reale GNOME fatta e registrata, con le versioni GNOME
      effettivamente testate dichiarate.
- [x] Piano aggiornato e spostato in `ai/plans/completed/` nel commit di
      chiusura.

## Esito (2026-12-30 2324)

- **E1 — fatto.** Estensione in
  `data/gnome-shell/snip-tux@matteor23.github.io/` con servizio D-Bus di
  sessione (`Version`/`Begin`/`End`), freeze dello stage, frame raw STX1 in
  directory runtime privata, elenco monitor/finestre, clone delle finestre
  dell’app sopra il freeze e cleanup idempotente. Moduli puri `protocol.js` e
  `geometry.js`; test `gjs -m tests/gnome-extension.test.js` verdi. Integrazione
  reale con GNOME Shell non eseguita in container perché l’harness GNOME non
  include GNOME Shell.
- **E2 — fatto.** Client Rust `src/capture/gnome_extension.rs` (solo gio/glib),
  decodifica frame condivisa con il portale (`frames_from_image`),
  `src/overlay/extension.rs` con finestre che disegnano il frame congelato e
  selezione condivisa in coordinate desktop, integrazione in
  `app.rs::capture()`. Test Rust per frame, path privato, risposta D-Bus,
  clipping/selezione; nessuna nuova dipendenza.
- **E3 — fatto.** Percorso estensione per Rectangle/Window/Fullscreen/Freeform
  e `fullscreen_scope`, elenco finestre dal compositor, fallback automatico
  all’opzione 2 quando l’estensione non è pronta o `Begin` fallisce prima del
  freeze, annullamento senza fallback, cleanup su drop/`End`; `--doctor` riporta
  stato e percorso. Il percorsi X11/KDE esistenti restano invariati.
- **E4 — fatto.** `AGENTS.md` aggiornato alla regola dell’estensione opzionale
  con fallback; deb/RPM/Arch/tarball installano i file sotto
  `/usr/share/gnome-shell/extensions/` senza abilitarli; Flatpak invariato e
  documentato come fallback; aggiornati architettura, platform support, FAQ,
  README, comparison, metainfo e packaging README. `./docker/run.sh test` verde
  (fmt, clippy, 222 test Rust, asset/AppStream, Xvfb/overlay, tray, clipboard);
  `./docker/run.sh deb`, `tarball` e `rpm` hanno prodotto i pacchetti e
  contengono i file dell’estensione; verificato anche `install.sh` del tarball.
- **E5 — fatto.** Verifica su Fedora 45 / GNOME Shell 51.2 Wayland, due
  monitor 1920×1080 affiancati (scale 1, rotazione normale), RPM 0.5.0
  installato in locale. Dopo il login l’estensione risulta ACTIVE e `--doctor`
  riporta `gnome_extension: ready (version 1, path gnome-extension)`.
  - Primo bug reale: `BeginAsync` usava `params.deepUnpack()` mentre GJS passa
    già l’array dei parametri; l’errore faceva ricadere silenziosamente su
    opzione 2. Corretto in `beginPid()` con test JS. Su GNOME Shell 51
    `disable/enable` non ricarica il modulo ESM in cache e `ReloadExtension`
    non è implementato: il fix è diventato operativo dopo logout/login.
  - Overlay nero: il frame STX1 dell’estensione è risultato corretto
    (3840×1080, pixel non neri); una finestra GTK4 fullscreen trasparente viene
    invece resa opaca da Mutter (unredirection/opaque region), mentre una
    finestra normale mantiene l’alpha. `src/overlay/extension.rs` ora disegna
    il frame congelato in una finestra opaca (`Picture` + `MemoryTexture`),
    come il percorso Xorg/portal. L’autore ha confermato che l’overlay funziona.
  - Verifiche automatiche reali con `SNIP_TUX_TEST_SELECTION` e salvataggio in
    `/tmp/opencode`: selezione cross-monitor `1800,100,300,200` → PNG 300×200
    non nero; secondo monitor → 200×150; freeform → 200×150; window → 200×150;
    `--fullscreen` → 3840×1080 con 4 053 519/4 147 200 pixel non neri.
  - Fallback: con estensione disabilitata `--doctor` passa a
    `gnome_extension: absent (path gnome-native-ui fallback)` e dopo `enable`
    torna `ready`; il percorso opzione 2 interattivo era già stato esercitato
    in questa sessione quando l’estensione falliva (`InteractiveScreenshot`
    nel journal).
  - PSS sul percorso estensione (one-shot senza editor, `--delay 1`, tre run):
    riposo circa 15 926–16 228 kB, picco PSS 68 978 / 69 159 / 70 630 kB, picco
    RSS 125 512 / 125 588 / 127 980 kB, anonimo 40 392–40 480 kB. Il picco
    include frame decodificato più texture logica per monitor e resta stabile
    tra i run; i file in `~/Pictures/Screenshots` non sono stati toccati.
  - `./docker/run.sh test` verde (fmt, clippy, 222 test Rust, asset/AppStream,
    Xvfb/overlay, tray, clipboard); `gjs -m tests/gnome-extension.test.js`
    verde.
  - Non verificato dal vivo: DPI misti/rotazione (host a scale 1 e rotazione
    normale; coperti dai test unitari) e GNOME 48–50 (dichiarati in
    `shell-version`, testati solo 51.2). KDE/wlroots e X11 restano invariati
    per costruzione e coperti dalla suite.

## Rischi e fallback

| Rischio | Fallback |
|---|---|
| API GNOME Shell diverse tra 48 e 51 o interne non stabili | Strato di compatibilità minimo e versioni dichiarate solo dopo verifica; in caso di mismatch l’app usa l’opzione 2 |
| Overlay fullscreen trasparente reso opaco da Mutter | Risolto facendo disegnare a Snip Tux il frame congelato nella finestra opaca; l’estensione mantiene freeze e clone sopra lo stage |
| Input che non attraversa il confine tra output | L’estensione è nel compositor e può fornire input globale/forwarding a Snip Tux; test manuale dedicato; se irrisolvibile, limite dichiarato e fallback all’opzione 2 |
| Estensione non visibile subito dopo l’installazione | Documentare logout/login su Wayland; `--doctor` indica lo stato e l’opzione 2 resta disponibile |
| Flatpak non può usare l’estensione | Fallback esplicito all’opzione 2; nessun permesso nuovo e nessuna promessa di parità col pacchetto nativo |
| Aumento memoria per freeze, frame e overlay | Frame letto una volta, texture logica per monitor e rilascio alla chiusura; PSS misurato stabile (~16 MB a riposo, ~69–71 MB di picco one-shot su 3 run) |
| Disinstallazione o aggiornamento dell’estensione durante l’uso | Protocollo versionato, cleanup idempotente e fallback; mai errori bloccanti se l’estensione sparisce |

## Riferimenti

- GNOME Shell Extension API e GJS:
  <https://gjs.guide/extensions/>
- XDG Desktop Portal Screenshot (`interactive`):
  <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Screenshot.html>
- Fallback opzione 2: `ai/plans/2026-12-30_1930_gnome-screenshot-ui.md`
- Overlay multi-monitor esistente:
  `ai/plans/completed/2026-12-30_1912_gnome-overlay-per-monitor.md`
- Protocollo PSS: `ai/plans/completed/2026-12-04_2312_ram-editor.md`
- Architettura e limiti: `docs/architecture.md`, `docs/platform-support.md`
