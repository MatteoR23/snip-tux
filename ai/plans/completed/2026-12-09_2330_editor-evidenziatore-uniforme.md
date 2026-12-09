# Editor: l'evidenziatore salvato deve essere uniforme come l'anteprima

## Stato avanzamento

- Stato: completato
- Avanzamento: 4/4 passi (100%)
- Ultimo aggiornamento: 2026-12-09 2345
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| R1 — Maschera di copertura in `render.rs` | fatto |
| R2 — Test di regressione | fatto |
| R3 — Verifica suite, manuale e memoria | fatto |
| R4 — Note di release e chiusura | fatto |

- Data: 2026-12-09
- Timebox: 1 sessione
- Fase precedente: `2026-12-07_0054_wayland-gnome-kde.md` (bloccata a W6, non toccata da questa fase)
- Fase successiva: release 0.3.2 con la correzione

## 1. Obiettivo

L'evidenziatore disegnato nell'editor è **uniforme nell'anteprima** e mostra
**cerchi gialli più scuri lungo la banda nel file salvato**. Il difetto è
visibile su ogni evidenziatore non banale ed è riproducibile a ogni salvataggio.

Le due rese usano percorsi diversi:

- **Anteprima** — `src/editor/view.rs:383-415`: il tratto viene costruito come un
  unico path e disegnato con **una sola** `cr.stroke()` a
  `set_source_rgba(r, g, b, 0.35)`. Cairo compone il colore una volta sola per
  pixel: banda uniforme al 35%.
- **Salvataggio** — `src/editor/document.rs:109-124` chiama `render.rs`:
  `draw_stroke` spezza il path in segmenti (`path.windows(2)`) e **compone ogni
  segmento separatamente** (`draw_segment` → `blend` con
  `alpha = coverage * opacity`). Le estremità tonde dei segmenti consecutivi si
  sovrappongono e l'alpha si accumula.

Con opacità 0.35, sorgente-over:

| Segmenti sovrapposti | Alpha risultante |
|---|---|
| 1 | 0.35 (quello che mostra l'anteprima) |
| 2 | 0.58 |
| 5 | 0.88 |
| 10 | 0.99 |

Ai punti campione il tratto è coperto da più segmenti che a metà fra due
campioni, quindi l'alpha oscilla lungo la linea: **dischi più gialli a ogni
punto campione, uniti da tratti più chiari** — i cerchi. Con campioni densi
(drag lento) la banda satura quasi a tinta piena; con campioni radi (drag
veloce) i dischi si vedono distinti. Lo stesso accumulo produce l'anello a
pallini sulle ellissi (128 segmenti) e la macchia dove l'evidenziatore incrocia
sé stesso.

Il risultato atteso, dopo il fix: il PNG salvato e l'anteprima mostrano lo
stesso tratto, con la sola differenza dell'antialiasing sul bordo.

Fuori perimetro: nessun cambio di config, formato, strumenti o scorciatoie;
l'anteprima cairo resta com'è; freeform, trasparenza e clipboard non cambiano.

## 2. Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Composizione | una maschera di copertura per tratto, `max` per pixel, **un solo** blend con `opacità` | è ciò che fa cairo nell'anteprima: un path, una composizione |
| Profondità maschera | `u8` (0–255) | 256 livelli bastano per l'antialiasing; 1 byte per pixel |
| Ambito | bounding box del path + raggio, clampato all'immagine | nessun buffer a dimensione immagine |
| Pattern | solido, tratteggiato e puntinato usano la stessa maschera | l'anteprima li disegna comunque con un solo `stroke()` |
| Tratti distinti | maschere e blend separati, in ordine | l'anteprima disegna un tratto per volta; l'accumulo **tra** tratti diversi è corretto e resta |
| Autointersezione | nessun accumulo dentro il singolo tratto | come cairo; l'incrocio dello stesso colpo non deve scurire |
| Forme | rettangolo ed ellisse passano dalla stessa maschera | stesso difetto sull'ellisse traslucida |
| API e config | invariate | il difetto è di rasterizzazione, non di modello |
| Dipendenze | nessuna | `image` e `std` bastano |

## 3. Design

### 3.1 Maschera di copertura

In `src/editor/render.rs`, un tipo interno al modulo:

```rust
struct Coverage {
    x0: u32,
    y0: u32,
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Coverage {
    fn new(image: (u32, u32), path: &[(f64, f64)], radius: f64) -> Option<Self>;
    fn add_segment(&mut self, a: (f64, f64), b: (f64, f64), radius: f64);
    fn blend_into(self, image: &mut RgbaImage, color: [u8; 3], opacity: f64);
}
```

- `new`: bounding box dei punti (`min`/`max`) esteso di `radius + 1.0`,
  arrotondato verso l'esterno e clampato a `(0, 0, width, height)`. Se vuota,
  `None` e il tratto non disegna nulla.
- `add_segment`: la stessa matematica di distanza di oggi
  (`src/editor/render.rs:172-191`); la copertura diventa
  `clamp(radius + 0.5 - distance, 0.0, 1.0)`, quantizzata in `u8` e salvata con
  `max` nella cella. Nessun colore, nessuna fusione.
- `blend_into`: un solo passaggio sulle celle non nulle, con
  `alpha = coverage / 255 * opacity` e la `blend()` esistente, invariata.

`draw_stroke` diventa quindi: path → maschera → un blend. `draw_dashed` e
`draw_dotted` riempiono la stessa maschera al posto di comporre a ogni
sottosegmento; un punto resta un segmento a lunghezza zero (un disco), come
oggi.

### 3.2 Compatibilità con il comportamento attuale

- `draw_strokes` continua a disegnare i tratti in ordine: due tratti diversi si
  sovrappongono e si scuriscono, esattamente come nell'anteprima.
- La geometria di dash e dot (`dash_lengths`, `dot_step`) non cambia: i test
  esistenti su spazi e pallini restano verdi.
- La penna ha opacità 1 e non mostra il difetto; passa dallo stesso codice senza
  cambiare aspetto (il blend singolo con copertura massima è equivalentemente
  opaco).

### 3.3 Memoria

La maschera è limitata al bbox del tratto e viene liberata alla fine di
`draw_stroke`:

- evidenziatore orizzontale su 4K: circa 3.9k × 22 px ≈ 86 kB;
- caso peggiore, scarabocchio su tutto lo schermo 4K: 3840 × 2160 ≈ 8.3 MB
  transitori, restituiti subito;
- nessuna copia aggiuntiva dell'immagine: `render()` continua a clonare il base
  una volta, come oggi.

Se la misura di R3 mostrasse un picco non accettabile, il fallback è elaborare
la maschera a strisce orizzontali (stessa semantica, picco costante per riga);
non è il default perché aggiunge complessità senza un caso che lo richieda.

## 4. Passi operativi

### R1 — Maschera di copertura in `render.rs`

Refactor di `draw_stroke`/`draw_segment`/`draw_dashed`/`draw_dotted` come in
3.1. `blend()` e `outline()` non cambiano. Commento di modulo aggiornato: la
composizione avviene una volta per tratto, non per segmento.

### R2 — Test di regressione

In `render.rs`, nuovi test headless (nessun display):

1. `a_dense_highlighter_is_uniform` — campioni ogni 1 px su una linea,
   opacità 0.35: il canale verde al centro è quello di un singolo blend
   (≈227 su bianco) e identico in due punti lontani dalle estremità.
2. `a_sparse_highlighter_has_no_beads` — campioni ogni 12 px: alpha al punto
   campione uguale a quella a metà fra due campioni (tolleranza 1/255).
3. `a_self_crossing_highlighter_is_uniform` — tratto che incrocia sé stesso:
   il pixel dell'incrocio ha la stessa alpha di un punto rettilineo.
4. `a_translucent_ellipse_outline_is_uniform` — ellisse con colore traslucido:
   due punti dell'anello a angoli diversi hanno la stessa alpha (tolleranza
   1/255).
5. I test esistenti su penna, tratteggio, puntinato, ordine e clipping restano
   invariati e verdi.

### R3 — Verifica suite, manuale e memoria

- `./docker/run.sh test` (fmt + clippy + test) sul commit di implementazione.
- Prova manuale X11 a 1x e 2x: evidenziatore su testo, salvataggio, confronto
  anteprima/file (stesso valore tonale, nessun cerchio), penna e tratteggio
  invariati. Esito registrato qui.
- Memoria: protocollo di `2026-12-04_2312_ram-editor.md` (M1/M5) —
  `/proc/<pid>/smaps_rollup`, editor aperto con cattura a schermo intero,
  tratto disegnato, editor chiuso. Baseline: misura attuale sullo stesso
  binario prima del fix.

### R4 — Note di release e chiusura

- `docs/releases/0.3.2.md`: correzione dell'evidenziatore salvato, nessun
  cambio di interfaccia; gli evidenti cerchi gialli spariscono e il file
  coincide con l'anteprima.
- Aggiornare il commento in `view.rs` se serve a riflettere la parità reale.
- Stato `completato`, tabella aggiornata, `git mv` in `ai/plans/completed/`.

## 5. Misure e verifiche

End-to-end su X11 in un container (Xvfb, `SNIP_TUX_TEST_FRAME`, editor reale,
strumenti cliccati con `xdotool`). Il frame di test ha blu costante 128, quindi
l'alpha dell'evidenziatore si legge da `1 - B/128`.

| Prova | Banda salvata | Alpha al centro | Anteprima | Esito |
|---|---|---|---|---|
| 1x, campioni ogni 15 px | 18 px, righe 48–65 | 0.352, deviazione 0.0000 | 0.352 | uniforme, nessun cerchio |
| 2x (`GDK_SCALE=2`), stessi campioni | 18 px, righe 98–115 | 0.352, deviazione 0.0000 | 0.352 | uniforme, nessun cerchio |

- Parità anteprima/export: il nuovo test disegna lo stesso evidenziatore con
  cairo (`paint_stroke`, la funzione usata dal preview) e con `render.rs`;
  differenza massima 2/255 su tutto l'interno della banda.
- Picco di memoria, caso peggiore 4K (3840×2160, scarabocchio a tutto schermo):
  `VmHWM` +8 372 kB (8.17 MiB) in 0.13 s, sotto il limite di 8.5 MB.
- PSS a editor aperto, stesso scenario e stesso binario di debug: codice
  precedente 72 384 kB, codice nuovo 72 768 kB (+384 kB, rumore), anonimo
  +36 kB. Nessuna regressione.

## 6. Criteri di accettazione

- [x] Il PNG salvato mostra una banda uniforme: nessun cerchio, stesso valore
      tonale dell'anteprima (tolleranza 1/255 per canale).
- [x] Penna, rettangolo, ellisse, tratteggiato e puntinato invariati (test
      esistenti verdi + controllo visivo).
- [x] `./docker/run.sh test` verde; clippy senza warning.
- [x] Nessuna nuova dipendenza, `Cargo.toml` invariato.
- [x] Memoria: PSS a editor aperto entro +2 MB dalla baseline, chiusura che
      rientra, picco transitorio ≤ 8.5 MB per uno scarabocchio 4K.
- [x] Verifica manuale X11 1x e 2x registrata nel piano.
- [x] Piano chiuso e spostato in `completed/` con `git mv`.

## 7. Rischi e fallback

| Rischio | Fallback |
|---|---|
| Bbox enorme per uno scarabocchio | maschera `u8` + clamp; se il picco sfora, strisce per riga |
| Antialiasing diverso da cairo sul bordo | accettato: è già dichiarato in `view.rs`; cambia solo il bordo, non la geometria |
| File già salvati con il difetto | non si riscrive nulla: la correzione vale dai salvataggi successivi |
| Regressione nascosta su pattern | test dedicati a dash/dot + confronto manuale |

## 8. Prossime mosse

La correzione è chiusa. La release 0.3.2 porta la correzione, `docs/releases/0.3.2.md`
e le note; il piano Wayland `2026-12-07_0054_wayland-gnome-kde.md` resta
bloccato a W6 e non viene toccato.
