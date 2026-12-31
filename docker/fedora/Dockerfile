# syntax=docker/dockerfile:1
#
# Native Fedora 42 RPM build environment.
#
# The RPM cannot package the Debian 13 binary: Debian links
# libtesseract.so.5 while Fedora's tesseract-libs provides
# libtesseract.so.5.5. Building in Fedora 42 keeps the same glibc 2.41 and
# GTK 4.18 / libadwaita 1.7 floor as the Debian image, and links Fedora's
# runtime libraries. The base digest is pinned so a rebuild cannot silently
# change the toolchain.

FROM fedora:42@sha256:99e203b80b1c3d8f7e161ec10a68fd02b081ef83a3963553e513c82846b97814

ARG RUST_VERSION=1.85.1

ENV LANG=C.UTF-8 \
    LC_ALL=C.UTF-8 \
    RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    CARGO_TARGET_DIR=/build/.docker-target/fedora

RUN dnf -y --setopt=install_weak_deps=False install \
        ca-certificates \
        curl \
        git \
        file \
        gcc \
        pkgconf-pkg-config \
        gtk4-devel \
        libadwaita-devel \
        gtk4-layer-shell-devel \
        clang \
        clang-devel \
        tesseract-devel \
        leptonica-devel \
        rpm-build \
        cargo-rpm-macros \
        desktop-file-utils \
        appstream \
        rpmlint \
        tar \
        gzip \
        xz \
    && dnf clean all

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

# The container runs with the host UID/GID so files written into the bind mount
# belong to the invoking user. The toolchain directories must stay writable for
# that user, so widen the permissions once here.
RUN chmod -R a+rwX "${RUSTUP_HOME}" "${CARGO_HOME}"

RUN (getent group 1000 >/dev/null || groupadd --gid 1000 dev) \
    && (getent passwd 1000 >/dev/null || useradd --uid 1000 --gid 1000 --create-home --shell /bin/bash dev)

COPY docker/entrypoint.sh /usr/local/bin/entrypoint
RUN chmod 0755 /usr/local/bin/entrypoint

USER dev
WORKDIR /build

ENTRYPOINT ["/usr/local/bin/entrypoint"]
CMD ["rpm"]
