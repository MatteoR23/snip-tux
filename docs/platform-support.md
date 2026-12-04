# Platform support

## Matrix

| Environment | Capture | Overlay | Window mode | Status |
|---|---|---|---|---|
| X11: XFCE, KDE X11, i3, GNOME Xorg, ... | `XGetImage` + XShm | full-desktop canvas | EWMH | supported since 0.1 |
| KDE Plasma 6 Wayland, native package | KWin `ScreenShot2` | layer-shell | KWin `queryWindowInfo` + `CaptureWindow` | after 0.2 |
| wlroots: sway, Hyprland, labwc, river, wayfire; niri | `ext-image-copy-capture` / `wlr-screencopy` | layer-shell | IPC where available, else rectangle | after 0.2 |
| Flatpak on KDE / wlroots | portal screenshot | layer-shell | not available (sandbox) | after 0.2 |
| Other Wayland without layer-shell | portal screenshot | none | none | degraded: fullscreen + editor crop |
| **GNOME Wayland** | blocked | blocked | blocked | **unsupported, exit 3** |
| GNOME Xorg | `XGetImage` | full-desktop canvas | EWMH | works via the X11 backend |

## Why GNOME Wayland is unsupported

GNOME Shell restricts `org.gnome.Shell.Screenshot` to the portal backend and its
own settings daemon; third-party applications are rejected. It also does not
implement the layer-shell protocol, so an application cannot draw a full-screen
selection overlay above other windows.

The only ways to get the Windows-style workflow on GNOME Wayland would be:

1. delegate the selection to the GNOME Shell UI through the portal, losing our
   overlay and our capture modes; or
2. ship a GNOME Shell extension, with per-version maintenance.

Both are out of scope. Snip Tux detects GNOME Wayland and exits with a clear
message and exit code `3`. GNOME on X11 is supported by the X11 backend.

Detection uses `XDG_SESSION_TYPE`/`WAYLAND_DISPLAY` plus
`XDG_CURRENT_DESKTOP`/`XDG_SESSION_DESKTOP`; it is covered by a unit test.

## Known limitations

- **X11**: root coordinates are non-negative; negative offsets are a Wayland
  logical-layout concept. 30-bit visuals and HDR are not supported in 0.1.
- **KDE Wayland**: KWin D-Bus interfaces are available to unsandboxed
  applications only. Flatpak uses the portal path.
- **Flatpak**: window mode is unavailable because compositor IPC and KWin D-Bus
  are not reachable from the sandbox. Rectangle and fullscreen remain available.
- **Portal**: the v3 `target` option (area/window) is not implemented by current
  GNOME/KDE backends, so it is not used for selection.
- **Clipboard on X11**: the selection is owned by the process that copies it.
  A clipboard manager must take it over (`SAVE_TARGETS`) for the image to
  survive that process; GDK requests the handoff when the UI exits. Without a
  manager the image is lost when the window closes. On Wayland there is no
  `SAVE_TARGETS`: the image survives only while its process runs (GNOME plan,
  G8).
- **Resident model**: `--resident` runs a supervisor that holds no GTK state;
  a capture is a child process that exits when the editor closes. The shortcut
  and the tray are X11-only in 0.2: `XGrabKey` and StatusNotifierItem have no
  Wayland equivalent without the `GlobalShortcuts` portal and a tray host. The
  Wayland phase revisits both.
- **Autostart**: the tray menu's "Start at login" writes
  `$XDG_CONFIG_HOME/autostart/snip-tux.desktop`, which runs `snip-tux
  --resident`; the tray and the shortcut come up without a capture. Without
  it the shortcut only works after a manual launch.
- **OCR needs tessdata**: the `.deb` depends on the tesseract runtime and
  recommends the English and Italian language packs. `--doctor` reports the
  tessdata directory and the missing languages.

## Minimum versions

- GTK 4.18
- libadwaita 1.7
- Rust 1.85.1 (source builds)
- Debian 13 / Ubuntu 25.04+ / Fedora 42+ / current Arch

Artifacts are built in Debian 13 to keep the glibc floor at 2.41. Building on a
newer distribution would make the `.deb` uninstallable on Debian 13.

## Test matrix

| Target | How |
|---|---|
| X11, one monitor | host XFCE + Xvfb |
| X11, two monitors | Xvfb + `xrandr --setmonitor` |
| X11, 2x scale | `GDK_SCALE=2` on Xvfb |
| KDE Wayland | VM or spare machine |
| wlroots | nested sway/headless sway |
| GNOME Wayland | rejection test only (fake env) |
| Flatpak | clean container on KDE/wlroots and GNOME |
