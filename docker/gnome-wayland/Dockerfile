# syntax=docker/dockerfile:1
#
# GNOME Wayland test harness.
#
# The release environment is docker/Dockerfile; this image exists only to run
# the application inside a real GNOME Wayland session for the Wayland plan.
# The base is the same Debian 13 digest as the release image, so GTK, glibc and
# the supported floor stay identical; only the desktop stack is added.
#
# The session is a nested GNOME Shell inside Xvfb. It is a full Wayland
# compositor with its own socket, so the application talks real Wayland and
# the real xdg-desktop-portal-gnome, not a mock.

FROM debian:trixie@sha256:3cda3ca472ce45507a5109c6a3907093e24d9ae67d55954c9a07a45665dafba2

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    LC_ALL=C.UTF-8

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        file \
        dbus-x11 \
        xvfb \
        xauth \
        x11-utils \
        xdotool \
        libglib2.0-bin \
        gnome-shell \
        mutter \
        gnome-settings-daemon \
        gnome-session-bin \
        xdg-desktop-portal \
        xdg-desktop-portal-gnome \
        gsettings-desktop-schemas \
        dconf-gsettings-backend \
        libgtk-4-1 \
        libadwaita-1-0 \
        libgtk4-layer-shell0 \
        libgl1-mesa-dri \
        libglx-mesa0 \
        libegl1 \
        libgles2 \
        libtesseract5 \
        libleptonica6 \
        tesseract-ocr \
        tesseract-ocr-eng \
        adwaita-icon-theme \
        librsvg2-common \
        hicolor-icon-theme \
        fonts-cantarell \
        fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/*

# The session script starts Xvfb, a private D-Bus, a nested GNOME Shell and the
# portal, then runs the scenarios. Evidence lands in /evidence.
COPY docker/gnome-wayland/session.sh /usr/local/bin/session
RUN chmod 0755 /usr/local/bin/session

WORKDIR /build
ENTRYPOINT ["/usr/local/bin/session"]
