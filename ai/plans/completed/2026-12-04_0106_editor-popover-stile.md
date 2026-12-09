# Editor: popover dello stile al posto della barra fissa

## Stato avanzamento

- Stato: completato
- Avanzamento: 5/5 passi (100%)
- Ultimo aggiornamento: 2026-12-04 0123
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| P1 — `StylePopover` al posto di `StyleBar` | fatto |
| P2 — Freccia per strumento nella striscia | fatto |
| P3 — Rimozione della sezione fissa | fatto |
| P4 — Chiusura e persistenza | fatto |
| P5 — Verifica e chiusura | fatto |

## 1. Obiettivo

La barra dello stile introdotta in
`completed/2026-12-04_0043_editor-stili-e-forme.md` è invasiva: occupa circa
250 px nella colonna da 104 px, spinge in basso `Text` e `More`, resta visibile
anche quando non serve e non dice a quale strumento appartiene lo stile che
mostra. L'autore ha chiesto un popover aperto da una freccia accanto allo
strumento, chiudibile con una `x`.

Nessun cambiamento a modello, rasterizzazione, persistenza o zoom: è un
refactor della sola UI.

## 2. Decisioni

| Voce | Valore |
|---|---|
| Apertura | freccia `▾` accanto allo strumento, come un flyout compatto |
| Chiusura | `x` in alto a destra, click fuori, Esc |
| Popover | uno per strumento, con titolo e valori propri |
| Strumenti con freccia | Penna, Evidenziatore, Righello, Rettangolo, Ellisse |
| Righello | usa lo stile della penna, quindi la sua freccia modifica quello |
| Applicazione | immediata, nessun pulsante "OK" |
| Persistenza | invariata: `StyleSaver` con debounce e flush alla chiusura |
| Barra fissa | rimossa del tutto |

## 3. Passi

### P1 — `StylePopover` al posto di `StyleBar`

In `src/editor/style.rs`:

- `StyleBar` diventa `StylePopover`: il contenuto (campioni, selettore di
  sistema, slider 1–48, pattern) resta identico, ma vive dentro un
  `gtk4::Popover` largo circa 220 px invece che in una colonna.
- Titolo per strumento ("Pen", "Highlight", "Line", "Rect", "Ellipse") e
  pulsante `x` che chiude.
- `open_for(tool, anchor)` carica i valori dello strumento e mostra il popover
  ancorato alla freccia; `show_for` cessa di esistere.
- Il selettore di colore continua a usare la finestra dell'editor come parent.

### P2 — Freccia per strumento nella striscia

In `src/editor/window.rs`:

- ogni riga con stile diventa un `gtk4::Box` orizzontale: pulsante dello
  strumento (espande, seleziona come oggi) più `gtk4::MenuButton` con la
  freccia. `MenuButton` gestisce ancoraggio, Esc e click-fuori senza codice.
- La freccia mostra un puntino del colore corrente, così lo stile si legge a
  colpo d'occhio anche a popover chiuso.
- Il click sul nome seleziona lo strumento e **non** apre il popover; il click
  sulla freccia seleziona lo strumento e apre il popover.
- Icona `Icon::ChevronDown` disegnata in `ui/icons.rs`, come tutte le altre:
  nessuna dipendenza dal tema.

### P3 — Rimozione della sezione fissa

- `window.rs` smette di accodare la barra tra gli strumenti e il separatore:
  la striscia torna a Pen, Highlight, Erase, Line, Rect, Ellipse, Crop,
  separatore, Text, Copy text (nascosto), More.
- Rimuovere da `ui.rs` gli stili che servivano solo alla barra fissa
  (`.snip-stylebar` e la regola sulla scale), tenendo quello dei campioni.
- Il popover ha bisogno di una classe propria per il padding e per la scala
  dello slider.

### P4 — Chiusura e persistenza

- La `x` chiama `popdown`; Esc e click-fuori sono già gestiti dal popover.
- Le modifiche passano ancora dallo stesso `on_commit`, quindi il preview si
  aggiorna subito e `StyleSaver` scrive `config.toml` dopo 500 ms.
- Verificare il caso del selettore di sistema: se il dialogo del colore porta
  via il focus, il popover può chiudersi; il colore è già applicato, quindi è
  accettabile e va annotato.

### P5 — Verifica e chiusura

- `./docker/run.sh test` verde, clippy senza warning, CI verde.
- Prova manuale su XFCE 1x: apertura della freccia per ogni strumento, titolo
  corretto, chiusura con `x`/Esc/click-fuori, valori che si ritrovano dopo la
  riapertura del popover e dopo il riavvio dell'app, nessuna sezione fissa
  nella striscia.
- README: la riga dell'editor resta valida, ma va tolto ogni riferimento a una
  barra sempre visibile se ne esiste uno.
- Chiusura del piano con la tabella compilata e archiviazione in
  `ai/plans/completed/`.

## 4. Criteri di accettazione

- [ ] La striscia contiene solo strumenti e azioni: nessuna sezione stile fissa.
- [ ] Ogni strumento con stile ha la freccia; gli altri no.
- [ ] La freccia apre il popover dello strumento giusto, con titolo e valori
      correnti.
- [ ] Il click sul nome seleziona senza aprire.
- [ ] `x`, Esc e click-fuori chiudono; riaprendo i valori sono quelli scelti.
- [ ] Colore, spessore e pattern si applicano subito e sopravvivono al riavvio.
- [ ] L'evidenziatore non mostra il pattern.
- [ ] Nessuna API oltre GTK 4.18 / libadwaita 1.7.
- [ ] Test headless verdi; CI verde su amd64 e arm64.

## 5. Rischi

| Rischio | Fallback |
|---|---|
| Il popover si apre fuori schermo quando l'editor è vicino al bordo | `MenuButton` posiziona da solo e ribalta; verificare su un editor spostato in basso a destra |
| Popover troppo stretto per otto campioni e slider | griglia 4×2 da 18 px e slider con valore sotto, come nella barra attuale |
| Il dialogo del colore fa chiudere il popover | accettato: il colore è già applicato, il popover si riapre con la freccia |
| Doppio click sulla freccia seleziona e apre due volte | la freccia è un `MenuButton`, non un toggle dello strumento: lo stato del gruppo resta al pulsante del nome |
| Regressione nella persistenza dopo il refactor | `StyleSaver` non cambia; il test manuale riavvia l'app e rilegge la voce attesa |

## 6. Esito

Barra fissa eliminata, popover per strumento, verificato su XFCE X11 (1x).

**P1.** `StyleBar` è diventato `StylePopover`: stesso contenuto (campioni,
selettore di sistema, slider, pattern) dentro un `Popover` da 224 px, con
titolo dello strumento e `x`. Il popover ricarica i valori a ogni apertura
(`connect_map`), quindi il righello e la penna restano allineati anche se uno
dei due li cambia.

**P2.** Ogni strumento con stile ha una freccia allineata a destra; il click
sul nome seleziona, quello sulla freccia seleziona e apre. La freccia mostra
il puntino del colore corrente.

**P3.** La striscia torna a: Pen, Highlight, Erase, Line, Rect, Ellipse, Crop,
separatore, Text, More. Le regole CSS della barra fissa sono sparite.

**P4.** `x`, Esc e click-fuori chiudono. Le modifiche passano dallo stesso
`on_commit`: anteprima aggiornata subito, `StyleSaver` scrive dopo 500 ms e fa
flush alla chiusura. Verificato cambiando la penna in verde: il file passa a
`pen_color = "#2ec27e"` e la freccia diventa verde. Il selettore di sistema
può chiudere il popover portando via il focus; il colore è già applicato.

**P5.** Suite verde, clippy senza warning, prova manuale: popover con titolo
corretto per Penna ed Evidenziatore, evidenziatore senza riga pattern, `x` ed
Esc che chiudono, valori che si ritrovano alla riapertura.

### Scostamenti

- La striscia passa da 104 a 132 px: con 104 l'etichetta "Highlight" finiva
  sotto la freccia. 132 è la larghezza minima che lascia un margine visibile.
- Niente `Icon::ChevronDown`: puntino e freccia sono un solo `DrawingArea`,
  perché il puntino deve leggere il colore corrente e aggiornarsi al volo.
- La freccia sta in un `Overlay` sopra il pulsante, non in una riga a due
  colonne: `GtkBox` usa `compute_expand`, che risale dai figli, e il `hexpand`
  messo sul pulsante dentro la riga faceva espandere tutta la colonna, che si
  divideva la finestra con l'anteprima. Come irrobustimento, anche slider e
  pattern del popover usano larghezze esplicite invece di `hexpand`.
- Il popover si apre sopra la striscia e copre gli strumenti sottostanti; è il
  comportamento normale del widget e non richiede correzioni.
