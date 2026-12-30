# Packaging

Release channels for 0.4:

| Channel | Status | Notes |
|---|---|---|
| Debian `.deb` | released | Built in Debian 13 for the correct glibc floor |
| Fedora `.rpm` | released | Built in Fedora 42; Fedora 42+; `dnf install ./...` |
| tarball | released | Binary + assets + `install.sh`, amd64/arm64 |
| Flatpak | built locally | Portal-first build; Flathub PR pending |
| Arch PKGBUILD | in repository | Build with `makepkg -si`; not submitted to AUR |
| AppImage | not planned | GTK4 bundling is large and duplicates Flatpak |

The Debian package depends on `libgtk4-layer-shell0`; the Fedora RPM requires
`gtk4`, `libadwaita`, `gtk4-layer-shell`, `tesseract-libs`, `leptonica` and
`glibc`, and recommends the English and Italian `tesseract-langpack-*` packages;
an Arch package needs `gtk4-layer-shell`. The Flatpak bundles the libraries it
needs and uses the desktop portal for the capture.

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

Native packages also install the optional GNOME Wayland capture extension under
`/usr/share/gnome-shell/extensions/snip-tux@matteor23.github.io/` (metadata,
`extension.js`, `protocol.js`, `geometry.js`). They never enable it or write
dconf; the user runs `gnome-extensions enable` and logs out and back in on
Wayland. The extension is absent from the Flatpak; the Flatpak uses the native
GNOME screenshot UI fallback through the portal.

## Fedora

The spec lives in `packaging/rpm/snip-tux.spec`. Its `Version` comes from the
crate version at build time (`snip_version` passed by the entrypoint), so there
is no duplicated version to bump. The Release workflow builds it inside the
pinned Fedora 42 container (`docker/fedora/Dockerfile`) with `rpmbuild`,
packaging the Fedora build and the same assets as the `.deb`, and publishes
`snip-tux-<version>-1.x86_64.rpm` (and `aarch64` when the arm64 runner is
available). Fedora 42+ is supported: glibc 2.41 and GTK 4.18 / libadwaita 1.7
match the Debian 13 floor. The Debian binary cannot be reused because Debian
links `libtesseract.so.5` while Fedora's `tesseract-libs` provides
`libtesseract.so.5.5`.

Install with `sudo dnf install ./snip-tux-<version>-1.x86_64.rpm`. Fedora
language packs store tessdata in `/usr/share/tesseract/tessdata`, which Snip
Tux searches alongside the Debian and Arch paths; `TESSDATA_PREFIX` and the
colon-separated `TESSDATA_CANDIDATES` override discovery. The RPM is not
submitted to Fedora repositories or COPR.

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
