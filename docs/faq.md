# FAQ

## Is Wayland supported?

Yes on GNOME and KDE. On GNOME Wayland Snip Tux supports an optional GNOME-only
Shell extension (`snip-tux@matteor23.github.io`): when installed and enabled it
freezes the compositor stage and Snip Tux uses its own overlay, mode bar, window
list and cross-monitor selection, without the portal flash or permission dialog.
Without the extension (or when it is disabled, incompatible or fails before
freezing), Snip Tux asks the portal for the native interactive screenshot UI
(`interactive: true`), so GNOME handles area/screen/window selection over all
monitors and returns the cropped PNG directly to the editor. On KDE and
compositors that expose `zwlr_layer_shell_v1`, Snip Tux uses the portal
screenshot and its own per-output layer-shell overlay; compositors without
layer-shell fall back to fullscreen overlays.

Wayland is a public beta in 0.5.0. The GNOME extension is verified on Fedora 45
with GNOME Shell 51.2; the rest of the real-session matrix (other GNOME
versions, 2x, rotation, other desktops) is tested by users. Report what breaks.

## Can I select a window on Wayland?

On KDE/wlroots Snip Tux has no portable window enumeration and the screenshot
portal does not expose the target window, so window mode stays X11-only there.
On GNOME with the optional extension, GNOME Shell supplies the window list and
`--window` works like on X11; without the extension the native GNOME screenshot
UI decides whether an area, screen or window can be selected, and Snip Tux's
`--window`/`--rect`/`--fullscreen` flags do not preselect that mode.

## Why can I not select across two monitors on Wayland?

On GNOME with the optional extension, Snip Tux's overlay shares one selection
state in desktop coordinates across all monitors, so a drag can cross their
boundary. Without the extension the native GNOME screenshot UI spans all
monitors and Snip Tux imports the resulting cropped PNG. On KDE/wlroots Snip
Tux's own Wayland surface cannot receive a drag that leaves it: each output
gets its own overlay and frozen frame, so the selection stays on the output
where it started. On X11 the virtual desktop is one canvas and a selection can
span monitors.

## How do I install the optional GNOME extension?

Native packages install its files under
`/usr/share/gnome-shell/extensions/snip-tux@matteor23.github.io/` but never
enable it. On GNOME Wayland, log out and back in once so GNOME Shell discovers
the extension, then run
`gnome-extensions enable snip-tux@matteor23.github.io`. After updating the
extension files, log out and back in again so GNOME Shell loads the new code.
Run `gnome-extensions disable snip-tux@matteor23.github.io` to go back to the
native UI fallback. The Flatpak does not include or install the extension.
`snip-tux --doctor` reports whether it is ready, incompatible or absent.

## Why is there no tray icon on GNOME Wayland?

GNOME does not show StatusNotifierItem icons without an AppIndicator extension.
The optional Snip Tux capture extension does not provide a tray. Without one,
there is no resident keeper on GNOME; the copy lives while the application is
open.

## Does the clipboard survive after the app closes?

On X11 and KDE Wayland, the optional supervisor can keep the selection alive
when no clipboard manager is running. On GNOME Wayland the capture extension
does not add a tray, so the copy lives only while the application is open. If a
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

## Is 0.5.0 stable?

It is a public beta. X11 capture and editing are covered by the headless suite.
Wayland is exercised by container harnesses and the GNOME extension is verified
on GNOME Shell 51.2; the rest of the real-session matrix is delegated to users.
The known limits are listed in [platform-support.md](platform-support.md).

## Where do I report a bug?

Open an issue at <https://github.com/MatteoR23/snip-tux/issues> and include:

- distribution and version;
- desktop and session type (`echo $XDG_SESSION_TYPE`);
- Snip Tux version and installation channel;
- steps to reproduce, expected and actual result;
- the output of `snip-tux --doctor`.
