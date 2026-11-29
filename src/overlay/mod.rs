//! Selection overlay.
//!
//! X11 uses one canvas covering the virtual desktop. Wayland uses one
//! layer-shell surface per output. The selection state machine and rendering
//! are shared; only the host window differs.

/// Capture mode currently shown by the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    Rectangle,
    Window,
    Fullscreen,
    Freeform,
}
