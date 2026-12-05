//! The colour picker that lives inside the style popover.
//!
//! The editor used to open GTK's `ColorDialog`, a separate window with its own
//! titlebar and theme. This widget keeps the choice inside the popover: a
//! saturation/brightness plane, a hue bar, a preview and a hex entry, drawn
//! with cairo and styled by the application.
//!
//! The areas keep no images: they repaint a few gradients on demand, so a drag
//! allocates nothing. Handlers keep weak references to the widgets and share a
//! small state, so the popover (and the window) can still be freed.

use std::cell::Cell;
use std::rc::Rc;

use gtk4::cairo::{Context, LinearGradient};
use gtk4::prelude::*;

use super::style::paint_chip;
use crate::config::Color;
use crate::ui;

/// A colour as hue (0–360), saturation and value (0–1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsv {
    pub h: f64,
    pub s: f64,
    pub v: f64,
}

impl Hsv {
    /// The HSV form of `color`; greys and black have hue 0.
    pub fn from_rgb(color: Color) -> Self {
        let (red, green, blue) = color.components();
        let max = red.max(green).max(blue);
        let min = red.min(green).min(blue);
        let delta = max - min;

        let hue = if delta <= f64::EPSILON {
            0.0
        } else if max == red {
            60.0 * ((green - blue) / delta)
        } else if max == green {
            60.0 * ((blue - red) / delta + 2.0)
        } else {
            60.0 * ((red - green) / delta + 4.0)
        };

        Self {
            h: hue.rem_euclid(360.0),
            s: if max <= f64::EPSILON {
                0.0
            } else {
                delta / max
            },
            v: max,
        }
    }

    /// The RGB form, with every component clamped to its range.
    pub fn to_rgb(self) -> Color {
        let (red, green, blue) = self.components();
        let channel = |value: f64| (value * 255.0).round().clamp(0.0, 255.0) as u8;
        Color::rgb(channel(red), channel(green), channel(blue))
    }

    /// The colour as cairo components.
    fn components(self) -> (f64, f64, f64) {
        let hue = if self.h.is_finite() {
            self.h.rem_euclid(360.0)
        } else {
            0.0
        };
        let saturation = self.s.clamp(0.0, 1.0);
        let value = self.v.clamp(0.0, 1.0);

        let chroma = value * saturation;
        let second = chroma * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
        let offset = value - chroma;
        let (red, green, blue) = match (hue / 60.0) as u32 {
            0 => (chroma, second, 0.0),
            1 => (second, chroma, 0.0),
            2 => (0.0, chroma, second),
            3 => (0.0, second, chroma),
            4 => (second, 0.0, chroma),
            _ => (chroma, 0.0, second),
        };
        (red + offset, green + offset, blue + offset)
    }
}

/// Parse `#rrggbb`, with or without the hash, in either case.
pub fn parse_hex(text: &str) -> Option<Color> {
    let text = text.trim();
    let hex = text.strip_prefix('#').unwrap_or(text);
    if hex.len() != 6 || !hex.chars().all(|value| value.is_ascii_hexdigit()) {
        return None;
    }

    let channel = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
    Some(Color::rgb(channel(0..2)?, channel(2..4)?, channel(4..6)?))
}

/// The text the entry shows for `color`.
pub fn hex_text(color: Color) -> String {
    color.to_string().to_uppercase()
}

/// The picker widget plus the handle used to sync it with the style.
pub struct ColorPicker {
    inner: Rc<Inner>,
    widgets: Widgets,
}

struct Inner {
    hsv: Cell<Hsv>,
    on_change: Rc<dyn Fn(Color)>,
}

#[derive(Clone)]
struct Widgets {
    plane: glib::WeakRef<gtk4::DrawingArea>,
    hue: glib::WeakRef<gtk4::DrawingArea>,
    preview: glib::WeakRef<gtk4::DrawingArea>,
    entry: glib::WeakRef<gtk4::Entry>,
}

impl Widgets {
    fn redraw(&self) {
        for area in [
            self.plane.upgrade(),
            self.hue.upgrade(),
            self.preview.upgrade(),
        ]
        .into_iter()
        .flatten()
        {
            area.queue_draw();
        }
    }

    fn sync_entry(&self, color: Color) {
        if let Some(entry) = self.entry.upgrade() {
            if !entry.has_focus() {
                entry.set_text(&hex_text(color));
                entry.remove_css_class("error");
            }
        }
    }
}

impl ColorPicker {
    /// Build the page and the handle that loads a colour into it.
    ///
    /// The returned handle holds only weak references to the widgets, so the
    /// popover is not kept alive by the style callbacks.
    pub fn new(initial: Color, on_change: Rc<dyn Fn(Color)>) -> (gtk4::Box, Self) {
        let inner = Rc::new(Inner {
            hsv: Cell::new(Hsv::from_rgb(initial)),
            on_change,
        });

        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 8);

        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let preview = gtk4::DrawingArea::new();
        preview.set_content_width(24);
        preview.set_content_height(24);
        preview.set_valign(gtk4::Align::Center);
        {
            let inner = Rc::clone(&inner);
            preview.set_draw_func(move |_, cr, width, height| {
                paint_chip(cr, width, height, inner.hsv.get().to_rgb());
            });
        }

        let entry = gtk4::Entry::new();
        entry.set_hexpand(true);
        entry.set_text(&hex_text(initial));
        entry.set_tooltip_text(Some("Colour as #rrggbb"));
        row.append(&preview);
        row.append(&entry);
        root.append(&row);

        let plane = gtk4::DrawingArea::new();
        plane.set_content_height(140);
        plane.set_hexpand(true);
        plane.set_tooltip_text(Some("Saturation and brightness"));
        {
            let inner = Rc::clone(&inner);
            plane.set_draw_func(move |_, cr, width, height| {
                draw_plane(cr, width, height, inner.hsv.get());
            });
        }

        let hue = gtk4::DrawingArea::new();
        hue.set_content_height(14);
        hue.set_hexpand(true);
        hue.set_tooltip_text(Some("Hue"));
        {
            let inner = Rc::clone(&inner);
            hue.set_draw_func(move |_, cr, width, height| {
                draw_hue(cr, width, height, inner.hsv.get().h);
            });
        }

        root.append(&plane);
        root.append(&hue);

        let widgets = Widgets {
            plane: plane.downgrade(),
            hue: hue.downgrade(),
            preview: preview.downgrade(),
            entry: entry.downgrade(),
        };

        let apply_plane: Rc<dyn Fn(f64, f64)> = {
            let inner = Rc::clone(&inner);
            let widgets = widgets.clone();
            Rc::new(move |x, y| {
                let Some(area) = widgets.plane.upgrade() else {
                    return;
                };
                let (width, height) = (f64::from(area.width()), f64::from(area.height()));
                if width <= 0.0 || height <= 0.0 {
                    return;
                }

                let mut hsv = inner.hsv.get();
                hsv.s = (x / width).clamp(0.0, 1.0);
                hsv.v = (1.0 - y / height).clamp(0.0, 1.0);
                set_hsv(&inner, &widgets, hsv);
            })
        };
        attach_gestures(&plane, apply_plane);

        let apply_hue: Rc<dyn Fn(f64, f64)> = {
            let inner = Rc::clone(&inner);
            let widgets = widgets.clone();
            Rc::new(move |x, _| {
                let Some(area) = widgets.hue.upgrade() else {
                    return;
                };
                let width = f64::from(area.width());
                if width <= 0.0 {
                    return;
                }

                let mut hsv = inner.hsv.get();
                hsv.h = (x / width).clamp(0.0, 1.0) * 360.0;
                set_hsv(&inner, &widgets, hsv);
            })
        };
        attach_gestures(&hue, apply_hue);

        let apply_hex: Rc<dyn Fn()> = {
            let inner = Rc::clone(&inner);
            let widgets = widgets.clone();
            Rc::new(move || {
                let Some(entry) = widgets.entry.upgrade() else {
                    return;
                };

                match parse_hex(&entry.text()) {
                    Some(color) => {
                        entry.remove_css_class("error");
                        set_hsv(&inner, &widgets, Hsv::from_rgb(color));
                    }
                    None => entry.add_css_class("error"),
                }
            })
        };
        entry.connect_activate({
            let apply = Rc::clone(&apply_hex);
            move |_| apply()
        });
        let focus = gtk4::EventControllerFocus::new();
        focus.connect_leave({
            let apply = Rc::clone(&apply_hex);
            move |_| apply()
        });
        entry.add_controller(focus);

        let picker = Self { inner, widgets };
        picker.widgets.sync_entry(initial);
        (root, picker)
    }

    /// Load `color` without emitting the change callback.
    pub fn set_color(&self, color: Color) {
        self.inner.hsv.set(Hsv::from_rgb(color));
        self.widgets.redraw();
        self.widgets.sync_entry(color);
    }
}

/// Store `hsv`, refresh the widgets and tell the style about the new colour.
fn set_hsv(inner: &Rc<Inner>, widgets: &Widgets, hsv: Hsv) {
    inner.hsv.set(hsv);
    let color = hsv.to_rgb();
    widgets.redraw();
    widgets.sync_entry(color);
    (inner.on_change)(color);
}

/// A click selects a point, a drag keeps updating it.
fn attach_gestures(area: &gtk4::DrawingArea, apply: Rc<dyn Fn(f64, f64)>) {
    let click = gtk4::GestureClick::new();
    click.set_button(gtk4::gdk::BUTTON_PRIMARY);
    {
        let apply = Rc::clone(&apply);
        click.connect_pressed(move |_, _, x, y| apply(x, y));
    }
    area.add_controller(click);

    let drag = gtk4::GestureDrag::new();
    {
        let apply = Rc::clone(&apply);
        drag.connect_drag_begin(move |_, x, y| apply(x, y));
    }
    {
        let apply = Rc::clone(&apply);
        drag.connect_drag_update(move |gesture, offset_x, offset_y| {
            if let Some((start_x, start_y)) = gesture.start_point() {
                apply(start_x + offset_x, start_y + offset_y);
            }
        });
    }
    area.add_controller(drag);
}

/// The saturation/brightness plane: white at the top left, the hue at the top
/// right, black along the bottom.
fn draw_plane(cr: &Context, width: i32, height: i32, hsv: Hsv) {
    let (width, height) = (f64::from(width), f64::from(height));
    if width <= 1.0 || height <= 1.0 {
        return;
    }

    let _ = cr.save();
    ui::rounded_rectangle(cr, 0.5, 0.5, width - 1.0, height - 1.0, 6.0);
    cr.clip();

    let (red, green, blue) = Hsv {
        h: hsv.h,
        s: 1.0,
        v: 1.0,
    }
    .components();
    let horizontal = LinearGradient::new(0.0, 0.0, width, 0.0);
    horizontal.add_color_stop_rgb(0.0, 1.0, 1.0, 1.0);
    horizontal.add_color_stop_rgb(1.0, red, green, blue);
    cr.set_source(&horizontal).ok();
    cr.rectangle(0.0, 0.0, width, height);
    let _ = cr.fill();

    let vertical = LinearGradient::new(0.0, 0.0, 0.0, height);
    vertical.add_color_stop_rgba(0.0, 0.0, 0.0, 0.0, 0.0);
    vertical.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 1.0);
    cr.set_source(&vertical).ok();
    cr.rectangle(0.0, 0.0, width, height);
    let _ = cr.fill();
    let _ = cr.restore();

    ui::rounded_rectangle(cr, 0.5, 0.5, width - 1.0, height - 1.0, 6.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.35);
    cr.set_line_width(1.0);
    let _ = cr.stroke();

    let x = (hsv.s * width).clamp(6.0, width - 6.0);
    let y = ((1.0 - hsv.v) * height).clamp(6.0, height - 6.0);
    cr.arc(x, y, 5.2, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.6);
    cr.set_line_width(1.4);
    let _ = cr.stroke();
    cr.arc(x, y, 4.1, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
    cr.set_line_width(1.6);
    let _ = cr.stroke();
}

/// The hue bar: the six primary stops, red at both ends.
fn draw_hue(cr: &Context, width: i32, height: i32, hue: f64) {
    let (width, height) = (f64::from(width), f64::from(height));
    if width <= 1.0 || height <= 1.0 {
        return;
    }
    let radius = (height - 1.0) / 2.0;

    let _ = cr.save();
    ui::rounded_rectangle(cr, 0.5, 0.5, width - 1.0, height - 1.0, radius);
    cr.clip();

    let gradient = LinearGradient::new(0.0, 0.0, width, 0.0);
    for step in 0..=6 {
        let offset = f64::from(step) / 6.0;
        let (red, green, blue) = Hsv {
            h: offset * 360.0,
            s: 1.0,
            v: 1.0,
        }
        .components();
        gradient.add_color_stop_rgb(offset, red, green, blue);
    }
    cr.set_source(&gradient).ok();
    cr.rectangle(0.0, 0.0, width, height);
    let _ = cr.fill();
    let _ = cr.restore();

    ui::rounded_rectangle(cr, 0.5, 0.5, width - 1.0, height - 1.0, radius);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.35);
    cr.set_line_width(1.0);
    let _ = cr.stroke();

    let x = (hue / 360.0 * width).clamp(3.0, width - 3.0);
    cr.rectangle(x - 2.0, 1.0, 4.0, height - 2.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.65);
    let _ = cr.fill();
    cr.rectangle(x - 1.0, 2.0, 2.0, height - 4.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
    let _ = cr.fill();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(left: Color, right: Color) -> bool {
        let channel = |a: u8, b: u8| a.abs_diff(b) <= 1;
        channel(left.r, right.r) && channel(left.g, right.g) && channel(left.b, right.b)
    }

    #[test]
    fn primaries_keep_their_hue() {
        assert_eq!(
            Hsv::from_rgb(Color::rgb(0xff, 0x00, 0x00)),
            Hsv {
                h: 0.0,
                s: 1.0,
                v: 1.0
            }
        );
        assert_eq!(
            Hsv::from_rgb(Color::rgb(0x00, 0xff, 0x00)),
            Hsv {
                h: 120.0,
                s: 1.0,
                v: 1.0
            }
        );
        assert_eq!(
            Hsv::from_rgb(Color::rgb(0x00, 0x00, 0xff)),
            Hsv {
                h: 240.0,
                s: 1.0,
                v: 1.0
            }
        );
    }

    #[test]
    fn greys_have_no_hue_or_saturation() {
        let grey = Hsv::from_rgb(Color::rgb(0x80, 0x80, 0x80));
        assert_eq!(grey.h, 0.0);
        assert_eq!(grey.s, 0.0);
        assert!((grey.v - 0.501_960_784_3).abs() < 0.001);

        assert_eq!(
            Hsv::from_rgb(Color::rgb(0x00, 0x00, 0x00)),
            Hsv {
                h: 0.0,
                s: 0.0,
                v: 0.0
            }
        );
        assert_eq!(
            Hsv::from_rgb(Color::rgb(0xff, 0xff, 0xff)),
            Hsv {
                h: 0.0,
                s: 0.0,
                v: 1.0
            }
        );
    }

    #[test]
    fn rgb_survives_the_round_trip() {
        for color in [
            Color::rgb(0x1a, 0x1a, 0x1a),
            Color::rgb(0xe0, 0x1b, 0x24),
            Color::rgb(0xff, 0x78, 0x00),
            Color::rgb(0x1c, 0x71, 0xd8),
            Color::rgb(0x91, 0x41, 0xac),
            Color::rgb(0x2e, 0xc2, 0x7e),
            Color::rgb(0xbf, 0x40, 0x40),
        ] {
            assert!(near(Hsv::from_rgb(color).to_rgb(), color), "{color}");
        }
    }

    #[test]
    fn hsv_is_clamped_before_conversion() {
        let red = Hsv {
            h: 360.0,
            s: 3.0,
            v: 2.0,
        }
        .to_rgb();
        assert_eq!(red, Color::rgb(0xff, 0x00, 0x00));

        let magenta = Hsv {
            h: -60.0,
            s: 1.0,
            v: 1.0,
        }
        .to_rgb();
        assert_eq!(magenta, Color::rgb(0xff, 0x00, 0xff));

        let black = Hsv {
            h: 200.0,
            s: 1.0,
            v: -1.0,
        }
        .to_rgb();
        assert_eq!(black, Color::rgb(0x00, 0x00, 0x00));
    }

    #[test]
    fn hex_accepts_the_usual_forms() {
        let expected = Color::rgb(0xbf, 0x40, 0x40);
        for text in ["#bf4040", "#BF4040", "bf4040", " BF4040 "] {
            assert_eq!(parse_hex(text), Some(expected), "{text}");
        }
    }

    #[test]
    fn hex_rejects_broken_values() {
        for text in ["", "#", "#bf404", "#bf40400", "#gg4040", "bf 4040"] {
            assert_eq!(parse_hex(text), None, "{text}");
        }
    }

    #[test]
    fn hex_text_is_uppercase() {
        assert_eq!(hex_text(Color::rgb(0xbf, 0x40, 0x40)), "#BF4040".to_owned());
    }
}
