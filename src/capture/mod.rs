//! Pixel sources.
//!
//! A backend returns one frame per output at native resolution. Capture must
//! happen before any overlay window is mapped, so the overlay never appears in
//! the captured frames.

use anyhow::Result;

use crate::display::Output;

#[cfg(feature = "x11")]
pub mod x11;

/// A captured output frame in RGBA8.
#[derive(Debug, Clone)]
pub struct Frame {
    pub output: Output,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A source of screen pixels.
pub trait PixelSource {
    fn capture_all(&mut self) -> Result<Vec<Frame>>;
}
