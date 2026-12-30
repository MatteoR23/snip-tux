//! Layer-shell placement for Wayland compositors that support it (KWin).
//!
//! The canvas becomes an overlay layer surface anchored to every edge of the
//! output, with exclusive keyboard focus. It sits above panels and windows and
//! receives the selection gestures without a focus fight.

use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use super::Placement;
use crate::display::Rect;

/// Wayland host based on `wlr-layer-shell`.
pub struct LayerShellPlacement;

impl Placement for LayerShellPlacement {
    fn pointer(&self) -> Option<(i32, i32)> {
        // No global pointer on Wayland; the compositor owns it.
        None
    }

    fn attach(&self, window: &gtk4::Window, bounds: Rect) {
        self.attach_output(window, bounds, None);
    }

    fn attach_output(&self, window: &gtk4::Window, _bounds: Rect, monitor: Option<&gdk4::Monitor>) {
        window.init_layer_shell();
        if let Some(monitor) = monitor {
            window.set_monitor(Some(monitor));
        }
        window.set_layer(Layer::Overlay);
        window.set_keyboard_mode(KeyboardMode::Exclusive);
        window.set_namespace(Some("snip-tux-overlay"));
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            window.set_anchor(edge, true);
        }
    }

    fn name(&self) -> &'static str {
        "layer-shell"
    }
}
