# GNOME X11 session (test harness)

Disposable container with Xvfb + Mutter, used to check the application under a
real X11 window manager for the GNOME desktop. Real-session checks (2x, two
monitors, rotation) are delegated to users.

**It is not the release environment.** Releases are built and tested with the
published image described in `../README.md`; this container only adds a desktop
stack so the overlay, window mode and editor can be exercised under Mutter.

## Usage

```bash
./docker/gnome/run.sh                 # every scenario
./docker/gnome/run.sh rect window     # a subset
```

The script:

1. builds `snip-tux-gnome-x11:1` if it is missing (Debian 13, same digest as the
   release image, plus Mutter, Xvfb, xdotool, ImageMagick and the GTK runtime);
2. builds the release binary with the official image, so it links against the
   GTK 4.18 floor, and the `x11_test_window` example;
3. starts Xvfb at 1600x1000 with Mutter as the window manager inside a private
   D-Bus session;
4. runs the scenarios and prints `PASS`/`FAIL` for each.

Everything it produces lands in `docker/gnome/out/`:

| File | What it is |
|---|---|
| `gnome-overlay.png` | the selection canvas with the mode bar, for review |
| `gnome-editor.png` | the Adwaita editor window |
| `app.log` | application output for the whole session |
| `mutter.log`, `xvfb.log` | session logs when something does not start |
| `test-window.log` | the colour window used by the window-mode scenario |

## Scenarios

| Name | Checks |
|---|---|
| `fullscreen` | captures the whole Xvfb screen: PNG must be exactly 1600x1000 |
| `rect` | drags a 360x200 region: the saved PNG must match exactly |
| `window` | maps a 300x200 window at (200,150), clicks it in window mode: the capture must cover the client area, not the whole screen, and the centre pixel must be `#3366ff` |
| `shots` | writes the overlay and editor screenshots |

An exit code of 0 means every scenario passed.

## GNOME Shell

By default the window manager is Mutter alone, which is what matters for
overlay placement, `override-redirect` focus and EWMH. To also get the Shell
(panel, workarea reduced by the top bar), rebuild with:

```bash
docker build --build-arg WITH_SHELL=1 \
    --file docker/gnome/Dockerfile \
    --tag snip-tux-gnome-x11:shell .
```

The session script does not start the Shell; this is for the manual pass.

## Limits

- Software rendering (`LIBGL_ALWAYS_SOFTWARE=1`), so timings are not meaningful.
- X11 only: the Wayland path needs a real compositor; use the Wayland harnesses.
- The screen is 1600x1000; multi-monitor and 2x still need the manual matrix.
