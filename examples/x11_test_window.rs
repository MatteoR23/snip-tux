//! Open a solid-colour window for the headless capture check.
//!
//! `xsetroot -solid` does not repaint the Xvfb root window reliably, so the
//! capture test puts a known colour on screen with a real window instead.
//!
//! ```text
//! cargo run --example x11_test_window -- '#00ff00'
//! ```
//!
//! The window defaults to 400x300 at (100,100) and the process stays alive
//! until killed. It prints `ready` once the window is mapped.
//!
//! ```text
//! cargo run --example x11_test_window -- '#00ff00'
//! cargo run --example x11_test_window -- '#00ff00' --rect=0,0,1280,720
//! ```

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
    let mut colour = String::from("#00ff00");
    let mut geometry = (X, Y, WIDTH, HEIGHT);

    for arg in std::env::args().skip(1) {
        if let Some(value) = arg.strip_prefix("--rect=") {
            geometry = parse_geometry(value)?;
        } else if arg.starts_with('-') {
            bail!("unknown option {arg:?}");
        } else {
            colour = arg;
        }
    }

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
        geometry.0,
        geometry.1,
        geometry.2,
        geometry.3,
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
        "ready: {}x{} at ({},{}) colour {}",
        geometry.2,
        geometry.3,
        geometry.0,
        geometry.1,
        format_colour(red, green, blue)
    );

    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn parse_geometry(value: &str) -> Result<(i16, i16, u16, u16)> {
    let parts: Vec<&str> = value.split(',').collect();
    if parts.len() != 4 {
        bail!("--rect expects X,Y,W,H, got {value:?}");
    }

    let number = |index: usize, name: &str| -> Result<i32> {
        parts[index]
            .trim()
            .parse::<i32>()
            .with_context(|| format!("--rect {name}"))
    };

    Ok((
        i16::try_from(number(0, "x")?).context("--rect x is out of range")?,
        i16::try_from(number(1, "y")?).context("--rect y is out of range")?,
        u16::try_from(number(2, "width")?).context("--rect width is out of range")?,
        u16::try_from(number(3, "height")?).context("--rect height is out of range")?,
    ))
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
