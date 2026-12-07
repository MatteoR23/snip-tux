#!/usr/bin/env bash
#
# GNOME Wayland session for the Wayland plan.
#
# Runs Mutter's headless backend: a real GNOME Wayland compositor with a
# virtual monitor and no GPU. GNOME Shell is not used here because it requires
# logind (systemd) and Xwayland, which a plain container does not provide; the
# Shell and the real GNOME portal dialog are checked on a real session (VM) in
# W6. The application still talks a real Mutter Wayland compositor.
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
    export XDG_CURRENT_DESKTOP=GNOME
    export XDG_SESSION_DESKTOP=gnome

    mutter --headless --no-x11 --virtual-monitor 1280x720 \
        >"$EVIDENCE/mutter.log" 2>&1 &
    mutter=$!
    trap "kill $mutter 2>/dev/null || true" EXIT

    socket=""
    for _ in $(seq 1 200); do
        socket="$(ls "$XDG_RUNTIME_DIR"/wayland-* 2>/dev/null \
            | grep -v "\.lock$" | head -n 1 || true)"
        [ -n "$socket" ] && break
        sleep 0.1
    done
    if [ -z "$socket" ]; then
        echo "FAIL  Mutter exposed no Wayland socket"
        tail -n 40 "$EVIDENCE/mutter.log" || true
        exit 1
    fi
    export WAYLAND_DISPLAY="$(basename "$socket")"
    echo "PASS  Wayland socket: $WAYLAND_DISPLAY"

    if ! kill -0 "$mutter" 2>/dev/null; then
        echo "FAIL  Mutter exited after creating the socket"
        tail -n 40 "$EVIDENCE/mutter.log" || true
        exit 1
    fi
    echo "PASS  Mutter is running (headless, virtual monitor)"

    # --doctor must see the Wayland session. Exit 3 is still expected until W4
    # changes the backend detection: the check here is the environment, not the
    # final behaviour.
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

    # No GNOME Shell means no org.gnome.Shell.Screenshot: the compositor
    # screenshot and the real portal backend are VM checks in W6. W3/W4 use a
    # fake portal on this bus for the pixel-source tests.
'
status=$?
if (( status != 0 )); then
    fail "the GNOME Wayland session failed"
fi
pass "GNOME Wayland session"
