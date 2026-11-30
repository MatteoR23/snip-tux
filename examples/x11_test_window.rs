//! Open a solid-colour window for the headless capture check.
//!
//! `xsetroot -solid` does not repaint the Xvfb root window reliably, so the
//! capture test puts a known colour on screen with a real window instead.
//!
//! ```text
//! cargo run --example x11_test_window -- '#00ff00'
//! ```
//!
//! The window is 400x300 at (100,100) and the process stays alive until killed.
//! It prints `ready` once the window is mapped.

use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use x11rb::connection::Connection;
use x11rb::image::PixelLayout;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ConnectionExt as _, CreateWindowAux, EventMask, WindowClass};

const WIDTH: u16 = 400;
const HEIGHT: u16 = 300;
const X: i16 = 100;
const Y: i16 = 100;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let colour = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "#00ff00".to_owned());
    let (red, green, blue) = parse_colour(&colour)?;

    let (conn, screen_num) = x11rb::connect(None).context("connecting to the X server")?;
    let screen = &conn.setup().roots[screen_num];

    let visual = screen
        .allowed_depths
        .iter()
        .flat_map(|depth| depth.visuals.iter())
        .find(|visual| visual.visual_id == screen.root_visual)
        .copied()
        .context("the root visual is missing from the server setup")?;
    let layout = PixelLayout::from_visual_type(visual)
        .context("the root visual is not true-colour or direct-colour")?;

    let pixel = layout.encode((
        u16::from(red) * 257,
        u16::from(green) * 257,
        u16::from(blue) * 257,
    ));

    let window = conn.generate_id().context("allocating a window id")?;
    conn.create_window(
        screen.root_depth,
        window,
        screen.root,
        X,
        Y,
        WIDTH,
        HEIGHT,
        0,
        WindowClass::INPUT_OUTPUT,
        screen.root_visual,
        &CreateWindowAux::new()
            .background_pixel(pixel)
            .event_mask(EventMask::EXPOSURE | EventMask::STRUCTURE_NOTIFY),
    )
    .context("CreateWindow")?;
    conn.map_window(window).context("MapWindow")?;
    conn.flush().context("flushing the connection")?;

    loop {
        match conn.wait_for_event().context("waiting for MapNotify")? {
            Event::MapNotify(_) => break,
            _ => continue,
        }
    }

    println!(
        "ready: {WIDTH}x{HEIGHT} at ({X},{Y}) colour {}",
        format_colour(red, green, blue)
    );

    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn parse_colour(value: &str) -> Result<(u8, u8, u8)> {
    let hex = value.strip_prefix('#').unwrap_or(value);
    if hex.len() != 6 {
        bail!("expected a colour like #00ff00, got {value:?}");
    }

    let parse = |range: std::ops::Range<usize>| -> Result<u8> {
        u8::from_str_radix(&hex[range], 16).with_context(|| format!("parsing {value:?}"))
    };

    Ok((parse(0..2)?, parse(2..4)?, parse(4..6)?))
}

fn format_colour(red: u8, green: u8, blue: u8) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}
