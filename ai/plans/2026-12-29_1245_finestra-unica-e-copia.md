# Finestra unica e copia una sola volta

## Stato avanzamento

- Stato: pronto
- Avanzamento: 0/4 passi (0%)
- Ultimo aggiornamento: 2026-12-29 1245
- In corso: —
- Bloccato da: —
- Prossima azione: F1 — stato esplicito della UI e attivazione della finestra esistente

| Passo | Stato |
|---|---|
| F1 — Stato esplicito della UI e attivazione | da fare |
| F2 — Copia una sola volta per cattura | da fare |
| F3 — Test headless e harness | da fare |
| F4 — Verifica X11 e chiusura | da fare |

- Data: 2026-12-29
- Timebox: 1 giorno
- Fase precedente: lancio pubblico 0.4 (ancora in corso, non toccato da questo fix)

## Obiettivo

Eliminare due sintomi dello stesso difetto di struttura:

1. lanciare `snip-tux` mentre esiste già un'istanza con una finestra aperta
   apre una nuova finestra invece di riportare in primo piano quella corrente;
2. con più finestre/attivazioni la stessa immagine viene copiata più volte
   negli appunti.

La regola diventa: **una sola finestra UI per processo e una sola consegna
agli appunti per cattura**. La seconda attivazione non avvia una nuova cattura
e non tocca gli appunti.

## Causa

- `GtkApplication`/`adw::Application` con `APP_ID` fa già da single instance
  tramite D-Bus: una seconda esecuzione chiama `activate` nel processo primario.
- In `src/app.rs`, `activate()` non guarda se esiste già una finestra e
  `capturing` viene riportato a `false` prima di aprire l'editor. Una seconda
  attivazione durante l'editor quindi avvia una nuova cattura e crea una nuova
  finestra.
- `finish()` copia l'immagine a ogni cattura. Finché ogni attivazione apre una
  cattura nuova, la stessa schermata viene ricopiata più volte.
- Il supervisore residente ignora una nuova richiesta mentre il figlio è vivo
  (`busy`), anche quando il figlio ha solo l'editor aperto e la richiesta
  dovrebbe limitarsi a presentarlo.

## Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Finestra già aperta | `activate` chiama `present()` sull'unica finestra e termina | Semantica standard di single instance; nessuna cattura nuova, nessuna copia nuova |
| Cattura in corso | Una nuova attivazione viene ignorata | Non si impilano overlay né si avviano due catture |
| Finestra unica | `Runtime` tiene uno stato esplicito `Idle` / `Capturing` / `Editing` con riferimento debole alla finestra | Lo stato induce le transizioni; niente controlli impliciti su `application.windows()` |
| Copia | Avviene solo in `finish()`, una volta per cattura, prima di aprire l'editor | L'attivazione di una finestra esistente non è una cattura e non copia |
| Supervisore residente | Se il figlio vivo ha l'editor aperto, una richiesta di cattura lo attiva/presenta invece di restare in silenzio | Coerente con il tray e con il single instance; nessun secondo figlio mentre è in corso una cattura |
| Opzioni CLI della seconda istanza | Non sostituiscono quelle della prima; la seconda istanza presenta la finestra esistente | Evita finestre duplicate e comportamento sorprendente |
| Chiusura finestra | `Editing -> Idle`; senza finestre e senza catture il processo esce come oggi | La cattura successiva riparte pulita |

## Precondizioni

- Il comportamento attuale è documentato in `docs/architecture.md` e i vincoli
  in `AGENTS.md`.
- `./docker/run.sh test` è verde su `main` prima dei cambi.

## Passi operativi

### F1 — Stato esplicito della UI e attivazione

- Sostituire `capturing: Cell<bool>` con uno stato esplicito in `Runtime`
  (`Idle`, `Capturing`, `Editing` con `WeakRef` alla finestra dell'editor o
  della finestra di errore).
- In `activate`:
  - `Capturing` → ritorno immediato;
  - `Editing` con finestra ancora viva → `present()` e ritorno;
  - `Idle` → avvio della cattura come oggi.
- Collegare chiusura/distruzione della finestra a `Editing -> Idle` e
  ripulire lo stato se `upgrade()` fallisce.
- Tenere `application.hold()` coerente: una cattura in corso o una finestra
  aperta mantengono il processo vivo; niente hold orfani.
- Aggiornare il commento di modulo in `src/app.rs`: il single instance è reso
  effettivo dallo stato della UI, non solo da `adw::Application`.

### F2 — Copia una sola volta per cattura

- Rendere `finish` l'unico punto che consegna l'immagine agli appunti e
  legarlo a una transizione `Capturing -> Editing`/uscita che può avvenire una
  sola volta.
- Assicurare che presentare una finestra esistente o ignorare una seconda
  attivazione non passi mai da `finish` né da `copy_with_policy`.
- Nel supervisore residente, distinguere "cattura in corso" da "editor
  aperto": con l'editor aperto, una richiesta del tray lancia l'attivazione
  del processo esistente (che presenta la finestra) senza avviare una seconda
  cattura; con una cattura in corso continua a ignorare.
- Non cambiare la policy degli appunti (manager, supervisore, Wayland): resta
  quella documentata.

### F3 — Test headless e harness

- Estrarre la logica di transizione in una funzione pura testabile senza
  display e aggiungere test unitari:
  - `Idle` + attivazione → `Capturing`;
  - `Capturing` + attivazione → resta `Capturing`, nessuna nuova cattura;
  - `Editing` + attivazione → resta `Editing`, richiesta di presentare, nessuna
    cattura e nessuna copia;
  - chiusura finestra → `Idle`;
  - una sola transizione di completamento cattura per sessione.
- Se il banco headless Xvfb lo consente, aggiungere un test che lancia due
  processi con lo stesso `APP_ID`, verifica che resti una sola finestra e che
  la seconda attivazione non produca una seconda copia; altrimenti registrare
  il check manuale nel piano.
- `./docker/run.sh test` warning-free.

### F4 — Verifica X11 e chiusura

- Verifica manuale X11 1x e 2x:
  - cattura → editor aperto → secondo lancio: la finestra esistente torna in
    primo piano, nessuna nuova finestra, appunti non riscritti;
  - secondo lancio durante overlay: nessuna seconda cattura;
  - chiusura editor → nuovo lancio: parte una cattura nuova;
  - tray con editor aperto: presenta la finestra; tray durante una cattura:
    non apre nulla;
  - appunti/manager: una sola voce per cattura.
- Misurare il PSS prima/dopo con il protocollo di
  `ai/plans/completed/2026-12-04_2312_ram-editor.md`: l'apertura/chiusura
  dell'editor non deve regredire.
- Aggiornare `docs/architecture.md` (single instance e stato UI).
- Aggiornare il progresso del piano e spostarlo in `ai/plans/completed/` con
  `git mv` nel commit di chiusura.

## Criteri di accettazione

- [ ] Con una finestra aperta, una seconda esecuzione non crea una nuova
      finestra: presenta quella esistente.
- [ ] Durante una cattura, una seconda attivazione viene ignorata.
- [ ] Una cattura produce una sola consegna agli appunti; presentare la
      finestra esistente non copia nulla.
- [ ] Alla chiusura dell'editor lo stato torna `Idle` e la cattura successiva
      funziona.
- [ ] Il tray presenta l'editor esistente e non duplica la cattura.
- [ ] Test unitari headless verdi e `./docker/run.sh test` warning-free.
- [ ] Verifica manuale X11 1x/2x registrata nel piano.
- [ ] Nessuna regressione PSS rispetto al protocollo RAM.

## Rischi e fallback

| Rischio | Fallback |
|---|---|
| `activate` remoto arriva con opzioni CLI diverse | Presentare la finestra esistente; documentare che la seconda istanza non riavvia la cattura |
| Finestra distrutta ma `WeakRef` ancora viva per un ciclo | `upgrade()` + controllo `is_visible`/chiusura; test sulla transizione `Idle` |
| Il residente lancia un figlio mentre l'editor è aperto e il figlio resta vivo | Il figlio che si attiva su un'istanza esistente esce subito dopo l'attivazione; child watch azzera `busy` |
| Test D-Bus non replicabile nel container headless | Test unitari della macchina a stati + verifica manuale X11 registrata |

## Prossime mosse

F1 — stato esplicito della UI e attivazione della finestra esistente.
