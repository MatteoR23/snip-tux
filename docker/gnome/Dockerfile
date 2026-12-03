# syntax=docker/dockerfile:1
#
# Disposable GNOME desktop for the support plan
# (ai/plans/2026-12-01_0031_gnome-support.md).
#
# This is NOT the release environment: releases are built with the published
# image in docker/Dockerfile. This container exists to check the application
# under Mutter with a real X11 session inside Xvfb.
#
# The base is the same Debian 13 digest as the release image, so the GTK and
# glibc floor are identical; only the desktop stack is added.

FROM debian:trixie@sha256:3cda3ca472ce45507a5109c6a3907093e24d9ae67d55954c9a07a45665dafba2

ARG WITH_SHELL=0

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    LC_ALL=C.UTF-8

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        dbus-x11 \
        xvfb \
        xauth \
        x11-utils \
        xdotool \
        imagemagick \
        mutter \
        libgl1-mesa-dri \
        libglx-mesa0 \
        libegl1 \
        libgles2 \
        libgtk-4-1 \
        libadwaita-1-0 \
        libtesseract5 \
        libleptonica6 \
        tesseract-ocr \
        tesseract-ocr-eng \
        adwaita-icon-theme \
        librsvg2-common \
        hicolor-icon-theme \
        fonts-dejavu-core \
        ca-certificates \
    && if [ "${WITH_SHELL}" = "1" ]; then \
        apt-get install -y --no-install-recommends gnome-shell; \
    fi \
    && rm -rf /var/lib/apt/lists/*

# The session script starts Xvfb, a private D-Bus, Mutter, and then runs the
# scenarios. It writes screenshots and PNG captures to /evidence.
COPY docker/gnome/session.sh /usr/local/bin/session
RUN chmod 0755 /usr/local/bin/session

WORKDIR /build
ENTRYPOINT ["/usr/local/bin/session"]
