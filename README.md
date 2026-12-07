# Snip Tux

A lightweight, native Linux screenshot tool inspired by the Windows 11 Snipping Tool.
Written in Rust with GTK4 and libadwaita.

> **Status: early development.** 0.3 is the Wayland release: GNOME and KDE
> through the desktop portal. **Wayland is new and still needs real-session
> testing; treat it as a preview and report bugs.**

## Why

Linux has excellent screenshot utilities, but none reproduces the Snipping Tool
workflow end to end: a frozen-screen overlay, rectangle /
window / fullscreen / freeform selection, a delay, automatic copy, and an editor
with annotations and OCR. Snip Tux aims to fill that gap with a small native
binary and no Electron, Qt, or Python runtime.

## Platform support

| Environment | Status |
|---|---|
| X11 (XFCE, KDE X11, i3, GNOME Xorg, ...) | Supported |
| GNOME Wayland | Supported (0.3)*: portal + fullscreen overlay |
| KDE Plasma 6 Wayland | Supported (0.3)*: portal + layer-shell |
| wlroots / niri (sway, Hyprland, labwc, river, wayfire) | Layer-shell where supported, else fullscreen overlay (0.3)* |
| Flatpak on KDE / wlroots | Planned (portal + rectangle/fullscreen) |
| Other Wayland without layer-shell | Degraded (fullscreen + editor crop) |

\* **Wayland is new in 0.3.0 and still needs testing; it may contain bugs.** The
code path is exercised by the container harnesses (Mutter headless and KWin
virtual), but the real-session matrix — the portal permission dialog, the GNOME
Shell, 2x, multiple monitors, rotation — is still being verified on the lab VMs.
Window mode and a selection spanning two monitors are not available on Wayland;
see [docs/platform-support.md](docs/platform-support.md).

## Features

- Rectangle, window, fullscreen, and freeform capture on X11
- Wayland (0.3)*: rectangle, fullscreen and freeform on GNOME (fullscreen
  overlay) and KDE (layer-shell), pixels from the desktop portal
- On KDE Wayland the background supervisor can keep the copied image through
  `wlr-data-control`; on GNOME the copy lives while the application is open
- Window mode and a selection across two monitors are not available on Wayland
- Multi-monitor virtual desktop, including mixed DPI and rotated outputs
- Frozen-screen overlay with crosshair, size label, and a floating mode bar
- Capture delay (3 / 5 / 10 seconds)
- Automatic copy to clipboard and optional save; when no clipboard manager is
  running, an opt-in background supervisor keeps the last image alive
- Editor: scrollable preview with fit/100%/Ctrl+wheel zoom, crop, pen,
  highlighter and rectangle/ellipse outlines with colour, width and pattern,
  eraser, ruler, undo/redo
- OCR from the editor, copied straight to the clipboard
- StatusNotifierItem tray icon on X11 and KDE Wayland, opt-in at first launch:
  it is the handle of the background process that keeps the copy when no
  clipboard manager is running. It never initializes GTK; bind a shortcut in
  your desktop to `snip-tux`
- `--resident` starts the tray supervisor; every capture is a separate process
  that exits when the editor closes. `--no-resident` is accepted for
  compatibility with scripts
- At rest the supervisor holds about 26 MB RSS in the test container, the same
  as before the clipboard owner; a held PNG adds its own size and is released
  when another app takes the selection
- "Start at login" in the tray menu, stored as an XDG autostart entry
- `config.toml` in `~/.config/snip-tux/` (no GSettings, no dconf)
- CLI flags for scripting and desktop shortcuts

Wayland window mode, multi-monitor selection and the GNOME Shell portal dialog
are the remaining limits; the harnesses in `docker/gnome-wayland` and
`docker/kde-wayland` cover the automated path.

## Requirements

- Linux on amd64 or arm64
- GTK **4.18+** and libadwaita **1.7+**
- Rust **1.85.1** and edition 2024 (source builds only)

The release build environment is a Docker container based on Debian 13; see
[docs/architecture.md](docs/architecture.md) and `docker/README.md`.

## Build

The Docker environment is a published image (`ghcr.io/matteor23/snip-tux-dev`),
pulled on first use and pinned by digest in `docker/image.lock`. Nothing
rebuilds it.

```bash
./docker/run.sh test
./docker/run.sh build
```

Host build (only for development; the container is the reference):

```bash
cargo build --release --locked
```

## Usage

```bash
snip-tux --rect          # rectangular selection
snip-tux --window        # window selection
snip-tux --fullscreen    # entire desktop
snip-tux --delay 3       # wait 3 seconds before capturing
snip-tux --doctor        # environment diagnostics, no display required
```

When no capture flag is given, the capture starts in the mode from the
configuration file. The floating bar over the frozen screen switches between
rectangle, window, fullscreen and freeform before selecting.

## Configuration

Settings live in `${XDG_CONFIG_HOME:-~/.config}/snip-tux/config.toml`.
See [`data/config.toml.example`](data/config.toml.example). The file is
hand-editable and comments are preserved when the application updates a value.

## Documentation

- [AGENTS.md](AGENTS.md) — instructions for coding agents and contributors
- [docs/architecture.md](docs/architecture.md) — backend model and coordinate rules
- [docs/platform-support.md](docs/platform-support.md) — support matrix and limitations
- [ai/plans/](ai/plans/) — phase plans, one per development phase

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). Third-party notices are in
[THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).

Maintainer: MatteoR91.
