# Platform support

## Matrix

| Environment | Capture | Overlay | Window mode | Status |
|---|---|---|---|---|
| X11: XFCE, KDE X11, i3, GNOME Xorg, ... | `XGetImage` + XShm | full-desktop canvas | EWMH | supported since 0.1 |
| GNOME Wayland | portal screenshot (`interactive: true`) | GNOME native screenshot UI | GNOME UI | 0.4 beta* |
| KDE Plasma 6 Wayland | portal screenshot (KWin backend) | layer-shell per output | rectangle only | 0.4 beta* |
| wlroots: sway, Hyprland, labwc, river, wayfire; niri | portal screenshot | layer-shell where supported, else fullscreen | rectangle only | 0.4 beta* |
| Flatpak on KDE / wlroots | portal screenshot | layer-shell / fullscreen | not available (sandbox) | in progress |
| Other Wayland | portal screenshot | fullscreen | rectangle only | degraded |
| GNOME Xorg | `XGetImage` | full-desktop canvas | EWMH | works via the X11 backend |

* **Wayland is a public beta in 0.4 and still needs testing; it may contain
bugs.** The container harnesses exercise the code path; the real-session
matrix — the portal permission dialog, the GNOME Shell, 2x, multiple monitors,
rotation — is verified by users in the field. Report what breaks.

## Why the portal, not a Shell extension

On GNOME Wayland a third-party application cannot read the framebuffer. Snip
Tux calls the Screenshot portal with `interactive: true`; GNOME Shell opens its
native screenshot UI over all monitors, lets the user pick area/screen/window
(including across monitors) and returns the cropped PNG. Snip Tux imports that
image directly into its editor, without its own overlay and without the
Screenshot portal flash. No Shell extension is needed.

KDE and wlroots use the non-interactive Screenshot portal and Snip Tux's own
overlay: a layer-shell surface per output (or fullscreen toplevel fallback),
with the frozen desktop split into one frame per monitor. The selection stays
on the output where it starts.

The limits are real: on KDE/wlroots a Wayland toplevel covers one output and a
drag cannot cross two surfaces; on GNOME the selection and its modes belong to
GNOME's UI, so Snip Tux's `--rect`/`--window`/`--fullscreen`/freeform flags do
not preselect GNOME's target. Window mode needs a portable window enumeration
that neither KDE nor wlroots exposes. When neither X11 nor the portal is
available the binary exits 3 with the reason.

## Known limitations

- **Real-session coverage**: the project verifies Wayland and GNOME Xorg in
  headless harnesses only. The portal permission dialog, the GNOME Shell, 2x,
  two monitors, rotation and the editor position under GNOME Xorg are checked
  by users; a defect reported there is a bug to fix, not an expected limit.
- **X11**: root coordinates are non-negative; negative offsets are a Wayland
  logical-layout concept. 30-bit visuals and HDR are not supported.
- **KDE Wayland**: KWin D-Bus interfaces are available to unsandboxed
  applications only. Flatpak uses the portal path.
- **Flatpak**: window mode is unavailable because compositor IPC and KWin D-Bus
  are not reachable from the sandbox. Rectangle and fullscreen remain available.
- **Portal**: the v3 `target` option (area/window) is not implemented by current
  GNOME/KDE backends, so it is not used for selection.
- **Clipboard on X11**: the selection is owned by the process that copies it.
  `--doctor` reports whether a clipboard manager owns `CLIPBOARD_MANAGER`. With
  one, GDK hands the selection over on exit (`SAVE_TARGETS`) and no background
  process is needed. Without one, keeping the copy requires the background
  supervisor the first launch offers to enable: it owns the selection itself and
  serves `image/png`, with INCR for large images. If the user declines, the
  automatic copy is skipped and the capture is save-only; the editor's Copy
  button still works while the window is open.
- **Clipboard on Wayland**: there is no `SAVE_TARGETS` and GDK does not store
  the selection on exit. On KDE the supervisor owns the selection with
  `wlr-data-control` when the tray is enabled; on GNOME the copy lives while the
  application is open. `--doctor` reports the backend and the policy.
- **Resident model**: `--resident` runs a supervisor that holds no GTK state;
  a capture is a child process that exits when the editor closes. It runs only
  when `[tray].enabled` is true. The tray is available on X11 and KDE Wayland;
  GNOME exposes no tray without an extension, so no keeper runs there.
- **Window mode on Wayland**: unavailable; there is no portable window
  enumeration and the portal does not expose the target window. The rectangle
  frames the window by hand.
- **Multi-monitor on Wayland**: on GNOME the native GNOME screenshot UI owns
  the selection over all monitors, so area selection can span monitors; Snip
  Tux receives one cropped PNG. On KDE/wlroots each output has its own overlay
  surface and frozen frame (`fullscreen_on_monitor`/`set_monitor`), and a
  selection is confined to the output where it starts.
- **Autostart**: answering "keep in background" writes
  `$XDG_CONFIG_HOME/autostart/snip-tux.desktop`, which runs `snip-tux
  --resident`; the tray menu's "Start at login" toggles the same entry. Without
  it the supervisor starts on demand at the next capture when it is enabled.
- **OCR needs tessdata**: the packages depend on the tesseract runtime; the
  Debian package recommends `tesseract-ocr-eng` and `tesseract-ocr-ita`, the
  Fedora RPM recommends `tesseract-langpack-eng` and `tesseract-langpack-ita`.
  Snip Tux searches Debian (`/usr/share/tesseract-ocr/5/tessdata`), Fedora
  (`/usr/share/tesseract/tessdata`) and Arch/upstream (`/usr/share/tessdata`)
  paths; `TESSDATA_PREFIX` and the colon-separated `TESSDATA_CANDIDATES`
  override discovery. `--doctor` reports the tessdata directory and the missing
  languages.

## Minimum versions

- GTK 4.18
- libadwaita 1.7
- Rust 1.85.1 (source builds)
- Debian 13 / Ubuntu 25.04+ / Fedora 42+ / current Arch

The `.deb` is built in Debian 13 to keep the glibc floor at 2.41. The RPM is
built in a pinned Fedora 42 container, with the same glibc 2.41 and GTK 4.18 /
libadwaita 1.7 floor, so it links Fedora's runtime libraries (including
`libtesseract.so.5.5` instead of Debian's `libtesseract.so.5`). Building on a
newer distribution would make the artifacts uninstallable on their minimum
release.

## Test matrix

| Target | How |
|---|---|
| X11, one monitor | host XFCE + Xvfb |
| X11, two monitors | Xvfb + `xrandr --setmonitor` |
| X11, 2x scale | `GDK_SCALE=2` on Xvfb |
| GNOME Wayland, code path | `docker/gnome-wayland`: Mutter headless + virtual monitor + test frame |
| KDE Wayland, code path | `docker/kde-wayland`: KWin virtual + layer-shell + `wlr-data-control` |
| GNOME/KDE Wayland, real session | field testing by users of 0.4.x: portal dialog, 2x, two monitors, rotation |
| wlroots | nested sway/headless sway |
| Flatpak | clean container on KDE/wlroots and GNOME |
