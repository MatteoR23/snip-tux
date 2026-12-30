#!/usr/bin/env bash
#
# KDE Wayland session harness.
#
# Starts KWin's virtual backend (a real Wayland compositor with no GPU and no
# physical output), a private session bus and the xdg-desktop-portal stack. The
# application then runs as a Wayland client on KWin's socket and captures
# through the real KDE Screenshot portal.
#
# Usage (inside the container):
#   session
#
# The exit code is non-zero if a check fails. Evidence lands in /evidence.

set -uo pipefail

APP="${APP:-/build/.docker-target/release/snip-tux}"
EVIDENCE="${EVIDENCE:-/evidence}"
mkdir -p "$EVIDENCE"

pass() { printf 'PASS  %s\n' "$*"; }
fail() {
    printf 'FAIL  %s\n' "$*"
    exit 1
}

export APP EVIDENCE
export XDG_RUNTIME_DIR=/tmp/runtime
mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
export LIBGL_ALWAYS_SOFTWARE=1

# D-Bus-activated services inherit the bus environment, not variables exported
# later inside the shell. Set the desktop environment before dbus-run-session.
export XDG_SESSION_TYPE=wayland
export XDG_CURRENT_DESKTOP=KDE
export XDG_SESSION_DESKTOP=KDE
# The harness has no Plasma session for the portal backend: keep its Qt process
# offscreen. KWin itself still renders with OpenGL through /dev/dri.
export QT_QPA_PLATFORM=offscreen
export GTK_A11Y=none
# Test-only: the minimal container has no KService desktop-file resolution for
# the portal backend, so KWin's caller authorization check cannot match it.
export KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1

dbus-run-session -- bash -eu -c '
    export XDG_RUNTIME_DIR=/tmp/runtime
    export LIBGL_ALWAYS_SOFTWARE=1
    export XDG_SESSION_TYPE=wayland
    export XDG_CURRENT_DESKTOP=KDE
    export XDG_SESSION_DESKTOP=KDE
    export QT_QPA_PLATFORM=offscreen
    export GTK_A11Y=none
    export KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1

    kwin_wayland --virtual --width 1280 --height 720 \
        >"$EVIDENCE/kwin.log" 2>&1 &
    kwin=$!
    trap "kill $kwin 2>/dev/null || true" EXIT

    socket=""
    for _ in $(seq 1 200); do
        socket="$(ls "$XDG_RUNTIME_DIR"/wayland-* 2>/dev/null \
            | grep -v "\.lock$" | head -n 1 || true)"
        [ -n "$socket" ] && break
        sleep 0.1
    done
    if [ -z "$socket" ]; then
        echo "FAIL  KWin exposed no Wayland socket"
        tail -n 40 "$EVIDENCE/kwin.log" || true
        exit 1
    fi
    export WAYLAND_DISPLAY="$(basename "$socket")"
    echo "PASS  Wayland socket: $WAYLAND_DISPLAY"

    dbus-update-activation-environment WAYLAND_DISPLAY XDG_RUNTIME_DIR \
        XDG_SESSION_TYPE XDG_CURRENT_DESKTOP XDG_SESSION_DESKTOP \
        QT_QPA_PLATFORM GTK_A11Y KWIN_SCREENSHOT_NO_PERMISSION_CHECKS \
        2>/dev/null || true

    kwin_wayland --version >"$EVIDENCE/kwin-version.log" 2>&1 || true
    head -n 1 "$EVIDENCE/kwin-version.log" | sed "s/^/      /" || true

    # KWin owns its D-Bus name; the portal backend talks to it.
    if gdbus call --session \
        --dest org.freedesktop.DBus \
        --object-path /org/freedesktop/DBus \
        --method org.freedesktop.DBus.NameHasOwner \
        org.kde.KWin 2>/dev/null | grep -q true; then
        echo "PASS  org.kde.KWin is on the bus"
    else
        echo "WARN  org.kde.KWin is not on the bus yet"
    fi

    # The screenshot D-Bus interface is only exported by KWin with OpenGL
    # compositing, which the virtual backend enables with a DRM render node.
    screenshot_ready=0
    for _ in $(seq 1 100); do
        if gdbus call --session \
            --dest org.freedesktop.DBus \
            --object-path /org/freedesktop/DBus \
            --method org.freedesktop.DBus.NameHasOwner \
            org.kde.KWin.ScreenShot2 2>/dev/null | grep -q true; then
            screenshot_ready=1
            break
        fi
        sleep 0.1
    done
    if [ "$screenshot_ready" != 1 ]; then
        echo "FAIL  KWin did not expose org.kde.KWin.ScreenShot2 (OpenGL/DRM required)"
        tail -n 40 "$EVIDENCE/kwin.log" || true
        exit 1
    fi
    echo "PASS  org.kde.KWin.ScreenShot2 is on the bus"

    portal_ready=0
    for _ in $(seq 1 150); do
        if gdbus introspect --session \
            --dest org.freedesktop.portal.Desktop \
            --object-path /org/freedesktop/portal/desktop 2>/dev/null \
            | grep -q "org.freedesktop.portal.Screenshot"; then
            portal_ready=1
            break
        fi
        gdbus call --session \
            --dest org.freedesktop.DBus \
            --object-path /org/freedesktop/DBus \
            --method org.freedesktop.DBus.StartServiceByName \
            org.freedesktop.portal.Desktop 0 >/dev/null 2>&1 || true
        sleep 0.2
    done
    if [ "$portal_ready" != 1 ]; then
        echo "FAIL  xdg-desktop-portal did not expose Screenshot"
        gdbus introspect --session \
            --dest org.freedesktop.portal.Desktop \
            --object-path /org/freedesktop/portal/desktop 2>&1 || true
        exit 1
    fi
    echo "PASS  KDE Screenshot portal is ready"

    # xdg-desktop-portal-kde saves its result here before returning the URI.
    mkdir -p /tmp/Pictures
    unset DISPLAY

    # A visible window makes the captured PNG meaningful and lets the checks
    # reject a black or empty screenshot.
    GDK_BACKEND=wayland GSETTINGS_BACKEND=memory gtk4-demo \
        >"$EVIDENCE/gtk4-demo.log" 2>&1 &
    demo=$!
    trap "kill $kwin $demo 2>/dev/null || true" EXIT
    sleep 2
    if ! kill -0 "$demo" 2>/dev/null; then
        echo "FAIL  gtk4-demo exited before capture"
        cat "$EVIDENCE/gtk4-demo.log" || true
        exit 1
    fi
    echo "PASS  gtk4-demo window is running"

    # --doctor must see the Wayland session: the check here is the environment.
    set +e
    "$APP" --doctor >"$EVIDENCE/doctor.log" 2>&1
    doctor_code=$?
    set -e
    if ! grep -q "wayland_display: present" "$EVIDENCE/doctor.log"; then
        echo "FAIL  --doctor did not see the Wayland session"
        cat "$EVIDENCE/doctor.log"
        exit 1
    fi
    echo "PASS  --doctor sees Wayland (exit $doctor_code)"

    cat >"$EVIDENCE/app.toml" <<'TOML'
version = 1
[after_capture]
copy = false
open_editor = false
auto_save = true
[save]
directory = "/evidence"
format = "png"
template = "real"
[tray]
enabled = false
asked = true
TOML

    rm -f /evidence/real*.png /evidence/kde-*.png

    # Fullscreen: real screenshot through org.freedesktop.portal.Screenshot,
    # no SNIP_TUX_TEST_FRAME.
    if ! RUST_LOG=snip_tux=debug timeout 20 "$APP" --fullscreen --no-editor \
        --config "$EVIDENCE/app.toml" >>"$EVIDENCE/app.log" 2>&1; then
        echo "FAIL  fullscreen capture through the KDE portal"
        tail -n 30 "$EVIDENCE/app.log" || true
        exit 1
    fi
    saved=/evidence/real.png
    if [ ! -f "$saved" ] || ! file "$saved" | grep -q "1280 x 720"; then
        echo "FAIL  fullscreen capture: missing or unexpected size"
        cat "$EVIDENCE/app.log" || true
        exit 1
    fi
    if ! tesseract "$saved" stdout 2>/dev/null | grep -q "GTK Demo"; then
        echo "FAIL  fullscreen capture: GTK Demo window not visible"
        cat "$EVIDENCE/gtk4-demo.log" || true
        exit 1
    fi
    cp "$saved" "$EVIDENCE/kde-fullscreen.png"
    echo "PASS  fullscreen through the KDE portal: 1280 x 720"

    # Rectangle: the portal supplies the frozen desktop and the real
    # layer-shell overlay crops it. The container has no pointer, so the
    # selection is injected at desktop coordinates.
    rm -f /evidence/real*.png
    if ! RUST_LOG=snip_tux=debug SNIP_TUX_TEST_SELECTION=400,200,400,300 \
        timeout 20 "$APP" --rect --no-editor \
        --config "$EVIDENCE/app.toml" >>"$EVIDENCE/app.log" 2>&1; then
        echo "FAIL  rectangle capture through the KDE portal"
        tail -n 30 "$EVIDENCE/app.log" || true
        exit 1
    fi
    if [ ! -f "$saved" ] || ! file "$saved" | grep -q "400 x 300"; then
        echo "FAIL  rectangle capture: missing or unexpected size"
        cat "$EVIDENCE/app.log" || true
        exit 1
    fi
    if ! tesseract "$saved" stdout 2>/dev/null | grep -q "GTK Demo"; then
        echo "FAIL  rectangle capture: GTK Demo window not visible"
        cat "$EVIDENCE/gtk4-demo.log" || true
        exit 1
    fi
    cp "$saved" "$EVIDENCE/kde-rect.png"
    echo "PASS  rectangle through the KDE portal + layer-shell: 400 x 300"

    # The Wayland keeper: a supervisor owns the selection with wlr-data-control,
    # the capture process exits, and a separate client still reads the image.
    cat >"$EVIDENCE/copy.toml" <<'TOML'
version = 1
[after_capture]
copy = true
open_editor = false
auto_save = false
[tray]
enabled = true
asked = true
TOML
    "$APP" --resident --config "$EVIDENCE/copy.toml" \
        >"$EVIDENCE/supervisor.log" 2>&1 &
    supervisor=$!
    sleep 1
    SNIP_TUX_TEST_FRAME=1 "$APP" --fullscreen --no-editor \
        --config "$EVIDENCE/copy.toml" >>"$EVIDENCE/app.log" 2>&1
    sleep 1
    if kill -0 "$supervisor" 2>/dev/null; then
        rm -f /evidence/clipboard.png
        if wl-paste --type image/png >/evidence/clipboard.png 2>"$EVIDENCE/wl-paste.log" \
            && file /evidence/clipboard.png | grep -q "1280 x 720"; then
            echo "PASS  clipboard survives the child (supervisor alive)"
        else
            echo "FAIL  the Wayland clipboard does not survive the child"
            cat "$EVIDENCE/wl-paste.log" || true
            kill "$supervisor" 2>/dev/null || true
            exit 1
        fi
    else
        echo "FAIL  the supervisor exited"
        tail -n 20 "$EVIDENCE/supervisor.log" || true
        exit 1
    fi
    kill "$supervisor" 2>/dev/null || true
'
status=$?
if (( status != 0 )); then
    fail "the KDE Wayland session failed"
fi
pass "KDE Wayland session"
