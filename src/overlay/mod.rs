//! Selection overlay.
//!
//! X11 uses one canvas covering the virtual desktop. Wayland uses one
//! fullscreen window over the frozen capture. The selection state machine and
//! rendering are shared; only the host window differs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::display::{Output, Rect};

pub mod canvas;
pub mod extension;
pub mod mask;
#[cfg(feature = "wayland")]
pub mod multi;
pub mod place;
pub mod state;

pub use canvas::Outcome;
pub use state::{Phase, Selection, SelectionMode};

/// The canvas callback invoked when a selection is cancelled from outside.
type CancelCallback = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

/// Cancellation handle for one selection session.
///
/// A second activation can arrive while the overlay's nested main loop is
/// running. The application calls [`CancelToken::cancel`] and the canvas
/// finishes with [`Outcome::Cancelled`], dropping its frozen frames instead of
/// stacking another overlay.
#[derive(Clone, Default)]
pub struct CancelToken {
    requested: Rc<Cell<bool>>,
    callback: CancelCallback,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_cancelled(&self) -> bool {
        self.requested.get()
    }

    /// Ask the active selection to stop. Calling it more than once is a no-op.
    pub fn cancel(&self) {
        if self.requested.replace(true) {
            return;
        }
        let callback = self.callback.borrow().clone();
        if let Some(callback) = callback {
            callback();
        }
    }

    /// Register the canvas callback. At most one selection runs at a time.
    pub fn on_cancel(&self, callback: Rc<dyn Fn()>) {
        if self.requested.get() {
            callback();
        } else {
            *self.callback.borrow_mut() = Some(callback);
        }
    }
}

/// Show the selection canvas and block until the user decides.
///
/// The state machine and the drawing live in [`canvas`]; this chooses the host:
/// layer-shell on Wayland compositors that support it (KWin), a fullscreen
/// toplevel on the others (GNOME), and the virtual-desktop window on X11.
pub fn select(
    initial: SelectionMode,
    frames: &[crate::capture::Frame],
    candidates: &[crate::windows::WindowInfo],
    cancel: &CancelToken,
) -> anyhow::Result<Outcome> {
    #[cfg(feature = "wayland")]
    {
        if crate::capture::is_wayland_session() {
            if frames.len() > 1 {
                let monitors = wayland_monitors();
                if gtk4_layer_shell::is_supported() {
                    return select_wayland_multi(
                        initial,
                        frames,
                        candidates,
                        cancel,
                        &place::layer_shell::LayerShellPlacement,
                        &monitors,
                    );
                }
                return select_wayland_multi(
                    initial,
                    frames,
                    candidates,
                    cancel,
                    &place::fullscreen::FullscreenPlacement,
                    &monitors,
                );
            }
            if gtk4_layer_shell::is_supported() {
                return canvas::select(
                    initial,
                    frames,
                    candidates,
                    &place::layer_shell::LayerShellPlacement,
                    cancel,
                );
            }
            return canvas::select(
                initial,
                frames,
                candidates,
                &place::fullscreen::FullscreenPlacement,
                cancel,
            );
        }
    }

    #[cfg(feature = "x11")]
    {
        canvas::select(
            initial,
            frames,
            candidates,
            &place::x11::X11Placement::connect(),
            cancel,
        )
    }

    #[cfg(not(feature = "x11"))]
    {
        canvas::select(
            initial,
            frames,
            candidates,
            &place::fullscreen::FullscreenPlacement,
            cancel,
        )
    }
}

/// Show the transparent overlay used above a GNOME Shell frozen stage.
pub fn select_extension(
    initial: SelectionMode,
    frames: &[crate::capture::Frame],
    candidates: &[crate::windows::WindowInfo],
    cancel: &CancelToken,
) -> anyhow::Result<Outcome> {
    #[cfg(feature = "wayland")]
    {
        let monitors = wayland_monitors();
        let views: Vec<multi::View<'_>> = frames
            .iter()
            .map(|frame| {
                let monitor = monitors
                    .iter()
                    .find(|(rect, _)| *rect == frame.output.logical)
                    .map(|(_, monitor)| monitor);
                multi::View {
                    frame,
                    bounds: frame.output.logical,
                    placement: &place::fullscreen::FullscreenPlacement,
                    monitor,
                }
            })
            .collect();
        extension::select(initial, &views, candidates, cancel)
    }
    #[cfg(not(feature = "wayland"))]
    {
        let _ = (initial, frames, candidates, cancel);
        anyhow::bail!("the GNOME extension overlay requires the wayland feature")
    }
}

#[cfg(feature = "wayland")]
fn wayland_monitors() -> Vec<(Rect, gdk4::Monitor)> {
    use gdk4::prelude::*;

    let Some(display) = gdk4::Display::default() else {
        return Vec::new();
    };
    let model = display.monitors();
    let mut monitors = Vec::new();
    for index in 0..model.n_items() {
        let Some(monitor) = model.item(index).and_downcast::<gdk4::Monitor>() else {
            continue;
        };
        if !monitor.is_valid() {
            continue;
        }
        let geometry = monitor.geometry();
        monitors.push((
            Rect::new(
                geometry.x(),
                geometry.y(),
                geometry.width().max(1) as u32,
                geometry.height().max(1) as u32,
            ),
            monitor,
        ));
    }
    monitors
}

#[cfg(feature = "wayland")]
fn select_wayland_multi(
    initial: SelectionMode,
    frames: &[crate::capture::Frame],
    candidates: &[crate::windows::WindowInfo],
    cancel: &CancelToken,
    placement: &dyn place::Placement,
    monitors: &[(Rect, gdk4::Monitor)],
) -> anyhow::Result<Outcome> {
    let views: Vec<multi::View<'_>> = frames
        .iter()
        .map(|frame| {
            let monitor = monitors
                .iter()
                .find(|(rect, _)| *rect == frame.output.logical)
                .map(|(_, monitor)| monitor);
            multi::View {
                frame,
                bounds: frame.output.logical,
                placement,
                monitor,
            }
        })
        .collect();
    multi::select(initial, &views, candidates, cancel)
}

/// The output the floating mode bar belongs to.
///
/// With two monitors side by side, the centre of the virtual desktop is the
/// bezel between them: a bar centred on the whole canvas ends up split across
/// the seam. Anchor it to the output under the pointer instead, which is where
/// the user is looking when the capture starts; fall back to the primary
/// output, then to the whole desktop.
pub fn anchor_output(outputs: &[Output], pointer: Option<(i32, i32)>, bounds: Rect) -> Rect {
    if let Some(point) = pointer {
        if let Some(output) = outputs.iter().find(|output| output.logical.contains(point)) {
            return output.logical;
        }
    }

    outputs
        .iter()
        .find(|output| output.primary)
        .map(|output| output.logical)
        .unwrap_or(bounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::Transform;

    fn output(name: &str, x: i32, primary: bool) -> Output {
        Output {
            name: name.to_owned(),
            logical: Rect::new(x, 0, 1920, 1080),
            scale: 1.0,
            transform: Transform::Normal,
            primary,
        }
    }

    #[test]
    fn the_bar_follows_the_pointer_across_monitors() {
        let outputs = vec![output("left", 0, true), output("right", 1920, false)];

        assert_eq!(
            anchor_output(&outputs, Some((300, 400)), Rect::new(0, 0, 3840, 1080)),
            Rect::new(0, 0, 1920, 1080)
        );
        assert_eq!(
            anchor_output(&outputs, Some((2500, 400)), Rect::new(0, 0, 3840, 1080)),
            Rect::new(1920, 0, 1920, 1080)
        );
    }

    #[test]
    fn without_a_pointer_the_primary_output_wins() {
        let outputs = vec![output("left", 0, false), output("right", 1920, true)];
        assert_eq!(
            anchor_output(&outputs, None, Rect::new(0, 0, 3840, 1080)),
            Rect::new(1920, 0, 1920, 1080)
        );
    }

    #[test]
    fn a_pointer_outside_the_layout_falls_back_to_the_primary() {
        let outputs = vec![output("left", 0, true), output("right", 1920, false)];
        assert_eq!(
            anchor_output(&outputs, Some((-50, -50)), Rect::new(0, 0, 3840, 1080)),
            Rect::new(0, 0, 1920, 1080)
        );
    }

    #[test]
    fn with_no_outputs_the_whole_desktop_is_the_anchor() {
        let bounds = Rect::new(0, 0, 3840, 1080);
        assert_eq!(anchor_output(&[], Some((10, 10)), bounds), bounds);
        assert_eq!(anchor_output(&[], None, bounds), bounds);
    }
}
