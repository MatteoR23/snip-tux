//! Full-desktop selection overlay for X11.
//!
//! Spike harness for `docs/architecture.md`: it proves whether a single GTK
//! window can cover the whole virtual desktop without a window manager moving
//! or resizing it, and whether a frozen capture stays pixel-accurate behind it.
//!
//! ```text
//! cargo run --example x11_overlay
//! cargo run --example x11_overlay -- --demo-rect=100,100,400,300 --hold=3
//! cargo run --example x11_overlay -- --select=100,100,400,300 --output=/tmp/shot.png
//! ```
//!
//! The overlay captures **before** mapping any window, so it can never appear
//! in its own screenshot.
//!
//! GTK4 deliberately has no `window.move`, so the canvas is placed by talking to
//! X11 directly: the surface is made override-redirect and configured to the
//! virtual bounds. That is the crux of the canvas decision, not a workaround to
//! hide.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use gtk4::prelude::*;
use snip_tux::capture::{Frame, PixelSource, x11::X11Source};
use snip_tux::display::{Rect, virtual_bounds};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt as _, InputFocus, StackMode,
};

fn main() -> ExitCode {
    let args = match Args::parse() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("error: {error:#}");
            return ExitCode::FAILURE;
        }
    };

    let outcome = match args.select {
        Some(selection) => run_headless(selection, args.output.as_deref()),
        None => run_overlay(&args),
    };

    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

// --- arguments ---------------------------------------------------------

#[derive(Debug, Default)]
struct Args {
    select: Option<Rect>,
    demo_rect: Option<Rect>,
    output: Option<PathBuf>,
    hold: Option<Duration>,
}

impl Args {
    fn parse() -> Result<Self> {
        let mut args = Args::default();

        for arg in std::env::args().skip(1) {
            if let Some(value) = arg.strip_prefix("--select=") {
                args.select = Some(parse_rect(value, "--select")?);
            } else if let Some(value) = arg.strip_prefix("--demo-rect=") {
                args.demo_rect = Some(parse_rect(value, "--demo-rect")?);
            } else if let Some(value) = arg.strip_prefix("--output=") {
                args.output = Some(PathBuf::from(value));
            } else if let Some(value) = arg.strip_prefix("--hold=") {
                let seconds = value
                    .parse::<u64>()
                    .with_context(|| format!("--hold expects seconds, got {value:?}"))?;
                args.hold = Some(Duration::from_secs(seconds));
            } else if arg == "--help" || arg == "-h" {
                println!(
                    "usage: x11_overlay [--select=X,Y,W,H --output=PATH] \
                     [--demo-rect=X,Y,W,H] [--hold=SECONDS]"
                );
                std::process::exit(0);
            } else {
                bail!("unknown option {arg:?}");
            }
        }

        Ok(args)
    }
}

fn parse_rect(value: &str, flag: &str) -> Result<Rect> {
    let parts: Vec<&str> = value.split(',').collect();
    if parts.len() != 4 {
        bail!("{flag} expects X,Y,W,H, got {value:?}");
    }

    let number = |index: usize, name: &str| -> Result<i32> {
        parts[index]
            .trim()
            .parse::<i32>()
            .with_context(|| format!("{flag} {name}"))
    };

    let width = u32::try_from(number(2, "width")?).context("width must be positive")?;
    let height = u32::try_from(number(3, "height")?).context("height must be positive")?;

    Ok(Rect::new(number(0, "x")?, number(1, "y")?, width, height))
}

// --- capture -----------------------------------------------------------

/// Capture every output and paint them into one virtual-desktop buffer.
fn capture_desktop() -> Result<(Rect, Vec<u8>)> {
    let mut source = X11Source::connect()?;
    let outputs = source.outputs()?;
    let bounds = virtual_bounds(&outputs).context("no outputs to capture")?;
    let frames = source.capture_all()?;

    Ok((bounds, compose(&frames, bounds)))
}

fn compose(frames: &[Frame], bounds: Rect) -> Vec<u8> {
    let mut data = vec![0u8; bounds.width as usize * bounds.height as usize * 4];

    for frame in frames {
        let offset_x = (frame.output.logical.x - bounds.x) as usize;
        let offset_y = (frame.output.logical.y - bounds.y) as usize;
        let row_bytes = frame.width as usize * 4;

        for row in 0..frame.height as usize {
            let source = row * row_bytes;
            let destination = ((offset_y + row) * bounds.width as usize + offset_x) * 4;
            data[destination..destination + row_bytes]
                .copy_from_slice(&frame.rgba[source..source + row_bytes]);
        }
    }

    data
}

fn crop(source: &[u8], source_width: u32, rect: Rect) -> Vec<u8> {
    let stride = source_width as usize * 4;
    let row_bytes = rect.width as usize * 4;
    let mut out = Vec::with_capacity(row_bytes * rect.height as usize);

    for row in 0..rect.height as usize {
        let start = (rect.y as usize + row) * stride + rect.x as usize * 4;
        out.extend_from_slice(&source[start..start + row_bytes]);
    }

    out
}

fn save_png(path: &std::path::Path, width: u32, height: u32, rgba: Vec<u8>) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
    }

    let image =
        image::RgbaImage::from_raw(width, height, rgba).context("frame does not match its size")?;
    image
        .save(path)
        .with_context(|| format!("writing {}", path.display()))
}

/// `--select`: capture a region without showing anything. Headless and usable
/// under Xvfb.
fn run_headless(selection: Rect, output: Option<&std::path::Path>) -> Result<()> {
    let started = std::time::Instant::now();
    let (bounds, desktop) = capture_desktop()?;
    println!("captured in {} ms", started.elapsed().as_millis());

    let visible = selection
        .intersection(&bounds)
        .context("the selection does not overlap any output")?;
    println!(
        "bounds: {},{} {}x{}",
        bounds.x, bounds.y, bounds.width, bounds.height
    );
    println!(
        "selection: {},{} {}x{}",
        visible.x, visible.y, visible.width, visible.height
    );

    let local = Rect::new(
        visible.x - bounds.x,
        visible.y - bounds.y,
        visible.width,
        visible.height,
    );
    let pixels = crop(&desktop, bounds.width, local);

    match output {
        Some(path) => {
            save_png(path, visible.width, visible.height, pixels)?;
            println!("saved: {}", path.display());
        }
        None => println!("no --output given, discarding the capture"),
    }

    Ok(())
}

// --- overlay -----------------------------------------------------------

#[derive(Debug, Default)]
struct Selection {
    start: Option<(f64, f64)>,
    current: Option<(f64, f64)>,
    demo: Option<Rect>,
}

impl Selection {
    fn rect(&self) -> Option<Rect> {
        if let Some(demo) = self.demo {
            return Some(demo);
        }

        let (sx, sy) = self.start?;
        let (cx, cy) = self.current?;
        let rect = Rect::from_corners(
            (sx.round() as i32, sy.round() as i32),
            (cx.round() as i32, cy.round() as i32),
        );

        if rect.is_empty() { None } else { Some(rect) }
    }
}

fn run_overlay(args: &Args) -> Result<()> {
    gtk4::init().context("gtk4::init")?;

    // Capture first: the overlay must never appear in its own screenshot.
    let started = std::time::Instant::now();
    let (bounds, desktop) = capture_desktop()?;
    println!("captured in {} ms", started.elapsed().as_millis());
    println!(
        "desktop: {},{} {}x{}",
        bounds.x, bounds.y, bounds.width, bounds.height
    );

    let width = bounds.width as i32;
    let height = bounds.height as i32;

    let texture = gdk4::MemoryTexture::new(
        width,
        height,
        gdk4::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from(desktop.as_slice()),
        bounds.width as usize * 4,
    );

    let picture = gtk4::Picture::for_paintable(&texture);
    picture.set_content_fit(gtk4::ContentFit::Fill);

    let state = Rc::new(RefCell::new(Selection {
        demo: args.demo_rect,
        ..Selection::default()
    }));

    let area = gtk4::DrawingArea::new();
    area.set_hexpand(true);
    area.set_vexpand(true);

    let label = gtk4::Label::new(None);
    label.add_css_class("overlay-size");
    label.set_halign(gtk4::Align::Start);
    label.set_valign(gtk4::Align::Start);
    label.set_margin_start(12);
    label.set_margin_top(12);

    let overlay = gtk4::Overlay::new();
    overlay.set_child(Some(&picture));
    overlay.add_overlay(&area);
    overlay.add_overlay(&label);

    let window = gtk4::Window::builder()
        .decorated(false)
        .default_width(width)
        .default_height(height)
        .child(&overlay)
        .build();

    // --- drawing -----------------------------------------------------
    area.set_draw_func({
        let state = Rc::clone(&state);
        move |_, cr, width, height| {
            let selection = state.borrow().rect();

            let Some(rect) = selection else {
                // Nothing selected yet: dim everything.
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.45);
                cr.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
                let _ = cr.fill();
                return;
            };

            let (x, y) = (f64::from(rect.x), f64::from(rect.y));
            let (w, h) = (f64::from(rect.width), f64::from(rect.height));
            let (width, height) = (f64::from(width), f64::from(height));

            // Dim only the four bands around the selection, so the selected
            // pixels stay exactly as captured.
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.45);
            for (bx, by, bw, bh) in [
                (0.0, 0.0, width, y),
                (0.0, y + h, width, height - y - h),
                (0.0, y, x, h),
                (x + w, y, width - x - w, h),
            ] {
                cr.rectangle(bx, by, bw, bh);
            }
            let _ = cr.fill();

            cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
            cr.set_line_width(1.0);
            cr.rectangle(x + 0.5, y + 0.5, w - 1.0, h - 1.0);
            let _ = cr.stroke();
        }
    });

    // --- label -------------------------------------------------------
    let update_label = {
        let label = label.clone();
        let state = Rc::clone(&state);
        move || match state.borrow().rect() {
            Some(rect) => {
                label.set_text(&format!("{} x {}", rect.width, rect.height));
                label.set_margin_start(rect.x.max(0) + 12);
                label.set_margin_top(rect.y.max(0) + 12);
            }
            None => label.set_text("drag to select, Esc to cancel"),
        }
    };
    update_label();

    // --- pointer -----------------------------------------------------
    let drag = gtk4::GestureDrag::new();
    drag.connect_drag_begin({
        let state = Rc::clone(&state);
        let area = area.clone();
        move |_, x, y| {
            let mut state = state.borrow_mut();
            state.start = Some((x, y));
            state.current = Some((x, y));
            drop(state);
            area.queue_draw();
        }
    });
    drag.connect_drag_update({
        let state = Rc::clone(&state);
        let area = area.clone();
        let update_label = update_label.clone();
        move |_, offset_x, offset_y| {
            let mut state = state.borrow_mut();
            let start = state.start.unwrap_or((offset_x, offset_y));
            state.current = Some((start.0 + offset_x, start.1 + offset_y));
            drop(state);
            area.queue_draw();
            update_label();
        }
    });
    drag.connect_drag_end({
        let state = Rc::clone(&state);
        let area = area.clone();
        let update_label = update_label.clone();
        let window = window.clone();
        let desktop = desktop.clone();
        let output = args.output.clone();
        move |_, offset_x, offset_y| {
            {
                let mut state = state.borrow_mut();
                let start = state.start.unwrap_or((offset_x, offset_y));
                state.current = Some((start.0 + offset_x, start.1 + offset_y));
            }
            area.queue_draw();
            update_label();

            let Some(rect) = state.borrow().rect() else {
                return;
            };

            println!(
                "selected: {},{} {}x{}",
                rect.x, rect.y, rect.width, rect.height
            );

            let Some(visible) = rect.intersection(&bounds) else {
                eprintln!("error: the selection does not overlap any output");
                window.close();
                return;
            };

            if let Some(path) = output.as_deref() {
                let local = Rect::new(
                    visible.x - bounds.x,
                    visible.y - bounds.y,
                    visible.width,
                    visible.height,
                );
                let pixels = crop(&desktop, bounds.width, local);
                match save_png(path, visible.width, visible.height, pixels) {
                    Ok(()) => println!("saved: {}", path.display()),
                    Err(error) => eprintln!("error: {error:#}"),
                }
            }

            window.close();
        }
    });
    area.add_controller(drag);

    // --- keys --------------------------------------------------------
    let keys = gtk4::EventControllerKey::new();
    keys.connect_key_pressed({
        let window = window.clone();
        move |_, key, _, _| {
            if key == gdk4::Key::Escape {
                println!("cancelled");
                window.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }
    });
    window.add_controller(keys);

    // --- X11 placement ------------------------------------------------
    // GTK4 has no way to position a window, and `gtk_window_present()` clamps a
    // toplevel to the workarea of the monitor it lands on. The canvas is
    // therefore made override-redirect so no window manager manages it, and its
    // geometry is forced again after the window is mapped, once GTK has had its
    // say.
    let x11_connection = Rc::new(
        x11rb::connect(None)
            .context("opening a second X connection for placement")?
            .0,
    );

    window.connect_realize({
        let x11_connection = Rc::clone(&x11_connection);
        move |window| {
            let Some(xid) = xid_of(window) else {
                eprintln!("error: the window has no X11 surface after realize");
                return;
            };

            let result: Result<(), x11rb::errors::ConnectionError> = (|| {
                x11_connection.change_window_attributes(
                    xid,
                    &ChangeWindowAttributesAux::new().override_redirect(1),
                )?;
                x11_connection.set_input_focus(InputFocus::PARENT, xid, 0u32)?;
                x11_connection.flush()?;
                Ok(())
            })();

            if let Err(error) = result {
                eprintln!("warning: could not make the canvas override-redirect: {error}");
            }

            force_geometry(&x11_connection, xid, width, height);
        }
    });

    // --- run ---------------------------------------------------------
    let main_loop = glib::MainLoop::new(None, false);
    window.connect_destroy({
        let main_loop = main_loop.clone();
        move |_| main_loop.quit()
    });

    if let Some(hold) = args.hold {
        let window = window.clone();
        let main_loop = main_loop.clone();
        glib::timeout_add_local_once(hold, move || {
            println!("held at {}x{}", window.width(), window.height());
            window.close();
            // `close()` alone is not enough: with a window manager the toplevel
            // may survive it, and the process would hang in `run()`.
            main_loop.quit();
        });
    }

    window.connect_map({
        let x11_connection = Rc::clone(&x11_connection);

        move |window| {
            // GTK has already clamped the toplevel by now, so force the real
            // geometry once more.
            let early = window.clone();
            let connection = Rc::clone(&x11_connection);
            glib::timeout_add_local_once(Duration::from_millis(50), move || {
                if let Some(xid) = xid_of(&early) {
                    force_geometry(&connection, xid, width, height);
                }
            });

            let late = window.clone();
            let connection = Rc::clone(&x11_connection);
            glib::timeout_add_local_once(Duration::from_millis(300), move || {
                println!("mapped: {}x{}", late.width(), late.height());

                let Some(xid) = xid_of(&late) else {
                    return;
                };
                if let Ok(Ok(geometry)) = connection.get_geometry(xid).map(|cookie| cookie.reply())
                {
                    println!(
                        "x11 geometry: {},{} {}x{}",
                        geometry.x, geometry.y, geometry.width, geometry.height
                    );
                }
                if let Ok(Ok(attributes)) = connection
                    .get_window_attributes(xid)
                    .map(|cookie| cookie.reply())
                {
                    println!("override_redirect: {}", attributes.override_redirect);
                }
            });
        }
    });

    window.present();
    main_loop.run();

    Ok(())
}

/// The X11 window id behind a GTK window.
fn xid_of(window: &gtk4::Window) -> Option<u32> {
    let surface = window.surface()?;
    let x11_surface = surface.downcast_ref::<gdk4_x11::X11Surface>()?;
    // gdk4-x11 exposes the id as u64; the X11 protocol uses u32.
    Some(x11_surface.xid() as u32)
}

/// Place the canvas over the whole virtual desktop and keep it on top.
fn force_geometry(
    connection: &x11rb::rust_connection::RustConnection,
    xid: u32,
    width: i32,
    height: i32,
) {
    let result: Result<(), x11rb::errors::ConnectionError> = (|| {
        connection.configure_window(
            xid,
            &ConfigureWindowAux::new()
                .x(0)
                .y(0)
                .width(width as u32)
                .height(height as u32)
                .stack_mode(StackMode::ABOVE),
        )?;
        connection.flush()?;
        Ok(())
    })();

    if let Err(error) = result {
        eprintln!("warning: could not size the canvas: {error}");
    }
}
