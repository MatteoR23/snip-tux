# syntax=docker/dockerfile:1
#
# Debian unstable (sid) source-package build environment.
#
# The Debian archive accepts packages built from source against the versions
# available in unstable, not the prebuilt release binary. This image uses the
# Debian toolchain (cargo/rustc, debhelper, dh-cargo, lintian) and the Debian
# development libraries for the source-package target.

FROM debian:unstable@sha256:b6b3b9515e9797b85ec02b3025ff043caeabc2480a985e6817687decc51ab76d

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    LC_ALL=C.UTF-8 \
    CARGO_HOME=/tmp/cargo \
    CARGO_TARGET_DIR=/build/.docker-target/debian-sid

COPY docker/debian-sid/rust-packages.txt /tmp/rust-packages.txt

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        curl \
        git \
        pkgconf \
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
        cargo \
        rustc \
        dh-cargo \
        debhelper \
        dpkg-dev \
        lintian \
        desktop-file-utils \
        appstream \
        shellcheck \
        file \
        tar \
        gzip \
        xz-utils \
    && xargs -a /tmp/rust-packages.txt \
        apt-get install -y --no-install-recommends \
    && rm -rf /var/lib/apt/lists/* /tmp/rust-packages.txt

RUN (getent group 1000 >/dev/null || groupadd --gid 1000 dev) \
    && (getent passwd 1000 >/dev/null || useradd --uid 1000 --gid 1000 --create-home --shell /bin/bash dev) \
    && mkdir -p /tmp/cargo \
    && chmod 1777 /tmp/cargo

COPY docker/entrypoint.sh /usr/local/bin/entrypoint
RUN chmod 0755 /usr/local/bin/entrypoint

USER dev
WORKDIR /build

ENTRYPOINT ["/usr/local/bin/entrypoint"]
CMD ["deb-src"]
