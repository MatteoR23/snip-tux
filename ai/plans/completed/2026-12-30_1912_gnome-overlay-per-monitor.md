# Overlay GNOME per-monitor su Wayland

## Stato avanzamento

- Stato: completato
- Avanzamento: 4/4 passi (100%)
- Ultimo aggiornamento: 2026-12-30 1925
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| G1 — Frame per-monitor dal PNG del portale e test | fatto |
| G2 — Overlay multi-finestra con stato condiviso | fatto |
| G3 — Integrazione app, documentazione e verifiche | fatto |
| G4 — Verifica manuale dual-monitor, PSS e chiusura | fatto |

- Data: 2026-12-30
- Timebox: 1-2 sessioni
- Fase precedente: finestra unica, copia e release Fedora (completate)
- Fase successiva: —

## Obiettivo

Su GNOME Wayland con due monitor l'overlay attuale è rotto: il portale
restituisce una sola PNG dell'intero desktop, `PortalSource` la modella come un
unico `pseudo_output` che copre tutti i monitor, e `FullscreenPlacement` apre
una sola finestra fullscreen su un monitor stirando dentro l'intero desktop
(`ContentFit::Fill`). Il risultato è un'immagine schiacciata e selezione
incoerente.

Questa fase implementa l'alternativa 1: ritagliare la PNG del portale in un
frame per monitor e mostrare un overlay fullscreen **su ciascun monitor**, con
lo stato di selezione condiviso. Resta il limite strutturale di Wayland: una
selezione non può attraversare il confine tra due monitor, perché una
superficie Wayland non può coprire più output né ricevere il drag fuori da sé.

Non si usa l'UI nativa di GNOME (`interactive: true`) e non si introduce una
GNOME Shell extension. KDE/wlroots non devono regredire; il percorso X11 resta
il canvas singolo override-redirect attuale.

## Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Frame | `capture/portal` divide il PNG del portale in un `Frame` per ogni monitor GDK, con output logico, scala derivata dalla slice e porzione di pixel esatta | `display::plan_export` e la composizione lavorano già per-output; serve solo ricostruire i frame corretti |
| Geometria | La mappatura usa il bounds virtuale dei monitor e il rapporto immagine/bounds; ogni slice deve cadere su pixel interi e avere proporzioni coerenti. Se il layout non è mappabile, errore chiaro (o fallback documentato) invece di stirare | Evita di reintrodurre silenziosamente il bug attuale con DPI misti/rotazioni |
| Overlay GNOME | Una finestra `GtkWindow` fullscreen per monitor con `gtk_window_fullscreen_on_monitor(&monitor)`; GTK/GDK Wayland passa il `wl_output` a `xdg_toplevel.set_fullscreen`; le finestre restano a opacità 0 durante la transizione fullscreen e vengono rivelate a superficie pronta | È l'API GTK 4.18 disponibile e il compositor GNOME rispetta l'output preferito nella richiesta fullscreen; l'opacità evita l'animazione delle nostre finestre |
| Stato selezione | Outcome e cancellazione condivisi tra le finestre; ogni finestra ha il proprio canvas con mode/selezione locale e barra ancorata al proprio output; coordinate della selezione in spazio desktop, convertite in locale in ogni canvas; la prima finestra che conferma chiude tutte | Il drag nasce su una superficie e non può migrare; mantenere lo stato locale evita reset incrociati e cicli tra finestre, mentre outcome/cancel devono essere unici |
| Barra e fullscreen | Ogni finestra ha la propria barra modalità ancorata al proprio output; il pulsante Fullscreen seleziona il monitor di quella finestra; `--fullscreen` da CLI continua a comporre il desktop secondo `fullscreen_scope` | Mantiene il significato dei comandi e non costringe a una selezione impossibile tra monitor |
| Limiti Wayland | La selezione resta confinata al monitor su cui inizia; niente selezione cross-monitor né window mode su Wayland | Vincolo del protocollo Wayland, documentato in FAQ e platform support |
| Memoria | Le slice sostituiscono il buffer unico senza duplicare l'intera immagine per ogni finestra; ogni finestra usa solo la propria texture; buffer rilasciati alla chiusura | Vincolo di memoria del progetto; misura PSS prima/dopo obbligatoria |
| Dipendenze | Nessuna nuova dipendenza crate, nessun bump delle crate fissate, API floor GTK 4.18 / libadwaita 1.7 invariato | Vincoli del progetto |

## Precondizioni

- `./docker/run.sh test` verde sul commit di partenza.
- Ok esplicito dell'autore al piano.
- Host/sessione GNOME Wayland con due monitor per la verifica manuale reale
  (quello dell'autore); i test automatici restano headless.
- Restano validi eventuali fix già presenti su portale e permessi screenshot
  (dialog Allow/Deny e reset del permesso negato).
- Per il test manuale KDE/wlroots, se disponibile, verificare che il percorso
  layer-shell non regredisca.

## Passi operativi

### G1 — Frame per-monitor dal PNG del portale e test

- In `src/capture/portal.rs`:
  - estendere `MonitorInfo` con un nome output (connector GDK se disponibile,
    altrimenti indice `portal-N`), geometria logica, scala e primary;
  - sostituire il singolo `pseudo_output` con una funzione pura che, dati i
    monitor e la PNG decodificata, calcola:
    - bounds virtuale dei monitor;
    - fattore di scala globale dell'immagine del portale
      (`image_width / bounds.width`, verificato contro l'altezza);
    - rettangolo sorgente in pixel per ogni monitor (arrotondamento coerente
      ai bordi, nessun buco/sovrapposizione, gestione coordinate negative);
    - un `Frame` per monitor con `Output` logico del monitor, `scale` derivata
      dalla slice, `transform: Normal` e pixel copiati solo una volta;
  - se la geometria non è mappabile (immagine incoerente, arrotondamenti
    eccessivi, DPI/rotazioni non rappresentabili), restituire un errore
    chiaro e documentato invece di produrre un overlay stirato;
  - mantenere il comportamento a un solo monitor identico a oggi (incluso il
    controllo di scala plausibile);
  - non trattenere la PNG completa dopo la divisione.
- Aggiornare/aggiungere test unitari headless:
  - un monitor: un frame, stessi pixel/scale di prima;
  - due monitor affiancati e impilati, anche con origine negativa;
  - scala globale 2x e verifica che ogni slice abbia i pixel esatti della
    sorgente;
  - immagine con dimensioni incoerenti rispetto al layout: errore chiaro;
  - nomi output e flag primary coerenti.

### G2 — Overlay multi-finestra con stato condiviso

- In `src/overlay/`:
  - creare un modulo multi-finestra con outcome, cancellazione, main loop e
    chiusura condivisi; ogni canvas locale mantiene modalità, `Selection`,
    barra e label del proprio monitor;
  - creare un canvas per frame/output:
    - su GNOME Wayland usare `gtk_window_fullscreen_on_monitor(&monitor)` per
      ciascun monitor GDK (mappando i frame ai monitor per geometria logica);
    - su KDE/wlroots/layer-shell continuare a usare layer-shell; se il
      compositor supporta più output, applicare il monitor al relativo surface
      e condividere lo stesso stato, senza rompere il caso a un monitor;
    - su X11 mantenere il singolo canvas override-redirect esistente;
  - coordinate: eventi locali del canvas di un monitor convertiti in
    coordinate desktop aggiungendo l'origine dell'output; il disegno di ogni
    canvas ritaglia la selezione condivisa nel proprio rettangolo locale;
  - modalità e barre: ogni finestra mostra la propria barra modalità/label;
    Fullscreen seleziona l'output di quella finestra;
  - input: drag/click su una finestra aggiornano il canvas di quel monitor;
    Esc o Cancel su qualsiasi finestra annullano tutte; alla conferma di una
    finestra si chiude l'intera sessione e si restituisce l'outcome una sola
    volta;
  - evitare cicli di riferimenti forti tra finestre e callback; usare
    weak reference come nel canvas attuale;
  - chiudere tutte le finestre in modo idempotente su cancel, errore o
    distruzione imprevista.

### G3 — Integrazione app, documentazione e verifiche

- In `src/app.rs`:
  - usare i frame per-monitor nella cattura portal;
  - mantenere `CaptureMode::Fullscreen` come composizione diretta secondo
    `fullscreen_scope` (`All` = tutti gli output, `Active` = primario);
  - verificare che una selezione confermata su un monitor passi a
    `compose_selection` con il rettangolo desktop corretto e apra l'editor con
    i pixel giusti;
  - verificare che permesso negato/annullato chiuda ancora tutto senza errori.
- Aggiornare la documentazione:
  - `docs/architecture.md`: descrivere frame per-monitor del portale, overlay
    GNOME per-monitor con `fullscreen_on_monitor`, stato condiviso e limite
    del drag confinato all'output;
  - `docs/platform-support.md` e `docs/faq.md`: correggere la descrizione del
    multi-monitor GNOME Wayland (niente più immagine unica stirata; selezione
    per monitor, nessuna selezione tra monitor);
  - `README.md`: aggiornare i limiti Wayland se necessario.
- Aggiungere test headless per:
  - traduzione coordinate locali ↔ desktop su output con origini diverse;
  - selezione fullscreen su un output;
  - chiusura/cancel condivisi e outcome preso una sola volta;
  - nessuna regressione nei test X11/Xvfb, tray e clipboard esistenti.

### G4 — Verifica manuale dual-monitor, PSS e chiusura

- Eseguire `./docker/run.sh test` (fmt, clippy, test Rust, asset, Xvfb, tray,
  clipboard) e i test Python della release se toccati.
- Test manuale GNOME Wayland dual-monitor reale:
  - avvio: il dialog di permesso Allow/Deny funziona come prima;
  - ogni monitor mostra la propria immagine congelata alla scala corretta,
    senza stiramenti né barre fuori posto;
  - Rectangle e Freeform funzionano su entrambi i monitor e la selezione resta
    confinata al monitor corrente;
  - Fullscreen dalla barra cattura il monitor della finestra;
  - `--fullscreen` da CLI cattura tutto il desktop o il primario secondo
    `fullscreen_scope`;
  - conferma: l'editor riceve esattamente i pixel selezionati; Esc/Cancel
    chiude tutte le finestre;
  - prova anche con due monitor di scale diverse/ruotati se disponibile:
    annotare l'esito o l'errore chiaro.
- Misurare il PSS prima/dopo con il protocollo di
  `ai/plans/completed/2026-12-04_2312_ram-editor.md` su una cattura dual
  monitor (o fixture sintetica equivalente) e registrare i numeri nel piano;
  nessuna regressione oltre il rumore di misura/una copia attesa delle slice.
- Se disponibile, smoke test KDE/wlroots per garantire che il percorso
  layer-shell a un monitor resti invariato.
- Aggiornare stato, esito e deviazioni; quando tutti i criteri sono verificati
  impostare `Stato: completato` e spostare il piano in
  `ai/plans/completed/` con `git mv` nel commit di chiusura.

## Criteri di accettazione

- [x] Su GNOME Wayland con due monitor l'overlay mostra un frame per monitor,
      non l'intero desktop stirato su una sola finestra.
- [x] Ogni finestra è fullscreen sul proprio monitor tramite
      `fullscreen_on_monitor` e la barra modalità è ancorata al proprio output.
- [x] Rectangle e Freeform funzionano su ciascun monitor; la selezione resta
      confinata al monitor e non attraversa il confine.
- [x] Fullscreen dalla barra seleziona il monitor della finestra;
      `--fullscreen` da CLI mantiene `fullscreen_scope` All/Active.
- [x] Conferma, Esc e Cancel chiudono tutte le finestre e restituiscono un solo
      outcome; permesso Allow/Deny invariato.
- [x] Test unitari coprono slicing multi-monitor, coordinate negative, scala
      2x, geometria incoerente e stato condiviso; `./docker/run.sh test` verde.
- [x] Documentazione aggiornata e limiti Wayland dichiarati senza promettere
      selezione cross-monitor.
- [x] PSS misurato e registrato; nessuna regressione oltre il previsto.
- [x] X11 e il caso a singolo monitor non regrediscono; KDE/wlroots non
      regrediscono se testati.
- [x] Piano aggiornato e spostato in `ai/plans/completed/` nel commit di
      chiusura.

## Esito (2026-12-30 1922)

- **G1 — fatto.** `src/capture/portal.rs` divide il PNG del portale in un frame
  per monitor usando il layout GDK, valida scala/aspetto/limiti e testa
  monitor singolo, affiancati, impilati con origine negativa, 2x, nome
  fallback e geometria incoerente. Il percorso X11 non è stato toccato.
- **G2 — fatto.** Aggiunto `src/overlay/multi.rs`: un canvas per monitor con
  outcome/cancellazione condivisi, chiusura idempotente di tutte le finestre,
  `fullscreen_on_monitor` su GNOME e `set_monitor` su layer-shell. Ogni canvas
  mantiene il proprio stato/selezione/barra; le finestre restano a opacità 0
  durante la transizione fullscreen e vengono rivelate dopo 180 ms.
  Deviazione dichiarata: lo stato di selezione/modalità è locale al canvas,
  non condiviso; sono condivisi solo outcome, cancel e chiusura.
- **G3 — fatto.** `overlay::select` instrada il multi-output Wayland sul nuovo
  modulo, mantenendo il canvas singolo per X11 e per il caso a un monitor.
  Aggiornati `docs/architecture.md`, `docs/platform-support.md`, `docs/faq.md`,
  `docs/comparison.md` e `README.md`. La flash dello screenshot resta di
  `xdg-desktop-portal-gnome` (chiama GNOME Shell con `flash=true`, non
  configurabile dal portale); l'animazione delle nostre finestre è mitigata.
- **G4 — fatto.** Test reali su GNOME Wayland dual-monitor (Fedora 45,
  outputs=2, bounds 3840×1080): cattura reale riuscita con `SNIP_TUX_TEST_SELECTION`
  sul secondo monitor, uscita 0 e PNG salvato 200×150 dai pixel corretti.
  `./docker/run.sh test` verde (fmt, clippy, test, asset, Xvfb/tray/clipboard);
  `cargo test --all-features` 210 test verdi; clippy pulito. PSS editor aperto
  stesso scenario: baseline vecchio release 41 982 kB (Rss 96 512 kB) → nuovo
  release 42 844 kB (Rss 97 512 kB), +862 kB (~2%), dentro il rumore/una
  copia delle slice, nessuna regressione. `snip-tux --no-editor --rect`
  installato con test selection sul secondo monitor ha salvato un PNG 200×150.

## Rischi e fallback

| Rischio | Fallback |
|---|---|
| Il compositor GNOME ignora l'output richiesto da `fullscreen_on_monitor` | GDK Wayland invia `wl_output` a `xdg_toplevel.set_fullscreen` e Mutter lo supporta; se una versione lo ignora, verificare con `WAYLAND_DEBUG=client` e documentare il limite o riposizionare la finestra/loggare |
| DPI misti o rotazioni rendono il PNG del portale non mappabile sui monitor GDK | Validazione geometrica con errore chiaro; test manuale con scale/rotazioni; non tornare a stirare l'intero desktop |
| Più finestre fullscreen creano conflitti di focus o Esc non raggiunge quella attiva | Condividere cancel via token e collegare key controller a ogni finestra; verificare con test manuale, chiudere tutte su cancel |
| Selezione condivisa produce doppio finish o stato incoerente | Outcome protetto da un solo consumo; test unitari su cancel/finish multipli; callback con weak reference |
| Aumento di memoria per più texture/contesti GL | Slice totali pari all'immagine originale, niente cloni per evento, rilascio buffer; misura PSS prima/dopo |
| Regressione KDE/wlroots cambiando l'host overlay | Percorso layer-shell isolato e smoke test; se il multi-output layer-shell non è pronto, mantenere il comportamento a un output e limitare la nuova host a GNOME |
| Selezione tra monitor attesa dall'utente | Documentare che Wayland non la consente; eventuale fase successiva ibrida con UI nativa GNOME solo su richiesta esplicita |

## Riferimenti

- GTK 4, `gtk_window_fullscreen_on_monitor`:
  <https://docs.gtk.org/gtk4/method.Window.fullscreen_on_monitor.html>
- xdg-shell, `xdg_toplevel.set_fullscreen(output)`:
  <https://wayland.app/protocols/xdg-shell#xdg_toplevel:request:set_fullscreen>
- GTK Wayland: `gdk_wayland_toplevel_fullscreen_on_monitor` nella sorgente GTK
- Limiti Wayland del progetto: `docs/platform-support.md`, `docs/faq.md`
- Piano precedente: `ai/plans/completed/2026-12-30_1757_pacchetto-fedora-rpm.md`
