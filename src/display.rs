//! Output layout and DPI math.
//!
//! This module is pure: no GTK, X11, or Wayland dependencies. The rest of the
//! application works in logical coordinates and converts to physical pixels per
//! output.

/// Rectangle in logical or physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Rotation sent by the display server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
}

/// One connected output.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub name: String,
    pub logical: Rect,
    pub scale: f64,
    pub transform: Transform,
    pub primary: bool,
}

// Layout and DPI tests land in Phase 0, step 6.
