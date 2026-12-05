//! Icons drawn with cairo.
//!
//! The interface needs real glyphs, but it cannot trust the icon theme: stock
//! symbolic names are missing on some desktops, and when the SVG loader is
//! absent the theme returns a broken shape. Drawing the glyphs here makes them
//! identical everywhere, keeps them crisp at any scale, and lets them follow
//! the widget's CSS colour (light on the accent bar, dark on the light header).
//!
//! Every glyph lives in a 16x16 box and is stroked with round caps, so the same
//! path reads correctly at 16, 20 or 32 pixels.

use gtk4::cairo::Context;
use gtk4::prelude::*;

/// The glyphs the application uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Rectangle,
    Ellipse,
    PatternSolid,
    PatternDashed,
    PatternDotted,
    Window,
    Fullscreen,
    Freeform,
    Pen,
    Highlighter,
    Eraser,
    Ruler,
    Crop,
    Zoom,
    Text,
    Undo,
    Redo,
    Copy,
    Save,
    Close,
    Menu,
    Back,
    ChevronRight,
}

/// Paint `icon` centred in a `size` square at `(x, y)`.
pub fn paint(icon: Icon, cr: &Context, x: f64, y: f64, size: f64, rgba: (f64, f64, f64, f64)) {
    let scale = size / 16.0;

    let _ = cr.save();
    cr.translate(x, y);
    cr.scale(scale, scale);
    cr.set_source_rgba(rgba.0, rgba.1, rgba.2, rgba.3);
    cr.set_line_width(1.6);
    cr.set_line_cap(gtk4::cairo::LineCap::Round);
    cr.set_line_join(gtk4::cairo::LineJoin::Round);

    match icon {
        Icon::Rectangle => {
            cr.set_dash(&[2.0, 2.0], 0.0);
            cr.rectangle(2.6, 3.6, 10.8, 8.8);
        }
        Icon::Ellipse => {
            // Slightly wider than tall, the way a selection oval looks.
            let _ = cr.save();
            cr.translate(8.0, 8.0);
            cr.scale(1.0, 0.72);
            cr.arc(0.0, 0.0, 5.6, 0.0, std::f64::consts::TAU);
            let _ = cr.restore();
        }
        Icon::PatternSolid => {
            cr.move_to(2.0, 8.0);
            cr.line_to(14.0, 8.0);
        }
        Icon::PatternDashed => {
            cr.set_dash(&[3.0, 2.0], 0.0);
            cr.move_to(2.0, 8.0);
            cr.line_to(14.0, 8.0);
        }
        Icon::PatternDotted => {
            for x in [2.5, 6.5, 10.5, 14.0] {
                cr.move_to(x, 8.0);
                cr.line_to(x, 8.0);
            }
            cr.set_line_cap(gtk4::cairo::LineCap::Round);
            cr.set_line_width(2.2);
        }
        Icon::Window => {
            cr.rectangle(2.6, 3.2, 10.8, 9.6);
            cr.move_to(2.6, 6.4);
            cr.line_to(13.4, 6.4);
        }
        Icon::Fullscreen => {
            cr.move_to(2.6, 6.0);
            cr.line_to(2.6, 3.4);
            cr.line_to(5.2, 3.4);
            cr.move_to(10.8, 3.4);
            cr.line_to(13.4, 3.4);
            cr.line_to(13.4, 6.0);
            cr.move_to(13.4, 10.0);
            cr.line_to(13.4, 12.6);
            cr.line_to(10.8, 12.6);
            cr.move_to(5.2, 12.6);
            cr.line_to(2.6, 12.6);
            cr.line_to(2.6, 10.0);
        }
        Icon::Freeform => {
            cr.move_to(2.8, 9.4);
            cr.curve_to(2.8, 6.2, 5.4, 4.0, 8.3, 4.0);
            cr.curve_to(11.1, 4.0, 13.2, 5.8, 13.2, 8.0);
            cr.curve_to(13.2, 10.4, 10.9, 12.4, 8.4, 12.4);
            cr.curve_to(6.9, 12.4, 5.9, 11.8, 5.9, 10.9);
            cr.curve_to(5.9, 10.0, 6.6, 9.4, 7.7, 9.4);
        }
        Icon::Pen => {
            cr.move_to(3.0, 13.0);
            cr.line_to(4.1, 9.4);
            cr.line_to(10.7, 2.8);
            cr.curve_to(11.3, 2.2, 12.2, 2.2, 12.8, 2.8);
            cr.curve_to(13.4, 3.4, 13.4, 4.3, 12.8, 4.9);
            cr.line_to(6.2, 11.5);
            cr.close_path();
            cr.move_to(9.6, 4.6);
            cr.line_to(11.0, 6.0);
        }
        Icon::Highlighter => {
            cr.move_to(4.0, 11.6);
            cr.line_to(6.1, 9.5);
            cr.line_to(10.8, 4.8);
            cr.line_to(12.5, 6.5);
            cr.line_to(7.8, 11.2);
            cr.close_path();
            cr.move_to(10.2, 3.5);
            cr.line_to(12.5, 5.8);
            cr.move_to(3.0, 13.6);
            cr.line_to(13.0, 13.6);
        }
        Icon::Eraser => {
            cr.move_to(6.3, 12.6);
            cr.line_to(3.4, 9.7);
            cr.curve_to(3.0, 9.3, 3.0, 8.7, 3.4, 8.3);
            cr.line_to(8.8, 2.9);
            cr.curve_to(9.2, 2.5, 9.8, 2.5, 10.2, 2.9);
            cr.line_to(12.4, 5.1);
            cr.curve_to(12.8, 5.5, 12.8, 6.1, 12.4, 6.5);
            cr.line_to(6.3, 12.6);
            cr.close_path();
            cr.move_to(8.8, 5.2);
            cr.line_to(10.9, 7.3);
            cr.move_to(6.3, 12.6);
            cr.line_to(13.2, 12.6);
        }
        Icon::Ruler => {
            cr.move_to(3.2, 10.4);
            cr.line_to(10.4, 3.2);
            cr.line_to(12.8, 5.6);
            cr.line_to(5.6, 12.8);
            cr.close_path();
            cr.move_to(6.1, 6.6);
            cr.line_to(7.3, 7.8);
            cr.move_to(7.7, 5.0);
            cr.line_to(8.9, 6.2);
            cr.move_to(9.3, 3.4);
            cr.line_to(10.5, 4.6);
        }
        Icon::Crop => {
            cr.move_to(4.6, 2.4);
            cr.line_to(4.6, 11.4);
            cr.line_to(13.6, 11.4);
            cr.move_to(2.4, 4.6);
            cr.line_to(11.4, 4.6);
            cr.line_to(11.4, 13.6);
        }
        Icon::Zoom => {
            // Magnifier: the button next to it carries "Fit" or "100%".
            cr.arc(7.0, 7.0, 4.0, 0.0, std::f64::consts::TAU);
            cr.move_to(10.0, 10.0);
            cr.line_to(13.2, 13.2);
        }
        Icon::Text => {
            // A "T" with a baseline: the action reads text from the capture.
            cr.move_to(3.2, 3.6);
            cr.line_to(12.8, 3.6);
            cr.move_to(8.0, 3.6);
            cr.line_to(8.0, 12.4);
            cr.move_to(5.6, 12.4);
            cr.line_to(10.4, 12.4);
        }
        Icon::Undo => {
            cr.move_to(6.0, 4.0);
            cr.line_to(3.0, 7.0);
            cr.line_to(6.0, 10.0);
            cr.move_to(3.0, 7.0);
            cr.line_to(9.6, 7.0);
            cr.curve_to(11.8, 7.0, 13.0, 8.4, 13.0, 10.2);
            cr.curve_to(13.0, 11.6, 12.4, 12.6, 11.4, 13.2);
        }
        Icon::Redo => {
            cr.move_to(10.0, 4.0);
            cr.line_to(13.0, 7.0);
            cr.line_to(10.0, 10.0);
            cr.move_to(13.0, 7.0);
            cr.line_to(6.4, 7.0);
            cr.curve_to(4.2, 7.0, 3.0, 8.4, 3.0, 10.2);
            cr.curve_to(3.0, 11.6, 3.6, 12.6, 4.6, 13.2);
        }
        Icon::Copy => {
            cr.rectangle(2.6, 2.6, 8.4, 8.4);
            cr.rectangle(5.0, 5.0, 8.4, 8.4);
        }
        Icon::Save => {
            cr.move_to(3.0, 2.6);
            cr.line_to(11.0, 2.6);
            cr.line_to(13.2, 4.8);
            cr.line_to(13.2, 13.2);
            cr.line_to(3.0, 13.2);
            cr.close_path();
            cr.move_to(5.4, 2.6);
            cr.line_to(5.4, 6.4);
            cr.line_to(10.6, 6.4);
            cr.line_to(10.6, 2.6);
            cr.move_to(5.4, 13.2);
            cr.line_to(5.4, 9.2);
            cr.line_to(10.8, 9.2);
            cr.line_to(10.8, 13.2);
        }
        Icon::Close => {
            cr.move_to(4.6, 4.6);
            cr.line_to(11.4, 11.4);
            cr.move_to(11.4, 4.6);
            cr.line_to(4.6, 11.4);
        }
        Icon::Menu => {
            for y in [5.0, 8.0, 11.0] {
                cr.move_to(3.4, y);
                cr.line_to(12.6, y);
            }
        }
        Icon::Back => {
            cr.move_to(10.2, 4.0);
            cr.line_to(6.0, 8.0);
            cr.line_to(10.2, 12.0);
        }
        Icon::ChevronRight => {
            cr.move_to(6.0, 4.0);
            cr.line_to(10.2, 8.0);
            cr.line_to(6.0, 12.0);
        }
    }

    let _ = cr.stroke();
    let _ = cr.restore();
}

/// A widget that paints `icon` in the surrounding widget's colour.
pub fn widget(icon: Icon) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::new();
    area.set_content_width(16);
    area.set_content_height(16);
    area.set_valign(gtk4::Align::Center);

    area.set_draw_func(move |area, cr, width, height| {
        let rgba = area.color();
        let color = (
            f64::from(rgba.red()),
            f64::from(rgba.green()),
            f64::from(rgba.blue()),
            f64::from(rgba.alpha()),
        );

        let size = f64::from(width.min(height));
        let x = (f64::from(width) - size) / 2.0;
        let y = (f64::from(height) - size) / 2.0;
        paint(icon, cr, x, y, size, color);
    });

    area
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk4::cairo::{Format, ImageSurface};

    const ALL: &[Icon] = &[
        Icon::Rectangle,
        Icon::Ellipse,
        Icon::PatternSolid,
        Icon::PatternDashed,
        Icon::PatternDotted,
        Icon::Window,
        Icon::Fullscreen,
        Icon::Freeform,
        Icon::Pen,
        Icon::Highlighter,
        Icon::Eraser,
        Icon::Ruler,
        Icon::Crop,
        Icon::Zoom,
        Icon::Text,
        Icon::Undo,
        Icon::Redo,
        Icon::Copy,
        Icon::Save,
        Icon::Close,
        Icon::Menu,
    ];

    fn coverage(icon: Icon) -> f64 {
        let mut surface = ImageSurface::create(Format::ARgb32, 16, 16).expect("surface");
        {
            let cr = Context::new(&surface).expect("context");
            // A distinctive colour: any pixel that is not black came from us.
            paint(icon, &cr, 0.0, 0.0, 16.0, (1.0, 1.0, 1.0, 1.0));
        }

        let stride = surface.stride() as usize;
        let data = surface.data().expect("data");
        let mut ink = 0usize;

        for row in 0..16usize {
            for column in 0..16usize {
                let offset = row * stride + column * 4;
                let alpha = data[offset + 3];
                if alpha > 8 {
                    ink += 1;
                }
            }
        }

        ink as f64 / (16.0 * 16.0)
    }

    #[test]
    fn every_icon_draws_something() {
        for icon in ALL {
            let ink = coverage(*icon);
            assert!(ink > 0.02, "{icon:?} draws nothing ({ink:.3})");
        }
    }

    /// The bug this module exists to prevent: a glyph that renders as a filled
    /// block. A dense glyph (two overlapping rectangles for copy) is fine; a
    /// solid 16x16 square is not.
    #[test]
    fn no_icon_fills_the_whole_box() {
        for icon in ALL {
            let ink = coverage(*icon);
            assert!(ink < 0.75, "{icon:?} is a blob ({ink:.3})");
        }
    }

    #[test]
    fn icons_can_be_painted_at_any_size() {
        for size in [12.0, 16.0, 24.0, 32.0] {
            let surface =
                ImageSurface::create(Format::ARgb32, size as i32, size as i32).expect("surface");
            let cr = Context::new(&surface).expect("context");
            paint(Icon::Pen, &cr, 0.0, 0.0, size, (0.0, 0.0, 0.0, 1.0));
            drop(cr);
        }
    }
}
