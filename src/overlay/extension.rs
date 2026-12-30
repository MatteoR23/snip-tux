//! Multi-output overlay used above a GNOME Shell freeze.
//!
//! The extension freezes the compositor stage and clones these windows above
//! it. Each window draws its own frozen frame plus the dimming, selection,
//! label and mode bar. The frame is painted by GTK instead of relying on a
//! transparent fullscreen window: GNOME/Mutter renders fullscreen Wayland
//! toplevels opaque, which would turn a transparent overlay black. Selection
//! state is shared in desktop coordinates so a drag can cross output
//! boundaries.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use gtk4::prelude::*;

use super::CancelToken;
use super::canvas::Outcome;
use super::multi::View;
use super::state::{Confirmed, Selection, SelectionMode};
use crate::capture::compose_canvas;
use crate::display::Rect;
use crate::ui;
use crate::windows::WindowInfo;

const ACCENT: (f64, f64, f64) = (0.0, 0.471, 0.831);

struct Shared {
    mode: Rc<Cell<SelectionMode>>,
    state: Rc<RefCell<Selection>>,
    candidates: Rc<Vec<WindowInfo>>,
    bounds: Rect,
    dragging: Rc<Cell<bool>>,
    refreshers: RefCell<Vec<Rc<dyn Fn()>>>,
}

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

    let bounds = views
        .iter()
        .map(|view| view.bounds)
        .filter(|bounds| !bounds.is_empty())
        .reduce(|left, right| left.union(&right));
    let Some(bounds) = bounds else {
        return Ok(Outcome::Cancelled);
    };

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

    let shared = Rc::new(Shared {
        mode: Rc::new(Cell::new(initial)),
        state: Rc::new(RefCell::new(Selection::new(initial).with_bounds(bounds))),
        candidates: Rc::new(candidates.to_vec()),
        bounds,
        dragging: Rc::new(Cell::new(false)),
        refreshers: RefCell::new(Vec::new()),
    });

    let refresh_all: Rc<dyn Fn()> = {
        let shared = Rc::clone(&shared);
        Rc::new(move || {
            let refreshers: Vec<_> = shared.refreshers.borrow().clone();
            for refresh in refreshers {
                refresh();
            }
        })
    };

    for view in views {
        build_view(
            view,
            Rc::clone(&shared),
            Rc::clone(&outcome),
            main_loop.clone(),
            Rc::clone(&windows),
            Rc::clone(&finish_shared),
            Rc::clone(&refresh_all),
        );
    }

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

#[allow(clippy::too_many_arguments)]
fn build_view(
    view: &View<'_>,
    shared: Rc<Shared>,
    outcome: Rc<RefCell<Option<Outcome>>>,
    main_loop: glib::MainLoop,
    windows: Rc<RefCell<Vec<glib::WeakRef<gtk4::Window>>>>,
    finish_shared: Rc<dyn Fn(Outcome)>,
    refresh_all: Rc<dyn Fn()>,
) {
    let bounds = view.bounds;
    let hover: Rc<RefCell<Option<WindowInfo>>> = Rc::new(RefCell::new(None));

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
        let state = Rc::clone(&shared.state);
        let mode = Rc::clone(&shared.mode);
        let hover = Rc::clone(&hover);
        move |_, cr, width, height| {
            let mode_now = mode.get();
            let state = state.borrow();
            let (canvas_width, canvas_height) = (f64::from(width), f64::from(height));

            let highlight = match mode_now {
                SelectionMode::Window => hover
                    .borrow()
                    .as_ref()
                    .and_then(|window| local_rect(window.rect, bounds)),
                SelectionMode::Fullscreen => Some(Rect::new(0, 0, width as u32, height as u32)),
                _ => state.rect().and_then(|rect| local_rect(rect, bounds)),
            };

            cr.set_fill_rule(gtk4::cairo::FillRule::EvenOdd);
            cr.rectangle(0.0, 0.0, canvas_width, canvas_height);
            if mode_now == SelectionMode::Freeform && state.rect().is_some() {
                for (index, (px, py)) in state.path().iter().enumerate() {
                    let (px, py) = (f64::from(*px - bounds.x), f64::from(*py - bounds.y));
                    if index == 0 {
                        cr.move_to(px, py);
                    } else {
                        cr.line_to(px, py);
                    }
                }
                cr.close_path();
            } else if let Some(rect) = highlight {
                cr.rectangle(
                    f64::from(rect.x),
                    f64::from(rect.y),
                    f64::from(rect.width),
                    f64::from(rect.height),
                );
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

    let refresh: Rc<dyn Fn()> = {
        let area = area.downgrade();
        let label = label.downgrade();
        let state = Rc::clone(&shared.state);
        let mode = Rc::clone(&shared.mode);
        let hover = Rc::clone(&hover);
        let candidates = Rc::clone(&shared.candidates);
        Rc::new(move || {
            let (text, margin_start, margin_top) = {
                let state = state.borrow();
                label_text(
                    mode.get(),
                    &state,
                    hover.borrow().as_ref(),
                    &candidates,
                    bounds,
                )
            };
            if let Some(label) = label.upgrade() {
                label.set_text(&text);
                label.set_margin_start(margin_start);
                label.set_margin_top(margin_top);
            }
            if let Some(area) = area.upgrade() {
                area.queue_draw();
            }
        })
    };
    shared.refreshers.borrow_mut().push(Rc::clone(&refresh));
    refresh();

    let finish = {
        let finish_shared = Rc::clone(&finish_shared);
        Rc::new(move |result: Outcome| finish_shared(result)) as Rc<dyn Fn(Outcome)>
    };

    {
        let state = Rc::clone(&shared.state);
        let finish = Rc::clone(&finish);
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
        button.set_active(candidate == shared.mode.get());
        match &first {
            Some(first) => button.set_group(Some(first)),
            None => first = Some(button.clone()),
        }
        button.connect_toggled({
            let shared = Rc::clone(&shared);
            let hover = Rc::clone(&hover);
            let refresh_all = Rc::clone(&refresh_all);
            let refresh = Rc::clone(&refresh);
            let area = area.downgrade();
            move |button| {
                if !button.is_active() {
                    return;
                }
                shared.mode.set(candidate);
                *shared.state.borrow_mut() = Selection::new(candidate).with_bounds(shared.bounds);
                shared.dragging.set(false);
                *hover.borrow_mut() = None;
                if let Some(area) = area.upgrade() {
                    area.set_cursor_from_name(match candidate {
                        SelectionMode::Window => None,
                        _ => Some("crosshair"),
                    });
                }
                refresh_all();
                refresh();
            }
        });
        bar.append(&button);
    }

    bar.append(&gtk4::Separator::new(gtk4::Orientation::Vertical));
    let cancel_button = ui::icon_button(ui::icons::Icon::Close, "Cancel (Esc)");
    cancel_button.connect_clicked({
        let state = Rc::clone(&shared.state);
        let finish = Rc::clone(&finish);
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

    let controller = gtk4::EventControllerLegacy::new();
    controller.connect_event({
        let shared = Rc::clone(&shared);
        let hover = Rc::clone(&hover);
        let finish = Rc::clone(&finish);
        let refresh_all = Rc::clone(&refresh_all);
        move |_, event| {
            let mode = shared.mode.get();
            let point = event
                .position()
                .map(|(x, y)| (x.round() as i32 + bounds.x, y.round() as i32 + bounds.y));

            match event.event_type() {
                gdk4::EventType::ButtonPress => {
                    let primary = event
                        .downcast_ref::<gdk4::ButtonEvent>()
                        .is_some_and(|button| button.button() == 1);
                    if !primary {
                        return glib::Propagation::Proceed;
                    }
                    let Some(point) = point else {
                        return glib::Propagation::Proceed;
                    };
                    match mode {
                        SelectionMode::Rectangle | SelectionMode::Freeform => {
                            shared.state.borrow_mut().begin(point);
                            shared.dragging.set(true);
                            refresh_all();
                            glib::Propagation::Stop
                        }
                        SelectionMode::Window => {
                            if let Some(window) = shared
                                .candidates
                                .iter()
                                .rev()
                                .find(|window| window.rect.contains(point))
                                .cloned()
                            {
                                shared.state.borrow_mut().cancel();
                                finish(Outcome::Selected(Confirmed {
                                    rect: window.rect,
                                    path: None,
                                }));
                            }
                            glib::Propagation::Stop
                        }
                        SelectionMode::Fullscreen => {
                            shared.state.borrow_mut().cancel();
                            finish(Outcome::Selected(Confirmed {
                                rect: bounds,
                                path: None,
                            }));
                            glib::Propagation::Stop
                        }
                    }
                }
                gdk4::EventType::MotionNotify => {
                    let Some(point) = point else {
                        return glib::Propagation::Proceed;
                    };
                    if mode == SelectionMode::Window {
                        let found = shared
                            .candidates
                            .iter()
                            .rev()
                            .find(|window| window.rect.contains(point))
                            .cloned();
                        let changed = hover.borrow().as_ref().map(|window| window.rect)
                            != found.as_ref().map(|window| window.rect);
                        *hover.borrow_mut() = found;
                        if changed {
                            refresh_all();
                        }
                    }
                    if shared.dragging.get()
                        && matches!(mode, SelectionMode::Rectangle | SelectionMode::Freeform)
                    {
                        shared.state.borrow_mut().update(point);
                        refresh_all();
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                }
                gdk4::EventType::ButtonRelease => {
                    if !shared.dragging.get() {
                        return glib::Propagation::Proceed;
                    }
                    let Some(point) = point else {
                        return glib::Propagation::Proceed;
                    };
                    shared.dragging.set(false);
                    let confirmed = shared.state.borrow_mut().finish(point);
                    refresh_all();
                    if let Some(confirmed) = confirmed {
                        finish(Outcome::Selected(confirmed));
                    }
                    glib::Propagation::Stop
                }
                gdk4::EventType::KeyPress => {
                    let escape = event
                        .downcast_ref::<gdk4::KeyEvent>()
                        .is_some_and(|key| key.keyval() == gdk4::Key::Escape);
                    if escape {
                        shared.state.borrow_mut().cancel();
                        finish(Outcome::Cancelled);
                        glib::Propagation::Stop
                    } else {
                        glib::Propagation::Proceed
                    }
                }
                _ => glib::Propagation::Proceed,
            }
        }
    });
    area.add_controller(controller);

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

    view.placement.attach_output(&window, bounds, view.monitor);
    window.present();
    area.grab_focus();
    refresh_all();
}

fn local_rect(rect: Rect, bounds: Rect) -> Option<Rect> {
    rect.intersection(&bounds).map(|rect| {
        Rect::new(
            rect.x - bounds.x,
            rect.y - bounds.y,
            rect.width,
            rect.height,
        )
    })
}

fn label_text(
    mode: SelectionMode,
    state: &Selection,
    hover: Option<&WindowInfo>,
    candidates: &[WindowInfo],
    bounds: Rect,
) -> (String, i32, i32) {
    match mode {
        SelectionMode::Window if candidates.is_empty() => (
            "No capturable windows\nthis desktop exposes no window list".to_owned(),
            14,
            14,
        ),
        SelectionMode::Window => match hover {
            Some(window) => {
                let title = if window.title.is_empty() {
                    window.class.clone()
                } else {
                    window.title.clone()
                };
                (
                    format!("{} × {}\n{}", window.rect.width, window.rect.height, title),
                    (window.rect.x - bounds.x).max(0) + 14,
                    (window.rect.y - bounds.y).max(0) + 14,
                )
            }
            None => ("Click a window · Esc to cancel".to_owned(), 14, 14),
        },
        SelectionMode::Fullscreen => (
            format!("{} × {} · fullscreen", bounds.width, bounds.height),
            14,
            14,
        ),
        SelectionMode::Freeform => match state.rect().and_then(|rect| local_rect(rect, bounds)) {
            Some(rect) => (
                format!("{} × {}", rect.width, rect.height),
                rect.x.max(0) + 14,
                rect.y.max(0) + 14,
            ),
            None => ("Draw a shape · Esc to cancel".to_owned(), 14, 14),
        },
        SelectionMode::Rectangle => match state.rect().and_then(|rect| local_rect(rect, bounds)) {
            Some(rect) => (
                format!("{} × {}", rect.width, rect.height),
                rect.x.max(0) + 14,
                rect.y.max(0) + 14,
            ),
            None => ("Drag to select · Esc to cancel".to_owned(), 14, 14),
        },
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
    fn local_rect_clips_to_the_view() {
        let bounds = Rect::new(1920, 0, 1920, 1080);
        assert_eq!(
            local_rect(Rect::new(1900, 50, 500, 400), bounds),
            Some(Rect::new(0, 50, 480, 400))
        );
        assert_eq!(local_rect(Rect::new(0, 0, 100, 100), bounds), None);
    }

    #[test]
    fn label_for_a_cross_monitor_selection_stays_local() {
        let bounds = Rect::new(1920, 0, 1920, 1080);
        let mut state =
            Selection::new(SelectionMode::Rectangle).with_bounds(Rect::new(0, 0, 3840, 1080));
        state.begin((1800, 100));
        state.update((2100, 300));
        let (text, margin_start, margin_top) =
            label_text(SelectionMode::Rectangle, &state, None, &[], bounds);
        assert_eq!(text, "180 × 200");
        assert_eq!(margin_start, 14);
        assert_eq!(margin_top, 114);
    }

    #[test]
    fn test_selection_parser_requires_four_non_empty_values() {
        assert_eq!(
            parse_test_selection("0,0,100,50"),
            Some(Rect::new(0, 0, 100, 50))
        );
        assert_eq!(parse_test_selection("0,0,0,50"), None);
        assert_eq!(parse_test_selection("0,0,100"), None);
    }
}
