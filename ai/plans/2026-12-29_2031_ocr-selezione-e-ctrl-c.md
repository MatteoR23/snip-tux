# OCR sulla cattura pulita, selezione testo e Ctrl+C

## Stato avanzamento

- Stato: in corso
- Avanzamento: 3/4 passi (75%)
- Ultimo aggiornamento: 2026-12-29 2044
- In corso: T4 — conferma manuale X11 1x/2x dell'autore
- Bloccato da: —
- Prossima azione: conferma manuale dell'autore su X11 reale, poi spostare il piano in completed

| Passo | Stato |
|---|---|
| T1 — OCR sull'immagine senza annotazioni | fatto |
| T2 — Cache OCR separata dalla modalità testo | fatto |
| T3 — Ctrl+C: testo selezionato oppure immagine piatta | fatto |
| T4 — Test, verifica X11 e chiusura | in corso |

- Data: 2026-12-29
- Timebox: 1 giorno
- Fase precedente: finestra unica e copia una sola volta (completata)
- Fase successiva: —

## Obiettivo

Rendere affidabile la selezione del testo riconosciuto anche dopo aver
evidenziato o annotato la cattura, e dare a Ctrl+C la semantica attesa:

- se c'è una selezione di testo OCR non vuota, Ctrl+C copia **solo il testo
  selezionato**;
- se non c'è selezione di testo, Ctrl+C copia **l'immagine appiattita** con
  annotazioni e crop applicati, come il pulsante Copy.

Sintomi riportati:

1. dopo aver evidenziato del testo, il riconoscimento/selezione del testo è
   difficile o parziale;
2. Ctrl+C non copia il testo dopo aver scelto uno strumento di annotazione;
3. Ctrl+C non copia nulla quando non c'è una selezione testo, invece di copiare
   l'immagine.

## Causa

- `window.rs` passa a `ocr::spawn` `preview.rendered()`: l'OCR legge l'immagine
  con annotazioni già rasterizzate. L'evidenziatore tinge i pixel del testo e
  riduce il contrasto, quindi tesseract perde parole o sbaglia i box e la
  selezione diventa difficile.
- `Preview::set_tool()` chiama `clear_text()`: scegliere Highlighter o un altro
  strumento elimina il layer OCR. Premendo Text l'OCR viene rieseguito
  sull'immagine sporca di annotazioni.
- Ctrl+C è gestito solo se `preview.has_text()` è vero e cade su `text_all()`
  quando non c'è selezione. Fuori dalla modalità testo non copia l'immagine.
  Il controller è inoltre agganciato al contenuto della finestra riusata e non
  c'è un focus esplicito sulla `DrawingArea`.

## Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Sorgente OCR | Base della cattura con crop applicato, senza annotazioni | Le annotazioni non devono degradare il riconoscimento; le coordinate restano quelle dell'immagine renderizzata perché crop e dimensioni coincidono |
| Memoria | Nessuna seconda immagine persistente | Esistono già base RGBA unica e annotazioni vettoriali; l'OCR usa solo il buffer temporaneo per il worker |
| Cache OCR | `Recognized` tenuto in cache; la modalità di selezione testo è uno stato separato | Scegliere un tool esce dalla selezione ma non costringe a rifare OCR; premere Text rientra subito |
| Invalidazione cache | Solo crop/clear crop e nuova cattura | Undo/redo, clear annotations e cambio tool non cambiano i pixel della base né i box |
| Selezione | Scegliere un tool o premere Esc esce dalla modalità testo e azzera la selezione; la cache resta | Evita selezione “fantasma” mentre si disegna; Ctrl+C copia l'immagine se non c'è selezione attiva |
| Ctrl+C con selezione | Copia il testo selezionato | Comportamento richiesto dall'autore |
| Ctrl+C senza selezione | Copia l'immagine appiattita con annotazioni e crop | Comportamento richiesto dall'autore; stesso percorso del pulsante Copy |
| Copy text | Resta l'azione esplicita: selezione oppure, se assente, tutto il testo OCR | Il pulsante dichiara già questa semantica; Ctrl+C segue la regola selezione/immagine |
| Campo editabile | Se il focus è su un widget editabile (es. hex del colore), Ctrl+C non viene intercettato | Non rompere il copia/incolla nativo dei campi di testo |
| Controller tastiera | Un solo handler legato alla finestra riusata e collegato al Preview corrente, azzerato in discard | Evita handler duplicati e cicli di riferimenti tra finestra e contenuto |

## Precondizioni

- `./docker/run.sh test` verde su `main` prima dei cambi.
- Branch dedicato `ocr-ctrl-c`; nessuna modifica al branch Flatpak.
- Restano validi i vincoli di memoria: callback con riferimenti deboli, nessun
  clone persistente dell'immagine per evento, buffer grandi restituiti al sistema.

## Passi operativi

### T1 — OCR sull'immagine senza annotazioni

- Esporre da `Document`/`Preview` l'immagine da dare all'OCR: base con crop
  applicato e nessuna annotazione (riusare `cropped_base()` o un metodo
  equivalente).
- In `window.rs` passare questa immagine a `ocr::spawn` al posto di
  `rendered()` e aggiornare il commento che oggi dichiara che le annotazioni
  fanno parte di ciò che OCR legge.
- Verificare che i box restino allineati: le annotazioni non cambiano
  dimensioni né crop, quindi le coordinate dell'immagine OCR coincidono con
  quelle del rendering mostrato.

### T2 — Cache OCR separata dalla modalità testo

- In `Preview` separare:
  - risultato OCR in cache (`Option<Recognized>`);
  - modalità selezione testo attiva;
  - stato delle parole selezionate.
- Premere Text:
  - se la modalità testo è attiva, uscire e azzerare la selezione;
  - se la cache esiste, rientrare in selezione senza rieseguire tesseract;
  - altrimenti avviare OCR sulla sorgente di T1.
- Scegliere un tool di disegno, premere Esc, oppure usare undo/redo e clear
  annotations: uscire dalla selezione e azzerare la selezione, mantenendo la
  cache OCR.
- Su crop o clear crop: invalidare cache e selezione, perché i box non
  corrispondono più ai pixel mostrati.
- Il pulsante Copy text continua a copiare la selezione oppure tutto il testo
  OCR quando non c'è selezione.

### T3 — Ctrl+C: testo selezionato oppure immagine piatta

- Centralizzare la decisione in una funzione pura testabile:
  - selezione testo non vuota → copia testo;
  - altrimenti → copia immagine piatta (`render()` con annotazioni e crop).
- Gestire Ctrl+C a livello di finestra editor, con un solo controller che
  punta al Preview corrente:
  - non accumulare controller quando la finestra viene riusata;
  - in `discard()` scollegare/azzerare il riferimento al Preview vecchio;
  - non creare cicli strong tra finestra, Preview e widget.
- Se il widget focalizzato è editabile, lasciare passare Ctrl+C al campo.
- Mostrare toast coerenti: testo copiato, immagine copiata, errore di copia;
  nessun silenzio quando non c'è testo selezionato ma si copia l'immagine.
- Escape e Ctrl+A restano attivi solo in modalità testo; Ctrl+C funziona anche
  fuori dalla modalità testo perché deve poter copiare l'immagine.
- il pulsante Copy e Ctrl+C devono usare lo stesso percorso di copia immagine
  per non divergere.

### T4 — Test, verifica X11 e chiusura

- Test unitari headless:
  - l'immagine OCR ignora le annotazioni e applica il crop;
  - OCR su una fixture con testo ed evidenziatore sopra riconosce le stesse
    parole della base pulita;
  - cambio tool conserva la cache ma azzera la selezione;
  - crop invalida cache e selezione;
  - decisione Ctrl+C: selezione presente → testo; selezione vuota/assente →
    immagine;
  - copia immagine con annotazioni e crop produce i pixel attesi.
- Se praticabile in headless Xvfb, aggiungere un controllo clipboard per il
  testo e per l'immagine; altrimenti registrare i check manuali nel piano.
- Verifica manuale X11 1x e 2x:
  - cattura con testo → evidenziatore sul testo → Text: le parole sono
    riconosciute e selezionabili;
  - trascina per selezionare parole → Ctrl+C → gli appunti contengono il testo
    selezionato;
  - deseleziona/Esc → Ctrl+C → gli appunti contengono l'immagine appiattita con
    evidenziatore e crop;
  - focus nel campo hex del colore → Ctrl+C copia il valore del campo, non
    testo OCR né immagine;
  - seconda cattura nella stessa finestra: Ctrl+C continua a funzionare una
    sola volta e senza handler duplicati.
- Misurare il PSS prima/dopo con il protocollo di
  `ai/plans/completed/2026-12-04_2312_ram-editor.md`: apertura/chiusura editor e
  copia non devono regredire e non deve restare una seconda immagine in memoria.
- Aggiornare `docs/architecture.md` (OCR sulla base, cache OCR, semantica
  Ctrl+C).
- `./docker/run.sh test` warning-free.
- Aggiornare lo stato del piano e spostarlo in `ai/plans/completed/` con
  `git mv` nel commit di chiusura.

## Esito parziale (2026-12-29 2044)

- **T1 — fatto.** `Preview::ocr_image()` passa a OCR `Document::cropped_base()`
  (base con crop, senza annotazioni). `document.rs` verifica che l'evidenziatore
  cambi l'export ma non la sorgente OCR; il test end-to-end in `ocr.rs` riconosce
  ancora `Snip Tux` con evidenziatore sopra.
- **T2 — fatto.** `State` separa cache `Recognized` (`has_text`), modalità
  selezione (`text_active`) e selezione. Scegliere un tool, Esc, undo/redo e
  clear annotations escono dalla selezione ma conservano la cache; crop e
  clear crop la invalidano. `Text` rientra in selezione senza rifare tesseract.
  Test unitari in `view.rs` coprono cache, selezione, select-all e invalidazione.
- **T3 — fatto.** La decisione pura `copy_target` restituisce `Text` solo con
  una selezione non vuota, altrimenti `Image`. `EditorWindow` possiede un solo
  `EventControllerKey` sulla finestra, collegato al `Preview` attivo e azzerato
  in `discard`; la copia immagine usa lo stesso percorso del pulsante Copy. Il
  focus su `Entry`/`Text` lascia passare Ctrl+C/Ctrl+A/Escape nativi.
- **Test automatici.** `./docker/run.sh test`: fmt e clippy warning-free, 202
  test verdi (inclusi i 4 nuovi test `view` e i 2 nuovi test document/OCR),
  asset validi, harness Xvfb/tray/clipboard passati.
- **Verifica X11 end-to-end via XTEST su Xvfb dedicato 1x (1280×800) e 2x
  (`GDK_SCALE=2`, 2560×1600, finestra 2200×1440):**
  - 1x: Text → drag su `Snip Tux` → Ctrl+C copia il testo `Snip Tux`; Esc →
    Ctrl+C copia l'immagine 1280×800;
  - 1x: Highlighter sul testo → Text rientra dalla cache senza rifare OCR → la
    selezione è ancora possibile e Ctrl+C copia `Snip Tux`;
  - 1x: Crop attorno al testo evidenziato → Ctrl+C copia l'immagine 676×392
    con 5284 pixel gialli (annotazione e crop applicati); Text rifà OCR sul crop
    pulito e Ctrl+A/Ctrl+C copiano `Snip Tux\nICR Selection`;
  - 1x: focus nel campo hex del colore → Ctrl+A/Ctrl+C copiano `#FFD400`, non
    OCR né immagine;
  - 1x: seconda attivazione con editor aperto → stessa finestra e stesso XID
    `0x400004`, una sola finestra, Ctrl+C copia ancora l'immagine 1280×800;
  - 2x: Text → drag → Ctrl+C copia `Snip Tux`; Esc → Ctrl+C copia l'immagine
    2560×1600.
- **PSS (`/proc/<pid>/smaps_rollup`, container Xvfb):**
  - 1x editor appena aperto: Rss 123308 kB, Pss 101485 kB, Anonymous 35080 kB;
  - 1x dopo seconda attivazione sulla stessa finestra: Rss 124940 kB,
    Pss 103113 kB, Anonymous 36692 kB (+1.6 MB, nessuna crescita per feature);
  - 1x dopo Ctrl+C immagine: Rss 134956 kB, Pss 110236 kB, Anonymous 40872 kB
    (una sola immagine tenuta dagli appunti);
  - 2x dopo Ctrl+C immagine: Pss 164312 kB; secondo Ctrl+C: Pss 164364 kB
    (+52 kB, stabile).
  - Nessuna seconda immagine persistente: l'OCR usa solo il buffer temporaneo
    del worker, già previsto prima del fix.
- **Docs:** `docs/architecture.md` aggiornato con OCR sulla base, cache e
  semantica Ctrl+C.
- **Da fare:** conferma manuale dell'autore su X11 reale 1x/2x; alla conferma,
  spostare il piano in `ai/plans/completed/` con `git mv`.

## Criteri di accettazione

- [x] L'OCR legge la base con crop e senza annotazioni; evidenziatore e penna
      non degradano il riconoscimento.
- [x] Dopo aver evidenziato, Text rende di nuovo selezionabili le parole senza
      rieseguire OCR e senza perdere i box.
- [x] Con una selezione testuale non vuota, Ctrl+C copia solo il testo
      selezionato.
- [x] Senza selezione testuale, Ctrl+C copia l'immagine appiattita con
      annotazioni e crop applicati.
- [x] Ctrl+C non viene intercettato quando il focus è in un campo editabile.
- [x] Il riuso della finestra non accumula controller né riferimenti forti.
- [x] Test unitari verdi e `./docker/run.sh test` warning-free.
- [ ] Verifica manuale X11 1x/2x registrata nel piano.
- [x] Nessuna regressione PSS e nessuna seconda immagine persistente.

## Rischi e fallback

| Rischio | Fallback |
|---|---|
| Box OCR rimasti in cache dopo un crop | Invalidare cache e selezione su crop/clear crop; test dedicato |
| Controller tastiera duplicato sulla finestra riusata | Un solo controller creato con la finestra, riferimento al Preview azzerato in discard; test di riuso e PSS |
| Cycle tra finestra e Preview tramite callback strong | Usare weak/clear esplicito in discard; verificare con chiusura/riapertura e PSS |
| Ctrl+C rubato al campo hex del colore | Controllare il focus editabile prima di gestire il tasto e verificarlo manualmente |
| OCR su immagine base più lento o buffer temporaneo doppio | Il worker riceve già un buffer temporaneo; rimuovere la rasterizzazione delle annotazioni riduce il lavoro, misurare PSS |

## Riferimenti

- `ai/plans/completed/2026-12-29_1245_finestra-unica-e-copia.md`: finestra
  riusata e un solo punto di copia per cattura.
- `ai/plans/completed/2026-12-09_2330_editor-evidenziatore-uniforme.md`:
  compositing dell'evidenziatore.
- `ai/plans/completed/2026-12-04_2312_ram-editor.md`: protocollo di misura PSS.
