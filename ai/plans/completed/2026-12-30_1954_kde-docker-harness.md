# Harness Docker KDE Wayland con portale reale

## Stato avanzamento

- Stato: completato
- Avanzamento: 3/3 passi (100%)
- Ultimo aggiornamento: 2026-12-30 2001
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| K1 — Dipendenze immagine KDE | fatto |
| K2 — Sessione con portale KDE reale e device DRM | fatto |
| K3 — Documentazione, verifica e chiusura | fatto |

- Data: 2026-12-30
- Timebox: 1 sessione
- Fase precedente: UI screenshot nativa GNOME (in corso su Flatpak/PSS)
- Fase successiva: —

## Obiettivo

Rendere l'harness `docker/kde-wayland/` capace di eseguire il percorso
KDE Wayland reale senza `SNIP_TUX_TEST_FRAME`: KWin virtuale con compositing
OpenGL, `xdg-desktop-portal-kde` funzionante, cattura PNG vera dal portale
KDE, overlay layer-shell e crop.

La verifica manuale del 2026-12-30 ha mostrato che l'immagine attuale non basta:

- il backend KDE carica `ScreenshotDialog.qml` anche per la cattura non
  interattiva; mancano i moduli QML `Kirigami`, `QtQuick.Controls/Layouts` e
  il modulo `org.kde.plasma.lookandfeel` con i dati `look-and-feel`;
- `xdg-desktop-portal-kde` va avviato con un ambiente XDG completo (le
  variabili esportate dopo l'avvio del bus D-Bus non arrivano ai servizi
  attivati) e con `QT_QPA_PLATFORM=offscreen` nell'immagine minimale;
- KWin virtuale espone `org.kde.KWin.ScreenShot2` solo con compositing OpenGL,
  quindi serve un nodo DRM (`/dev/dri`) passato al container;
- nel container minimale il controllo autorizzativo di KWin non risolve il
  desktop file del portale: si usa `KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1`,
  solo per il test;
- il portale KDE salva in `$HOME/Pictures`: la directory deve esistere;
- per avere una finestra visibile nello screenshot serve un'app di test
  (`gtk4-demo` da `gtk-4-examples`).

## Passi

### K1 — Dipendenze immagine KDE

Aggiornare `docker/kde-wayland/Dockerfile` con i pacchetti QML minimi
(`qml6-module-qtquick`, `qml6-module-qtquick-controls`,
`qml6-module-qtquick-layouts`, `qml6-module-qtquick-templates`,
`qml6-module-qtquick-window`, `qml6-module-qtqml-workerscript`,
`qml6-module-org-kde-kirigami`), l'estrazione mirata di
`org.kde.plasma.lookandfeel` e dei dati `look-and-feel` da
`plasma-workspace`/`plasma-workspace-data` (senza installare l'intero Plasma)
e `gtk-4-examples` per `gtk4-demo`. Commentare nel Dockerfile perché servono
e perché il backend resta volutamente `offscreen`.

### K2 — Sessione con portale KDE reale e device DRM

Aggiornare `docker/kde-wayland/run.sh` per passare `/dev/dri` a Docker quando
presente (e fallire con un messaggio chiaro se manca: senza DRM KWin usa
QPainter e il portale KDE non può catturare). Aggiornare `session.sh` per:

- esportare `XDG_SESSION_TYPE`, `XDG_CURRENT_DESKTOP`, `XDG_SESSION_DESKTOP`,
  `QT_QPA_PLATFORM` e `KWIN_SCREENSHOT_NO_PERMISSION_CHECKS` prima di
  `dbus-run-session`, aggiornare l'ambiente di attivazione D-Bus con
  `WAYLAND_DISPLAY` e attendere `org.freedesktop.portal.Screenshot`;
- creare `/tmp/Pictures`, avviare `gtk4-demo` come contenuto visibile e
  fare catture **reali** senza `SNIP_TUX_TEST_FRAME`: fullscreen e rectangle
  con overlay layer-shell (selezione iniettata con `SNIP_TUX_TEST_SELECTION`,
  perché il container non ha puntatore);
- verificare dimensioni e contenuto non uniforme dei PNG prodotti e salvare
  evidenza in `/evidence` (`kde-fullscreen.png`, `kde-rect.png`, log);
- mantenere i controlli esistenti su `--doctor` e clipboard keeper, adattati
  al nuovo ambiente.

### K3 — Documentazione, verifica e chiusura

Aggiornare `docker/kde-wayland/README.md` (cosa prova ora l'harness, requisito
`/dev/dri`, file di evidenza, limite multi-monitor/input). Costruire l'immagine
e eseguire `./docker/kde-wayland/run.sh` fino a verde; controllare i PNG con
`identify`/ispezione visiva. Aggiornare lo stato del piano, spostarlo in
`ai/plans/completed/` con `git mv` nello stesso commit e pushare.

## Esito

- **K1 — fatto.** `docker/kde-wayland/Dockerfile` installa i moduli QML
  necessari, `gtk-4-examples` e, in un layer separato, estrae
  `org.kde.plasma.lookandfeel`, `org.kde.plasma.workspace.dialogs` e i dati
  `look-and-feel` da `plasma-workspace`/`plasma-workspace-data` senza
  installare l'intero Plasma.
- **K2 — fatto.** `run.sh` richiede e passa `/dev/dri`; `session.sh` esporta
  l'ambiente XDG prima di `dbus-run-session`, aggiorna l'ambiente di
  attivazione, attende `ScreenShot2` e `org.freedesktop.portal.Screenshot`,
  crea `/tmp/Pictures`, avvia `gtk4-demo` e cattura davvero dal portale KDE
  fullscreen e rectangle con overlay layer-shell, verificando dimensioni e
  contenuto con Tesseract. Il test clipboard resta attivo.
- **K3 — fatto.** README aggiornato. Build dell'immagine e
  `SNIP_TUX_IMAGE=snip-tux-local:dev ./docker/kde-wayland/run.sh` verdi:
  `kde-fullscreen.png` 1280x720 (1004 colori), `kde-rect.png` 400x300
  (258 colori), tutti i controlli PASS inclusa la clipboard.

## Non obiettivi

- Non cambiare le immagini release Debian/Fedora né `docker/image.lock`.
- Non cambiare il percorso di cattura dell'app né il codice sorgente.
- Non usare l'harness per la matrice reale KDE (multi-monitor, 2x, rotazione,
  dialog del portale): resta verifica sul campo.

## Verifica

- Immagine KDE costruita senza errori e con dimensione contenuta.
- `./docker/kde-wayland/run.sh` verde, con catture reali dal portale KDE.
- PNG fullscreen `1280x720` e rect `400x300`, non uniformi, con finestra
  visibile.
- `git status` pulito dopo commit e push.
