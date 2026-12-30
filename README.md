# Snip Tux

[![CI](https://github.com/MatteoR23/snip-tux/actions/workflows/ci.yml/badge.svg)](https://github.com/MatteoR23/snip-tux/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/MatteoR23/snip-tux?label=release)](https://github.com/MatteoR23/snip-tux/releases)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

A native Linux screenshot and annotation tool with a frozen overlay,
rectangle/window/fullscreen/freeform selection, annotations and OCR.
Written in Rust with GTK4 and libadwaita, with no Electron, Qt or Python
runtime.

> **0.5 is a public beta.** X11 is covered by the headless test suite; Wayland
> is exercised by container harnesses and the GNOME extension is verified on
> GNOME Shell 51.2. Real-session feedback is what the project needs now. See
> [platform support](docs/platform-support.md) for the exact limits.

<p align="center">
  <img src="docs/assets/demo.gif" alt="Snip Tux: overlay, selection, editor and highlight" width="80%">
</p>
<p align="center">
  <img src="docs/assets/overlay.png" alt="Snip Tux overlay with the rectangle, window, fullscreen and freeform modes" width="49%">
  <img src="docs/assets/editor-16x9.png" alt="Snip Tux editor with the annotation tools" width="49%">
</p>

## Why Snip Tux

Most Linux screenshot tools stop at “select a region”. Snip Tux keeps the
capture flow in one place: a frozen screen, a mode bar that switches between
four selection modes before the first click, an editor with annotations and
crop, and OCR that turns the text in the image into a clipboard selection.

It is a small native binary. The capture path, the overlay, the editor and the
tray do not pull in a browser engine or a second GUI toolkit.

## Features

- Rectangle, window, fullscreen and freeform capture on X11, and on GNOME
  Wayland with the optional GNOME Shell extension (cross-monitor selection
  included).
- Wayland: on GNOME the optional GNOME Shell capture extension freezes the
  compositor stage and gives Snip Tux its own overlay and cross-monitor
  selection, with automatic fallback to GNOME's native interactive screenshot
  UI through the desktop portal; on KDE and other compositors that expose
  `gtk4-layer-shell` Snip Tux uses the portal screenshot with a per-output
  layer-shell overlay.
- Multi-monitor virtual desktop, including mixed DPI and rotated outputs.
- Capture delay (3 / 5 / 10 seconds).
- Frozen-screen overlay with crosshair, size label and a floating mode bar.
- Automatic copy to the clipboard and optional save.
- Optional background supervisor that keeps the copied image alive when no
  clipboard manager is running; on KDE Wayland it can use
  `wlr-data-control`.
- Editor: scrollable preview, fit/100%/Ctrl+wheel zoom, crop, pen, highlighter,
  rectangle and ellipse outlines, eraser, ruler, undo and redo.
- OCR from the editor, copied straight to the clipboard.
- StatusNotifierItem tray icon on X11 and KDE Wayland, with “Start at login”.
- `config.toml` in `~/.config/snip-tux/`; no GSettings, no dconf.
- CLI flags for shortcuts and scripts.

## Install

### Debian 13

Add the signed APT repository (Debian 13, `trixie`):

```bash
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://matteor23.github.io/snip-tux/apt/snip-tux-archive-keyring.gpg \
  | sudo tee /etc/apt/keyrings/snip-tux.gpg >/dev/null
echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/snip-tux.gpg] https://matteor23.github.io/snip-tux/apt trixie main" \
  | sudo tee /etc/apt/sources.list.d/snip-tux.list
sudo apt update && sudo apt install snip-tux
snip-tux --doctor
```

Verify the key fingerprint
`DF7D A55F 2F04 0560 C70A  7C77 DEAB CE5A F64F 2B04` with
`gpg --show-keys --with-fingerprint /etc/apt/keyrings/snip-tux.gpg`.
A direct `.deb` download remains available on GitHub Releases.

### Fedora 42+

```bash
sudo dnf install ./snip-tux-0.5.0-1.x86_64.rpm
snip-tux --doctor
```

The RPM is built in a pinned Fedora 42 container and targets Fedora 42+ (glibc
2.41, GTK 4.18, libadwaita 1.7). Dependencies are resolved by `dnf`; the English
and Italian language packs are recommended and can be installed explicitly with
`sudo dnf install tesseract-langpack-eng tesseract-langpack-ita`.

### Tarball

```bash
tar xf snip-tux-0.5.0-linux-x86_64.tar.gz
cd snip-tux-0.5.0-linux-x86_64
sudo ./install.sh              # or: PREFIX=$HOME/.local ./install.sh
```

### Optional GNOME extension

Native packages install the GNOME extension files under
`/usr/share/gnome-shell/extensions/snip-tux@matteor23.github.io/` but never
enable them. On GNOME Wayland, log out and back in once after installing so
GNOME Shell discovers the extension, then enable it:

```bash
gnome-extensions enable snip-tux@matteor23.github.io
```

After updating the extension files, log out and back in again so GNOME Shell
loads the new code. Without the extension Snip Tux automatically uses GNOME's
native screenshot UI through the desktop portal. The Flatpak does not include
or install the extension.

### Flathub

The Flathub package is in progress for 0.5. Until it is accepted, use the Debian
package, the Fedora RPM or the tarball. The Flatpak build is portal-first;
sandbox limits are documented in the release notes.

### From source

Requirements: GTK 4.18+, libadwaita 1.7+, Rust 1.85.1 and edition 2024.

```bash
cargo build --release --locked
```

The reference build environment is the pinned Debian 13 container:

```bash
./docker/run.sh test
./docker/run.sh build
```

Do not use the host GTK version to judge release behaviour.

## Usage

```bash
snip-tux --rect          # rectangular selection
snip-tux --window        # window selection
snip-tux --fullscreen    # entire desktop
snip-tux --delay 3       # wait 3 seconds before capturing
snip-tux --doctor        # environment diagnostics, no display required
```

With no capture flag, the capture starts in the mode from the configuration
file. The floating bar over the frozen screen switches between rectangle,
window, fullscreen and freeform before selecting.

Bind `snip-tux` to a desktop shortcut; the application does not need a global
hotkey daemon. The tray menu can enable “Start at login” through an XDG
autostart entry.

## Platform support

| Environment | Status |
|---|---|
| X11 (XFCE, KDE X11, i3, GNOME Xorg, ...) | Supported |
| GNOME Wayland | Supported (0.5 beta): optional GNOME extension + native screenshot UI fallback |
| KDE Plasma 6 Wayland | Supported (0.5 beta): portal + layer-shell |
| wlroots / niri (sway, Hyprland, labwc, river, wayfire) | Layer-shell where supported, else fullscreen overlay |
| Other Wayland without layer-shell | Degraded: fullscreen overlay + editor crop |
| Flatpak on KDE / wlroots | In progress: portal + rectangle/fullscreen |

The real-session matrix, including the portal permission dialog, the GNOME
Shell, 2x, multiple monitors and rotation, is being tested by users in the
field. Report what breaks; a defect reported there is a bug to fix, not an
expected limitation.

## Limits

- On KDE/wlroots window mode is not available: there is no portable window
  enumeration and the portal does not expose the target window. On GNOME with
  the optional extension GNOME Shell supplies the window list; without it the
  native screenshot UI chooses what can be captured (area/screen/window), and
  Snip Tux flags do not preselect that mode.
- On KDE/wlroots a selection cannot span two monitors: each output gets its own
  overlay and the selection stays on the output where it started. On GNOME
  with the optional extension Snip Tux's overlay shares the selection across
  monitors; without it the native GNOME screenshot UI spans all monitors.
- The extension is optional and never auto-enabled. On GNOME Wayland, log out
  and back in after installing it so GNOME Shell discovers it, then enable it;
  log out and back in again after updating its files. The Flatpak does not
  include it and always uses the portal fallback.
- On GNOME Wayland the tray icon is not visible without an AppIndicator
  extension, so there is no resident keeper; the copy lives while the
  application is open.
- The GNOME extension is verified on Fedora 45 with GNOME Shell 51.2 Wayland;
  other GNOME versions, mixed DPI/rotation and the remaining Wayland desktop
  environments still need field testing.

## Configuration

Settings live in `${XDG_CONFIG_HOME:-~/.config}/snip-tux/config.toml`. See
[`data/config.toml.example`](data/config.toml.example). The file is
hand-editable and comments are preserved when the application updates a value.

## FAQ

**Does it work on Wayland?**
Yes on GNOME and KDE. On GNOME with the optional GNOME Shell extension Snip Tux
uses its own frozen overlay and cross-monitor selection; without the extension
it falls back automatically to GNOME's native interactive screenshot UI through
the desktop portal. On KDE and compositors that expose layer-shell it uses the
portal screenshot and draws its own per-output overlay, falling back to
fullscreen overlays elsewhere. Wayland is a public beta in 0.5.

**Is it a drop-in replacement for Flameshot or Spectacle?**
No. It is a different workflow: frozen overlay, four modes and an editor with
OCR. Try it next to the tool you already use.

**Why Rust and GTK4?**
A small native binary, no Electron runtime, and the same GTK stack used by the
GNOME desktop.

**Where are my settings?**
`~/.config/snip-tux/config.toml`.

**Can I use it in a script?**
Yes. `--rect`, `--window`, `--fullscreen`, `--delay` and `--no-editor` are
stable enough for shortcuts. `--doctor` prints environment diagnostics.

## Documentation

- [docs/architecture.md](docs/architecture.md) — backend model and coordinate rules
- [docs/platform-support.md](docs/platform-support.md) — support matrix and limitations
- [docs/install.md](docs/install.md) — installation per channel
- [docs/apt-repository.md](docs/apt-repository.md) — APT repository layout, signing and maintenance
- [docs/faq.md](docs/faq.md) — longer answers
- [docs/comparison.md](docs/comparison.md) — how Snip Tux differs
- [docs/launch/press-kit.md](docs/launch/press-kit.md) — press material
- [ai/plans/](ai/plans/) — phase plans

## Contributing

Bug reports and feature requests are welcome. Use
[GitHub Issues](https://github.com/MatteoR23/snip-tux/issues) and include the
output of `snip-tux --doctor`, your distribution, desktop and session type.
See [CONTRIBUTING.md](CONTRIBUTING.md) for the build and test workflow.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). Third-party notices are in
[THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).

Maintainer: MatteoR91.
