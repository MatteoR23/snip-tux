#!/usr/bin/env bash
#
# GNOME X11 session for the support plan.
#
# Starts Xvfb, a private D-Bus session and Mutter as the window manager, then
# runs the scenarios against the release binary built with the official image.
# The screenshots and captures it leaves in /evidence are the hand-over
# material for the person doing the manual pass.
#
# Usage (inside the container):
#   session            # every scenario
#   session fullscreen rect window shots
#
# The exit code is non-zero if any scenario fails, so the same script can be
# wired into CI once a runner has the disposable image.

set -uo pipefail

APP=/build/.docker-target/release/snip-tux
EVIDENCE=/evidence
SHOTS=/tmp/shots
CONFIG_HOME=/tmp/cfg
LOG="$EVIDENCE/app.log"

SCENARIOS=("$@")
if [ ${#SCENARIOS[@]} -eq 0 ]; then
    SCENARIOS=(fullscreen rect window shots)
fi

mkdir -p "$EVIDENCE" "$CONFIG_HOME" "$SHOTS"
: >"$LOG"

failures=0
pass() { printf 'PASS  %s\n' "$*"; }
fail() {
    printf 'FAIL  %s\n' "$*"
    failures=$((failures + 1))
}

# --- session ------------------------------------------------------------

export DISPLAY=:99
export XDG_RUNTIME_DIR=/tmp/runtime
export LIBGL_ALWAYS_SOFTWARE=1
mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"

Xvfb "$DISPLAY" -screen 0 1600x1000x24 +extension RANDR >"$EVIDENCE/xvfb.log" 2>&1 &
XVFB_PID=$!

for _ in $(seq 1 100); do
    if xdpyinfo >/dev/null 2>&1; then
        break
    fi
    sleep 0.1
done

mutter --x11 --replace --sm-disable >"$EVIDENCE/mutter.log" 2>&1 &
MUTTER_PID=$!

# Mutter is ready when it advertises itself on the root window.
wm_ready=0
for _ in $(seq 1 100); do
    if xprop -root _NET_SUPPORTING_WM_CHECK 2>/dev/null | grep -q 'window id'; then
        wm_ready=1
        break
    fi
    sleep 0.1
done

if [ "$wm_ready" != "1" ]; then
    fail "Mutter did not start; see mutter.log"
    kill "$XVFB_PID" "$MUTTER_PID" 2>/dev/null
    exit 1
fi
pass "Mutter is managing $DISPLAY"

cleanup() {
    kill "$MUTTER_PID" "$XVFB_PID" 2>/dev/null
    wait 2>/dev/null
}
trap cleanup EXIT

# --- helpers ------------------------------------------------------------

write_config() {
    local open_editor="$1"
    mkdir -p "$CONFIG_HOME/snip-tux"
    cat >"$CONFIG_HOME/snip-tux/config.toml" <<EOF
[after_capture]
copy = false
open_editor = ${open_editor}
auto_save = true

[save]
directory = "${SHOTS}"
template = "shot"
format = "png"
EOF
}

wait_for_class() {
    for _ in $(seq 1 100); do
        if xdotool search --class "snip-tux" >/dev/null 2>&1; then
            return 0
        fi
        sleep 0.1
    done
    return 1
}

png_size() {
    identify -format '%wx%h' "$1" 2>/dev/null
}

expect_size() {
    local file="$1" expected="$2" label="$3"
    if [ ! -s "$file" ]; then
        fail "$label: no capture written"
        return 1
    fi

    local actual
    actual=$(png_size "$file")
    if [ "$actual" = "$expected" ]; then
        pass "$label: ${actual} px"
        return 0
    fi

    fail "$label: expected ${expected} px, got ${actual:-<unreadable>}"
    return 1
}

run_app() {
    # --no-resident: the harness waits for the command to finish, and the
    # scenario session has no tray host anyway.
    XDG_CONFIG_HOME="$CONFIG_HOME" timeout 25 "$APP" --no-resident "$@" >>"$LOG" 2>&1
}

# --- scenarios ----------------------------------------------------------

scenario_fullscreen() {
    write_config false
    rm -f "$SHOTS"/*.png

    if run_app --fullscreen --no-editor; then
        expect_size "$SHOTS/shot.png" "1600x1000" "fullscreen"
    else
        fail "fullscreen: the application exited with an error"
    fi
}

scenario_rect() {
    write_config false
    rm -f "$SHOTS"/*.png

    XDG_CONFIG_HOME="$CONFIG_HOME" timeout 25 "$APP" --rect --no-editor >>"$LOG" 2>&1 &
    local pid=$!

    if ! wait_for_class; then
        fail "rect: the overlay never mapped"
        kill "$pid" 2>/dev/null
        return
    fi
    sleep 0.4

    xdotool mousemove 120 120
    xdotool mousedown 1
    for step in 160 240 320 400 480; do
        xdotool mousemove "$step" 320
        sleep 0.08
    done
    xdotool mouseup 1

    wait "$pid" 2>/dev/null

    # The drag is 480-120 = 360 wide and 320-120 = 200 tall.
    expect_size "$SHOTS/shot.png" "360x200" "rectangle selection"
}

scenario_window() {
    write_config false
    rm -f "$SHOTS"/*.png

    /build/.docker-target/debug/examples/x11_test_window '#3366ff' --rect=200,150,300,200 \
        >"$EVIDENCE/test-window.log" 2>&1 &
    local window_pid=$!

    local ready=0
    for _ in $(seq 1 50); do
        if grep -q '^ready:' "$EVIDENCE/test-window.log" 2>/dev/null; then
            ready=1
            break
        fi
        sleep 0.1
    done
    if [ "$ready" != "1" ]; then
        fail "window: the test window never mapped"
        kill "$window_pid" 2>/dev/null
        return
    fi
    sleep 0.3

    XDG_CONFIG_HOME="$CONFIG_HOME" timeout 25 "$APP" --window --no-editor >>"$LOG" 2>&1 &
    local pid=$!

    if ! wait_for_class; then
        fail "window: the overlay never mapped"
        kill "$pid" "$window_pid" 2>/dev/null
        return
    fi
    sleep 0.4

    # Click in the middle of the test window.
    xdotool mousemove 350 250 click 1
    wait "$pid" 2>/dev/null
    kill "$window_pid" 2>/dev/null

    if [ ! -s "$SHOTS/shot.png" ]; then
        fail "window: no capture written"
        return
    fi

    local actual
    actual=$(png_size "$SHOTS/shot.png")
    local width="${actual%x*}"
    local height="${actual#*x}"

    # The window manager may add a title bar: the capture must cover at least
    # the client area and must not be the whole screen.
    if [ "${width:-0}" -ge 300 ] && [ "${height:-0}" -ge 200 ] \
        && [ "${width:-0}" -lt 1600 ] && [ "${height:-0}" -lt 1000 ]; then
        pass "window selection: ${actual} px (client area 300x200)"
    else
        fail "window selection: got ${actual:-<unreadable>}, expected about 300x200"
    fi

    local center_x=$((width / 2))
    local center_y=$((height / 2))
    local pixel
    pixel=$(convert "$SHOTS/shot.png" -format "%[pixel:p{${center_x},${center_y}}]" info: 2>/dev/null)
    if printf '%s' "$pixel" | grep -qi '3366ff\|51,102,255'; then
        pass "window pixel at the centre is the test colour"
    else
        fail "window pixel at the centre is ${pixel:-<none>}, expected #3366ff"
    fi
}

scenario_shots() {
    # Overlay with the mode bar, for the manual review.
    write_config false
    rm -f "$SHOTS"/*.png
    XDG_CONFIG_HOME="$CONFIG_HOME" timeout 20 "$APP" --rect --no-editor >>"$LOG" 2>&1 &
    local pid=$!

    if wait_for_class; then
        sleep 0.6
        import -window root "$EVIDENCE/gnome-overlay.png" 2>>"$LOG"
        pass "overlay screenshot: $EVIDENCE/gnome-overlay.png"
    else
        fail "shots: the overlay never mapped"
    fi
    kill "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null

    # Editor, so the tester sees the Adwaita window under Mutter as well.
    write_config true
    rm -f "$SHOTS"/*.png
    XDG_CONFIG_HOME="$CONFIG_HOME" timeout 20 "$APP" --fullscreen >"$LOG" 2>&1 &
    pid=$!

    local wid=""
    for _ in $(seq 1 100); do
        wid=$(xdotool search --name '^Snip Tux$' 2>/dev/null | tail -1)
        if [ -n "$wid" ]; then
            break
        fi
        sleep 0.1
    done

    if [ -n "$wid" ]; then
        sleep 1
        import -window "$wid" "$EVIDENCE/gnome-editor.png" 2>>"$LOG"
        pass "editor screenshot: $EVIDENCE/gnome-editor.png"
    else
        fail "shots: the editor never mapped"
    fi
    kill "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
}

# --- run ----------------------------------------------------------------

printf 'session: %s\n' "$(mutter --version 2>/dev/null | head -1)"
printf 'binary:  %s\n' "$("$APP" --version 2>/dev/null || echo missing)"
printf 'scenarios: %s\n\n' "${SCENARIOS[*]}"

for scenario in "${SCENARIOS[@]}"; do
    case "$scenario" in
        fullscreen) scenario_fullscreen ;;
        rect) scenario_rect ;;
        window) scenario_window ;;
        shots) scenario_shots ;;
        *)
            fail "unknown scenario: $scenario"
            ;;
    esac
done

printf '\n%d failure(s)\n' "$failures"
exit "$([ "$failures" -eq 0 ] && echo 0 || echo 1)"
