# Docker build environment

The release environment is a Debian 13 (`trixie`) container. The base image is
pinned by digest, so a rebuild cannot silently change the toolchain.

It provides:

- GTK 4.18 and libadwaita 1.7 development headers (the API floor)
- gtk4-layer-shell 1.0 headers, so the `wayland` feature stays compilable
- Rust 1.85.1 with rustfmt and clippy
- Xvfb, dbus, and openbox for headless X11 tests
- `cargo-deb` 3.8.0

## Layout

```
docker/
├── Dockerfile      Debian 13 image, digest-pinned
├── entrypoint.sh   targets, runs inside the container
└── run.sh          wrapper: builds the image, mounts the repo
```

`justfile` in the repository root mirrors the same targets.

## Commands

```bash
./docker/run.sh test          # fmt + clippy + tests + asset validation
./docker/run.sh build         # release build
./docker/run.sh deb           # .deb into dist/
./docker/run.sh tarball       # tarball into dist/
./docker/run.sh pkgbuild      # lint packaging/arch/PKGBUILD
./docker/run.sh check-assets  # desktop entry, AppStream, man page, icon
./docker/run.sh gui           # run the binary on the host X11 socket
./docker/run.sh doctor        # toolchain and library versions
./docker/run.sh shell         # interactive shell
./docker/run.sh help          # target list
```

The first three are also available as `just test`, `just deb`, `just gui`.

## How the wrapper works

- **Identity.** The image is tagged `snip-tux-dev:<uid>-<gid>` and built with
  the host UID/GID, so files written into the bind mount belong to you. A
  different user builds a different image; layers are cached.
- **Repository.** Mounted at `/build`, read-write.
- **Build output.** Goes to `/build/.docker-target`, kept separate from the
  host's `target/` so the fast local loop and the container never fight over
  the same artifacts. Both are gitignored.
- **Cargo cache.** `${XDG_CACHE_HOME:-~/.cache}/snip-tux-docker/cargo` is
  mounted at `/cache/cargo`. It survives image rebuilds, so dependency
  downloads happen once.
- **Toolchain.** `/usr/local/rustup` and `/usr/local/cargo` live in the image;
  `CARGO_HOME` is redirected to the cache volume at runtime.

## Why Debian 13

It pins both the GTK/libadwaita API floor and the glibc floor (2.41). A binary
built on Arch would require a newer glibc and would not install on Debian 13.
The Arch PKGBUILD is validated separately, in an Arch container.

The host may have a much newer GTK (currently 4.24). It is fine for a fast
`cargo check` loop, but it cannot prove that the code stays inside the 4.18 /
1.7 floor. Only this container can.

## X11 in the container

`./docker/run.sh gui` mounts `/tmp/.X11-unix` and passes `DISPLAY` and
`XAUTHORITY`. Depending on the X server policy you may need to allow the
container first:

```bash
xhost +local:
```

Headless tests use Xvfb, which is installed in the image; the test target does
not need a display.
