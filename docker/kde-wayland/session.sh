#!/usr/bin/env bash
#
# KDE Wayland session for the Wayland plan.
#
# Starts KWin's virtual backend (a real Wayland compositor with no GPU and no
# physical output), a private session bus and the xdg-desktop-portal stack. The
# application then runs as a Wayland client on KWin's socket.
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

dbus-run-session -- bash -eu -c '
    export XDG_RUNTIME_DIR=/tmp/runtime
    export LIBGL_ALWAYS_SOFTWARE=1
    export XDG_SESSION_TYPE=wayland
    export XDG_CURRENT_DESKTOP=KDE
    export XDG_SESSION_DESKTOP=KDE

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

    for _ in $(seq 1 100); do
        if gdbus call --session \
            --dest org.freedesktop.DBus \
            --object-path /org/freedesktop/DBus \
            --method org.freedesktop.DBus.NameHasOwner \
            org.freedesktop.portal.Desktop 2>/dev/null | grep -q true; then
            break
        fi
        gdbus call --session \
            --dest org.freedesktop.DBus \
            --object-path /org/freedesktop/DBus \
            --method org.freedesktop.DBus.StartServiceByName \
            org.freedesktop.portal.Desktop 0 >/dev/null 2>&1 || true
        sleep 0.1
    done
    if ! gdbus call --session \
        --dest org.freedesktop.DBus \
        --object-path /org/freedesktop/DBus \
        --method org.freedesktop.DBus.NameHasOwner \
        org.freedesktop.portal.Desktop 2>/dev/null | grep -q true; then
        echo "FAIL  xdg-desktop-portal did not start"
        tail -n 40 "$EVIDENCE/kwin.log" || true
        exit 1
    fi
    echo "PASS  xdg-desktop-portal is on the bus"

    # --doctor must see the Wayland session. Exit 3 is still expected until W4
    # changes the backend detection.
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

    # End-to-end capture with a deterministic frame. The overlay goes through
    # the real KWin layer-shell placement; the selection is injected because a
    # container has no pointer to drag.
    cat >"$EVIDENCE/app.toml" <<'TOML'
version = 1
[after_capture]
copy = false
open_editor = false
auto_save = true
[save]
directory = "/evidence"
[tray]
enabled = false
asked = true
TOML
    unset DISPLAY

    check_capture() {
        mode="$1"
        expected="$2"
        selection="${3:-}"
        rm -f /evidence/Snip*.png
        if [ -n "$selection" ]; then
            SNIP_TUX_TEST_FRAME=1 SNIP_TUX_TEST_SELECTION="$selection" \
                "$APP" "$mode" --no-editor --config "$EVIDENCE/app.toml" \
                >>"$EVIDENCE/app.log" 2>&1
        else
            SNIP_TUX_TEST_FRAME=1 "$APP" "$mode" --no-editor \
                --config "$EVIDENCE/app.toml" >>"$EVIDENCE/app.log" 2>&1
        fi
        saved="$(ls -t /evidence/Snip*.png 2>/dev/null | head -n 1 || true)"
        if [ -z "$saved" ]; then
            echo "FAIL  $mode: no capture saved"
            exit 1
        fi
        if ! file "$saved" | grep -q "$expected"; then
            echo "FAIL  $mode: $(file "$saved")"
            exit 1
        fi
        echo "PASS  $mode: $expected"
    }

    check_capture --fullscreen "1280 x 720"
    check_capture --rect "400 x 300" "100,100,400,300"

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
