# Press kit

## Facts

| Item | Value |
|---|---|
| Name | Snip Tux |
| Version | 0.4.3 public beta |
| Platform | Linux, X11 and Wayland |
| Toolchain | Rust, GTK4, libadwaita |
| License | GPL-3.0-or-later |
| Repository | <https://github.com/MatteoR23/snip-tux> |
| Releases | <https://github.com/MatteoR23/snip-tux/releases> |
| Website | <https://matteor23.github.io/snip-tux/> |
| Contact | MatteoR91, see the GitHub profile |

Snip Tux is not affiliated with any operating-system vendor. Its name and
icon are original; the project does not ship vendor assets.

## Boilerplate

**25 words**

> Snip Tux is a native Linux screenshot and annotation tool: frozen overlay,
> four capture modes, editor, OCR and clipboard support. Rust + GTK4, no
> Electron.

**50 words**

> Snip Tux is a native Linux screenshot and annotation tool built with Rust and
> GTK4. It starts with a frozen overlay, offers rectangle, window, fullscreen
> and freeform selection, then opens an editor with annotations and OCR. It
> supports X11 and Wayland through the desktop portal, with no Electron or
> Python runtime.

**100 words**

> Snip Tux is a native screenshot and annotation tool for Linux, written in
> Rust with GTK4 and libadwaita. A capture starts immediately on a frozen
> screen; a floating bar switches between rectangle, window, fullscreen and
> freeform before selecting. Captures open an editor with crop, pen,
> highlighter, shapes, eraser, ruler, undo and redo, and OCR that copies the
> text under the selection. It runs on X11 and on Wayland through the desktop
> portal, keeps a few limits explicit, and ships as a small native binary with
> no Electron, Qt or Python runtime.

## Assets

- `docs/assets/social-card.png` — 1280×640 social card
- `docs/assets/overlay.png` — overlay with the mode bar and a selection
- `docs/assets/editor.png` — editor with a highlight stroke
- `docs/assets/overlay-16x9.png` — AppStream screenshot
- `docs/assets/editor-16x9.png` — AppStream screenshot
- `docs/assets/demo.gif` — short capture loop
- demo video — link added when recorded

## Install

Debian 13:

```bash
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://matteor23.github.io/snip-tux/apt/snip-tux-archive-keyring.gpg \
  | sudo tee /etc/apt/keyrings/snip-tux.gpg >/dev/null
echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/snip-tux.gpg] https://matteor23.github.io/snip-tux/apt trixie main" \
  | sudo tee /etc/apt/sources.list.d/snip-tux.list
sudo apt update && sudo apt install snip-tux
snip-tux --doctor
```

Key fingerprint: `DF7D A55F 2F04 0560 C70A  7C77 DEAB CE5A F64F 2B04`.
A direct `.deb` remains available on GitHub Releases.

Tarball:

```bash
tar xf snip-tux-0.4.3-linux-x86_64.tar.gz
cd snip-tux-0.4.3-linux-x86_64
sudo ./install.sh
```

Flathub: link added when the package is accepted.

## What to say, and what not to say

- Say what the tool does: frozen overlay, four modes, editor, OCR, X11 and
  Wayland.
- Say that 0.4 is a public beta and that real-session Wayland feedback is
  wanted.
- Do not claim stable Wayland, window mode on Wayland or a selection across
  two monitors.
- Do not use another product's name or logo to describe Snip Tux.
