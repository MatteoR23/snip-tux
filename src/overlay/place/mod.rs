//! Where the canvas window lives.
//!
//! The canvas only knows that it needs a window covering `bounds` and that some
//! pointer position helps anchor the mode bar. Everything else is the host's
//! job: on X11 the window is override-redirect and moved with `ConfigureWindow`
//! because GTK4 cannot position a toplevel; on Wayland the same window is made
//! fullscreen over the frozen capture.

use std::rc::Rc;

use gtk4::Window;

use crate::display::Rect;

#[cfg(feature = "x11")]
pub mod x11;

/// A fullscreen toplevel, used on Wayland when layer-shell is unavailable.
pub mod fullscreen;

/// `wlr-layer-shell`, available on KWin and wlroots compositors.
#[cfg(feature = "wayland")]
pub mod layer_shell;

/// The window host the canvas runs on.
pub trait Placement {
    /// Pointer position in desktop coordinates, when it can be read cheaply.
    fn pointer(&self) -> Option<(i32, i32)>;

    /// Take ownership of the window before it is presented.
    fn attach(&self, window: &Window, bounds: Rect);

    /// Attach a per-output Wayland window to a specific monitor when available.
    fn attach_output(&self, window: &Window, bounds: Rect, _monitor: Option<&gdk4::Monitor>) {
        self.attach(window, bounds);
    }

    /// Register what to do when the backend itself sees Escape.
    ///
    /// X11 grabs the key on the root window and reports it on its own
    /// connection, so the key reaches the backend even when the window manager
    /// does not focus the override-redirect canvas.
    fn set_cancel(&self, _cancel: Rc<dyn Fn()>) {}

    /// A short name for logs and diagnostics.
    fn name(&self) -> &'static str;
}
