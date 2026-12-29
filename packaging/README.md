# Packaging

Release channels for 0.4:

| Channel | Status | Notes |
|---|---|---|
| Debian `.deb` | released | Built in Debian 13 for the correct glibc floor |
| tarball | released | Binary + assets + `install.sh`, amd64/arm64 |
| Flatpak | built locally | Portal-first build; Flathub PR pending |
| Arch PKGBUILD | in repository | Build with `makepkg -si`; not submitted to AUR |
| AppImage | not planned | GTK4 bundling is large and duplicates Flatpak |

The Debian package depends on `libgtk4-layer-shell0`; an Arch package needs
`gtk4-layer-shell`. The Flatpak bundles the libraries it needs and uses the
desktop portal for the capture.

## Identity

- Package: `snip-tux`
- App ID: `io.github.MatteoR23.snip_tux`
- Maintainer: `MatteoR91 <matteorosada@gmail.com>`
- License: `GPL-3.0-or-later`

## Assets

- `data/io.github.MatteoR23.snip_tux.desktop`
- `data/io.github.MatteoR23.snip_tux.metainfo.xml`
- `data/icons/hicolor/scalable/apps/io.github.MatteoR23.snip_tux.svg`
- `data/snip-tux.1`
- `data/config.toml.example`

There is no GSettings schema, so no `glib-compile-schemas` step and no
maintainer scripts are required.

## Arch

The PKGBUILD lives in `packaging/arch/`. It builds from the release tarball and
installs the same assets as the Debian package. It is kept in the repository so
Arch users can build without waiting for an AUR maintainer. The Release workflow
updates `pkgver` and `sha256sums` after every published release.

## Flatpak

The manifest is `packaging/flatpak/io.github.MatteoR23.snip_tux.json`. It
targets the GNOME 51 runtime and bundles tesseract and leptonica for OCR. The
sandbox is portal-first: the capture uses
`org.freedesktop.portal.Screenshot`, and the tray, autostart and clipboard
keeper may behave differently from the native package. The release notes list
the limits. The Release workflow updates the pinned tag and commit after every
published release.
