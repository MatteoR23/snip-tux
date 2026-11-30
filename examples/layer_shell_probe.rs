//! Layer-shell probe for Phase 0 step 8.
//!
//! This is a development harness, not a deliverable: 0.1 is X11-only, and the
//! Wayland overlay arrives in Phase 2. The probe exists to keep
//! `gtk4-layer-shell` honest: it must keep compiling against GTK 4.18, and it
//! must be possible to check on a real compositor that a full-output overlay on
//! the `Overlay` layer receives keyboard input.
//!
//! ```text
//! cargo run --features wayland --example layer_shell_probe -- --hold=5
//! cargo run --features wayland --example layer_shell_probe -- --all-outputs
//! ```
//!
//! On X11, or on a compositor without `zwlr_layer_shell_v1`, `is_supported()`
//! is false and the probe exits with code 2 after explaining why. That is the
//! expected result on the X11 test machine.
//!
//! Acceptance for Phase 0 is the compile check only: `cargo clippy
//! --all-targets --all-features` builds this example, so the layer-shell API
//! cannot rot between phases. The manual run is recorded in the plan.

use std::process::ExitCode;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

fn main() -> ExitCode {
    let mut hold = Duration::from_secs(3);
    let mut all_outputs = false;

    for arg in std::env::args().skip(1) {
        if let Some(value) = arg.strip_prefix("--hold=") {
            match value.parse::<u64>() {
                Ok(seconds) => hold = Duration::from_secs(seconds),
                Err(_) => {
                    eprintln!("error: --hold expects seconds, got {value:?}");
                    return ExitCode::FAILURE;
                }
            }
        } else if arg == "--all-outputs" {
            all_outputs = true;
        } else {
            eprintln!("error: unknown option {arg:?}");
            return ExitCode::FAILURE;
        }
    }

    gtk4::init().expect("gtk4::init");

    if !gtk4_layer_shell::is_supported() {
        eprintln!(
            "error: this compositor has no zwlr_layer_shell_v1 support.\n\
             hint: the probe is meant for wlroots-based compositors and KWin; \
             on X11 there is nothing to test (0.1 uses the X11 canvas)."
        );
        return ExitCode::from(2);
    }

    println!(
        "layer-shell: supported, protocol {}, library {}.{}.{}",
        gtk4_layer_shell::protocol_version(),
        gtk4_layer_shell::major_version(),
        gtk4_layer_shell::minor_version(),
        gtk4_layer_shell::micro_version(),
    );

    let display = gtk4::gdk::Display::default().expect("a display");
    let monitors = display.monitors();
    for index in 0..monitors.n_items() {
        let Some(object) = monitors.item(index) else {
            continue;
        };
        let Ok(monitor) = object.downcast::<gtk4::gdk::Monitor>() else {
            continue;
        };
        let geometry = monitor.geometry();
        println!(
            "monitor {index}: {}x{} at {},{} scale {}",
            geometry.width(),
            geometry.height(),
            geometry.x(),
            geometry.y(),
            monitor.scale_factor(),
        );
    }

    let window = gtk4::Window::builder()
        .decorated(false)
        .default_width(640)
        .default_height(360)
        .build();

    // The order matters: init first, then every property, then present.
    window.init_layer_shell();
    window.set_namespace(Some("snip-tux-overlay-probe"));
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    // A selection overlay takes no space from the layout and must not push
    // other windows around, so no exclusive zone.
    window.set_exclusive_zone(0);

    if all_outputs {
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            window.set_anchor(edge, true);
        }
    } else {
        // Anchor one corner only, so the surface keeps its own size.
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Left, true);
    }

    let area = gtk4::DrawingArea::new();
    area.set_draw_func(|_, cr, width, height| {
        cr.set_source_rgba(0.1, 0.1, 0.1, 0.75);
        cr.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
        let _ = cr.fill();
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.9);
        cr.set_line_width(2.0);
        cr.rectangle(1.0, 1.0, f64::from(width) - 2.0, f64::from(height) - 2.0);
        let _ = cr.stroke();
    });
    window.set_child(Some(&area));

    let keys = gtk4::EventControllerKey::new();
    keys.connect_key_pressed(|_, key, _, _| {
        println!("key: {key:?}");
        glib::Propagation::Proceed
    });
    window.add_controller(keys);

    let main_loop = glib::MainLoop::new(None, false);
    let quit = {
        let main_loop = main_loop.clone();
        move || {
            println!("done");
            main_loop.quit();
        }
    };
    window.connect_destroy({
        let quit = quit.clone();
        move |_| quit()
    });

    // `close()` alone does not end the loop when a compositor keeps the
    // toplevel alive, so quit explicitly.
    let stop = quit.clone();
    glib::timeout_add_local_once(hold, move || {
        println!("held for {}s", hold.as_secs());
        stop();
    });

    window.present();
    main_loop.run();

    ExitCode::SUCCESS
}
