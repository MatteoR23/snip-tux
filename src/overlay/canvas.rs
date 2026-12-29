//! The selection canvas: state, drawing, and input.
//!
//! This module knows nothing about X11. It builds an undecorated window with
//! the frozen capture, the dimming layer, the mode bar and the gestures, and
//! asks a [`Placement`] to put that window on the desktop. X11 tiles one window
//! over the virtual desktop; the Wayland path makes the same window fullscreen
//! over the frozen capture.
//!
//! The capture starts immediately and a floating bar over the desktop switches
//! between rectangle, window, fullscreen and freeform without reopening
//! anything. The state machine lives in [`super::state`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use gtk4::prelude::*;

use super::CancelToken;
use super::place::Placement;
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

/// Accent used for the selection border.
const ACCENT: (f64, f64, f64) = (0.0, 0.471, 0.831);

/// Show the canvas over `frames` and block until the user selects or cancels.
///
/// This runs a nested main loop on purpose: capture is a short interaction that
/// must finish before the editor exists, and returning an outcome keeps the
/// calling code linear. The loop uses the same `glib` context as the
/// application.
pub fn select(
    initial: SelectionMode,
    frames: &[Frame],
    candidates: &[WindowInfo],
    placement: &dyn Placement,
    cancel: &CancelToken,
) -> Result<Outcome> {
    if cancel.is_cancelled() {
        return Ok(Outcome::Cancelled);
    }

    let outputs: Vec<_> = frames.iter().map(|frame| frame.output.clone()).collect();
    let bounds = virtual_bounds(&outputs).context("nothing to capture: no outputs")?;

    // Harness hook: a selection in desktop coordinates, applied after the
    // overlay maps. Never set in normal use; the window still goes through the
    // real placement and drawing path.
    let test_selection = std::env::var("SNIP_TUX_TEST_SELECTION")
        .ok()
        .and_then(|value| {
            let parsed = parse_test_selection(&value);
            if parsed.is_none() {
                tracing::warn!("invalid SNIP_TUX_TEST_SELECTION: {value}");
            }
            parsed
        });

    let canvas = compose_canvas(frames, bounds);
    let (canvas_width, canvas_height) = canvas.dimensions();
    let texture = gdk4::MemoryTexture::new(
        canvas_width as i32,
        canvas_height as i32,
        gdk4::MemoryFormat::R8g8b8a8,
        // Hand the buffer to GDK instead of copying it a second time.
        &glib::Bytes::from_owned(canvas.into_raw()),
        canvas_width as usize * 4,
    );

    let picture = gtk4::Picture::for_paintable(&texture);
    picture.set_content_fit(gtk4::ContentFit::Fill);

    let anchor = super::anchor_output(&outputs, placement.pointer(), bounds);

    let mode = Rc::new(Cell::new(initial));
    let state = Rc::new(RefCell::new(Selection::new(initial)));
    let hover: Rc<RefCell<Option<WindowInfo>>> = Rc::new(RefCell::new(None));
    let candidates: Rc<Vec<WindowInfo>> = Rc::new(candidates.to_vec());

    let area = gtk4::DrawingArea::new();
    area.set_hexpand(true);
    area.set_vexpand(true);
    area.set_focusable(true);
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

    // The callbacks that finish the interaction are registered on widgets the
    // window owns. Holding the window strongly here would make window → widget →
    // callback → window a reference cycle, so the closed window could never be
    // finalized and would keep the frozen canvas alive.
    let finish = {
        let main_loop = main_loop.clone();
        let outcome = Rc::clone(&outcome);
        let window = window.downgrade();
        move |result: Outcome| {
            *outcome.borrow_mut() = Some(result);
            if let Some(window) = window.upgrade() {
                window.close();
            }
            // `close()` alone is not enough when a WM exists: without an
            // explicit quit the process hangs in the nested loop (Phase 0).
            main_loop.quit();
        }
    };

    // A backend-level cancel (the X11 Escape grab) must use the same path as
    // the key controller: cancel the state and finish the nested loop.
    {
        let state = Rc::clone(&state);
        let finish = finish.clone();
        placement.set_cancel(Rc::new(move || {
            state.borrow_mut().cancel();
            finish(Outcome::Cancelled);
        }));
    }

    // A second activation from the application cancels the overlay through the
    // same outcome path, so the caller can discard the frozen frames and start
    // a fresh capture.
    {
        let state = Rc::clone(&state);
        let finish = finish.clone();
        cancel.on_cancel(Rc::new(move || {
            state.borrow_mut().cancel();
            finish(Outcome::Cancelled);
        }));
    }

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
        let area = area.downgrade();
        let press = Rc::clone(&press);
        let mode = Rc::clone(&mode);
        move |_, x, y| {
            if !matches!(
                mode.get(),
                SelectionMode::Rectangle | SelectionMode::Freeform
            ) {
                return;
            }
            let Some(area) = area.upgrade() else {
                return;
            };

            press.set((x, y));
            state
                .borrow_mut()
                .begin((x.round() as i32, y.round() as i32));
            area.queue_draw();
        }
    });
    drag.connect_drag_update({
        let state = Rc::clone(&state);
        let area = area.downgrade();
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
            let Some(area) = area.upgrade() else {
                return;
            };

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
        let area = area.downgrade();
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
            let Some(area) = area.upgrade() else {
                return;
            };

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
        let area = area.downgrade();
        let update_label = update_label.clone();
        let mode = Rc::clone(&mode);
        move |_, x, y| {
            if mode.get() != SelectionMode::Window {
                return;
            }
            let Some(area) = area.upgrade() else {
                return;
            };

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
            tracing::debug!(?key, "overlay key pressed");
            if key == gdk4::Key::Escape {
                state.borrow_mut().cancel();
                finish(Outcome::Cancelled);
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }
    });
    // Key events are delivered to the focus widget, not to the toplevel: the
    // controller must live on the canvas and the canvas must own the focus.
    area.add_controller(keys);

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

    // --- placement ----------------------------------------------------
    placement.attach(&window, bounds);
    window.present();
    area.grab_focus();

    if let Some(rect) = test_selection {
        let finish = finish.clone();
        glib::timeout_add_local_once(Duration::from_millis(600), move || {
            finish(Outcome::Selected(Confirmed { rect, path: None }));
        });
    }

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

/// Parse `x,y,width,height` for the harness-only selection hook.
fn parse_test_selection(value: &str) -> Option<Rect> {
    let mut parts = value.split(',').map(str::trim);
    let x = parts.next()?.parse().ok()?;
    let y = parts.next()?.parse().ok()?;
    let width: u32 = parts.next()?.parse().ok()?;
    let height: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || width == 0 || height == 0 {
        return None;
    }
    Some(Rect::new(x, y, width, height))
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
