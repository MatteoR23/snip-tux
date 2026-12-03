# syntax=docker/dockerfile:1
#
# Official build and test environment for Snip Tux.
#
# Debian 13 (trixie) pins the API floor (GTK 4.18, libadwaita 1.7) and the
# glibc floor (2.41). Building on a newer distribution would produce artifacts
# that do not install on Debian 13. See docs/platform-support.md.
#
# The digest is pinned so a rebuilt image cannot silently change the
# toolchain. Update it deliberately, together with the plan.

FROM debian:trixie@sha256:3cda3ca472ce45507a5109c6a3907093e24d9ae67d55954c9a07a45665dafba2

ARG RUST_VERSION=1.85.1
# cargo-deb uses let-chains, stable since Rust 1.88, so it cannot be built with
# the project MSRV. The packaging tool gets its own toolchain; the project keeps
# building with RUST_VERSION, and rust-toolchain.toml keeps the host honest.
ARG PACKAGING_RUST_VERSION=1.88.0
ARG CARGO_DEB_VERSION=3.8.0

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    LC_ALL=C.UTF-8 \
    RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    CARGO_TARGET_DIR=/build/.docker-target

# Runtime and build dependencies.
#
# gtk4-layer-shell is installed even though 0.1 is X11-only: the `wayland`
# feature must stay compilable so it cannot rot between phases.
#
# OCR (0.2): `leptess` reaches tesseract through `tesseract-sys`, which runs
# bindgen and therefore needs clang at build time. The tesseract and leptonica
# runtime libraries are also installed for the test suite, and the two language
# packs let the OCR test actually run instead of being skipped. None of this
# ships in the package: the `.deb` declares the runtime libraries as Depends.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential \
        pkg-config \
        ca-certificates \
        curl \
        git \
        libgtk-4-dev \
        libadwaita-1-dev \
        libgtk4-layer-shell-dev \
        clang \
        libclang-dev \
        libtesseract-dev \
        libleptonica-dev \
        tesseract-ocr \
        tesseract-ocr-eng \
        tesseract-ocr-ita \
        xvfb \
        xauth \
        x11-xserver-utils \
        dbus \
        openbox \
        desktop-file-utils \
        appstream \
        shellcheck \
        file \
        tar \
        gzip \
        xz-utils \
    && rm -rf /var/lib/apt/lists/*

# Rust toolchain, pinned to the version in rust-toolchain.toml.
RUN curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs -o /tmp/rustup-init.sh \
    && sh /tmp/rustup-init.sh -y \
        --no-modify-path \
        --profile minimal \
        --default-toolchain "${RUST_VERSION}" \
        --component rustfmt \
        --component clippy \
    && rm -f /tmp/rustup-init.sh \
    && rustc --version \
    && cargo --version \
    && cargo fmt --version \
    && cargo clippy --version

# Packaging tool, built with its own toolchain so the project MSRV stays 1.85.1.
RUN rustup toolchain install "${PACKAGING_RUST_VERSION}" --profile minimal \
    && cargo "+${PACKAGING_RUST_VERSION}" install --locked --version "${CARGO_DEB_VERSION}" cargo-deb \
    && cargo deb --version

# The container runs with the host UID/GID so files written into the bind mount
# belong to the invoking user. The toolchain directories must stay writable for
# that user, so widen the permissions once here.
RUN chmod -R a+rwX "${RUSTUP_HOME}" "${CARGO_HOME}"

# One fixed user, so the image is usable on its own. docker/run.sh overrides it
# at runtime with `--user <host uid>:<host gid>` and mounts the repository at
# /build, so build output belongs to the invoking user without a per-identity
# image. Nothing in here depends on the identity, which is what makes the image
# publishable as a single artifact (see docker/README.md).
RUN groupadd --gid 1000 dev \
    && useradd --uid 1000 --gid dev --create-home --shell /bin/bash dev

COPY docker/entrypoint.sh /usr/local/bin/entrypoint
RUN chmod 0755 /usr/local/bin/entrypoint

USER dev
WORKDIR /build

ENTRYPOINT ["/usr/local/bin/entrypoint"]
CMD ["test"]
