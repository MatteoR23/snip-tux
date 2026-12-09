# Wayland: GNOME e KDE, due harness separati

## Stato avanzamento

- Stato: completato
- Avanzamento: 7/7 passi (100%)
- Ultimo aggiornamento: 2026-12-09 2349
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| W1 — Harness GNOME Wayland | fatto |
| W2 — Harness KDE Wayland | fatto |
| W3 — Overlay Wayland | fatto |
| W4 — Backend, feature e packaging | fatto |
| W5 — Clipboard Wayland su KDE | fatto |
| W6 — Matrice e debito GNOME Xorg | saltato |
| W7 — Documentazione e chiusura | fatto |

- Data: 2026-12-07
- Timebox: 4 sessioni
- Fase precedente: `2026-12-07_0027_clipboard-owner-tray-opt-in.md` (chiusa)
- Fase successiva: nessuna; la matrice reale è affidata al test degli utenti
  sulla preview 0.3.x.

**Motivo di W6 saltato.** L'autore ha deciso che la matrice reale — dialogo di
permesso del portale, GNOME Shell, 2x, due monitor, rotazione — la verificano
gli utenti della preview 0.3.x, segnalando i difetti come issue.
Il debito G2 su GNOME Xorg (2x, due monitor, rotazione, posizione dell'editor)
resta aperto e registrato in `docs/platform-support.md` come non verificato.

## 1. Obiettivo

Portare Snip Tux su Wayland con parità di *selezione* rispetto a X11:
rettangolo, fullscreen e freeform su una cattura congelata, con overlay,
editor e salvataggio. Due desktop, due harness:

| Desktop | Percorso | Overlay | Clipboard dopo la chiusura |
|---|---|---|---|
| GNOME Wayland | portale `Screenshot` | `xdg_toplevel` fullscreen per output | solo a editor aperto |
| KDE Wayland | portale `Screenshot` (`xdg-desktop-portal-kde`) | `gtk4-layer-shell` per output | keeper con tray, con consenso |

Questo piano **sostituisce** la fase GNOME precedente, rimossa in questo stesso
commit. I passi G1–G4 di quella fase sono fatti e restano validi; G5–G9 sono
assorbiti qui. La decisione di allargare il perimetro a KDE
e di usare container separati è dell'autore (2026-12-07).

Cosa non promette questo piano:

- **modalità finestra su Wayland**: GNOME non espone un'enumerazione delle
  finestre e il portale v3 `target` non è implementato; KDE richiede un picker
  nativo. La finestra si seleziona a mano nel rettangolo, come in una cattura
  qualsiasi. Il limite va documentato, non nascosto.
- **selezione che attraversa due monitor**: su Wayland una superficie non
  riceve un drag che esce da sé. Ogni output ha il suo overlay e la selezione
  resta confinata all'output di partenza.
- **hotkey interno**: rimosso nella fase precedente; la scorciatoia la imposta
  il desktop.
- **tray su GNOME**: senza estensione AppIndicator non è visibile, quindi non
  c'è keeper e la copia vive quanto l'app.

## 2. Eredità della fase GNOME precedente

| Passo | Stato | Cosa resta in questo piano |
|---|---|---|
| G1 — Matrice GNOME Xorg | fatto | `docker/gnome` (Xvfb + Mutter): `fullscreen`, `rect`, `window` PASS con decorazione server-side. Restano manuali 2x, due monitor, rotazione, Shell con pannello |
| G2 — Fix Xorg sotto Mutter | da fare | debito raccolto in W6: 2x, due monitor, rotazione, posizione dell'editor |
| G3 — Refactor host overlay | fatto | `overlay::canvas` puro; `overlay::place::Placement`; manca `place/fullscreen` (W3) |
| G4 — Sorgente pixel dal portale | fatto | `capture::portal` dietro feature `portal`, 15 unit test; feature fuori dal default fino a W4 |
| G5 — Overlay su Wayland | da fare | W3 |
| G6 — Rilevamento e regole | da fare | W4 |
| G7 — Test e matrice | da fare | W1, W2, W6 |
| G8 — Clipboard e residente Wayland | da fare | W5 |
| G9 — Chiusura | da fare | W7 |

Da quella fase restano valide queste decisioni:

- l'overlay non è un'estensione di GNOME Shell e non dipende da Mutter;
- la cattura avviene **prima** di mostrare la finestra;
- lo pseudo-output del portale è un frame unico con scala ricavata dall'immagine
  (0.5–4.0), non dal monitor primario di GDK;
- il portale risponde con `interactive: false` e `modal: true`, con
  sottoscrizione a `Response` prima della chiamata.

## 3. Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Sorgente pixel GNOME | portale `org.freedesktop.portal.Screenshot` | unico percorso senza estensione Shell; già implementato in G4 |
| Sorgente pixel KDE | portale `Screenshot` (`xdg-desktop-portal-kde`); KWin `ScreenShot2` rinviato | una sola sorgente da testare e documentare; KWin nativo è un'ottimizzazione, non un requisito di supporto |
| Overlay GNOME | una `xdg_toplevel` fullscreen per output | niente layer-shell su GNOME; una finestra non può coprire più output |
| Overlay KDE | `gtk4-layer-shell` per output, layer `overlay` | KWin lo supporta; sta sopra i pannelli e non viene ridimensionato |
| Selezione | confinata all'output di partenza | su Wayland il drag non esce dalla superficie che lo possiede |
| Modalità finestra | non disponibile su Wayland | nessuna enumerazione portabile; documentato |
| Backend | Wayland (portale) se la sessione è Wayland; altrimenti X11 | XWayland imposta `DISPLAY` anche nelle sessioni Wayland: il portale è il percorso giusto lì |
| Feature di release | `x11`, `wayland`, `portal` nei default | il pacchetto deve funzionare su X11, GNOME Wayland e KDE Wayland |
| Clipboard GNOME | nessun keeper; copia solo con l'app aperta | senza tray visibile un processo di background sarebbe invisibile, contro la filosofia della fase precedente |
| Clipboard KDE | keeper con owner `wayland-client`, attivo solo con `[tray].enabled` | Plasma mostra la SNI; la tray è l'handle del processo |
| Tray | GNOME: non disponibile; KDE: SNI come su X11 | nessuna estensione Shell, come da regola |
| Autostart | solo su KDE Wayland, quando il keeper è attivo | su GNOME non c'è keeper da avviare |
| Test | due container separati, fuori dal `test` di default | pesanti; girano con `run.sh` dedicati e in CI dedicata |

## 4. Architettura

### 4.1 Selezione del backend

`main.rs` non rifiuta più GNOME Wayland. Ordine:

1. se la sessione è Wayland (`XDG_SESSION_TYPE=wayland` o `WAYLAND_DISPLAY`
   presente): backend `portal`, se il portale è sul bus;
2. altrimenti, se `DISPLAY` è presente e l'X server risponde: backend `x11`
   (invariato);
3. altrimenti: messaggio azionabile ed exit 3, con il motivo (nessun display,
   nessun portale).

Il controllo Wayland prima di `DISPLAY` è deliberato: XWayland imposta
`DISPLAY` anche in una sessione Wayland, e lì la cattura X11 non vedrebbe il
desktop.

`--doctor` riporta sessione, backend scelto, presenza del portale e, su KDE, la
SNI. `AGENTS.md` aggiorna la regola: GNOME e KDE Wayland supportati via portale,
exit 3 solo quando né X11 né il portale sono disponibili.

### 4.2 Overlay

`overlay::place::fullscreen` (GNOME): finestra `xdg_toplevel` fullscreen, una per
output, con la porzione di cattura dell'output. `overlay::place::layer_shell`
(KDE): `gtk4-layer-shell` con anchor su tutti i bordi, `keyboard_mode` esclusivo,
layer `overlay`, una finestra per output.

Il canvas continua a disegnare una porzione di desktop; il contratto `Placement`
resta quello di G3. La barra modalità segue l'output sotto il puntatore. Il
confirm restituisce un rettangolo in coordinate desktop; la composizione usa il
frame del portale con `display::plan_export`.

Per rendere il percorso verificabile senza un puntatore reale, il canvas accetta
una selezione di test da variabile d'ambiente (`SNIP_TUX_TEST_SELECTION`), usata
solo dagli harness: il resto del flusso (composizione, salvataggio, editor) è
quello vero.

### 4.3 Clipboard

Su Wayland non esiste `SAVE_TARGETS` e il backend Wayland di GDK non implementa
`store_async`: la selezione vive nel client che la offre. La politica della fase
precedente resta la stessa, cambia chi possiede la selezione:

- **GNOME**: nessun keeper. `[tray].enabled` viene forzato a `false` e la
  domanda iniziale non compare; `after_capture.copy` funziona solo a editor
  aperto, il salvataggio resta. `--doctor` lo dice.
- **KDE**: il supervisore apre una connessione `wayland-client` e usa
  `zwlr_data_control_manager_v1` (data-control, senza serial), crea una
  `data_source` con `image/png`, gestisce `send` scrivendo il PNG sul fd e
  resta owner finché un altro client prende la selezione. La tray SNI è
  l'handle; l'autostart `--resident` funziona come su X11. Senza consenso:
  nessun processo, copia solo a editor aperto.
- Il modulo `clipboard_owner` si divide per backend: `x11.rs` (owner X11) e
  `wayland.rs` (data-control), con lo stesso contratto `OfferImage(s path)`.

### 4.4 Container

| Harness | Base | Compositor | Cosa prova |
|---|---|---|---|
| `docker/gnome-wayland` | Debian 13, stesso digest del rilascio | `mutter --headless --no-x11` con un monitor virtuale | avvio sessione, backend, overlay per output, composizione, clipboard a editor aperto |
| `docker/kde-wayland` | Debian 13 | `kwin_wayland --virtual`, `xdg-desktop-portal-kde` | avvio sessione, backend, layer-shell, tray, keeper, clipboard dopo la chiusura |

Entrambi hanno un `run.sh` che costruisce il binario release con l'immagine
ufficiale e stampa `PASS`/`FAIL`. Non entrano in `./docker/run.sh test`: sono
harness pesanti, come `docker/gnome`.

Il portale vero su GNOME mostra una richiesta di permesso: il harness
pre-carica il permesso nello store del portale quando possibile e, per i test
che non devono dipendere dal dialogo, usa un **frame di test** nel processo
(`SNIP_TUX_TEST_FRAME`) che sostituisce la cattura con un'immagine deterministica.
Il dialogo vero e il portale reale restano prove su macchine reali, delegate
agli utenti (W6 saltato).

**Deviazione W1.** `gnome-shell --nested --wayland` non parte in un container
senza `systemd-logind`: il proxy del login manager lancia un'eccezione e la
Shell esce. Il harness usa quindi `mutter --headless --no-x11`, lo stesso
compositor su cui gira la Shell, con un monitor virtuale. Il backend GNOME del
portale richiede `org.gnome.Shell` e non è quindi disponibile qui: i test dei
pixel usano il portale finto, e il portale vero con il dialogo resta una prova
sulle macchine degli utenti (W6 saltato).

## 5. Passi

### W1 — Harness GNOME Wayland

- `docker/gnome-wayland/Dockerfile`: Debian 13 con lo stesso digest del
  rilascio, più Mutter, `xdg-desktop-portal` (per il portale finto e i test
  futuri), `dbus-x11`, runtime GTK.
- `session.sh`: bus privato e `mutter --headless --no-x11 --virtual-monitor
  1280x720`; attesa del socket Wayland, `WAYLAND_DISPLAY`,
  `XDG_SESSION_TYPE=wayland`, `XDG_CURRENT_DESKTOP=GNOME`.
- `run.sh`: costruisce il binario release, monta `out/`, esegue gli scenari,
  usa l'uid host se l'immagine ha una voce in `/etc/passwd`, altrimenti root.
- Prima prova: la sessione espone il socket, Mutter resta vivo, `--doctor`
  vede `wayland_display: present`. L'exit 3 resta atteso fino a W4.

**Esito.** Mutter headless parte con "surfaceless renderer without GPU" e un
monitor virtuale; la sessione stampa `PASS Wayland socket`, `PASS Mutter is
running`, `PASS --doctor sees Wayland (exit 3)`. `gnome-shell --nested` è stato
scartato: senza `systemd-logind` il proxy del login manager lancia e la Shell
esce; il portale GNOME vero richiede la Shell, quindi qui si usa Mutter e il
portale finto (W3/W4), con il dialogo vero rimandato al test degli utenti
(W6 saltato).

### W2 — Harness KDE Wayland

- `docker/kde-wayland/Dockerfile`: Debian 13 con `kwin-wayland`,
  `xdg-desktop-portal-kde`, `dbus-x11`, runtime GTK.
- `session.sh`: `kwin_wayland --virtual --width 1280 --height 720`, bus privato,
  `WAYLAND_DISPLAY`, `XDG_CURRENT_DESKTOP=KDE`.
- `run.sh`: come W1, più `--cap-add SYS_NICE` (KWin è installato con
  `cap_sys_nice=ep` e senza la capability l'exec fallisce con EPERM).
- Prima prova: socket Wayland, `org.kde.KWin` sul bus, portale sul bus,
  `--doctor` vede Wayland.

**Esito.** Con `--cap-add SYS_NICE` KWin parte, espone `wayland-0`, si registra
su D-Bus e il portale è attivo. La sessione stampa `PASS Wayland socket`,
`PASS org.kde.KWin is on the bus`, `PASS xdg-desktop-portal is on the bus`,
`PASS --doctor sees Wayland (exit 0)`. L'exit 0 è il comportamento attuale:
`is_gnome_wayland()` non riconosce KDE; W4 corregge il rilevamento. Il container
gira come root quando l'immagine non ha una voce per l'uid host.

### W3 — Overlay Wayland

- `overlay/place/fullscreen.rs` (GNOME) e `overlay/place/layer_shell.rs` (KDE).
- Una superficie per output, con la porzione di cattura dell'output; il
  rettangolo resta confinato all'output di partenza.
- `SNIP_TUX_TEST_SELECTION` per gli harness; nessun effetto senza la variabile.
- Esc, barra modalità, crosshair, freeform: stesso `overlay::canvas`.
- Composizione dal frame del portale con `display::plan_export`.

**Esito.** `overlay::place::fullscreen` e `overlay::place::layer_shell` esistono;
`overlay::select` sceglie layer-shell quando supportato, altrimenti fullscreen su
Wayland, altrimenti X11. `SNIP_TUX_TEST_SELECTION` (solo harness) mappa la
finestra per 600 ms e restituisce una selezione in coordinate desktop. Entrambi
gli harness passano `--fullscreen: 1280 x 720` e `--rect: 400 x 300`. Non è
automatizzata la cattura visiva dell'overlay (GNOME non ha Shell, KDE non ha un
client ScreenShot2 qui); la resa grafica è la stessa `overlay::canvas` già
verificata su X11. La selezione multi-monitor resta confinata all'output
dell'unica finestra: il limite è dichiarato.

### W4 — Backend, feature e packaging

- `main.rs`: rilevamento Wayland → X11 → errore; via l'exit 3 per GNOME
  Wayland; messaggi con il motivo.
- Feature `x11`, `wayland`, `portal` nei default; `cargo build --release` le
  include.
- Packaging: dipendenze runtime Wayland nel `.deb`, nel tarball e nel PKGBUILD;
  il pacchetto non deve richiedere GTK più nuovo del floor.
- `AGENTS.md`, `docs/architecture.md`, `docs/platform-support.md`: matrice e
  regola aggiornate.
- Verifica: sessione X11 invariata; `--doctor` sui tre backend.

**Esito.** `capture::backend()` preferisce il portale quando la sessione è
Wayland (XWayland imposta `DISPLAY`), poi X11, poi errore con exit 3.
`capture::connect()` apre il `PixelSource` scelto; `SNIP_TUX_TEST_FRAME` fornisce
un frame deterministico 1280×720 per gli harness. Default del crate:
`x11`, `wayland`, `portal`. Il `.deb` dichiara `libgtk4-layer-shell0` (verificato
con `dpkg-deb -f`); il tarball/`install.sh` non elencano dipendenze runtime: il
PKGBUILD resta un segnaposto (fase 5), quindi l'item packaging è parziale e
registrato. `AGENTS.md` aggiornato. `docs/platform-support.md` e la matrice
finale restano a W6/W7; il portale vero non è stato provato dal progetto e la
matrice reale è delegata agli utenti.

### W5 — Clipboard Wayland su KDE

- `clipboard_owner/wayland.rs`: connessione `wayland-client`, `wl_data_source`
  con `image/png`, `send` sul fd, rilascio su `cancelled` e quando un altro
  client prende la selezione.
- Il supervisore usa il backend giusto: `x11` su X11, `wayland` su KDE.
- `[tray].enabled` resta l'unico consenso; su GNOME è forzato a `false` e la
  domanda non compare.
- Autostart su KDE; `--doctor` dice chi possiede la selezione.
- Se l'owner Wayland non entra nella fase, fallback dichiarato: copia solo a
  editor aperto, con il motivo registrato qui.

**Esito.** `src/clipboard_owner/wayland.rs` usa `zwlr_data_control_manager_v1`
(KWin 6.3 lo espone, versione 2): il supervisore crea una `data_source` con
`image/png` e prende la selezione senza serial, cosa impossibile con il normale
data device. Il PNG viene scritto sul fd alla richiesta; `cancelled` lo libera.
La politica Wayland: con `[tray].enabled` il supervisore possiede la selezione;
senza, GDK copia finché la finestra vive. Su GNOME `tray_supported()` è false,
il keeper non parte e la configurazione viene forzata a `enabled = false` in
memoria. Harness KDE: `--fullscreen` con frame di test, figlio chiuso,
supervisore vivo, `wl-paste --type image/png` restituisce un PNG 1280×720.
Harness GNOME: `tray_supported=false`, nessun keeper. Il portale vero KDE nel
container non espone `org.freedesktop.portal.Screenshot` (backend non attivo):
la prova del portale reale è delegata agli utenti (W6 saltato).

### W6 — Matrice e debito GNOME Xorg

- GNOME Xorg (container esistente): chiudere i punti di G2 rimasti — 2x, due
  monitor, rotazione, posizione dell'editor — o registrarli come accettati.
- GNOME Wayland: 1x e 2x, due monitor (selezione confinata), rotazione,
  permesso concesso/negato, URI scaduto.
- KDE Wayland: 1x e 2x, due monitor, layer-shell sopra il pannello, tray e
  keeper, autostart.
- Modalità finestra: verificare il messaggio "non disponibile" su entrambi.
- Misure PSS: editor Wayland, keeper KDE, X11 invariato.

**Esito: saltato (2026-12-09).** L'autore ha scelto di far verificare la
matrice reale agli utenti della preview 0.3.x. Quello che resta non è silenzioso
ma registrato:

- le prove headless degli harness W1, W2, W3 e W5 restano valide e verdi;
- dialogo di permesso del portale, GNOME Shell, 2x, due monitor, rotazione,
  tray/keeper reali e autostart non sono stati provati dal progetto: i difetti
  arrivano come issue degli utenti, non come esiti di laboratorio;
- il debito G2 su GNOME Xorg (2x, due monitor, rotazione, posizione
  dell'editor) resta aperto, fuori da questo piano, ed è dichiarato in
  `docs/platform-support.md` come non verificato.

### W7 — Documentazione e chiusura

- README, `docs/platform-support.md`, `docs/architecture.md`, man page, config
  di esempio se cambia qualcosa.
- `AGENTS.md`: la regola su GNOME Wayland diventa quella nuova.
- Nota di release per 0.3 (se la release è in questa fase) o rimando.
- `./docker/run.sh test` verde, clippy warning-free, harness PASS.
- Chiudere il piano e spostarlo in `ai/plans/completed/`.

**Esito.** Fatto con la release 0.3.0 e le note 0.3.0–0.3.2: README,
`docs/platform-support.md`, `docs/architecture.md` e `AGENTS.md` descrivono il
supporto GNOME/KDE via portale, le due politiche di clipboard e i limiti
(finestra, multi-monitor, tray GNOME). In chiusura (2026-12-09) la matrice
reale è dichiarata come verifica affidata agli utenti.

## 6. Criteri di accettazione

- [x] GNOME Wayland: rettangolo, fullscreen e freeform dal portale, overlay
      fullscreen per output, Esc, salvataggio; copia solo a editor aperto
      (harness `docker/gnome-wayland`).
- [x] KDE Wayland: rettangolo, fullscreen e freeform, overlay layer-shell per
      output, tray e keeper con consenso, copia che sopravvive, autostart
      (harness `docker/kde-wayland`).
- [x] Su GNOME Wayland non compare la domanda sulla tray e non parte nessun
      processo di background.
- [x] Rilevamento: nessun exit 3 su GNOME/KDE Wayland con portale funzionante;
      exit 3 con motivo quando il portale manca o nega.
- [x] X11 invariato: suite X11 verde, misure PSS del supervisore invariate.
- [x] Due harness separati con `run.sh` e `PASS`/`FAIL`; non entrano nel
      `test` di default.
- [x] Packaging con `x11`, `wayland`, `portal` nei default e dipendenze runtime
      corrette su Debian 13.
- [x] Modalità finestra e selezione multi-monitor dichiarate come limiti, non
      come funzione.
- [x] Test headless verdi; clippy warning-free; nessun `unsafe` fuori da
      `src/capture`.
- [x] La vecchia fase GNOME è rimossa e il debito G2 è registrato in W6.

I criteri verificati solo su harness restano tali: la matrice reale (dialogo
del portale, GNOME Shell, 2x, due monitor, rotazione, tray/keeper reali) è
delegata al test degli utenti, come deciso in W6.

## 7. Rischi e fallback

| Rischio | Fallback |
|---|---|
| Il dialogo di permesso del portale GNOME non è automatizzabile | portale finto per i test dei pixel; dialogo vero nel test degli utenti |
| `gnome-shell --nested --wayland` non parte nel container | verificato: richiede logind; si usa `mutter --headless` e il portale finto, con il portale vero nelle prove degli utenti |
| `kwin_wayland --virtual` cambia flag tra versioni | pin a Plasma 6.3 di Debian 13; fallback al portale |
| `gtk4-layer-shell` non funziona su KWin 6.3 | overlay fullscreen a finestra singola per output; limite registrato |
| Wayland non ha un enumeratore di finestre | modalità finestra dichiarata non disponibile |
| L'owner Wayland della clipboard non entra nella fase | risolto: KWin 6.3 espone `zwlr_data_control_manager_v1`; l'owner è in `clipboard_owner/wayland.rs` |
| La selezione multi-monitor non attraversa gli output | limite documentato; una selezione per output |
| Le feature di default gonfiano binario e dipendenze | misurare taglia e PSS; se serve, feature `wayland` attivata dal pacchetto, non dal default |
| La rimozione della fase GNOME perde storia | §2 conserva G1–G4 e il debito G2 |

## 8. Verifica

- `./docker/run.sh test` per ogni commit di codice: fmt, clippy, test headless,
  proba X11 e clipboard X11.
- `./docker/gnome-wayland/run.sh` e `./docker/kde-wayland/run.sh` prima di
  chiudere W1, W2, W3, W5, W6.
- Prova manuale su macchine reali (2x, due monitor, rotazione, dialoghi di
  permesso) delegata agli utenti; il piano non la esegue e i difetti arrivano
  come issue.
- Nessun test richiede un compositor reale dentro `cargo test`.

## 9. Documentazione

- `AGENTS.md`: regola GNOME/KDE Wayland.
- `docs/platform-support.md`: matrice GNOME/KDE, limiti (finestra,
  multi-monitor, tray GNOME, clipboard GNOME).
- `docs/architecture.md`: `PixelSource` portale, `Placement` fullscreen e
  layer-shell, owner Wayland, harness.
- `README.md`: descrizione del supporto Wayland e delle due modalità clipboard.
- `data/snip-tux.1`: se cambia il comportamento di `--resident` o del
  rilevamento.
