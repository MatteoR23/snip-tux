# GNOME Wayland session (test harness)

Disposable container with **Mutter's headless backend**: a real GNOME Wayland
compositor with a virtual monitor and no GPU. It is the automated harness for the
Wayland plan (`ai/plans/2026-12-07_0054_wayland-gnome-kde.md`).

**It is not the release environment.** Releases are built with the published
image described in `../README.md`; this container only adds the desktop stack so
the application talks a real Wayland compositor.

## Why Mutter and not GNOME Shell

GNOME Shell 48 requires a `systemd-logind` system bus and Xwayland. Neither is
available in a plain container, and the shell exits on the login-manager proxy.
Mutter headless is the same compositor the shell runs on: the application sees a
real Mutter Wayland session. The shell and the real GNOME portal dialog are
checked on a real session (VM) in W6; this harness uses a fake portal on the same
bus when a pixel source is needed (W3/W4).

## Usage

```bash
./docker/gnome-wayland/run.sh
```

The script:

1. builds `snip-tux-gnome-wayland:1` if it is missing (Debian 13, same digest
   as the release image, plus Mutter, the portals and the GTK runtime);
2. builds the release binary with the official image, so it links against the
   GTK 4.18 floor;
3. starts a private D-Bus session and `mutter --headless --no-x11`;
4. waits for the Wayland socket;
5. runs `snip-tux --doctor` inside the Wayland environment.

Evidence lands in `docker/gnome-wayland/out/`:

| File | What it is |
|---|---|
| `doctor.log` | `snip-tux --doctor` output |
| `mutter.log` | Mutter output |

## What it proves, and what it does not

- Proves: a real Mutter Wayland session starts with a virtual monitor, and the
  application sees a Wayland session.
- Does not prove yet: the overlay, the selection and the clipboard; those are
  W3–W5 of the plan and will add scenarios here.
- Does not prove: the real GNOME portal (needs the Shell) or its permission
  dialog; those are VM checks in W6.
