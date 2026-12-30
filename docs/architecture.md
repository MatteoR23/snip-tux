# Architecture

This document describes the design of Snip Tux. It is intentionally short and
living; update it when a decision changes. Platform limitations live in
[platform-support.md](platform-support.md).

## Goals and constraints

- Native GTK4 application, small binary, no Electron/Qt/Python runtime.
- amd64 and arm64 Linux.
- GTK 4.18 and libadwaita 1.7 are the API floor; do not use newer APIs.
- 0.1 is X11-only. Wayland is a separate phase with separate backends.
- No GSettings/dconf. Configuration is a TOML file.
- No telemetry, no network access at runtime.

## Backend model

Pixel acquisition, overlay rendering, and window geometry are independent:

| Component | Responsibility | Implementations |
|---|---|---|
| `PixelSource` | produce per-output frames | X11 (XShm), wlroots screencopy, ext-image-copy-capture, KWin `ScreenShot2`, portal |
| `OverlayHost` | draw the frozen desktop and selection UI | X11 full-desktop canvas, one fullscreen or layer-shell surface per output on Wayland |
| `WindowProvider` | window geometries for window mode | EWMH, sway IPC, Hyprland IPC, niri IPC, KWin `queryWindowInfo` |

Runtime selection order:

1. X11 session: X11 pixel source + X11 canvas overlay + EWMH windows.
2. KDE Wayland (unsandboxed): portal or KWin pixels + layer-shell per output + KWin window pick.
3. wlroots/niri Wayland: portal screencopy pixels + layer-shell per output + compositor IPC where available.
4. Other Wayland / Flatpak: portal pixels + layer-shell overlay if available;
   otherwise fullscreen capture into the editor (no rectangle overlay).
5. GNOME Wayland: if the optional GNOME Shell extension
   (`snip-tux@matteor23.github.io`) is ready, it freezes the stage in the
   compositor and Snip Tux uses its own overlay, window list and cross-monitor
   selection. Without it, the portal Screenshot with `interactive: true` opens
   GNOME's native screenshot UI over all monitors and Snip Tux imports the
   cropped PNG directly (no Snip Tux overlay). KDE/wlroots and X11 keep the
   custom canvas.

## Coordinate model

- The overlay and selection state live in **logical** coordinates.
- Each output contributes a frame at its native **physical** resolution.
- `Output` records logical rect, scale, transform, connector name, and primary flag.
- On Wayland the portal returns one PNG for the whole desktop; Snip Tux maps the
  GDK monitor layout onto it and slices one frame per monitor. A layout that
  cannot be mapped is rejected instead of being stretched.
- A selection is normalized before use (any drag direction, clamped to the layout).
- Within one output: export native pixels, 1:1.
- Multi-output, same scale: stitch at native resolution.
- Mixed DPI: export at the scale of the output with the largest intersection
  area. `display::plan_export` returns one tile per output, with a `source`
  region in that output's device pixels and a `dest` region in the composed
  image. When the two differ in size the consumer resamples. Ties keep the
  first output; mirrored outputs are read once, preferring the primary.
- Each output exposes two frame sizes: `upright_size` (rotation applied, what
  the editor consumes) and `raw_size` (what the capture backend delivers, with
  swapped axes at 90° and 270°). `Transform::upright_to_raw` maps between them.
- X11 root coordinates are non-negative. Negative logical coordinates exist on
  Wayland and in the internal model; they are covered by unit tests.
- Rotated outputs are transformed from their protocol transform before stitching.

## Capture flow

1. Hide the main window and wait for the compositor/server to settle.
2. Capture all outputs **before** mapping any overlay window.
3. Show the overlay (one canvas on X11, one layer surface per output on
   Wayland, or transparent per-output windows above the GNOME extension
   freeze). On GNOME without the extension the native UI owns this step.
4. On confirm, compose the selection from the per-output frames and open the editor.
5. On cancel, drop the frames and restore focus; the extension `End` call
   releases the compositor freeze.

The overlay never appears in the captured frames. Cursor capture is disabled by
default.

## UI session

The GTK process has one window and one capture session, following the Windows
11 Snipping Tool model. `GtkApplication` provides the D-Bus single instance and
forwards the activation options through the `command-line` signal. The runtime
state is `Idle -> Capturing -> Editing`:

- a second activation while `Editing` clears the editor content without saving
  or copying, hides the window and starts a fresh capture;
- a second activation while `Capturing` cancels the overlay/capture token and
  starts one fresh capture after the old one unwinds;
- the editor window is created once and its content is replaced for each new
  document;
- clipboard delivery happens only when a capture completes, once per capture;
- the editor window owns one key controller for the active preview; discarding
  the document clears that reference, so reuse never accumulates handlers;
- OCR reads the cropped base image without annotations. The recognised words
  stay cached when a drawing tool is selected or text mode is left, and only a
  crop change invalidates them; **Text** re-enters selection without running
  tesseract again;
- `Ctrl+C` in the editor copies the selected OCR text when the selection is
  non-empty, otherwise the flattened image with annotations and crop applied
  (the same path as the Copy button). Editable fields keep native `Ctrl+C`.

## Overlay placement on X11

GTK4 removed `gtk_window_move` and `gtk_window_resize`, so an application cannot
ask the window manager to place a window at a specific position. The X11 canvas
is therefore made override-redirect and configured directly through the server:

1. create an undecorated `GtkWindow` sized to the virtual desktop;
2. on `realize`, take the XID from `gdk_x11_surface_get_xid` and set
   `override_redirect`, so no window manager ever manages it;
3. after `map`, call `ConfigureWindow` again with the virtual bounds. This step
   is not optional: `gtk_window_present()` clamps a toplevel to the workarea of
   the monitor it lands on, so the geometry set before mapping is overwritten.
   On XFCE a 3840x1080 desktop otherwise becomes 1920x1050, one monitor minus
   the panel;
4. `SetInputFocus`, so the overlay receives Esc and drag events.

The alternative, one `fullscreen()` window per monitor, stays inside GTK but
needs N windows and a shared selection state. The single-canvas variant is what
`examples/x11_overlay.rs` implements; `./docker/run.sh test-x11` checks headlessly
that it covers the whole desktop and that the selected region stays pixel-exact
while everything around it is dimmed.

Dimming is drawn as four bands around the selection rather than a full-screen
veil plus a cut-out, so the selected pixels are literally the captured ones.

## Settings

- Path: `${XDG_CONFIG_HOME:-~/.config}/snip-tux/config.toml`.
- Parsed with `serde`, defaults for missing keys, unknown keys ignored.
- Written with `toml_edit` so comments and unknown keys survive.
- Invalid values never overwrite the file; `--doctor` reports the problem.
- Precedence: CLI > environment > config > defaults.

## Event loop and threads

- GTK4/GLib main loop owns all UI.
- Capture runs off the main loop (worker thread); frames are handed back as
  `glib::Bytes`/`gdk::Texture` on the main thread.
- D-Bus uses GIO (`gio::DBusConnection`), not a separate async runtime.
  This covers the portal, KWin `ScreenShot2`, and GlobalShortcuts.
- Wayland screencopy uses a dedicated `wayland-client` connection and blocking
  dispatch in the worker thread; the GTK connection is used only for surfaces.
- The optional GNOME extension is a separate GJS module loaded by GNOME Shell;
  it owns only the freeze, stage frame, window list and the private runtime
  file. Snip Tux keeps editor, annotations, OCR, export, config and clipboard.

## Resident supervisor

`--resident` runs a supervisor with a GLib main loop: config, the
StatusNotifierItem and the clipboard owner. It never calls `gtk4::init()`:
linking GTK costs about 2 MB PSS, initializing it brings in the whole GL stack.
A capture is a child process started with `--no-resident`; it exits when the
editor closes, so image buffers and GTK/GL state are not kept between captures.

- Single instance: the supervisor owns
  `io.github.MatteoR23.snip_tux.Resident` with `RequestName`; a second
  `--resident` exits quietly. The bus connection must outlive the request.
- Every tray or shortcut activation spawns the normal UI child. GApplication
  forwards it to the running UI instance, which follows the single-session
  rule: one window, one capture. A second activation discards the current
  capture (editor document or overlay in progress) and starts a new capture in
  the same window; it never opens another window and never copies the old
  image again. Children are reaped with `glib::child_watch_add_local`.
- Measured in the Debian 13 test container: 26 MB RSS / 23 MB PSS at rest, 5
  threads, no GL thread. The same binary built before the clipboard owner
  measures the same, so the owner costs nothing at rest. A held 1920×1080 PNG
  adds about 8 MB (its own size) and is released on `SelectionClear`, returning
  to the baseline. PSS depends on shared pages: compare a binary against itself
  in the same environment, not across machines.
- Clipboard: the capture process checks with `x11rb` whether a manager owns
  `CLIPBOARD_MANAGER`. With one, GDK hands the selection over when
  `GtkApplication` shuts down (`SAVE_TARGETS`) and the image survives the child,
  at the cost of a few seconds while the manager fetches it. Without a manager,
  and only with the user's consent, the supervisor owns `CLIPBOARD` itself: it
  exports `OfferImage(ay)` on `/Clipboard` and answers `TARGETS`, `TIMESTAMP`
  and `image/png`, using `INCR` above 128 KiB. A `SelectionClear` releases the
  bytes. Without a manager and without consent the automatic copy is skipped:
  the capture is save-only, and the editor's Copy button still works while the
  window is open.
- The clipboard owner must not use GDK: `gdk_display_open()` refuses to run
  before `gtk_init()`, so the owner is plain `x11rb` and keeps the supervisor
  inside its memory budget.

## Wayland backends

- Selection: the pixel source is chosen at startup. A Wayland session
  (`XDG_SESSION_TYPE=wayland` or `WAYLAND_DISPLAY`) uses
  `org.freedesktop.portal.Screenshot`; XWayland also sets `DISPLAY`, so the
  Wayland check comes first. An X11 session uses `XShm` as before. When neither
  is available the binary exits 3 with the reason.
- Overlay: on GNOME Wayland the optional GNOME Shell extension freezes the
  compositor stage and exposes a versioned D-Bus protocol (`Version`, `Begin`,
  `End`) plus a private runtime frame. Snip Tux sends its PID, slices the raw
  frame into one frame per monitor, and runs `overlay::extension`: transparent
  per-monitor GTK windows whose selection state is shared in desktop
  coordinates, so a drag can cross output boundaries. The extension clones
  those windows above the freeze and provides the window list; it does not
  draw annotations or the editor. If the extension is absent, disabled,
  incompatible or fails before freezing, Snip Tux falls back to the portal's
  interactive UI (`interactive: true`) and imports the cropped PNG. On
  KDE/wlroots the same `overlay::canvas` runs one `gtk4-layer-shell` surface
  per output (or a fullscreen toplevel fallback); on X11 it runs the
  virtual-desktop override-redirect window. On KDE/wlroots each Wayland surface
  keeps its own frozen frame and the drag stays where it starts.
- Window mode on Wayland: unavailable without the extension because there is no
  portable window enumeration and the portal does not expose the target window;
  with the GNOME extension the compositor supplies the window list and geometry.
  The rectangle still frames a window by hand on other backends.
- Clipboard: there is no `SAVE_TARGETS` on Wayland and GDK's Wayland backend
  does not implement `store_async`. On KDE the supervisor owns the selection
  through `wlr-data-control` (`zwlr_data_control_manager_v1`), the protocol
  clipboard managers use, so no input serial is needed. On GNOME, without a
  visible tray, the copy lives while the application is open.
- Harnesses: `docker/gnome-wayland` runs Mutter's headless backend;
  `docker/kde-wayland` runs KWin's virtual backend. Both are separate from the
  release image and are not part of `./docker/run.sh test`.

## Memory and window lifetime

- One editor keeps the base image (RGBA) plus one cairo surface (ARGB32)
  built once. Annotations are vectors drawn on top; a crop is a clip and a
  translate, never a copy. Nothing rebuilds the surface while the editor is
  open.
- No callback registered on a widget may hold that widget, or an ancestor of
  it, strongly. GTK already owns the hierarchy, so a strong capture closes a
  cycle, the toplevel is never finalized, and the image stays alive. Use
  `downgrade()`/`WeakRef` and `upgrade()` inside the callback, the pattern
  the gtk-rs book documents. The same rule applies to the overlay window.
- A window is closed through the window manager (`gtk_window_close` path):
  `gtk_window_destroy()` drops the toplevel reference and finalizes the
  hierarchy unless other references keep it alive. Destroying the X window
  directly bypasses this and is not a valid test.
- Large capture buffers must go back to the system when freed. glibc raises
  its dynamic mmap threshold after the first big free, which leaves tens of
  MB in the heap; `main` re-execs once with
  `MALLOC_MMAP_THRESHOLD_=131072` to keep frames, frozen canvas, composed
  image and editor surface on mmap.
- Measured on X11 1x with two 1920×1080 outputs: ~61 MB PSS for the resident
  process, ~+25 MB for an open editor, no growth per capture after the first.
  GTK/Mesa stay mapped for the life of a UI process; the resident supervisor
  drops that cost by keeping the UI in a separate process.

## Security and robustness

- Temporary files are created with mode 0600 in a private directory.
- No network access, no telemetry, no shell interpolation of user input.
- External commands (e.g. tesseract) are invoked with argument arrays.
- Capture failures leave no half-mapped overlay and no stuck keyboard grab.
- `unsafe` is limited to shm/mmap handling in capture backends.

## Module map

```
src/
├── main.rs        CLI, --version, --doctor, early GNOME Wayland rejection
├── app.rs         GTK application, actions, single instance
├── config.rs      TOML load/save, defaults, migration
├── display.rs     output model, layout, DPI math (pure, unit-tested)
├── capture/       pixel sources (x11, wayland, kwin, portal, gnome_extension)
├── windows/       window geometry providers
├── overlay/       selection state, hint bar, rendering
│   ├── canvas.rs  state, drawing, gestures; no window-system code
│   ├── extension.rs  transparent multi-output overlay above the GNOME freeze
│   └── place/     where the canvas window goes (x11, fullscreen, layer-shell)
├── editor/        document, annotations, styles, export, OCR (leptess)
├── clipboard.rs   image/text clipboard
├── clipboard_owner.rs  X11 CLIPBOARD owner and D-Bus handoff
└── tray.rs        StatusNotifierItem + DBusMenu over gio
```

The optional GNOME extension source lives in
`data/gnome-shell/snip-tux@matteor23.github.io/`; its pure protocol and geometry
modules are tested headlessly with `gjs -m tests/gnome-extension.test.js`.

The overlay split is deliberate: the canvas only knows the frozen frame and the
selection state machine, and a `Placement` owns the window. X11 makes the canvas
one override-redirect window over the virtual desktop; the Wayland phase will
reuse the same canvas in a fullscreen window.

## Version pinning

| Component | Version | Reason |
|---|---|---|
| Rust | 1.85.1 | edition 2024; matches Debian 13 toolchain |
| GTK | 4.18 | API floor; Debian 13 ships 4.18.6 |
| libadwaita | 1.7 | API floor; Debian 13 ships 1.7.6 |
| gtk4/gdk4 crate | 0.10.3 | last line supporting Rust 1.85 |
| libadwaita crate | 0.8.1 | pairs with gtk4 0.10 |
| gtk4-layer-shell crate | 0.7.1 | pairs with gtk4 0.10 |
| image crate | 0.25.9 | 0.25.10 requires Rust 1.88 |
| leptess | 0.14.0 | tesseract 5 through `tesseract-sys`; needs clang at build time |

Do not bump these without a recorded decision in the active plan.
