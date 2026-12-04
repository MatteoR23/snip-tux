# Editor: stili, forme e canvas navigabile

## Stato avanzamento

- Stato: completato
- Avanzamento: 7/7 passi (100%)
- Ultimo aggiornamento: 2026-12-04 0103
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| E1 — Undo/Redo consapevoli | fatto |
| E2 — Modello: pattern e forme | fatto |
| E3 — Rasterizzazione e hit test | fatto |
| E4 — Barra stile e persistenza | fatto |
| E5 — Strumenti forma e anteprima | fatto |
| E6 — Canvas scorrevole e zoom | fatto |
| E7 — Chiusura | fatto |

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

## 6. Esito

Implementato per intero, con verifica manuale su XFCE X11 (1x, un monitor).

**E1 — Undo/Redo consapevoli.** `Preview::can_undo`/`can_redo` leggono il
modello, e `connect_changed` è diventato una lista di callback: titolo e due
pulsanti si aggiornano su ogni modifica, undo, redo, clear e crop. Verificato:
all'apertura entrambi sono spenti; dopo un rettangolo Undo si accende; dopo
l'undo si accende Redo e Undo si spegne.

**E2 — Modello.** `StrokePattern` in `config.rs` (serde `solid`/`dashed`/
`dotted`), `StrokeKind::{Rectangle, Ellipse}`, `pattern` nello `Stroke`.
Rettangolo ed ellisse tengono i due angoli, `finish` scarta le forme con area
nulla e `outline` espande il contorno una volta sola.

**E3 — Rasterizzazione.** Il pattern cammina il contorno per lunghezza d'arco:
tratti e spazi per il tratteggiato, dischi a passo regolare per il puntinato,
misure derivate dallo spessore. La gomma usa `outline`, quindi prende anche le
forme. Test su continuità, spazi, bordo del rettangolo e arco dell'ellisse.

**E4 — Barra stile.** Sotto la striscia compare per penna, evidenziatore,
righello e forme: otto campioni più il selettore di sistema (`ColorDialog`),
slider 1–48 con valore, pattern a tre stati (nascosto per l'evidenziatore).
Le chiavi nuove sono `pen_pattern`, `shape_color`, `shape_width`,
`shape_pattern`; `StyleSaver` scrive con debounce di 500 ms e fa flush alla
chiusura, preservando commenti e chiavi sconosciute. Verificato: cambiando il
pattern con Rect attivo, `~/.config/snip-tux/config.toml` passa a
`shape_pattern = "dashed"` senza perdere i commenti.

**E5 — Strumenti forma.** Rect ed Ellipse nella striscia, icona nuova per
l'ellisse, anteprima cairo che usa lo stesso `outline` e gli stessi dash del
rasterizzatore. Verificato: rettangolo continuo e rettangolo tratteggiato
disegnati a mano, entrambi annullabili e ripristinabili.

**E6 — Canvas scorrevole.** La preview vive in una `ScrolledWindow`;
`ViewZoom::{Fit, Percent}` con passi 25–400%, Ctrl+rotella ancorato al
puntatore, pan con il tasto centrale, pulsante che alterna Fit e 100%,
etichetta che segue lo zoom anche da rotella. Verificato: 150% con barre di
scorrimento e immagine sotto il puntatore stabile.

**E7 — Chiusura.** 176 test verdi, clippy senza warning,
`./docker/run.sh test` verde; README e `docs/architecture.md` aggiornati;
`data/config.toml.example` documenta le chiavi nuove.

### Scostamenti

- Lo zoom manuale non entra in `config.toml`: il file conserva solo il valore
  iniziale `fit`/`100`, come previsto.
- Il pan è con il tasto centrale, non con un tasto dedicato: il primario resta
  al disegno e il secondario al menu di sistema.
- La voce "Start at login" del tray è stata corretta durante la verifica
  manuale: il pannello XFCE usa dbusmenu v3 (`AboutToShowGroup`, `EventGroup`)
  e scartava la riga per un `type` non valido. Fix separato in
  `fix(tray): answer the dbusmenu version 3 group calls`.
