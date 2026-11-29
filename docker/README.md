# Docker build environment

The release environment is a Debian 13 (`trixie`) container. It provides:

- GTK 4.18 and libadwaita 1.7 development headers
- gtk4-layer-shell headers for the Wayland phase
- Rust 1.85.1 with rustfmt and clippy
- Xvfb, dbus, and openbox for headless X11 tests
- `cargo-deb` 3.8.0

Planned files (Phase 0):

```
docker/
├── Dockerfile
├── Dockerfile.arch
├── entrypoint.sh
└── run.sh
```

Planned commands:

```bash
./docker/run.sh test
./docker/run.sh build
./docker/run.sh deb
./docker/run.sh tarball
./docker/run.sh pkgbuild
./docker/run.sh shell
./docker/run.sh gui
```

Why Debian 13: it pins the GTK/libadwaita API floor and the glibc floor. A
binary built on Arch would require a newer glibc and would not install on
Debian 13. The Arch PKGBUILD is validated in a separate Arch container.
