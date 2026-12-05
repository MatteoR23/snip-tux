# Editor: il dialogo colore resta pieno quando si ridimensiona

## Stato avanzamento

- Stato: pronto
- Avanzamento: 0/5 passi (0%)
- Ultimo aggiornamento: 2026-12-05 10:22
- In corso: —
- Bloccato da: —
- Prossima azione: C1 — individuare la finestra creata da `ColorDialog`

| Passo | Stato |
|---|---|
| C1 — Individuare la finestra creata da `ColorDialog` | da fare |
| C2 — Riempire la finestra e centrare il picker | da fare |
| C3 — Collegare l'helper al popover dello stile | da fare |
| C4 — Verifica manuale su GTK 4.24 e 4.18 | da fare |
| C5 — Memoria, documentazione e chiusura | da fare |

- Data: 2026-12-05
- Timebox: mezza sessione
- Fase precedente: nessuna (difetto UI della 0.2.2)
- Fase successiva: —

## 1. Obiettivo

Correggere il difetto del selettore colore: la finestra di `gtk4::ColorDialog` si apre
più grande del suo contenuto e, dopo un ridimensionamento, lascia una fascia non
disegnata che con il compositing di xfwm appare trasparente (desktop e terminale
visibili attraverso). Il contenuto deve riempire la finestra; con la finestra
allargata, `Cancel`/`Select` restano ancorati in basso a destra e il picker resta
centrato. Su GTK 4.18 il comportamento deve restare quello attuale.

## 2. Diagnosi (verificata il 2026-12-05)

1. Il dialogo è il fallback locale di `GtkColorDialog`, cioè
   `GtkColorChooserDialog`: GTK non ha un portale per il colore. La finestra la crea
   GTK, non noi.
2. Fino a GTK 4.20 il template `gtk/ui/gtkcolorchooserdialog.ui` ha `resizable = 0`
   e nessun allineamento sulla finestra. Da **GTK 4.22** il template mette
   `halign = center` e `valign = center` sulla finestra, incapsula il chooser in un
   `GtkScrolledWindow` con `max-content-height = 262` e toglie `resizable = 0`.
3. Su GTK 4.24.2 + xfwm (host) la finestra è ridimensionabile dal WM (hint: solo
   minimo, nessun massimo; `_NET_WM_ALLOWED_ACTIONS` contiene `RESIZE` e
   `MAXIMIZE_*`), ma GTK continua ad allocare il widget finestra alla dimensione
   naturale, in alto a sinistra; il resto della surface non viene mai disegnato. Con
   il compositing di xfwm attivo l'area non disegnata è alpha 0 e mostra il desktop.
4. Riproduzione minima: un programma GTK di ~30 righe che chiama
   `gtk_color_dialog_choose_rgba` con un parent apre 484×293 e, dopo
   `wmctrl -e … 760×540`, mostra il contenuto fermo in alto a sinistra e l'area
   restante nera/trasparente. Un `GtkDialog` normale con lo stesso contenuto si
   rialloca correttamente: non è una nostra configurazione.
5. Su GTK 4.18 (floor, Debian 13) il template vecchio non ha né allineamento né
   scroller e la finestra è non ridimensionabile: il difetto non esiste.
6. `GtkColorDialogButton` non è una soluzione: apre la stessa finestra
   (`button_clicked` → `gtk_color_dialog_choose_rgba`), verificato dal vivo. Le sole
   API non deprecate per il colore sono `ColorDialog` e `ColorDialogButton`.
7. Rendere la finestra non ridimensionabile toglie la trasparenza ma congela il
   formato compatto di GTK 4.22+: il picker personalizzato non ci sta e resta in uno
   scroller. È proprio il motivo per cui il dialogo viene allargato.

## 3. Decisioni

| Voce | Valore |
|---|---|
| API | `gtk4::ColorDialog`, nessuna API deprecata |
| Correzione | sulla finestra creata da GTK: `halign/valign = Fill`; scroller interno → contenitore `valign = Center` e `vexpand` |
| Individuazione | `gtk4::Window::toplevels()` prima di `choose_rgba`; nuova finestra con `transient_for() == editor` |
| Centratura | best-effort: se GTK cambia la struttura resta il solo riempimento, già corretto |
| Dimensione iniziale | quella naturale di GTK, nessuna forzatura: il resize ora funziona e non lascia aree morte |
| GTK 4.18 | i passi sono no-op: nessuno scroller, finestra già `Fill` e non ridimensionabile |
| Portale futuro | se `ColorDialog` passasse a un portale la finestra non esiste e l'helper non fa nulla |
| Dipendenze | nessuna |
| Memoria | nessuno stato nuovo; i riferimenti alle finestre vivono solo dentro la chiamata |

## 4. Passi operativi

### C1 — Individuare la finestra creata da `ColorDialog`

In `src/editor/style.rs`:

- `fn toplevel_snapshot() -> Vec<glib::Object>`: legge `gtk4::Window::toplevels()` e
  raccoglie gli oggetti presenti, per differenza.
- Prima di `dialog.choose_rgba(…)` prendere lo snapshot; subito dopo la chiamata (la
  finestra è creata in modo sincrono, verificato) cercare la prima finestra nuova con
  `transient_for() == Some(&editor)`.
- Se non c'è, `tracing::debug!` e nessun intervento: succede su GTK 4.18, con un
  portale, o se GTK cambia approccio.
- Nessun riferimento forte conservato dopo la chiamata.

### C2 — Riempire la finestra e centrare il picker

- `window.set_halign(Align::Fill)`, `window.set_valign(Align::Fill)`: la finestra
  disegna e alloca tutto lo spazio, come su GTK 4.18; i pulsanti dell'area azioni
  restano in basso a destra.
- `fn find_scroller(widget: &gtk4::Widget) -> Option<gtk4::ScrolledWindow>`: ricerca
  ricorsiva con `first_child`/`next_sibling` del primo `GtkScrolledWindow` (su GTK
  4.22+ è quello del chooser; su 4.18 non esiste e la funzione restituisce `None`).
- Se c'è: `scroller.parent()` (l'area contenuto del dialogo) →
  `set_valign(Align::Center)` e `set_vexpand(true)`; su una finestra più alta il
  blocco del picker resta centrato invece di stare in alto.
- Commento nel codice: riferimento a GTK 4.22+, al template e alla natura
  best-effort del passo.

### C3 — Collegare l'helper al popover dello stile

- Nel gestore del campione "Custom colour": prendere lo snapshot prima di
  `choose_rgba`, poi chiamare l'helper con l'editor aggiornato.
- Se il parent debole non si aggiorna (finestra già chiusa): aprire il dialogo come
  oggi senza parent e saltare l'helper.
- Nessun altro cambiamento: `with_alpha(false)`, `modal(true)`, titolo
  "Stroke colour", colore iniziale dallo stile dello strumento, `on_commit` +
  `refresh` alla conferma.

### C4 — Verifica manuale su GTK 4.24 e 4.18

- `./docker/run.sh test` (fmt, clippy, test) verde.
- Host X11 GTK 4.24.2, scala 1x e `GDK_SCALE=2`:
  - apertura dal chevron di Penna, Evidenziatore e Rettangolo: nessuna area non
    disegnata;
  - ridimensionamento più grande e più piccolo: pulsanti in basso a destra, picker
    centrato, nessuna fascia trasparente;
  - vista palette e vista "personalizzato" (+), massimizza/ripristina;
  - Select applica subito e persiste in `config.toml`; Cancel/Esc non cambiano nulla;
    il popover si riapre con la freccia.
- GTK 4.18 (immagine `docker/gnome` o VM Debian 13): stesso giro; la finestra resta
  non ridimensionabile e non deve cambiare aspetto.
- Annotare nel piano le dimensioni misurate a ogni passo e gli esiti.

### C5 — Memoria, documentazione e chiusura

- PSS prima/dopo con il protocollo di
  `completed/2026-12-04_2312_ram-editor.md`: avvio pulito con `--resident`, cinque
  cicli editor → dialogo colore → Cancel → chiusura editor, lettura di
  `/proc/<pid>/smaps_rollup`. Una crescita oltre ~0,5 MB blocca la fase.
- Documentazione: `README.md` e `docs/*.md` non citano il selettore; controllare
  `docs/architecture.md` e aggiornare solo se serve una riga sul workaround GTK
  4.22+.
- Chiusura: criteri spuntati, `Stato: completato`, `git mv` in
  `ai/plans/completed/` nello stesso commit.

## 5. Criteri di accettazione

- [ ] Nessuna API deprecata, nessuna dipendenza nuova, floor GTK 4.18 rispettato.
- [ ] Su GTK 4.24 il dialogo non mostra aree non disegnate né all'apertura né dopo un
      ridimensionamento.
- [ ] Con la finestra allargata, Cancel/Select restano in basso a destra e il picker
      è centrato.
- [ ] Su GTK 4.18 il dialogo resta identico a oggi.
- [ ] Il colore scelto si applica subito e compare in `config.toml`; Cancel/Esc non
      cambiano nulla.
- [ ] `./docker/run.sh test` verde e clippy senza warning.
- [ ] PSS stabile entro 0,5 MB su cinque cicli.
- [ ] Nessun riferimento forte o ciclo di riferimento introdotto.

## 6. Rischi e fallback

| Rischio | Fallback |
|---|---|
| GTK cambia la struttura interna del dialogo | il riempimento resta; la centratura è best-effort e si aggiorna alla nuova struttura |
| La finestra nuova non c'è (portale o GTK diversa) | l'helper non fa nulla e si usa il dialogo del sistema |
| Viene individuata la finestra sbagliata | filtro `transient_for == editor` più differenza prima/dopo; il titolo è un controllo aggiuntivo |
| Il picker resta scrollato alla dimensione naturale di GTK 4.22+ | accettato: è il formato compatto di GTK e il resize ora funziona; eventuale follow-up: minima 430×430 |
| WM senza compositing | l'area non disegnata sarebbe nera invece che trasparente; il riempimento la elimina comunque |
| Regressione di memoria | misura PSS in C5; se cresce, la fase si ferma e si indaga |

## 7. Riferimenti

- GTK 4.18 vs 4.22: `gtk/ui/gtkcolorchooserdialog.ui` (aggiunta di `halign`/`valign`
  e dello `GtkScrolledWindow`, rimozione di `resizable = 0`);
- `gtk/gtkcolordialogbutton.c` (4.24.2): `button_clicked` chiama
  `gtk_color_dialog_choose_rgba`;
- piano stile: `completed/2026-12-04_0106_editor-popover-stile.md`;
- protocollo memoria: `completed/2026-12-04_2312_ram-editor.md`.
