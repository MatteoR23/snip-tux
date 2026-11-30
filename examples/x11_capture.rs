//! Capture the X11 desktop, one PNG per output.
//!
//! This is a spike harness, not part of the release binary. It doubles as the
//! headless entry point used to check capture correctness under Xvfb.
//!
//! ```text
//! cargo run --example x11_capture -- /tmp/shots
//! cargo run --example x11_capture -- /tmp/shots --probe=640,360
//! ```
//!
//! Each output produces `<index>-<name>.png`. `--probe=X,Y` prints the colour
//! at that logical desktop coordinate as `#rrggbb`, so a shell script can
//! compare it against a known root background colour.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use snip_tux::capture::{Frame, PixelSource, x11::X11Source};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

struct Args {
    out_dir: PathBuf,
    probe: Option<(i32, i32)>,
}

fn parse_args() -> Result<Args> {
    let mut out_dir = std::env::temp_dir().join("snip-tux-capture");
    let mut probe = None;

    for arg in std::env::args().skip(1) {
        if let Some(value) = arg.strip_prefix("--probe=") {
            let (x, y) = value
                .split_once(',')
                .with_context(|| format!("--probe expects X,Y, got {value:?}"))?;
            probe = Some((
                x.trim().parse::<i32>().context("--probe x")?,
                y.trim().parse::<i32>().context("--probe y")?,
            ));
        } else if arg.starts_with('-') {
            bail!("unknown option {arg:?}");
        } else {
            out_dir = PathBuf::from(arg);
        }
    }

    Ok(Args { out_dir, probe })
}

fn run() -> Result<()> {
    let args = parse_args()?;

    std::fs::create_dir_all(&args.out_dir)
        .with_context(|| format!("creating {}", args.out_dir.display()))?;

    let mut source = X11Source::connect()?;
    let outputs = source.outputs()?;
    println!("outputs:");
    for output in &outputs {
        println!(
            "  {:<16} {:>5},{:<6} {:>5}x{:<5} primary={}",
            output.name,
            output.logical.x,
            output.logical.y,
            output.logical.width,
            output.logical.height,
            output.primary
        );
    }

    let frames = source.capture_all()?;
    for (index, frame) in frames.iter().enumerate() {
        let path = args
            .out_dir
            .join(format!("{index}-{}.png", frame.output.name));
        let image = image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba.clone())
            .context("frame buffer does not match its dimensions")?;
        image
            .save(&path)
            .with_context(|| format!("writing {}", path.display()))?;

        println!(
            "  captured {:<16} {}x{} -> {}",
            frame.output.name,
            frame.width,
            frame.height,
            path.display()
        );
    }

    if let Some(point) = args.probe {
        let (frame, local) = frame_at(&frames, point)
            .with_context(|| format!("no output covers the probe point {},{}", point.0, point.1))?;

        let offset = (local.1 as usize * frame.width as usize + local.0 as usize) * 4;
        let pixel = &frame.rgba[offset..offset + 3];
        println!("probe: #{:02x}{:02x}{:02x}", pixel[0], pixel[1], pixel[2]);
    }

    Ok(())
}

/// Find the frame covering a logical desktop point and return the pixel offset
/// inside it.
fn frame_at(frames: &[Frame], point: (i32, i32)) -> Option<(&Frame, (u32, u32))> {
    frames.iter().find_map(|frame| {
        if !frame.output.logical.contains(point) {
            return None;
        }

        Some((
            frame,
            (
                (point.0 - frame.output.logical.x) as u32,
                (point.1 - frame.output.logical.y) as u32,
            ),
        ))
    })
}
