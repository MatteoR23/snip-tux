# KDE Wayland session (test harness)

Disposable container with KWin's virtual backend running as a real Wayland
compositor, plus the `xdg-desktop-portal` and `xdg-desktop-portal-kde` stack.
It is the automated harness for the Wayland path on KDE.

**It is not the release environment.** Releases are built with the published
image described in `../README.md`; this container only adds the KDE stack so the
application talks a real Wayland compositor and the real KDE portal.

## Usage

```bash
./docker/kde-wayland/run.sh
```

The host needs a DRM render node (`/dev/dri/renderD*`): KWin's virtual backend
enables OpenGL only with a DRM device, and the KDE screenshot portal calls
KWin's `org.kde.KWin.ScreenShot2` interface, which exists only with OpenGL
compositing. `run.sh` passes `/dev/dri` to the container and fails with a clear
message if no render node is available.

The script:

1. builds `snip-tux-kde-wayland:1` if it is missing (Debian 13, same digest as
   the release image, plus KWin, the portal, the QML modules the KDE portal's
   dialog needs and `gtk4-demo`);
2. builds the release binary with the official image, so it links against the
   GTK 4.18 floor;
3. starts KWin with `--virtual` inside a private D-Bus session;
4. waits for the Wayland socket, `org.kde.KWin.ScreenShot2` and the
   `org.freedesktop.portal.Screenshot` interface;
5. opens `gtk4-demo` as visible desktop content and runs `snip-tux --doctor`;
6. captures a real fullscreen PNG and a real rectangle PNG through the KDE
   Screenshot portal, the rectangle one going through Snip Tux's layer-shell
   overlay;
7. runs the Wayland clipboard keeper check.

Evidence lands in `docker/kde-wayland/out/`:

| File | What it is |
|---|---|
| `doctor.log` | `snip-tux --doctor` output |
| `kwin.log`, `kwin-version.log` | KWin output and version |
| `gtk4-demo.log` | visible test window log |
| `kde-fullscreen.png` | real fullscreen capture through the KDE portal (`1280x720`) |
| `kde-rect.png` | real portal capture cropped by the layer-shell overlay (`400x300`) |
| `app.log` | capture log |
| `supervisor.log`, `clipboard.png`, `wl-paste.log` | clipboard keeper evidence |
| `xvfb.log` | reserved for the fallback path |

## What it proves, and what it does not

- Proves: KWin virtual runs OpenGL and exposes `org.kde.KWin.ScreenShot2`;
  `xdg-desktop-portal-kde` serves `org.freedesktop.portal.Screenshot`;
  `snip-tux` captures real PNGs through that portal without
  `SNIP_TUX_TEST_FRAME`; the rectangle goes through the real layer-shell
  overlay and crop; the captured images contain the visible `gtk4-demo` window
  (checked with Tesseract); the Wayland clipboard keeper survives the capture
  process.
- Harness-only details: the container has no Plasma shell or pointer, so the
  portal backend runs with `QT_QPA_PLATFORM=offscreen`, the rectangle selection
  is injected with `SNIP_TUX_TEST_SELECTION`, and KWin runs with
  `KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1` because the minimal image has no
  KService desktop-file resolution for the portal caller.
- Does not prove: the real KDE interactive portal dialog, pointer-driven
  selection, multi-monitor, 2x scale or rotation; those remain field checks on
  real sessions.
