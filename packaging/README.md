# Packaging

Release channels:

| Channel | Version | Notes |
|---|---|---|
| Arch PKGBUILD | 0.1 | built on Arch, no container needed |
| Debian `.deb` | 0.1 | built in Debian 13 for the correct glibc floor |
| tarball | 0.1 | binary + assets + `install.sh`, amd64/arm64 |
| Flatpak | 0.2 | portal-only build, after Wayland support |
| AppImage | 0.3+ | best effort; GTK4 bundling is large |

## Identity

- Package: `snip-tux`
- App ID: `io.github.MatteoR23.SnipTux`
- Maintainer: `MatteoR91 <matteorosada@gmail.com>`
- License: `GPL-3.0-or-later`

## 0.1 assets

- `data/io.github.MatteoR23.SnipTux.desktop`
- `data/io.github.MatteoR23.SnipTux.metainfo.xml`
- `data/icons/hicolor/scalable/apps/io.github.MatteoR23.SnipTux.svg`
- `data/snip-tux.1`
- `data/config.toml.example`

There is no GSettings schema, so no `glib-compile-schemas` step and no
maintainer scripts are required.
