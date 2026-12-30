//! Multi-output selection overlay for Wayland.
//!
//! Wayland gives every surface its own output and pointer focus; one window
//! cannot span two monitors. This module creates one independent canvas per
//! monitor, sharing only the final outcome and cancellation. A drag started on
//! one monitor stays there; whichever monitor confirms first closes the whole
//! session and returns a desktop-coordinate selection.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use gtk4::prelude::*;

use super::CancelToken;
use super::canvas::Outcome;
use super::place::Placement;
use super::state::{Confirmed, Selection, SelectionMode};
use crate::capture::{Frame, compose_canvas};
use crate::display::Rect;
use crate::ui;
use crate::windows::WindowInfo;

/// One monitor view: its own frozen frame and the window placement for it.
pub struct View<'a> {
    pub frame: &'a Frame,
    pub bounds: Rect,
    pub placement: &'a dyn Placement,
    pub monitor: Option<&'a gdk4::Monitor>,
}

const ACCENT: (f64, f64, f64) = (0.0, 0.471, 0.831);

pub fn select(
    initial: SelectionMode,
    views: &[View<'_>],
    candidates: &[WindowInfo],
    cancel: &CancelToken,
) -> Result<Outcome> {
    if views.is_empty() {
        return Ok(Outcome::Cancelled);
    }
    if cancel.is_cancelled() {
        return Ok(Outcome::Cancelled);
    }

    let outcome: Rc<RefCell<Option<Outcome>>> = Rc::new(RefCell::new(None));
    let main_loop = glib::MainLoop::new(None, false);
    let windows: Rc<RefCell<Vec<glib::WeakRef<gtk4::Window>>>> = Rc::new(RefCell::new(Vec::new()));

    let finish_shared: Rc<dyn Fn(Outcome)> = {
        let outcome = Rc::clone(&outcome);
        let main_loop = main_loop.clone();
        let windows = Rc::clone(&windows);
        Rc::new(move |result: Outcome| {
            if outcome.borrow().is_some() {
                return;
            }
            *outcome.borrow_mut() = Some(result);
            let open: Vec<_> = windows
                .borrow_mut()
                .drain(..)
                .filter_map(|window| window.upgrade())
                .collect();
            for window in open {
                window.close();
            }
            main_loop.quit();
        })
    };

    {
        let finish_shared = Rc::clone(&finish_shared);
        cancel.on_cancel(Rc::new(move || finish_shared(Outcome::Cancelled)));
    }

    for view in views {
        build_view(
            initial,
            view,
            candidates,
            Rc::clone(&outcome),
            main_loop.clone(),
            Rc::clone(&windows),
            Rc::clone(&finish_shared),
        );
    }

    // Harness hook: a selection in desktop coordinates, applied after the
    // overlay maps. Kept for single-monitor Wayland harnesses.
    if let Some(rect) = std::env::var("SNIP_TUX_TEST_SELECTION")
        .ok()
        .and_then(|value| parse_test_selection(&value))
    {
        let finish_shared = Rc::clone(&finish_shared);
        glib::timeout_add_local_once(Duration::from_millis(600), move || {
            finish_shared(Outcome::Selected(Confirmed { rect, path: None }));
        });
    }

    main_loop.run();

    let result = outcome.borrow_mut().take();
    Ok(result.unwrap_or(Outcome::Cancelled))
}

fn build_view(
    initial: SelectionMode,
    view: &View<'_>,
    candidates: &[WindowInfo],
    outcome: Rc<RefCell<Option<Outcome>>>,
    main_loop: glib::MainLoop,
    windows: Rc<RefCell<Vec<glib::WeakRef<gtk4::Window>>>>,
    finish_shared: Rc<dyn Fn(Outcome)>,
) {
    let bounds = view.bounds;
    let canvas = compose_canvas(std::slice::from_ref(view.frame), bounds);
    let (canvas_width, canvas_height) = canvas.dimensions();
    let texture = gdk4::MemoryTexture::new(
        canvas_width as i32,
        canvas_height as i32,
        gdk4::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(canvas.into_raw()),
        canvas_width as usize * 4,
    );

    let picture = gtk4::Picture::for_paintable(&texture);
    picture.set_content_fit(gtk4::ContentFit::Fill);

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
    windows.borrow_mut().push(window.downgrade());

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

    let finish = {
        let finish_shared = Rc::clone(&finish_shared);
        move |result: Outcome| {
            finish_shared(translate_outcome(result, bounds));
        }
    };

    {
        let state = Rc::clone(&state);
        let finish = finish.clone();
        view.placement.set_cancel(Rc::new(move || {
            state.borrow_mut().cancel();
            finish(Outcome::Cancelled);
        }));
    }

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

    let cancel_button = ui::icon_button(crate::ui::icons::Icon::Close, "Cancel (Esc)");
    cancel_button.connect_clicked({
        let state = Rc::clone(&state);
        let finish = finish.clone();
        move |_| {
            state.borrow_mut().cancel();
            finish(Outcome::Cancelled);
        }
    });
    bar.append(&cancel_button);

    let (_, natural, _, _) = bar.measure(gtk4::Orientation::Horizontal, -1);
    if natural > 0 {
        let centred = (bounds.width as i32 - natural) / 2;
        bar.set_halign(gtk4::Align::Start);
        bar.set_margin_start(centred.max(8));
    } else {
        bar.set_halign(gtk4::Align::Center);
    }

    overlay.add_overlay(&bar);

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
                finish(Outcome::Selected(confirmed));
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
    area.add_controller(keys);

    window.connect_destroy({
        let outcome = Rc::clone(&outcome);
        let main_loop = main_loop.clone();
        let finish_shared = Rc::clone(&finish_shared);
        move |_| {
            if outcome.borrow().is_none() {
                finish_shared(Outcome::Cancelled);
            } else {
                main_loop.quit();
            }
        }
    });

    // Keep the frozen canvas invisible while the compositor animates the
    // fullscreen transition; reveal it when the surface is in place.
    window.set_opacity(0.0);
    view.placement.attach_output(&window, bounds, view.monitor);
    window.present();
    area.grab_focus();
    {
        let reveal = window.downgrade();
        glib::timeout_add_local_once(Duration::from_millis(180), move || {
            if let Some(window) = reveal.upgrade() {
                window.set_opacity(1.0);
            }
        });
    }
}

fn translate_outcome(outcome: Outcome, bounds: Rect) -> Outcome {
    match outcome {
        Outcome::Selected(confirmed) => Outcome::Selected(Confirmed {
            rect: Rect::new(
                confirmed.rect.x + bounds.x,
                confirmed.rect.y + bounds.y,
                confirmed.rect.width,
                confirmed.rect.height,
            ),
            path: confirmed.path.map(|path| {
                path.into_iter()
                    .map(|(x, y)| (x + bounds.x, y + bounds.y))
                    .collect()
            }),
        }),
        Outcome::Cancelled => Outcome::Cancelled,
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_selection_is_translated_to_desktop_coordinates() {
        let bounds = Rect::new(1920, 0, 1920, 1080);
        let outcome = translate_outcome(
            Outcome::Selected(Confirmed {
                rect: Rect::new(100, 200, 300, 400),
                path: None,
            }),
            bounds,
        );
        let Outcome::Selected(confirmed) = outcome else {
            panic!("expected a selection");
        };
        assert_eq!(confirmed.rect, Rect::new(2020, 200, 300, 400));
    }

    #[test]
    fn a_freeform_path_is_translated_with_its_view() {
        let bounds = Rect::new(0, 1080, 1920, 1080);
        let outcome = translate_outcome(
            Outcome::Selected(Confirmed {
                rect: Rect::new(10, 20, 30, 40),
                path: Some(vec![(10, 20), (40, 20), (40, 60)]),
            }),
            bounds,
        );
        let Outcome::Selected(confirmed) = outcome else {
            panic!("expected a selection");
        };
        assert_eq!(confirmed.rect, Rect::new(10, 1100, 30, 40));
        assert_eq!(
            confirmed.path.unwrap(),
            vec![(10, 1100), (40, 1100), (40, 1140)]
        );
    }

    #[test]
    fn cancellation_stays_cancellation() {
        assert_eq!(
            translate_outcome(Outcome::Cancelled, Rect::new(1920, 0, 1920, 1080)),
            Outcome::Cancelled
        );
    }
}
