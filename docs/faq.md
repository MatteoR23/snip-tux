# FAQ

## Is Wayland supported?

Yes on GNOME and KDE through the desktop portal. GNOME gets one fullscreen
overlay per monitor over its slice of the frozen capture; KDE and compositors
that expose `zwlr_layer_shell_v1` get a per-output layer-shell surface.
Compositors without layer-shell fall back to fullscreen overlays. On GNOME the
portal may briefly show its own screenshot flash/permission UI before Snip Tux
maps the frozen overlay.

Wayland is a public beta in 0.4. The portal permission dialog, the GNOME Shell,
2x, multiple monitors and rotation are being tested on real sessions by users.
Report what breaks.

## Why can I not select a window on Wayland?

Wayland has no portable window enumeration, and the screenshot portal does not
expose the target window. Window mode stays X11-only. On Wayland, select the
window area with the rectangle tool.

## Why can I not select across two monitors on Wayland?

A Wayland surface cannot receive a drag that leaves it. Each output gets its own
overlay and its own frozen frame, so the selection stays on the output where it
started. On X11 the virtual desktop is one canvas and a selection can span
monitors.

## Why is there no tray icon on GNOME Wayland?

GNOME does not show StatusNotifierItem icons without an AppIndicator extension.
Snip Tux does not ship a Shell extension. Without a tray, there is no resident
keeper on GNOME; the copy lives while the application is open.

## Does the clipboard survive after the app closes?

On X11 and KDE Wayland, the optional supervisor can keep the selection alive
when no clipboard manager is running. On GNOME Wayland there is no visible tray
for the supervisor, so the copy lives only while the application is open. If a
clipboard manager is running, it owns the selection instead.

## Does OCR need extra packages?

Yes. Install tesseract and the language data, for example `tesseract-ocr-eng`
and `tesseract-ocr-ita`. The editor reports a missing language pack by name.
The language is set in `[ocr].language` in `config.toml` (`ita+eng` by default).

## Where is the configuration?

`${XDG_CONFIG_HOME:-~/.config}/snip-tux/config.toml`. It is a plain TOML file;
comments and unknown keys are preserved when the application updates a value.
There is no GSettings or dconf schema.

## Can I use it without a desktop shortcut?

Yes:

```bash
snip-tux --rect
snip-tux --window
snip-tux --fullscreen
snip-tux --delay 3
snip-tux --doctor
```

## Why is the binary built in Docker?

The release must link against the GTK 4.18 and libadwaita 1.7 floor, not the
host's newer libraries. The pinned Debian 13 image is the reference build
environment.

## Is 0.4 stable?

It is a public beta. X11 capture and editing are covered by the headless suite.
Wayland is exercised by container harnesses, and the real-session matrix is
delegated to users. The known limits are listed in
[platform-support.md](platform-support.md).

## Where do I report a bug?

Open an issue at <https://github.com/MatteoR23/snip-tux/issues> and include:

- distribution and version;
- desktop and session type (`echo $XDG_SESSION_TYPE`);
- Snip Tux version and installation channel;
- steps to reproduce, expected and actual result;
- the output of `snip-tux --doctor`.
