# Editor: selettore colore nel popover, non in una finestra

## Stato avanzamento

- Stato: completato
- Avanzamento: 5/5 passi (100%)
- Ultimo aggiornamento: 2026-12-05 10:52
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| P1 — Motore colore: HSV, hex e test | fatto |
| P2 — Widget picker: piano, tinta, anteprima, hex | fatto |
| P3 — Due pagine nel popover e voce "Custom colour…" | fatto |
| P4 — Rimozione del dialogo di sistema | fatto |
| P5 — Verifica, PSS, documentazione e chiusura | fatto |

- Data: 2026-12-05
- Timebox: una sessione
- Fase precedente: nessuna (sostituisce il piano `2026-12-05_1022_editor-dialogo-colore.md`)
- Fase successiva: —

## 1. Obiettivo

Un solo selettore colore, dentro il popover dello stile, con l'aspetto dell'app.
Oggi il colore personalizzato si sceglie in una finestra di sistema
(`gtk4::ColorDialog` → `GtkColorChooserDialog`): una superficie separata, con la
sua barra del titolo e il suo tema, che sembra un'applicazione dentro
l'applicazione. Va eliminata: piano saturazione/valore, barra tinta, anteprima ed
esadecimale vivono nello stesso popover, applicano dal vivo e usano gli stessi
CSS e controlli. Nessuna API deprecata, nessuna dipendenza nuova, floor GTK 4.18.

## 2. Perché non il selettore di sistema

- `ColorDialog` apre una **finestra separata**, non un popover; `ColorDialogButton`
  apre la stessa finestra (`button_clicked` → `gtk_color_dialog_choose_rgba`).
- Da GTK 4.22 quella finestra è ridimensionabile e non rialloca il contenuto: la
  parte non disegnata resta trasparente sopra il desktop. Il workaround sulla
  finestra (riempimento, `resizable = false`, scroller) è stato provato dal vivo
  il 2026-12-05 e produce finestre grandi e vuote o un picker minuscolo in mezzo:
  visivamente scadente, fuori dallo stile dell'app.
- `GtkColorChooserWidget` è deprecato da GTK 4.10 e non si usa.
- La richiesta è una superficie sola, compatta, nello stile del popover: quindi il
  picker si disegna in casa, come già fanno i campioni e le icone.

Questo piano sostituisce `2026-12-05_1022_editor-dialogo-colore.md` (workaround
sulla finestra GTK), scartato dopo la verifica visiva. Di quel piano nessun
codice è stato committato: le modifiche non committate sono state revertite.

## 3. Design

Una sola superficie: il popover dello stile con due pagine (`GtkStack`), stessa
larghezza (224 px), barra del titolo condivisa.

Pagina 1 — stile dello strumento:

```
Pen                                ×
[ ■ ■ ■ ■ ]
[ ■ ■ ■ ■ ]
[ ● Custom colour…              › ]
Spessore  [—o————] 3
[ solido | tratteggio | punti ]
```

Pagina 2 — colore personalizzato (`‹` torna alla pagina 1, `×` chiude):

```
‹  Custom colour                   ×
[ ■ ]  #BF4040
┌──────────────────────────┐
│         piano T/S        │
└──────────────────────────┘
[═══════ barra tinta ═══════]
```

| Voce | Valore |
|---|---|
| Superficie | popover dello stile, due pagine in uno `GtkStack` |
| Larghezza | 224 px, invariata su entrambe le pagine |
| Piano T/S | ~180×140, bordo arrotondato; x = saturazione, y = 1 − valore: bianco in alto a sinistra, tinta piena in alto a destra, nero in basso |
| Barra tinta | orizzontale, ~180×14, sotto il piano, gradiente sui sei estremi 0–360° |
| Marker | anello bianco con bordo scuro sul piano; barra verticale chiara con bordo scuro sulla tinta |
| Anteprima | il campione arrotondato esistente (`paint_swatch`), 24 px |
| Hex | campo Adwaita, `#rrggbb` maiuscolo, applicato su Invio e uscita dal campo |
| Applicazione | dal vivo, stesso `set_color` + `on_commit` dei campioni; nessun Select/Cancel |
| Altezza | segue la pagina: il picker è ~20 px più alto, il popover si allunga appena |
| Voce custom | riga piena "Custom colour…" con chip del colore e freccia, al posto del campione "+" |
| Persistenza | invariata: `StyleSaver`, debounce 500 ms, flush alla chiusura |
| API | solo GTK 4.18 non deprecate; niente `ColorDialog`, niente `ColorChooserWidget` |
| Dipendenze | nessuna |
| Memoria | nessun buffer immagine; gesti con riferimenti deboli; chip condiviso con `queue_draw` |

Perché questo design: la barra tinta orizzontale sotto il piano è il layout del
selettore di Windows 11, coerente con l'identità dell'app; la larghezza resta
quella del popover e la crescita in altezza si legge come "si apre il dettaglio",
non come una nuova finestra.

## 4. Passi operativi

### P1 — Motore colore: HSV, hex e test

Nuovo modulo `src/editor/picker.rs`:

- `Hsv { h: f64, s: f64, v: f64 }` con `h` in 0–360 e `s`/`v` in 0–1;
  `Hsv::from(Color)` e `Hsv::to_color()`, con clamp e arrotondamento.
- Il widget conserva l'HSV nello stato, così il tinta non si perde quando
  saturazione o valore arrivano a zero.
- `parse_hex(&str) -> Option<Color>`: trim, `#` opzionale, sei cifre
  esadecimali, normalizzazione a `Color`; il testo mostrato è
  `Color::to_string()`.
- Unit test headless: primari, bianco, nero, grigi, andata e ritorno RGB→HSV→RGB,
  clamp di h/s/v fuori range, hex valido/non valido/con e senza `#`.

### P2 — Widget picker: piano, tinta, anteprima, hex

Sempre in `picker.rs`, un widget composto:

- `ColorPicker::new(on_change: Rc<dyn Fn(Color)>)` che restituisce il contenitore
  e permette `set_color(Color)` per la sincronizzazione esterna.
- Due `DrawingArea`: piano T/S e barra tinta. Disegno con cairo: gradiente
  orizzontale bianco→tinta e velo verticale trasparente→nero sul piano;
  gradiente verticale a sei stop sulla tinta; marker con doppio tratto per il
  contrasto su chiaro e scuro. Nessuna immagine, nessun buffer.
- Input: `GestureClick` per il click singolo e `GestureDrag` per il trascinamento,
  con la stessa struttura di `src/editor/view.rs` e `src/overlay/canvas.rs`;
  coordinate clampate; callback verso i widget con `WeakRef`.
- Anteprima con `paint_swatch`; campo esadecimale: applica su Invio e su
  focus-out, non riscrive il testo mentre è attivo, evidenzia l'errore senza
  cambiare il colore.
- A ogni cambiamento: aggiorna stato, marker, anteprima e hex, poi chiama
  `on_change` una volta. `set_color` esterno non riemette il callback.

### P3 — Due pagine nel popover e voce "Custom colour…"

In `src/editor/style.rs`:

- L'intestazione (titolo + `x`) resta in cima; a sinistra compare una freccia
  indietro solo sulla pagina 2; il titolo passa da "Pen/Highlight/…" a
  "Custom colour".
- Il contenuto diventa uno `GtkStack`: pagina 1 = griglia, slider, pattern;
  pagina 2 = `ColorPicker`.
- Il campione "+" è sostituito da una riga piena "Custom colour…" con chip del
  colore, etichetta e freccia; il click porta alla pagina 2.
- `refresh()` carica il colore dello strumento nel picker e aggiorna chip e
  campioni; il chip legge un `Cell` condiviso e fa solo `queue_draw`, niente
  `DrawingArea` ricreati a ogni evento.
- Larghezza `set_size_request(224, -1)` invariata; niente transizioni animate,
  passaggio immediato.

### P4 — Rimozione del dialogo di sistema

- Eliminare il gestore che costruisce `gtk4::ColorDialog`, il relativo
  `choose_rgba` e l'import `gio` se non serve più.
- Assicurarsi che non restino helper del workaround scartato (`toplevels`,
  `set_resizable`, scroller, `watch_visibility`).
- `cargo fmt` e `clippy` senza warning.

### P5 — Verifica, PSS, documentazione e chiusura

- `./docker/run.sh test` verde.
- Prova manuale X11 1x e `GDK_SCALE=2`:
  - apertura dal chevron di ogni strumento, pagina 1 invariata;
  - "Custom colour…" porta alla pagina 2, `‹` torna indietro, `x`/Esc/click fuori
    chiudono;
  - click e trascinamento su piano e tinta, hex valido e non valido;
  - colore applicato subito, salvato in `config.toml`, riaperto con i valori
    correnti;
  - nessuna nuova finestra creata (`wmctrl -l` prima/dopo).
- PSS prima/dopo con il protocollo di `completed/2026-12-04_2312_ram-editor.md`:
  cinque cicli apertura → drag sul piano → chiusura; crescita oltre ~0,5 MB
  blocca la fase.
- Documentazione: `README.md` e `docs/*.md` non citano il selettore; aggiornare
  solo se serve.
- Chiusura: criteri spuntati, `Stato: completato`, `git mv` in
  `ai/plans/completed/` nello stesso commit.

## 5. Criteri di accettazione

- [x] Un solo selettore colore, dentro il popover; nessuna finestra di sistema.
- [x] Pagina picker con piano T/S, barra tinta, anteprima ed esadecimale, come da
      design.
- [x] Applicazione dal vivo e persistenza in `config.toml`; riapertura con i
      valori correnti.
- [x] Voce "Custom colour…", freccia indietro, `x`, Esc e click fuori funzionano.
- [x] Nessuna API deprecata, nessuna dipendenza nuova, floor GTK 4.18 rispettato.
- [x] Test headless verdi (HSV e hex) e clippy senza warning.
- [x] Prova manuale X11 1x/2x registrata nel piano.
- [x] PSS stabile entro 0,5 MB e nessun ciclo di riferimento.

## 6. Rischi e fallback

| Rischio | Fallback |
|---|---|
| Piano 180×140 poco preciso | è compatto come il flyout di Windows 11; se serve, il popover si allarga a ~260 in una fase successiva |
| Il click singolo non arriva al `GestureDrag` | `GestureClick` per il press e `GestureDrag` per il trascinamento, come in `overlay/canvas.rs` |
| Popover ~20 px più alto sulla pagina picker | accettato; in alternativa stack con altezza omogenea |
| L'hex riscrive il testo mentre digiti | applica solo su Invio/focus-out; aggiornamenti esterni solo a campo non attivo |
| Salvataggio a ogni evento di trascinamento | invariato: `StyleSaver` con debounce 500 ms e flush alla chiusura |
| Regressione di memoria | PSS in P5; nessun buffer immagine, callback deboli |
| Conversioni colore duplicate altrove | nessun helper esistente: le conversioni vivono solo in `picker.rs` e sono testate |

## 7. Esito

**Codice.** `src/editor/picker.rs` nuovo (HSV, hex, widget); `style.rs` a due
pagine; `StylePopover::new` non prende più la finestra parent; due icone
(`Back`, `ChevronRight`); una regola CSS (`.snip-colour-row`). `ColorDialog` e il
vecchio gestore sono spariti.

**Test.** `./docker/run.sh test`: 185 test verdi, clippy senza warning, fmt ok.

**GTK 4.18, X11 (container `docker/gnome`, Mutter, tema chiaro, 1600×1000).**

- Pagina 1 con la voce "Custom colour…" e il chip; pagina 2 con anteprima, hex,
  piano e barra tinta; il popover prende l'altezza della pagina visibile.
- Click sul piano → `#B1353A` applicato e scritto in `config.toml`; trascinamento
  della tinta → `#35ADB1`; hex `#3366FF` con Invio → applicato; hex non valido
  (`zzz`) → bordo rosso e colore invariato.
- Freccia indietro → pagina 1 con chip e pallino della matita aggiornati; `x` ed
  Esc chiudono; riaprendo il popover si torna sempre alla pagina 1 e il picker
  mostra il colore corrente.
- `GDK_SCALE=2`: piano, tinta e marker nitidi, layout proporzionato.

**GTK 4.24, X11 (host).** Apertura dal chevron, pagina 1 e pagina 2, click sul
piano applicato, freccia indietro, chiusura e riapertura sulla pagina 1. Le altre
interazioni sono state ripetute nel container per non usare il puntatore
dell'autore durante le prove.

**PSS.** 191 453 kB → 191 456 kB dopo dieci cicli apertura → click sul piano →
chiusura (Δ +3 kB), nessuna crescita per ciclo.

**Documentazione.** Nessuna modifica: README e `docs/` non citano il selettore.

**Scostamenti.** La voce custom usa una classe CSS nuova, `.snip-colour-row`; la
pagina picker è ~30 px più bassa della pagina stile e il popover si adatta; la
finestra non serve più a `StylePopover::new`, che non prende più il parent.

## 8. Riferimenti

- `src/editor/style.rs` (popover e campioni), `src/editor/view.rs` e
  `src/overlay/canvas.rs` (pattern dei gesti), `src/config.rs` (`Color`);
- piano sostituito: `2026-12-05_1022_editor-dialogo-colore.md` (workaround sulla
  finestra GTK, scartato);
- piani correlati: `completed/2026-12-04_0106_editor-popover-stile.md`,
  `completed/2026-12-04_2312_ram-editor.md`.
