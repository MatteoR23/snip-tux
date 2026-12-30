# syntax=docker/dockerfile:1
#
# KDE Wayland test harness.
#
# The release environment is docker/Dockerfile; this image exists only to run
# the application inside a real KWin Wayland session. The
# base is the same Debian 13 digest as the release image, so GTK, glibc and the
# supported floor stay identical; only the KDE stack is added.
#
# KWin's virtual backend is a real Wayland compositor with no GPU and no
# physical output: the application talks real Wayland and the KDE portal.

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
        wl-clipboard \
        xdotool \
        libglib2.0-bin \
        kwin-wayland \
        xdg-desktop-portal \
        xdg-desktop-portal-kde \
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
        fonts-dejavu-core \
        gtk-4-examples \
        qml6-module-qtquick \
        qml6-module-qtquick-controls \
        qml6-module-qtquick-layouts \
        qml6-module-qtquick-templates \
        qml6-module-qtquick-window \
        qml6-module-qtqml-workerscript \
        qml6-module-org-kde-kirigami \
    && rm -rf /var/lib/apt/lists/*

# xdg-desktop-portal-kde loads ScreenshotDialog.qml even for a non-interactive
# screenshot. Extract only the workspace dialogs, the look-and-feel QML module
# and the look-and-feel data instead of installing the whole plasma-workspace
# dependency tree. gtk4-demo gives the virtual desktop visible content; the
# session script drives the portal backend offscreen because the container has
# no Plasma shell.
RUN apt-get update \
    && cd /tmp \
    && apt-get download plasma-workspace plasma-workspace-data \
    && mkdir -p /tmp/kde-extract \
    && dpkg-deb -x /tmp/plasma-workspace_*.deb /tmp/kde-extract \
    && dpkg-deb -x /tmp/plasma-workspace-data_*.deb /tmp/kde-extract \
    && mkdir -p /usr/lib/x86_64-linux-gnu/qt6/qml/org/kde/plasma/workspace \
    && cp -r /tmp/kde-extract/usr/lib/x86_64-linux-gnu/qt6/qml/org/kde/plasma/lookandfeel \
             /usr/lib/x86_64-linux-gnu/qt6/qml/org/kde/plasma/ \
    && cp -r /tmp/kde-extract/usr/lib/x86_64-linux-gnu/qt6/qml/org/kde/plasma/workspace/dialogs \
             /usr/lib/x86_64-linux-gnu/qt6/qml/org/kde/plasma/workspace/ \
    && mkdir -p /usr/share/plasma \
    && cp -r /tmp/kde-extract/usr/share/plasma/look-and-feel /usr/share/plasma/ \
    && rm -rf /tmp/kde-extract /tmp/plasma-workspace*.deb /var/lib/apt/lists/*
#
# The session script starts a private D-Bus session, KWin's virtual backend and
# the portal, then runs the scenarios. Evidence lands in /evidence.
COPY docker/kde-wayland/session.sh /usr/local/bin/session
RUN chmod 0755 /usr/local/bin/session

WORKDIR /build
ENTRYPOINT ["/usr/local/bin/session"]
