//! Window geometry providers used by window mode.
//!
//! X11 uses EWMH, wlroots compositors use their IPC, and KWin uses
//! `queryWindowInfo` plus `CaptureWindow`.

#[cfg(feature = "x11")]
pub mod x11;

use crate::display::Rect;

/// A capturable window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub title: String,
    pub class: String,
    pub rect: Rect,
}

/// Provides window geometry in logical coordinates.
pub trait WindowProvider {
    fn windows(&self) -> anyhow::Result<Vec<WindowInfo>>;
}
