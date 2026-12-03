# Docker build environment

The release environment is a Debian 13 (`trixie`) container. The base image is
pinned by digest, so a rebuild cannot silently change the toolchain.

It is built once by CI and published as a package:

```
ghcr.io/matteor23/snip-tux-dev:1
```

`docker/run.sh` pulls that image and **never builds it**. The tag `:1` is the
moving tag; the exact layers are pinned by digest in `docker/image.lock`, so CI
and every developer run the same image.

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
├── image.lock      published image pinned by digest (written by CI)
└── run.sh          wrapper: pulls the image, mounts the repo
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
./docker/run.sh image         # rebuild the image locally (Dockerfile work)
./docker/run.sh help          # target list
```

Every target except `image` works offline once the image has been pulled once.
Set `SNIP_TUX_SKIP_PULL=1` to forbid the network pull entirely.

## How the wrapper works

- **Image.** Pulled from GHCR as `name@sha256:...`, the reference in
  `docker/image.lock`. `SNIP_TUX_IMAGE` overrides it and is used verbatim,
  never pulled: that is how a local build (`snip-tux-local:dev`) is selected.
- **Identity.** The image carries one fixed user; `run.sh` passes
  `--user "$(id -u):$(id -g)"` so files written into the bind mount belong to
  you. No image rebuild is needed for a different user or machine.
- **Home.** `HOME=/tmp` inside the container: an arbitrary uid has no passwd
  entry, and nothing may depend on one.
- **Repository.** Mounted at `/build`, read-write.
- **Build output.** Goes to `/build/.docker-target`, kept separate from the
  host's `target/` so the fast local loop and the container never fight over the
  same artifacts. Both are gitignored.
- **Cargo cache.** `${XDG_CACHE_HOME:-~/.cache}/snip-tux-docker/cargo` is
  mounted at `/cache/cargo` and survives image changes, so dependency downloads
  happen once.
- **Toolchain.** `/usr/local/rustup` and `/usr/local/cargo` live in the image
  and are world-writable; `CARGO_HOME` is redirected to the cache volume at
  runtime.

## Publishing

`.github/workflows/image.yml` owns the package:

- a pull request touching the Dockerfile builds it for amd64 without pushing;
- a push to `main` builds `linux/amd64` and `linux/arm64` and pushes `:1` and
  `:sha-<commit>`;
- the `verify` job then pulls `name@sha256:<digest>` and runs the whole test
  suite inside it. An image that does not pass is never pinned;
- the `pin` job commits `docker/image.lock` with the manifest digest
  (`chore(docker): pin image digest`) and dispatches CI on that commit, because
  a push made with `GITHUB_TOKEN` does not trigger workflows by itself.

The package is public without any manual step: a package linked to a public
repository inherits its visibility, and the OCI `source` label in the workflow
makes that link explicit. Verified on 2026-11-30 with an anonymous
`docker pull` (`ghcr.io/matteor23/snip-tux-dev:1`, manifest HTTP 200) and no
credentials configured. If the package is ever made private, `docker login
ghcr.io` with a token that has `read:packages` restores local access; CI reads
it through `GITHUB_TOKEN` either way.

## Why Debian 13

It pins both the GTK/libadwaita API floor and the glibc floor (2.41). A binary
built on Arch would require a newer glibc and would not install on Debian 13.
The Arch PKGBUILD is validated separately, in an Arch container.

The host may have a much newer GTK (currently 4.24). It is fine for a fast
`cargo check` loop, but it cannot prove that the code stays inside the 4.18 /
1.7 floor. Only this container can.

## X11 and the session bus in the container

`./docker/run.sh gui` mounts `/tmp/.X11-unix`, passes `DISPLAY` and
`XAUTHORITY`, and reuses the host name: the X cookie is stored per hostname, so
a container with a generated name is refused even with the right cookie. The
session bus socket is mounted too, which is what the tray icon and the resident
mode need; without it the application warns "no StatusNotifier host" and shows
no icon.

If the X server still rejects the container, allow it explicitly:

```bash
xhost +local:
```

The container binary links the tesseract and leptonica runtime libraries, so it
runs only against an image that has them. Until the published image is pinned
with those packages, select a local build:

```bash
SNIP_TUX_IMAGE=snip-tux-local:dev ./docker/run.sh gui
```

Running the binary outside the container needs the same libraries from the
distribution (for example `tesseract` on Arch, `libtesseract5` and
`libleptonica6` on Debian).

Headless tests use Xvfb, which is installed in the image; the test target does
not need a display.
