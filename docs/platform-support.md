# Platform support

## Matrix

| Environment | Capture | Overlay | Window mode | Status |
|---|---|---|---|---|
| X11: XFCE, KDE X11, i3, GNOME Xorg, ... | `XGetImage` + XShm | full-desktop canvas | EWMH | supported since 0.1 |
| GNOME Wayland | optional GNOME Shell extension freeze, else portal (`interactive: true`) | Snip Tux overlay with extension, else GNOME native UI | Snip Tux with extension, else GNOME UI | 0.5.0 beta* |
| KDE Plasma 6 Wayland | portal screenshot (KWin backend) | layer-shell per output | rectangle only | 0.5.0 beta* |
| wlroots: sway, Hyprland, labwc, river, wayfire; niri | portal screenshot | layer-shell where supported, else fullscreen | rectangle only | 0.5.0 beta* |
| Flatpak on KDE / wlroots | portal screenshot | layer-shell / fullscreen | not available (sandbox) | in progress |
| Other Wayland | portal screenshot | fullscreen | rectangle only | degraded |
| GNOME Xorg | `XGetImage` | full-desktop canvas | EWMH | works via the X11 backend |

* **Wayland is a public beta in 0.5.0 and still needs testing; it may contain
bugs.** The container harnesses exercise the code paths; the GNOME extension is
also verified on Fedora 45 / GNOME Shell 51.2 with two monitors. The rest of
the real-session matrix — other GNOME versions, 2x, rotation, other desktops —
is verified by users in the field. Report what breaks.

## Optional GNOME extension and portal fallback

On GNOME Wayland a third-party application cannot read the framebuffer or draw
one overlay across monitors. Snip Tux ships an **optional** GNOME-only Shell
extension (`snip-tux@matteor23.github.io`): when installed and enabled, it
freezes the compositor stage, gives Snip Tux the desktop frame and window list,
and lets Snip Tux draw its own overlay, mode bar and selection across monitors
without the portal flash, sound or permission dialog.

The extension is never enabled automatically and is not included in the
Flatpak; native packages install its files under
`/usr/share/gnome-shell/extensions/`, then the user logs out and back in once
so GNOME Shell discovers it and enables it with
`gnome-extensions enable snip-tux@matteor23.github.io` (after updating the
extension files, log out and back in again). It is optional: when it is missing, disabled,
incompatible or fails before freezing, Snip Tux automatically calls the
Screenshot portal with `interactive: true`. GNOME's native screenshot UI then
handles area/screen/window selection over all monitors and returns the cropped
PNG, which Snip Tux imports directly into its editor. No portal permission
dialog or flash is shown in that path either.

KDE and wlroots use the non-interactive Screenshot portal and Snip Tux's own
overlay: a layer-shell surface per output (or fullscreen toplevel fallback),
with the frozen desktop split into one frame per monitor. The selection stays
on the output where it starts.

The limits are real: on KDE/wlroots a Wayland toplevel covers one output and a
drag cannot cross two surfaces; on GNOME without the extension, the selection
and its modes belong to GNOME's UI, so Snip Tux's
`--rect`/`--window`/`--fullscreen`/freeform flags do not preselect GNOME's
target. With the extension those modes and cross-monitor selection are Snip
Tux's own. Window mode without the extension needs a portal target that GNOME
does not expose to regular clients; with the extension GNOME Shell provides the
window list. When neither X11 nor the portal is available the binary exits 3
with the reason.

## Known limitations

- **Real-session coverage**: X11 and the GNOME/KDE Wayland code paths are
  covered by headless harnesses. The optional GNOME extension is also verified
  on Fedora 45 / GNOME Shell 51.2 Wayland with two 1920×1080 monitors; other
  GNOME versions, 2x, rotation, other Wayland desktops and the editor position
  under GNOME Xorg are checked by users. A defect reported there is a bug to
  fix, not an expected limit.
- **X11**: root coordinates are non-negative; negative offsets are a Wayland
  logical-layout concept. 30-bit visuals and HDR are not supported.
- **KDE Wayland**: KWin D-Bus interfaces are available to unsandboxed
  applications only. Flatpak uses the portal path.
- **Flatpak**: window mode is unavailable because compositor IPC and KWin D-Bus
  are not reachable from the sandbox. On GNOME, the Flatpak never bundles or
  installs the optional extension and uses the interactive portal fallback;
  rectangle and fullscreen remain available.
- **GNOME extension**: optional, GNOME-only and loaded at login; after an update
  log out and back in. `snip-tux --doctor` reports whether it is ready,
  incompatible or absent and which path is used. It does not provide a tray
  icon or clipboard keeper.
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
- **Window mode on Wayland**: on KDE/wlroots it is unavailable: there is no
  portable window enumeration and the portal does not expose the target window,
  so the rectangle frames the window by hand. On GNOME it requires the optional
  extension (GNOME Shell supplies the window list); without it the native GNOME
  screenshot UI chooses the target.
- **Multi-monitor on Wayland**: on GNOME with the optional extension Snip Tux's
  overlay spans all monitors and a selection can cross their boundary; without
  the extension the native GNOME screenshot UI owns the selection over all
  monitors and returns one cropped PNG. On KDE/wlroots each output has its own
  overlay surface and frozen frame (`fullscreen_on_monitor`/`set_monitor`), and
  a selection is confined to the output where it starts.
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
| GNOME extension, pure modules | `gjs -m tests/gnome-extension.test.js` (protocol and geometry) |
| KDE Wayland, code path | `docker/kde-wayland`: KWin virtual + layer-shell + `wlr-data-control` |
| GNOME/KDE Wayland, real session | GNOME extension verified on GNOME Shell 51.2 (two monitors); remaining Wayland matrix tested by users |
| wlroots | nested sway/headless sway |
| Flatpak | clean container on KDE/wlroots and GNOME |
