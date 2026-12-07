//! Where the canvas window lives.
//!
//! The canvas only knows that it needs a window covering `bounds` and that some
//! pointer position helps anchor the mode bar. Everything else is the host's
//! job: on X11 the window is override-redirect and moved with `ConfigureWindow`
//! because GTK4 cannot position a toplevel; on Wayland (G5) the same window is
//! made fullscreen over the frozen capture.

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

    /// A short name for logs and diagnostics.
    fn name(&self) -> &'static str;
}
