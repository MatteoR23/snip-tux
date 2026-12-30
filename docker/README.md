# Docker build environment

There are three release/build environments, each pinned by base digest:

- Debian 13 (`trixie`) for tests, release builds, `.deb` and the tarball;
- Debian unstable (`sid`) for the Debian source package, `deb-src` and
  `lintian`, using the Debian toolchain and the versions in unstable;
- Fedora 42 for native RPM builds, so the binary links Fedora's runtime
  libraries (`libtesseract.so.5.5`, not Debian's `libtesseract.so.5`), and for
  the Fedora source RPM (`fedora-srpm`).

They are built once by CI and published as packages:

```
ghcr.io/matteor23/snip-tux-dev:1
ghcr.io/matteor23/snip-tux-debian-sid-dev:1
ghcr.io/matteor23/snip-tux-fedora-dev:1
```

`docker/run.sh` pulls those images and **never builds them**. The tag `:1` is
the moving tag; the exact layers are pinned by digest in `docker/image.lock`,
`docker/debian-sid/image.lock` and `docker/fedora/image.lock`, so CI and every
developer run the same images.

The Debian image provides:

- GTK 4.18 and libadwaita 1.7 development headers (the API floor)
- gtk4-layer-shell 1.0 headers, so the `wayland` feature stays compilable
- Rust 1.85.1 with rustfmt and clippy
- Xvfb, dbus, and openbox for headless X11 tests
- `cargo-deb` 3.8.0

The Debian unstable image provides:

- Debian `cargo`/`rustc`, `debhelper`, `dh-cargo`, `dpkg-dev` and `lintian`
- GTK 4, libadwaita and gtk4-layer-shell development headers from unstable
- clang/libclang, tesseract/leptonica development libraries, desktop-file-utils
  and appstream for the source package and checks
- the direct Debian Rust crate dependencies from `debian-sid/rust-packages.txt`

The Fedora image provides:

- Fedora 42 GTK 4.18, libadwaita 1.7 and gtk4-layer-shell development headers
- Rust 1.85.1 with rustfmt and clippy
- Fedora `rpmbuild`, `cargo-rpm-macros`, `clang-devel`, `rpmlint`,
  desktop-file-utils and appstream for the release RPM and the source RPM

## Layout

```
docker/
├── Dockerfile          Debian 13 image, digest-pinned
├── entrypoint.sh       targets, runs inside all containers
├── image.lock          published Debian image pinned by digest (written by CI)
├── run.sh              wrapper: pulls the image, mounts the repo
├── debian-sid/
│   ├── Dockerfile      Debian unstable source-package image, digest-pinned
│   ├── image.lock      published Debian sid image pinned by digest
│   └── rust-packages.txt  direct Debian Rust crate dependencies
└── fedora/
    ├── Dockerfile      Fedora 42 RPM image, digest-pinned
    └── image.lock      published Fedora image pinned by digest (written by CI)
```

`justfile` in the repository root mirrors the same targets.

## Commands

```bash
./docker/run.sh test          # fmt + clippy + tests + asset validation
./docker/run.sh build         # release build
./docker/run.sh deb           # .deb into dist/ (Debian 13 image)
./docker/run.sh deb-src       # Debian source package + lintian (Debian sid image)
./docker/run.sh rpm           # Fedora .rpm into dist/ (Fedora image)
./docker/run.sh fedora-srpm   # Fedora SRPM + vendor tarball (Fedora image)
./docker/run.sh tarball       # tarball into dist/
./docker/run.sh pkgbuild      # lint packaging/arch/PKGBUILD
./docker/run.sh check-assets  # desktop entry, AppStream, man page, icon
./docker/run.sh gui           # run the binary on the host X11 socket
./docker/run.sh doctor        # toolchain and library versions
./docker/run.sh shell         # interactive shell
./docker/run.sh image         # rebuild all local images (Dockerfile work)
./docker/run.sh help          # target list
```

Every target except `image` works offline once the image has been pulled once.
Set `SNIP_TUX_SKIP_PULL=1` to forbid the network pull entirely. `./docker/run.sh
image` builds `snip-tux-local:dev`, `snip-tux-local:fedora` and
`snip-tux-local:debian-sid`; select them with `SNIP_TUX_IMAGE`,
`SNIP_TUX_FEDORA_IMAGE` and `SNIP_TUX_DEBIAN_SID_IMAGE`.

## How the wrapper works

- **Image.** Pulled from GHCR as `name@sha256:...`, the reference in
  `docker/image.lock` (or `docker/fedora/image.lock` for `rpm`/`fedora-srpm`,
  `docker/debian-sid/image.lock` for `deb-src`). `SNIP_TUX_IMAGE`,
  `SNIP_TUX_FEDORA_IMAGE` and `SNIP_TUX_DEBIAN_SID_IMAGE` override the
  reference and are used verbatim, never pulled: that is how local builds are
  selected.
- **Identity.** The image carries one fixed user; `run.sh` passes
  `--user "$(id -u):$(id -g)"` so files written into the bind mount belong to
  you. No image rebuild is needed for a different user or machine.
- **Home.** `HOME=/tmp` inside the container: an arbitrary uid has no passwd
  entry, and nothing may depend on one.
- **Repository.** Mounted at `/build`, read-write.
- **Build output.** Goes to `/build/.docker-target`, kept separate from the
  host's `target/` so the fast local loop and the container never fight over the
  same artifacts. The `rpm` target uses `/build/.docker-target/fedora` so the
  Fedora and Debian builds never share objects. Both are gitignored.
- **Cargo cache.** `${XDG_CACHE_HOME:-~/.cache}/snip-tux-docker/cargo` is
  mounted at `/cache/cargo` and survives image changes, so dependency downloads
  happen once.
- **Toolchain.** `/usr/local/rustup` and `/usr/local/cargo` live in the image
  and are world-writable; `CARGO_HOME` is redirected to the cache volume at
  runtime.

## Publishing

`.github/workflows/image.yml` owns all three packages:

- a pull request touching a Dockerfile builds it for amd64 without pushing;
- a push to `main` builds `linux/amd64` and `linux/arm64` and pushes `:1` and
  `:sha-<commit>` for all images;
- the `verify` job runs the whole test suite on the Debian digest,
  `verify-fedora` builds the RPM and SRPM with the Fedora digest, and
  `verify-debian-sid` builds the Debian source package with the Debian sid
  digest. An untested image is never pinned;
- the `pin` job commits `docker/image.lock`, `docker/fedora/image.lock` and
  `docker/debian-sid/image.lock` with the manifest digests
  (`chore(docker): pin image digests`) and dispatches CI on that commit,
  because a push made with `GITHUB_TOKEN` does not trigger workflows by itself.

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
The Arch PKGBUILD is validated separately, in an Arch container. The Fedora RPM
is built natively in the Fedora 42 image: Debian's `libtesseract.so.5` and
Fedora's `libtesseract.so.5.5` are not interchangeable, so the Debian binary
cannot be packaged for Fedora. Fedora 42 keeps the same glibc 2.41 and GTK 4.18
/ libadwaita 1.7 floor.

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
