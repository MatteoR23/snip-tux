//! Full-desktop selection canvas on X11.
//!
//! The canvas is one undecorated window covering the virtual desktop, painted
//! with the frozen capture. It is made override-redirect and configured
//! directly through X11 because GTK4 cannot position a toplevel, and because
//! `present()` clamps a window to the workarea of one monitor (measured on
//! XFCE in Phase 0, see `docs/architecture.md`).
//!
//! The interaction mirrors the Windows 11 Snipping Tool: the capture starts
//! immediately and a floating bar over the desktop switches between rectangle,
//! window, fullscreen and freeform without reopening anything. The state
//! machine lives in [`super::state`]; this module is the host.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use gtk4::prelude::*;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt as _, InputFocus, StackMode,
};

use super::state::{Confirmed, Selection, SelectionMode};
use crate::capture::{Frame, compose_canvas};
use crate::display::{Rect, virtual_bounds};
use crate::ui;
use crate::windows::WindowInfo;

/// What the user did.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Selected(Confirmed),
    Cancelled,
}

/// Accent used for the selection border, the same blue as Snipping Tool.
const ACCENT: (f64, f64, f64) = (0.0, 0.471, 0.831);

/// Show the canvas and block until the user selects or cancels.
///
/// This runs a nested main loop on purpose: capture is a short interaction that
/// must finish before the editor exists, and returning an outcome keeps the
/// calling code linear. The loop uses the same `glib` context as the
/// application.
pub fn select(
    initial: SelectionMode,
    frames: &[Frame],
    candidates: &[WindowInfo],
) -> Result<Outcome> {
    let outputs: Vec<_> = frames.iter().map(|frame| frame.output.clone()).collect();
    let bounds = virtual_bounds(&outputs).context("nothing to capture: no outputs")?;

    ensure_gtk()?;

    let canvas = compose_canvas(frames, bounds);
    let texture = gdk4::MemoryTexture::new(
        canvas.width() as i32,
        canvas.height() as i32,
        gdk4::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from(canvas.as_raw().as_slice()),
        canvas.width() as usize * 4,
    );

    let picture = gtk4::Picture::for_paintable(&texture);
    picture.set_content_fit(gtk4::ContentFit::Fill);

    // One connection for both the pointer query and the placement below.
    let x11 = match x11rb::connect(None) {
        Ok((connection, screen)) => {
            let root = connection.setup().roots[screen].root;
            let pointer = connection
                .query_pointer(root)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .map(|reply| (i32::from(reply.root_x), i32::from(reply.root_y)));

            Some((Rc::new(connection), pointer))
        }
        Err(error) => {
            tracing::warn!("no X connection for placement: {error}");
            None
        }
    };

    let anchor = super::anchor_output(
        &outputs,
        x11.as_ref().and_then(|(_, pointer)| *pointer),
        bounds,
    );

    let mode = Rc::new(Cell::new(initial));
    let state = Rc::new(RefCell::new(Selection::new(initial)));
    let hover: Rc<RefCell<Option<WindowInfo>>> = Rc::new(RefCell::new(None));
    let candidates: Rc<Vec<WindowInfo>> = Rc::new(candidates.to_vec());

    let area = gtk4::DrawingArea::new();
    area.set_hexpand(true);
    area.set_vexpand(true);
    area.set_cursor_from_name(Some("crosshair"));

    let label = gtk4::Label::new(None);
    label.add_css_class(ui::OVERLAY_LABEL_CLASS);
    label.set_halign(gtk4::Align::Start);
    label.set_valign(gtk4::Align::Start);
    label.set_margin_start(14);
    label.set_margin_top(14);

    let overlay = gtk4::Overlay::new();
    overlay.set_child(Some(&picture));
    overlay.add_overlay(&area);
    overlay.add_overlay(&label);

    let window = gtk4::Window::builder()
        .decorated(false)
        .default_width(bounds.width as i32)
        .default_height(bounds.height as i32)
        .child(&overlay)
        .build();

    // --- drawing -----------------------------------------------------
    area.set_draw_func({
        let state = Rc::clone(&state);
        let hover = Rc::clone(&hover);
        let mode = Rc::clone(&mode);
        move |_, cr, width, height| {
            let state = state.borrow();
            let mode = mode.get();
            let (canvas_width, canvas_height) = (f64::from(width), f64::from(height));

            let hovered = hover.borrow().clone();
            let highlight = match mode {
                SelectionMode::Window => hovered.as_ref().map(|window| {
                    Rect::new(
                        window.rect.x - bounds.x,
                        window.rect.y - bounds.y,
                        window.rect.width,
                        window.rect.height,
                    )
                }),
                SelectionMode::Fullscreen => Some(Rect::new(0, 0, width as u32, height as u32)),
                _ => state.rect(),
            };

            // Even-odd: the canvas plus the selection means "everything except
            // the selection" in one path, and it works for rectangles and
            // freeform paths alike.
            cr.set_fill_rule(gtk4::cairo::FillRule::EvenOdd);
            cr.rectangle(0.0, 0.0, canvas_width, canvas_height);

            if let Some(rect) = highlight {
                let (x, y) = (f64::from(rect.x), f64::from(rect.y));
                let (w, h) = (f64::from(rect.width), f64::from(rect.height));

                if mode == SelectionMode::Freeform {
                    for (index, (px, py)) in state.path().iter().enumerate() {
                        let (px, py) = (f64::from(*px), f64::from(*py));
                        if index == 0 {
                            cr.move_to(px, py);
                        } else {
                            cr.line_to(px, py);
                        }
                    }
                    cr.close_path();
                } else {
                    cr.rectangle(x, y, w, h);
                }
            }

            cr.set_source_rgba(0.0, 0.0, 0.0, 0.42);
            let _ = cr.fill();

            // Accent outline so the selected pixels read as "active".
            if let Some(rect) = highlight {
                let (r, g, b) = ACCENT;
                cr.set_source_rgba(r, g, b, 1.0);
                cr.set_line_width(1.5);
                cr.rectangle(
                    f64::from(rect.x) + 0.75,
                    f64::from(rect.y) + 0.75,
                    f64::from(rect.width) - 1.5,
                    f64::from(rect.height) - 1.5,
                );
                let _ = cr.stroke();

                // Handles on the corners, like a crop box.
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
                cr.set_line_width(1.0);
                for (hx, hy) in [
                    (f64::from(rect.x), f64::from(rect.y)),
                    (
                        f64::from(rect.x + rect.width as i32) - 5.0,
                        f64::from(rect.y),
                    ),
                    (
                        f64::from(rect.x),
                        f64::from(rect.y + rect.height as i32) - 5.0,
                    ),
                    (
                        f64::from(rect.x + rect.width as i32) - 5.0,
                        f64::from(rect.y + rect.height as i32) - 5.0,
                    ),
                ] {
                    cr.rectangle(hx, hy, 5.0, 5.0);
                }
                let _ = cr.fill();
            }
        }
    });

    // --- label -------------------------------------------------------
    let update_label = {
        let label = label.clone();
        let state = Rc::clone(&state);
        let hover = Rc::clone(&hover);
        let mode = Rc::clone(&mode);
        let candidates = Rc::clone(&candidates);
        move || {
            let mode_now = mode.get();
            let state = state.borrow();

            match mode_now {
                SelectionMode::Window if candidates.is_empty() => {
                    label.set_text("No capturable windows\nthis desktop does not expose EWMH");
                    label.set_margin_start(14);
                    label.set_margin_top(14);
                }
                SelectionMode::Window => match hover.borrow().as_ref() {
                    Some(window) => {
                        let title = if window.title.is_empty() {
                            window.class.clone()
                        } else {
                            window.title.clone()
                        };
                        label.set_text(&format!(
                            "{} × {}\n{}",
                            window.rect.width, window.rect.height, title
                        ));
                        label.set_margin_start((window.rect.x - bounds.x).max(0) + 14);
                        label.set_margin_top((window.rect.y - bounds.y).max(0) + 14);
                    }
                    None => {
                        label.set_text("Click a window · Esc to cancel");
                        label.set_margin_start(14);
                        label.set_margin_top(14);
                    }
                },
                SelectionMode::Fullscreen => {
                    label.set_text(&format!(
                        "{} × {} · fullscreen",
                        bounds.width, bounds.height
                    ));
                    label.set_margin_start(14);
                    label.set_margin_top(14);
                }
                SelectionMode::Freeform => match state.rect() {
                    Some(rect) => {
                        label.set_text(&format!("{} × {}", rect.width, rect.height));
                        label.set_margin_start(rect.x.max(0) + 14);
                        label.set_margin_top(rect.y.max(0) + 14);
                    }
                    None => {
                        label.set_text("Draw a shape · Esc to cancel");
                        label.set_margin_start(14);
                        label.set_margin_top(14);
                    }
                },
                SelectionMode::Rectangle => match state.rect() {
                    Some(rect) => {
                        label.set_text(&format!("{} × {}", rect.width, rect.height));
                        label.set_margin_start(rect.x.max(0) + 14);
                        label.set_margin_top(rect.y.max(0) + 14);
                    }
                    None => {
                        label.set_text("Drag to select · Esc to cancel");
                        label.set_margin_start(14);
                        label.set_margin_top(14);
                    }
                },
            }
        }
    };
    update_label();

    // The outcome, filled by whichever callback finishes the interaction.
    let outcome: Rc<RefCell<Option<Outcome>>> = Rc::new(RefCell::new(None));
    let main_loop = glib::MainLoop::new(None, false);

    let finish = {
        let main_loop = main_loop.clone();
        let outcome = Rc::clone(&outcome);
        let window = window.clone();
        move |result: Outcome| {
            *outcome.borrow_mut() = Some(result);
            window.close();
            // `close()` alone is not enough when a WM exists: without an
            // explicit quit the process hangs in the nested loop (Phase 0).
            main_loop.quit();
        }
    };

    // --- mode bar ----------------------------------------------------
    let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
    bar.add_css_class(ui::MODE_BAR_CLASS);
    bar.set_valign(gtk4::Align::Start);
    bar.set_margin_top(14);

    let mut first: Option<gtk4::ToggleButton> = None;
    for candidate in [
        SelectionMode::Rectangle,
        SelectionMode::Window,
        SelectionMode::Fullscreen,
        SelectionMode::Freeform,
    ] {
        let button = ui::icon_toggle(ui::mode_icon(candidate), ui::mode_label(candidate));
        button.set_active(candidate == initial);

        match &first {
            Some(first) => button.set_group(Some(first)),
            None => first = Some(button.clone()),
        }

        button.connect_toggled({
            let state = Rc::clone(&state);
            let hover = Rc::clone(&hover);
            let mode = Rc::clone(&mode);
            let area = area.clone();
            let update_label = update_label.clone();
            move |button| {
                if !button.is_active() {
                    return;
                }

                mode.set(candidate);
                // Switching mode starts a new selection: leftovers from the
                // previous one would be confusing, and a stale path could be
                // applied to the wrong rectangle.
                *state.borrow_mut() = Selection::new(candidate);
                *hover.borrow_mut() = None;

                area.set_cursor_from_name(match candidate {
                    SelectionMode::Window => None,
                    _ => Some("crosshair"),
                });

                area.queue_draw();
                update_label();
            }
        });

        bar.append(&button);
    }

    bar.append(&gtk4::Separator::new(gtk4::Orientation::Vertical));

    let cancel = ui::icon_button(crate::ui::icons::Icon::Close, "Cancel (Esc)");
    cancel.connect_clicked({
        let state = Rc::clone(&state);
        let finish = finish.clone();
        move |_| {
            state.borrow_mut().cancel();
            finish(Outcome::Cancelled);
        }
    });
    bar.append(&cancel);

    // Centre the bar on the anchored output, not on the whole canvas: on two
    // side-by-side monitors the canvas centre is the bezel.
    let (_, natural, _, _) = bar.measure(gtk4::Orientation::Horizontal, -1);
    if natural > 0 {
        let anchor_left = anchor.x - bounds.x;
        let centred = anchor_left + (anchor.width as i32 - natural) / 2;
        bar.set_halign(gtk4::Align::Start);
        bar.set_margin_start(centred.max(anchor_left + 8).max(8));
    } else {
        // Not measurable yet: centring is still correct on a single output.
        bar.set_halign(gtk4::Align::Center);
    }

    overlay.add_overlay(&bar);

    // --- pointer -----------------------------------------------------
    // GestureDrag reports offsets relative to the press point, while the state
    // machine works in absolute canvas coordinates.
    let press = Rc::new(Cell::new((0.0f64, 0.0f64)));

    let drag = gtk4::GestureDrag::new();
    drag.connect_drag_begin({
        let state = Rc::clone(&state);
        let area = area.clone();
        let press = Rc::clone(&press);
        let mode = Rc::clone(&mode);
        move |_, x, y| {
            if !matches!(
                mode.get(),
                SelectionMode::Rectangle | SelectionMode::Freeform
            ) {
                return;
            }

            press.set((x, y));
            state
                .borrow_mut()
                .begin((x.round() as i32, y.round() as i32));
            area.queue_draw();
        }
    });
    drag.connect_drag_update({
        let state = Rc::clone(&state);
        let area = area.clone();
        let update_label = update_label.clone();
        let press = Rc::clone(&press);
        let mode = Rc::clone(&mode);
        move |_, offset_x, offset_y| {
            if !matches!(
                mode.get(),
                SelectionMode::Rectangle | SelectionMode::Freeform
            ) {
                return;
            }

            let (start_x, start_y) = press.get();
            let absolute = (
                (start_x + offset_x).round() as i32,
                (start_y + offset_y).round() as i32,
            );
            state.borrow_mut().update(absolute);
            area.queue_draw();
            update_label();
        }
    });
    drag.connect_drag_end({
        let state = Rc::clone(&state);
        let area = area.clone();
        let update_label = update_label.clone();
        let finish = finish.clone();
        let press = Rc::clone(&press);
        let mode = Rc::clone(&mode);
        move |_, offset_x, offset_y| {
            if !matches!(
                mode.get(),
                SelectionMode::Rectangle | SelectionMode::Freeform
            ) {
                return;
            }

            let (start_x, start_y) = press.get();
            let absolute = (
                (start_x + offset_x).round() as i32,
                (start_y + offset_y).round() as i32,
            );

            let confirmed = state.borrow_mut().finish(absolute);
            area.queue_draw();
            update_label();

            if let Some(confirmed) = confirmed {
                finish(Outcome::Selected(translate(confirmed, bounds)));
            }
        }
    });
    area.add_controller(drag);

    let motion = gtk4::EventControllerMotion::new();
    motion.connect_motion({
        let hover = Rc::clone(&hover);
        let area = area.clone();
        let update_label = update_label.clone();
        let mode = Rc::clone(&mode);
        move |_, x, y| {
            if mode.get() != SelectionMode::Window {
                return;
            }

            let point = (x.round() as i32 + bounds.x, y.round() as i32 + bounds.y);
            let found = candidates
                .iter()
                .rev()
                .find(|window| window.rect.contains(point))
                .cloned();

            let changed = hover.borrow().as_ref().map(|window| window.rect)
                != found.as_ref().map(|window| window.rect);
            *hover.borrow_mut() = found;

            if changed {
                area.queue_draw();
                update_label();
            }
        }
    });
    area.add_controller(motion);

    let click = gtk4::GestureClick::new();
    click.connect_pressed({
        let finish = finish.clone();
        let hover = Rc::clone(&hover);
        let mode = Rc::clone(&mode);
        move |_, _, _, _| match mode.get() {
            SelectionMode::Window => {
                if let Some(window) = hover.borrow().clone() {
                    finish(Outcome::Selected(Confirmed {
                        rect: window.rect,
                        path: None,
                    }));
                }
            }
            SelectionMode::Fullscreen => finish(Outcome::Selected(Confirmed {
                rect: bounds,
                path: None,
            })),
            _ => {}
        }
    });
    area.add_controller(click);

    // --- keys --------------------------------------------------------
    let keys = gtk4::EventControllerKey::new();
    keys.connect_key_pressed({
        let state = Rc::clone(&state);
        let finish = finish.clone();
        move |_, key, _, _| {
            if key == gdk4::Key::Escape {
                state.borrow_mut().cancel();
                finish(Outcome::Cancelled);
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }
    });
    window.add_controller(keys);

    // Losing the window must not leave the caller blocked forever.
    window.connect_destroy({
        let outcome = Rc::clone(&outcome);
        let main_loop = main_loop.clone();
        let state = Rc::clone(&state);
        move |_| {
            if outcome.borrow().is_none() {
                state.borrow_mut().cancel();
                *outcome.borrow_mut() = Some(Outcome::Cancelled);
            }
            main_loop.quit();
        }
    });

    // --- X11 placement ------------------------------------------------
    let connection = x11.as_ref().map(|(connection, _)| Rc::clone(connection));

    let width = bounds.width as i32;
    let height = bounds.height as i32;

    if let Some(connection) = connection.clone() {
        window.connect_realize({
            let connection = Rc::clone(&connection);
            move |window| {
                let Some(xid) = xid_of(window) else {
                    tracing::warn!("the canvas window has no X11 surface after realize");
                    return;
                };

                let result: Result<(), x11rb::errors::ConnectionError> = (|| {
                    connection.change_window_attributes(
                        xid,
                        &ChangeWindowAttributesAux::new().override_redirect(1),
                    )?;
                    connection.set_input_focus(InputFocus::PARENT, xid, 0u32)?;
                    connection.flush()?;
                    Ok(())
                })();

                if let Err(error) = result {
                    tracing::warn!("could not make the canvas override-redirect: {error}");
                }

                force_geometry(&connection, xid, width, height);
            }
        });
    }

    window.connect_map({
        let connection = connection.clone();
        move |window| {
            let Some(connection) = connection.clone() else {
                return;
            };

            // Once immediately, for the first frame, and once after GTK and the
            // window manager have had their say.
            let early = window.clone();
            let early_connection = Rc::clone(&connection);
            glib::timeout_add_local_once(Duration::from_millis(50), move || {
                if let Some(xid) = xid_of(&early) {
                    force_geometry(&early_connection, xid, width, height);
                }
            });

            let late = window.clone();
            let late_connection = Rc::clone(&connection);
            glib::timeout_add_local_once(Duration::from_millis(300), move || {
                if let Some(xid) = xid_of(&late) {
                    force_geometry(&late_connection, xid, width, height);
                }
            });
        }
    });

    window.present();
    main_loop.run();

    let outcome = outcome.borrow_mut().take();
    match outcome {
        Some(result) => Ok(result),
        None => {
            // The loop ended without a callback: treat it as a cancel so the
            // caller never receives an ambiguous result.
            Ok(Outcome::Cancelled)
        }
    }
}

/// Move a confirmed selection from canvas coordinates to desktop coordinates.
fn translate(confirmed: Confirmed, bounds: Rect) -> Confirmed {
    let rect = Rect::new(
        confirmed.rect.x + bounds.x,
        confirmed.rect.y + bounds.y,
        confirmed.rect.width,
        confirmed.rect.height,
    );

    let path = confirmed.path.map(|path| {
        path.into_iter()
            .map(|(x, y)| (x + bounds.x, y + bounds.y))
            .collect()
    });

    Confirmed { rect, path }
}

fn ensure_gtk() -> Result<()> {
    if gtk4::is_initialized() {
        return Ok(());
    }

    gtk4::init().context("initialising GTK")?;
    Ok(())
}

/// The X11 window id behind a GTK window.
fn xid_of(window: &gtk4::Window) -> Option<u32> {
    let surface = window.surface()?;
    let x11_surface = surface.downcast_ref::<gdk4_x11::X11Surface>()?;
    // gdk4-x11 exposes the id as u64; the X11 protocol uses u32.
    Some(x11_surface.xid() as u32)
}

/// Place the canvas over the whole virtual desktop and keep it on top.
fn force_geometry(
    connection: &x11rb::rust_connection::RustConnection,
    xid: u32,
    width: i32,
    height: i32,
) {
    let result: Result<(), x11rb::errors::ConnectionError> = (|| {
        connection.configure_window(
            xid,
            &ConfigureWindowAux::new()
                .x(0)
                .y(0)
                .width(width as u32)
                .height(height as u32)
                .stack_mode(StackMode::ABOVE),
        )?;
        connection.flush()?;
        Ok(())
    })();

    if let Err(error) = result {
        tracing::warn!("could not size the canvas: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_is_translated_to_desktop_coordinates() {
        let bounds = Rect::new(0, 0, 1920, 1080);
        let confirmed = Confirmed {
            rect: Rect::new(100, 200, 300, 400),
            path: None,
        };

        assert_eq!(
            translate(confirmed, bounds).rect,
            Rect::new(100, 200, 300, 400)
        );
    }

    #[test]
    fn a_path_is_translated_with_its_selection() {
        let bounds = Rect::new(1920, 0, 1920, 1080);
        let confirmed = Confirmed {
            rect: Rect::new(10, 20, 30, 40),
            path: Some(vec![(10, 20), (40, 20), (40, 60)]),
        };

        let translated = translate(confirmed, bounds);
        assert_eq!(translated.rect, Rect::new(1930, 20, 30, 40));
        assert_eq!(
            translated.path.unwrap(),
            vec![(1930, 20), (1960, 20), (1960, 60)]
        );
    }
}
