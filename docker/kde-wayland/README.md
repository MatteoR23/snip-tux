# KDE Wayland session (test harness)

Disposable container with KWin's virtual backend running as a real Wayland
compositor, plus the `xdg-desktop-portal` stack. It is the automated harness for
the Wayland plan (`ai/plans/2026-12-07_0054_wayland-gnome-kde.md`).

**It is not the release environment.** Releases are built with the published
image described in `../README.md`; this container only adds the KDE stack so the
application talks a real Wayland compositor and the KDE portal.

## Usage

```bash
./docker/kde-wayland/run.sh
```

The script:

1. builds `snip-tux-kde-wayland:1` if it is missing (Debian 13, same digest as
   the release image, plus KWin, the portal and the GTK runtime);
2. builds the release binary with the official image, so it links against the
   GTK 4.18 floor;
3. starts KWin with `--virtual` inside a private D-Bus session;
4. waits for the Wayland socket and for `xdg-desktop-portal` on the bus;
5. runs `snip-tux --doctor` inside the Wayland environment.

Evidence lands in `docker/kde-wayland/out/`:

| File | What it is |
|---|---|
| `doctor.log` | `snip-tux --doctor` output |
| `kwin.log`, `kwin-version.log` | KWin output and version |
| `xvfb.log` | reserved for the fallback path |

## What it proves, and what it does not

- Proves: the virtual KWin Wayland session starts, exposes a Wayland socket,
  runs the portal, and the application sees a Wayland session.
- Does not prove yet: the overlay, the layer-shell placement, the tray and the
  clipboard; those are W3–W5 of the plan and will add scenarios here.
- The screenshot of the compositor uses KWin's `ScreenShot2` in W3; the first
  session check is limited to the bus and the Wayland environment.
