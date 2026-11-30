//! Full-desktop selection canvas on X11.
//!
//! The canvas is one undecorated window covering the virtual desktop, painted
//! with the frozen capture. It is made override-redirect and configured
//! directly through X11 because GTK4 cannot position a toplevel, and because
//! `present()` clamps a window to the workarea of one monitor (measured on
//! XFCE in Phase 0, see `docs/architecture.md`).
//!
//! The interaction lives in [`super::state`]; this module is the host: it maps
//! pointer and key events onto the state machine and draws it.

use std::cell::RefCell;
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
use crate::windows::WindowInfo;

/// What the user did.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Selected(Confirmed),
    Cancelled,
}

/// Show the canvas and block until the user selects or cancels.
///
/// This runs a nested main loop on purpose: capture is a short interaction that
/// must finish before the editor exists, and returning an outcome keeps the
/// calling code linear. The loop uses the same `glib` context as the
/// application.
pub fn select(mode: SelectionMode, frames: &[Frame], candidates: &[WindowInfo]) -> Result<Outcome> {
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

    // The state is in desktop logical coordinates: the canvas origin is added
    // when an outcome is produced.
    let state = Rc::new(RefCell::new(Selection::new(mode)));

    let area = gtk4::DrawingArea::new();
    area.set_hexpand(true);
    area.set_vexpand(true);

    let label = gtk4::Label::new(Some("drag to select, Esc to cancel"));
    label.add_css_class("overlay-size");
    label.set_halign(gtk4::Align::Start);
    label.set_valign(gtk4::Align::Start);
    label.set_margin_start(12);
    label.set_margin_top(12);

    // Window mode has no drag: the window under the pointer is highlighted and
    // a click confirms it.
    let hover: Rc<RefCell<Option<WindowInfo>>> = Rc::new(RefCell::new(None));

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
    let candidates: Rc<Vec<WindowInfo>> = Rc::new(candidates.to_vec());

    area.set_draw_func({
        let state = Rc::clone(&state);
        let hover = Rc::clone(&hover);
        move |_, cr, width, height| {
            let state = state.borrow();
            let (canvas_width, canvas_height) = (f64::from(width), f64::from(height));
            let hovered = hover.borrow().clone();

            // Even-odd: the canvas plus the selection means "everything except
            // the selection" in one path, and it works for rectangles and
            // freeform paths alike.
            cr.set_fill_rule(gtk4::cairo::FillRule::EvenOdd);
            cr.rectangle(0.0, 0.0, canvas_width, canvas_height);

            let highlight = if state.mode() == SelectionMode::Window {
                hovered.as_ref().map(|window| {
                    Rect::new(
                        window.rect.x - bounds.x,
                        window.rect.y - bounds.y,
                        window.rect.width,
                        window.rect.height,
                    )
                })
            } else {
                None
            };

            if let Some(rect) = highlight.or_else(|| state.rect()) {
                let (x, y) = (f64::from(rect.x), f64::from(rect.y));
                let (w, h) = (f64::from(rect.width), f64::from(rect.height));

                if state.mode() == SelectionMode::Freeform {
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

            cr.set_source_rgba(0.0, 0.0, 0.0, 0.45);
            let _ = cr.fill();

            // Outline so the selection stays visible on dark captures.
            if let Some(rect) = highlight.or_else(|| state.rect()) {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
                cr.set_line_width(1.0);
                cr.rectangle(
                    f64::from(rect.x) + 0.5,
                    f64::from(rect.y) + 0.5,
                    f64::from(rect.width) - 1.0,
                    f64::from(rect.height) - 1.0,
                );
                let _ = cr.stroke();
            }
        }
    });

    // --- label -------------------------------------------------------
    let update_label = {
        let label = label.clone();
        let state = Rc::clone(&state);
        let hover = Rc::clone(&hover);
        move || {
            let state = state.borrow();
            if state.mode() == SelectionMode::Window {
                match hover.borrow().as_ref() {
                    Some(window) => {
                        let rect = Rect::new(
                            window.rect.x - bounds.x,
                            window.rect.y - bounds.y,
                            window.rect.width,
                            window.rect.height,
                        );
                        label.set_text(&format!(
                            "{} x {}\n{}",
                            window.rect.width,
                            window.rect.height,
                            if window.title.is_empty() {
                                &window.class
                            } else {
                                &window.title
                            }
                        ));
                        label.set_margin_start(rect.x.max(0) + 12);
                        label.set_margin_top(rect.y.max(0) + 12);
                    }
                    None => {
                        label.set_text("click a window, Esc to cancel");
                        label.set_margin_start(12);
                        label.set_margin_top(12);
                    }
                }
                return;
            }
            match (state.label(), state.rect()) {
                (Some(text), Some(rect)) => {
                    label.set_text(&text);
                    label.set_margin_start(rect.x.max(0) + 12);
                    label.set_margin_top(rect.y.max(0) + 12);
                }
                _ => {
                    label.set_text(if state.mode() == SelectionMode::Freeform {
                        "drag a shape, Esc to cancel"
                    } else {
                        "drag to select, Esc to cancel"
                    });
                    label.set_margin_start(12);
                    label.set_margin_top(12);
                }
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

    // --- pointer -----------------------------------------------------
    // GestureDrag reports offsets relative to the press point, while the state
    // machine works in absolute canvas coordinates.
    let press = Rc::new(std::cell::Cell::new((0.0f64, 0.0f64)));

    let drag = gtk4::GestureDrag::new();
    drag.connect_drag_begin({
        let state = Rc::clone(&state);
        let area = area.clone();
        let press = Rc::clone(&press);
        move |_, x, y| {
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
        move |_, offset_x, offset_y| {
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
        move |_, offset_x, offset_y| {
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
    if mode == SelectionMode::Window {
        // Hover highlights the window under the pointer; a click confirms it.
        let motion = gtk4::EventControllerMotion::new();
        motion.connect_motion({
            let hover = Rc::clone(&hover);
            let area = area.clone();
            let update_label = update_label.clone();
            move |_, x, y| {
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
            let hover = Rc::clone(&hover);
            let finish = finish.clone();
            move |_, _, _, _| {
                if let Some(window) = hover.borrow().clone() {
                    finish(Outcome::Selected(Confirmed {
                        rect: window.rect,
                        path: None,
                    }));
                }
            }
        });
        area.add_controller(click);
    } else {
        area.add_controller(drag);
    }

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
    let connection = match x11rb::connect(None) {
        Ok((connection, _)) => Some(Rc::new(connection)),
        Err(error) => {
            tracing::warn!("no second X connection for canvas placement: {error}");
            None
        }
    };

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
