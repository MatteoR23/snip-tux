# Editor: stili, forme e canvas navigabile

## Stato avanzamento

- Stato: pronto
- Avanzamento: 0/7 passi (0%)
- Ultimo aggiornamento: 2026-12-04 0043
- In corso: —
- Bloccato da: —
- Prossima azione: E1 — pulsanti undo/redo consapevoli

| Passo | Stato |
|---|---|
| E1 — Undo/Redo consapevoli | da fare |
| E2 — Modello: pattern e forme | da fare |
| E3 — Rasterizzazione e hit test | da fare |
| E4 — Barra stile e persistenza | da fare |
| E5 — Strumenti forma e anteprima | da fare |
| E6 — Canvas scorrevole e zoom | da fare |
| E7 — Chiusura | da fare |

## 1. Obiettivo

Cinque difetti d'uso dell'editor, segnalati dall'autore il 2026-12-04:

1. `Undo` e `Redo` sono sempre attivi, anche quando non c'è niente da
   annullare o ripristinare.
2. `Fit` e `100%` non si capiscono: su catture piccole sono identici, su
   catture grandi `100%` mostra solo il centro perché il canvas non scorre.
3. La penna non ha colore, spessore e pattern modificabili.
4. L'evidenziatore non ha colore e spessore modificabili.
5. Non si possono disegnare rettangoli ed ellissi, con lo stesso stile della
   penna.

## 2. Decisioni

| Voce | Valore |
|---|---|
| Fit / 100% | canvas in `ScrolledWindow`, zoom con Ctrl+rotella e pan; entrambi i comandi diventano utili |
| Persistenza stile | colore, spessore e pattern salvati in `config.toml` |
| Forme | solo contorno, nessun riempimento |
| Pattern disponibili | continuo, tratteggiato, puntinato |
| Evidenziatore | colore e spessore, senza pattern |
| Colori | otto campioni fissi più il selettore di sistema |
| Config | chiavi nuove, vecchi file ancora validi |

## 3. Passi

### E1 — Undo/Redo consapevoli

- `Preview::can_undo`/`can_redo` inoltrati al modello, che li ha già.
- Il callback `connect_changed` aggiorna anche `set_sensitive` dei due
  pulsanti; oggi ne esiste uno solo, quindi il registro dei callback diventa
  una lista.
- Coprire anche i percorsi che oggi non notificano: `clear_annotations`,
  `clear_crop`, fine di uno stroke.

### E2 — Modello: pattern e forme

In `editor/annotations.rs`:

- `StrokePattern { Solid, Dashed, Dotted }`, campo `pattern` nello `Stroke`.
- `StrokeKind::{Rectangle, Ellipse}`; per le forme `points` contiene i due
  angoli opposti, come `Ruler` tiene i due estremi.
- `begin` riceve pattern e resta l'unico punto in cui lo stroke nasce.
- `finish` scarta le forme con area nulla, non solo gli stroke con un punto.
- `intent` per l'anteprima: quando una forma viene estesa, il secondo punto si
  sostituisce al precedente invece di accumulare campioni.

### E3 — Rasterizzazione e hit test

In `editor/render.rs`:

- `outline(stroke) -> Vec<(f64, f64)>`: i punti liberi così come sono, il
  rettangolo in quattro lati, l'ellisse campionata (128 punti); è l'unica
  descrizione del contorno, usata da disegno, anteprima e gomma.
- Il pattern si applica camminando il contorno per lunghezza d'arco:
  continuo = segmenti originali, tratteggiato = tratti e spazi,
  puntinato = dischi a passo regolare. Le misure derivano dallo spessore, così
  il pattern resta leggibile a ogni dimensione.
- `hit_test` usa `outline`, quindi la gomma prende anche le forme.

### E4 — Barra stile e persistenza

- Sotto la striscia degli strumenti compare una sezione stile quando è attivo
  Penna, Evidenziatore o una Forma: otto campioni di colore più il selettore
  di sistema (`gtk4::ColorDialog`), slider dello spessore con valore visibile,
  pattern a tre stati per penna e forme. L'evidenziatore nasconde il pattern.
- Lo stile attivo vive in una struttura condivisa dalle finestre dell'app,
  così la cattura successiva eredita le scelte.
- Persistenza: le chiavi nuove entrano in `EditorConfig`
  (`pen_pattern`, `shape_color`, `shape_width`, `shape_pattern`), vengono
  scritte con `toml_edit` preservando commenti e chiavi sconosciute, e
  documentate in `data/config.toml.example`. La scrittura è ritardata di
  mezzo secondo per non toccare il disco a ogni pixel di slider.
- Nessun cambio alle chiavi esistenti: un file vecchio si carica e assume i
  default nuovi.

### E5 — Strumenti forma e anteprima

- `Tool::{Rectangle, Ellipse}` nella striscia, con icone disegnate in
  `ui/icons.rs` (l'ellisse è nuova, il rettangolo riusa il glifo esistente).
- L'anteprima dal vivo usa lo stesso `outline` e lo stesso pattern del
  rasterizzatore, così quello che vedi durante il drag è quello che esporti.
- Il trascinamento parte da un angolo e disegna verso il puntatore, in
  qualunque direzione; un click senza trascinamento non lascia nulla.

### E6 — Canvas scorrevole e zoom

- La `DrawingArea` finisce dentro una `ScrolledWindow`.
- In Fit l'area riempie la finestra e l'immagine è centrata, come oggi.
- A zoom manuale l'area viene dimensionata a `immagine × zoom` e le barre di
  scorrimento compaiono solo se serve; il disegno usa offset zero.
- Ctrl+rotella imposta lo zoom tra 25% e 400% mantenendo sotto il puntatore lo
  stesso punto dell'immagine; il pulsante nell'header cicla Fit → 100% → Fit e
  l'etichetta mostra la percentuale corrente.
- `Zoom` di configurazione resta `fit`/`100` come valore iniziale; lo zoom
  manuale vive solo nella finestra.

### E7 — Chiusura

- `./docker/run.sh test` verde, clippy senza warning, CI verde.
- Verifica manuale su XFCE 1x: undo/redo, penna con i tre pattern, evidenziatore,
  rettangolo ed ellisse, gomma su una forma, zoom con Ctrl+rotella e pan,
  riapertura dell'app che ricorda lo stile.
- README e `docs/architecture.md` aggiornati dove descrivono l'editor.

## 4. Criteri di accettazione

- [ ] `Undo` è inattivo a cronologia vuota e si attiva dopo la prima modifica;
      `Redo` si attiva solo dopo un undo e si spegne alla modifica successiva.
- [ ] La penna ha colore (campioni e selettore), spessore e tre pattern.
- [ ] L'evidenziatore ha colore e spessore, senza pattern.
- [ ] Rettangolo ed ellisse si disegnano in ogni direzione, con colore,
      spessore e pattern, si annullano e si cancellano con la gomma.
- [ ] Anteprima e immagine esportata mostrano lo stesso tratto.
- [ ] Fit mostra tutta l'immagine; 100% e lo zoom manuale permettono di
      raggiungere ogni angolo con le barre o con il pan.
- [ ] Lo stile sopravvive alla chiusura e alla riapertura dell'app.
- [ ] Vecchi `config.toml` si caricano senza errori.
- [ ] Nessuna API oltre GTK 4.18 / libadwaita 1.7.
- [ ] Test headless verdi; CI verde su amd64 e arm64.

## 5. Rischi

| Rischio | Fallback |
|---|---|
| Anteprima cairo e rasterizzatore divergono su pattern e forme | l'anteprima usa `outline`, quindi la divergenza può restare solo nello stile del cap; se si vede, il rasterizzatore è la verità e la preview si allinea |
| Scritture frequenti su `config.toml` mentre si muove lo slider | debounce di 500 ms e scrittura finale alla chiusura |
| Zoom e pan rompono la mappatura puntatore→immagine | la mappatura resta una funzione pura di `geometry` con test su offset negativi e zoom non interi |
| La `ColorDialog` non è disponibile su qualche tema | i campioni fissi restano; il selettore è un extra, non l'unico modo di scegliere un colore |
| Forme con area nulla o drag all'indietro | normalizzazione degli angoli al momento del disegno e scarto in `finish` |
