# Install

Snip Tux 0.4 is a public beta. Pick the channel that matches your distribution;
the Debian package and the tarball are available now, Flathub is in progress.

## Debian 13

### APT repository

The signed APT repository is the recommended channel for Debian 13:

```bash
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://matteor23.github.io/snip-tux/apt/snip-tux-archive-keyring.gpg \
  | sudo tee /etc/apt/keyrings/snip-tux.gpg >/dev/null
echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/snip-tux.gpg] https://matteor23.github.io/snip-tux/apt trixie main" \
  | sudo tee /etc/apt/sources.list.d/snip-tux.list
sudo apt update
sudo apt install snip-tux
snip-tux --doctor
```

Check the key fingerprint before trusting the repository:

```bash
gpg --show-keys --with-fingerprint /etc/apt/keyrings/snip-tux.gpg
```

The expected fingerprint is:

```text
DF7D A55F 2F04 0560 C70A  7C77 DEAB CE5A F64F 2B04
```

Updates arrive through normal APT upgrades:

```bash
sudo apt update && sudo apt upgrade
```

The repository covers Debian 13 (`trixie`, component `main`) for `amd64` and
`arm64`. It keeps the latest two stable releases. The package targets Debian 13
and the GTK 4.18 / libadwaita 1.7 floor; on a different distribution use the
tarball, Flatpak or build from source.

### Direct .deb

A direct download is still available on GitHub Releases:

```bash
sudo apt install ./snip-tux_0.4.3-1_amd64.deb
snip-tux --doctor
```

## Tarball

```bash
tar xf snip-tux-0.4.3-linux-x86_64.tar.gz
cd snip-tux-0.4.3-linux-x86_64
sudo ./install.sh
```

For a per-user install:

```bash
PREFIX=$HOME/.local ./install.sh
```

Make sure `$HOME/.local/bin` is in `PATH`.

## Flathub

The Flathub package is in progress for 0.4. When it is accepted, install it with:

```bash
flatpak install flathub io.github.MatteoR23.snip_tux
```

Until then, use the Debian package or the tarball. The Flatpak build is
portal-first; tray, autostart and the clipboard keeper may differ from the
native package, and the release notes state which limits apply.

## From source

Requirements:

- Linux on amd64 or arm64;
- GTK 4.18+ and libadwaita 1.7+;
- Rust 1.85.1 and edition 2024;
- tesseract and the language data for OCR.

```bash
cargo build --release --locked
```

The reference build is the pinned Debian 13 container:

```bash
./docker/run.sh test
./docker/run.sh build
```

## Verify the download

Every release includes `SHA256SUMS`:

```bash
sha256sum -c SHA256SUMS --ignore-missing
```

## First run

```bash
snip-tux --doctor
snip-tux --rect
```

The first launch may ask whether to keep a background supervisor for the
clipboard. On X11 and KDE Wayland it adds a tray icon; on GNOME Wayland the tray
is not visible without an AppIndicator extension, so there is no keeper there.

## Uninstall

Debian package, including the APT repository sources:

```bash
sudo apt remove snip-tux
sudo rm -f /etc/apt/sources.list.d/snip-tux.list \
  /etc/apt/keyrings/snip-tux.gpg
sudo apt update
```

Tarball install: remove the files listed by `install.sh`, or use the prefix you
chose. The configuration stays in `~/.config/snip-tux/` until you delete it.
