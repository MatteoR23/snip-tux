# FAQ

## Is Wayland supported?

Yes on GNOME and KDE through the desktop portal. On GNOME Snip Tux asks the
portal for the native interactive screenshot UI (`interactive: true`), so GNOME
handles area/screen/window selection over all monitors and returns the cropped
PNG directly to the editor: no flash from the Screenshot portal and no separate
Allow/Deny dialog (closing the GNOME UI cancels the capture). On KDE and
compositors that expose `zwlr_layer_shell_v1`, Snip Tux uses its own per-output
layer-shell overlay over the frozen capture; compositors without layer-shell
fall back to fullscreen overlays.

Wayland is a public beta in 0.4. The portal permission dialog, the GNOME Shell,
2x, multiple monitors and rotation are being tested on real sessions by users.
Report what breaks.

## Why can I not select a window on Wayland?

On KDE/wlroots Snip Tux has no portable window enumeration and the screenshot
portal does not expose the target window, so window mode stays X11-only there.
On GNOME the native GNOME screenshot UI decides whether an area, screen or
window can be selected; Snip Tux's `--window`/`--rect`/`--fullscreen` flags do
not preselect that mode.

## Why can I not select across two monitors on Wayland?

On GNOME the native screenshot UI spans all monitors, so its area selection can
cross monitors and Snip Tux imports the resulting cropped PNG. On KDE/wlroots
Snip Tux's own Wayland surface cannot receive a drag that leaves it: each
output gets its own overlay and frozen frame, so the selection stays on the
output where it started. On X11 the virtual desktop is one canvas and a
selection can span monitors.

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
