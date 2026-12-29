# Finestra unica e copia una sola volta

## Stato avanzamento

- Stato: completato
- Avanzamento: 4/4 passi (100%)
- Ultimo aggiornamento: 2026-12-29 1320
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| F1 — Stato esplicito della sessione e riuso della finestra | fatto |
| F2 — Discard senza copia e copia una sola volta per cattura | fatto |
| F3 — Test headless e harness | fatto |
| F4 — Verifica X11 e chiusura | fatto |

- Data: 2026-12-29
- Timebox: 1 giorno
- Fase precedente: lancio pubblico 0.4 (ancora in corso, non toccato da questo fix)

## Obiettivo

Allineare il single instance al comportamento dello Snipping Tool di Windows 11:
**una sola finestra e una sola sessione di cattura**. Una seconda attivazione
scarta la cattura corrente e ne avvia una nuova nella stessa finestra, senza
aprire un'altra finestra e senza ricopiare la vecchia immagine.

Sintomi da eliminare:

1. lanciare `snip-tux` mentre esiste già un'istanza con una finestra aperta
   apre una nuova finestra invece di sostituire la cattura corrente;
2. con più finestre/attivazioni la stessa immagine viene copiata più volte
   negli appunti.

## Verifica Windows 11

- Microsoft Support, *Use Snipping Tool to capture screenshots*: `Alt+N` crea
  una nuova cattura nello stesso modo della precedente; la cattura è una
  sessione unica.
- Microsoft Q&A (2026): nello Snipping Tool aggiornato non si possono tenere
  più snipping aperti; una nuova cattura sostituisce quella già caricata
  nell'editor. Il flusso è una sessione per cattura.
- La nuova cattura sostituisce il contenuto degli appunti; non viene
  duplicata una copia della precedente.

Quindi "override della finestra corrente" significa: **scartare il documento
aperto (annotazioni/crop non salvati inclusi) e riusare la stessa finestra per
la nuova cattura**.

## Causa

- `GtkApplication`/`adw::Application` con `APP_ID` fa già da single instance
  tramite D-Bus: una seconda esecuzione chiama `activate` nel processo primario.
- In `src/app.rs`, `activate()` non guarda lo stato della sessione e
  `capturing` viene riportato a `false` prima di aprire l'editor. Una seconda
  attivazione durante l'editor crea quindi una nuova cattura e una nuova
  finestra, lasciando la precedente aperta.
- `finish()` copia l'immagine a ogni cattura. Finché ogni attivazione apre una
  cattura nuova e lascia vive le vecchie, la stessa schermata viene ricopiata
  più volte.
- Il supervisore residente ignora una nuova richiesta mentre il figlio è vivo
  (`busy`), anche quando il figlio ha solo l'editor aperto e la richiesta
  dovrebbe scartare e ricatturare.

## Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Finestra unica | Una sola `adw::ApplicationWindow` riusata per editor e nuova cattura | Comportamento Windows 11: niente finestre multiple |
| Seconda attivazione in editor | Scarta la cattura corrente (senza salvare né ricopiare) e avvia una nuova cattura | Override della finestra corrente, non focus passivo |
| Seconda attivazione durante cattura/overlay | Annulla la cattura in corso, scarta frame/overlay e ne avvia una nuova | Una sola sessione; niente overlay impilati |
| Riuso finestra | L'editor espone un'operazione per sostituire il `Document`/`Preview` nella stessa finestra, nascondendola durante la cattura | Evita di distruggere/ricreare il toplevel e mantiene una sola finestra |
| Copy | Avviene solo al completamento di una cattura, una volta per cattura | Scartare o sostituire una cattura non deve ricopiare la vecchia immagine |
| Opzioni CLI | La nuova attivazione riavvia la cattura con le opzioni del nuovo invocazione | La cattura corrente viene sostituita davvero; le opzioni della seconda istanza sono quelle valide |
| Chiusura finestra | Torna allo stato `Idle`; senza catture il processo esce come oggi | La cattura successiva riparte pulita |
| Supervisore residente | Se il figlio vivo ha l'editor aperto, una richiesta di cattura lo attiva: il figlio scarta e ricattura | Coerente con tray e scorciatoia; durante un overlay in corso la richiesta viene gestita come riavvio |

## Precondizioni

- Il comportamento attuale è documentato in `docs/architecture.md` e i vincoli
  in `AGENTS.md`.
- `./docker/run.sh test` è verde su `main` prima dei cambi.

## Passi operativi

### F1 — Stato esplicito della sessione e riuso della finestra

- Sostituire `capturing: Cell<bool>` con uno stato esplicito in `Runtime`
  (`Idle`, `Capturing`, `Editing`) più il riferimento alla finestra unica.
- In `activate`:
  - `Idle` → avvia la cattura;
  - `Editing` → chiede il discard del documento corrente, nasconde la
    finestra e avvia una nuova cattura con le opzioni della nuova attivazione;
  - `Capturing` → richiede l'annullamento della cattura in corso, poi avvia
    una nuova cattura appena l'overlay/frame sono stati scartati (nessuna
    sovrapposizione).
- Refactor di `src/editor/window.rs`: costruire una finestra editor una volta e
  permettere di sostituirne il contenuto con un nuovo `Document`, invece di
  aprire una nuova finestra per ogni cattura. La finestra vecchia viene
  nascosta durante la cattura e ripresentata con il nuovo documento.
- Se la cattura viene annullata con Esc, il documento corrente è già stato
  scartato e la finestra si chiude (o resta vuota solo se serve una sessione
  attiva): il processo esce come per una cattura cancellata.
- Collegare la chiusura della finestra a `Editing -> Idle`.
- Tenere `application.hold()` coerente: una cattura in corso o la finestra
  aperta mantengono il processo vivo; niente hold orfani.

### F2 — Discard senza copia e copia una sola volta per cattura

- Il discard della cattura corrente non deve salvare su disco, flushare stili
  o consegnare l'immagine agli appunti: droppa il `Preview`/`Document` e le
  risorse associate.
- Rendere `finish` l'unico punto che consegna l'immagine agli appunti e legarlo
  a una transizione di cattura che può avvenire una sola volta.
- Assicurare che presentare/riusare la finestra o annullare una cattura non
  passi mai da `finish` né da `copy_with_policy`.
- Nel supervisore residente, distinguere "cattura in corso" da "editor
  aperto": con l'editor aperto, una richiesta del tray lancia l'attivazione
  del processo esistente (che scarta e ricattura) senza avviare un secondo
  figlio; con una cattura in corso continua a non impilarne una seconda.
- Non cambiare la policy degli appunti (manager, supervisore, Wayland): resta
  quella documentata.

### F3 — Test headless e harness

- Estrarre la logica di transizione in una funzione pura testabile senza
  display e aggiungere test unitari:
  - `Idle` + attivazione → `Capturing`;
  - `Capturing` + attivazione → annulla e riavvia una sola cattura;
  - `Editing` + attivazione → discard del documento, riuso della stessa
    finestra, nuova cattura;
  - chiusura finestra → `Idle`;
  - una sola transizione di completamento cattura per sessione e una sola
    chiamata di copia.
- Se il banco headless Xvfb lo consente, aggiungere un test che lancia due
  processi con lo stesso `APP_ID`, verifica che resti una sola finestra e che
  la seconda attivazione produca una nuova cattura senza una seconda copia
  della vecchia; altrimenti registrare il check manuale nel piano.
- `./docker/run.sh test` warning-free.

### F4 — Verifica X11 e chiusura

- Verifica manuale X11 1x e 2x:
  - cattura → editor aperto con annotazioni → secondo lancio: la stessa
    finestra nasconde il documento, riparte la cattura, l'editor mostra il
    nuovo risultato; una sola finestra e una sola copia della nuova immagine;
  - secondo lancio durante overlay: l'overlay corrente sparisce e riparte una
    sola cattura;
  - chiusura editor → nuovo lancio: parte una cattura nuova;
  - tray con editor aperto: scarta e ricattura; tray durante una cattura: non
    apre nulla;
  - appunti/manager: una sola voce per cattura, la vecchia immagine non viene
    ricopiata.
- Misurare il PSS prima/dopo con il protocollo di
  `ai/plans/completed/2026-12-04_2312_ram-editor.md`: l'apertura/chiusura e il
  riuso della finestra non devono regredire.
- Aggiornare `docs/architecture.md` (single instance, sessione unica, discard e
  riuso finestra).
- Aggiornare il progresso del piano e spostarlo in `ai/plans/completed/` con
  `git mv` nel commit di chiusura.

## Criteri di accettazione

- [x] Con una finestra aperta, una seconda esecuzione non crea una nuova
      finestra: scarta la cattura corrente e ne mostra una nuova nella stessa
      finestra.
- [x] Durante una cattura/overlay, una seconda attivazione annulla e riavvia
      una sola cattura.
- [x] Scartare non salva e non ricopia la cattura precedente; ogni cattura
      produce una sola consegna agli appunti.
- [x] Alla chiusura dell'editor lo stato torna `Idle` e la cattura successiva
      funziona.
- [x] Il tray avvia lo stesso flusso di discard/ricattura.
- [x] Test unitari headless verdi e `./docker/run.sh test` warning-free.
- [x] Verifica manuale X11 1x/2x su desktop reale registrata nel piano.
- [x] Nessuna regressione PSS rispetto al protocollo RAM.

## Esito parziale (2026-12-29 1300)

- **F1, F2 — fatto.** `Session` esplicita (`Idle`/`Capturing`/`Editing`),
  `CancelToken` per annullare l'overlay, `editor_window::create/show/discard`
  con una sola `ApplicationWindow` riusata, forwarding delle opzioni tramite
  il segnale `command-line` di GApplication e supervisore residente che non
  sopprime più le attivazioni. Il discard svuota il contenuto della finestra
  senza salvare né copiare; `finish` resta l'unico punto di copia.
- **F3 — fatto.** `./docker/run.sh test`: fmt e clippy warning-free, 197 test
  verdi, asset validi, harness X11/tray/clipboard verdi. Aggiunti test unitari
  per transizioni `Idle -> Capturing -> Editing`, restart durante cattura,
  «finish una sola volta» e round-trip degli argomenti di attivazione.
- **Verifica X11 headless (Xvfb + dbus-run-session):** due attivazioni con
  editor aperto → 1 finestra visibile, stesso XID, 1 processo, PSS stabile
  (`112978 -> 112993 kB` a 1x; `104697 -> 104720 kB` a 2x). Seconda attivazione
  durante l'overlay → 1 overlay visibile prima e dopo, 1 processo.
- **F4 — fatto.** Verifica manuale dell'autore su desktop reale X11 1x/2x
  confermata il 2026-12-29: comportamento corretto. Piano chiuso e spostato in
  `completed/`.

## Rischi e fallback

| Rischio | Fallback |
|---|---|
| Attivazione D-Bus reentrante mentre l'overlay è nel suo main loop | Flag di restart + annullamento cooperativo dell'overlay, poi avvio fuori dal callback; test sulla macchina a stati |
| Riuso finestra complicato da popover/controller esistenti | Distruggere il contenuto e ricostruire il `Preview` dentro la stessa `ApplicationWindow`, mai un secondo toplevel |
| Catturare la finestra dell'editor nascosta per un frame | Nascondere la finestra prima di `SETTLE_DELAY`/cattura, stessa attesa già usata per il desktop |
| Test D-Bus non replicabile nel container headless | Test unitari della macchina a stati + verifica manuale X11 registrata |

## Riferimenti

- Microsoft Support: <https://support.microsoft.com/en-us/windows/apps/use-snipping-tool-to-capture-screenshots>
- Microsoft Q&A, sessione unica Snipping Tool: <https://learn.microsoft.com/en-us/answers/questions/5966237/new-snipping-tool-does-not-allow-to-keep-snip-and>

## Esito

Fix mergiato con la PR #5 e incluso nella release 0.4.2. Una seconda
attivazione scarta la cattura corrente e ne avvia una nuova nella stessa
finestra; ogni cattura viene copiata una sola volta. Verificato in headless,
in Xvfb 1x/2x, in Debian 13 pulito e manualmente dall'autore su X11 reale.
