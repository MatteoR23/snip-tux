//! Selection overlay.
//!
//! X11 uses one canvas covering the virtual desktop. Wayland uses one
//! layer-shell surface per output. The selection state machine and rendering
//! are shared; only the host window differs.

pub mod mask;
pub mod state;

#[cfg(feature = "x11")]
pub mod x11;

pub use state::{Phase, Selection, SelectionMode};
