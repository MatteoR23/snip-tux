//! Fullscreen placement for Wayland compositors without layer-shell (GNOME).
//!
//! The canvas window is a normal `xdg_toplevel` made fullscreen after the
//! frozen capture: the compositor puts it on one output, and the texture under
//! it is the frozen desktop. Nothing is drawn above a live desktop, so no
//! privileged protocol is needed.

use gtk4::prelude::*;

use super::Placement;
use crate::display::Rect;

/// Wayland host based on a fullscreen toplevel.
pub struct FullscreenPlacement;

impl Placement for FullscreenPlacement {
    fn pointer(&self) -> Option<(i32, i32)> {
        // A Wayland client cannot query the global pointer; the mode bar falls
        // back to the primary output.
        None
    }

    fn attach(&self, window: &gtk4::Window, _bounds: Rect) {
        self.attach_output(window, _bounds, None);
    }

    fn attach_output(&self, window: &gtk4::Window, _bounds: Rect, monitor: Option<&gdk4::Monitor>) {
        window.set_decorated(false);
        match monitor {
            Some(monitor) => window.fullscreen_on_monitor(monitor),
            None => window.fullscreen(),
        }
    }

    fn name(&self) -> &'static str {
        "fullscreen"
    }
}
