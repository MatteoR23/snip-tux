# Examples

Spike harnesses and probes. None of them are part of the release binary.

They need the `x11` feature, which is on by default.

## `x11_capture.rs`

Captures every X11 output to a PNG and prints the geometry it found.

```bash
cargo run --example x11_capture -- /tmp/shots
cargo run --example x11_capture -- /tmp/shots --probe=640,360
```

`--probe=X,Y` prints the colour at a logical desktop coordinate as `#rrggbb`,
which is what the headless test compares against.

## `x11_test_window.rs`

Opens a solid-colour window and stays alive until killed. Used by
`./docker/run.sh test-x11` to put a known colour on screen.

```bash
cargo run --example x11_test_window -- '#00ff00'
cargo run --example x11_test_window -- '#00ff00' --rect=0,0,1280,720
```

## `x11_overlay.rs`

The selection overlay spike: full-virtual-desktop canvas, frozen capture behind
it, rubber-band, `WxH` label, Esc to cancel.

```bash
cargo run --example x11_overlay
cargo run --example x11_overlay -- --select=100,100,400,300 --output=/tmp/shot.png
cargo run --example x11_overlay -- --demo-rect=150,150,200,150 --hold=5
```

`--select` is the headless path: it captures and saves without showing anything.
`--demo-rect` plus `--hold` draws a fixed selection and quits, so a script can
screenshot the overlay and check it.

GTK4 has no window positioning, so the canvas is placed by setting
`override-redirect` and calling `ConfigureWindow` on the surface's XID. See
`docs/architecture.md`.
