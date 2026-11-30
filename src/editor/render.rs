//! Stroke rasterization.
//!
//! The model stores vector strokes; this is the only place that turns them into
//! pixels. It works on an `image` buffer rather than cairo so the editor and the
//! export share one implementation, and so the result is testable without a
//! display.
//!
//! A stroke is a chain of round-capped segments. Coverage is computed from the
//! distance to the segment, which gives a one-pixel antialiased edge without a
//! dependency.

use image::{Rgba, RgbaImage};

use super::annotations::{Stroke, StrokeKind};

/// Draw one stroke onto the image.
pub fn draw_stroke(image: &mut RgbaImage, stroke: &Stroke) {
    if stroke.points.len() < 2 {
        return;
    }

    let color = [stroke.color.r, stroke.color.g, stroke.color.b];
    let radius = f64::from(stroke.width.max(1)) / 2.0;
    let opacity = stroke.opacity.clamp(0.0, 1.0);

    for segment in stroke.points.windows(2) {
        draw_segment(image, segment[0], segment[1], radius, color, opacity);
    }
}

/// Draw every committed stroke, in order.
pub fn draw_strokes(image: &mut RgbaImage, strokes: &[Stroke]) {
    for stroke in strokes {
        draw_stroke(image, stroke);
    }
}

fn draw_segment(
    image: &mut RgbaImage,
    a: (f64, f64),
    b: (f64, f64),
    radius: f64,
    color: [u8; 3],
    opacity: f64,
) {
    let (width, height) = image.dimensions();
    let reach = radius + 1.0;

    let min_x = a.0.min(b.0) - reach;
    let max_x = a.0.max(b.0) + reach;
    let min_y = a.1.min(b.1) - reach;
    let max_y = a.1.max(b.1) + reach;

    let left = (min_x.floor().max(0.0) as u32).min(width);
    let right = (max_x.ceil().max(0.0) as u32).min(width);
    let top = (min_y.floor().max(0.0) as u32).min(height);
    let bottom = (max_y.ceil().max(0.0) as u32).min(height);

    if left >= right || top >= bottom {
        return;
    }

    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length_squared = dx * dx + dy * dy;

    for y in top..bottom {
        for x in left..right {
            let point = (f64::from(x) + 0.5, f64::from(y) + 0.5);

            let distance = if length_squared <= f64::EPSILON {
                (point.0 - a.0).hypot(point.1 - a.1)
            } else {
                let t = (((point.0 - a.0) * dx + (point.1 - a.1) * dy) / length_squared)
                    .clamp(0.0, 1.0);
                let closest = (a.0 + t * dx, a.1 + t * dy);
                (point.0 - closest.0).hypot(point.1 - closest.1)
            };

            let coverage = (radius + 0.5 - distance).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }

            let alpha = coverage * opacity;
            blend(image, x, y, color, alpha);
        }
    }
}

/// Source-over blend of one pixel.
fn blend(image: &mut RgbaImage, x: u32, y: u32, color: [u8; 3], alpha: f64) {
    let pixel = image.get_pixel(x, y);
    let destination_alpha = f64::from(pixel[3]) / 255.0;
    let source_alpha = alpha.clamp(0.0, 1.0);
    let out_alpha = source_alpha + destination_alpha * (1.0 - source_alpha);

    if out_alpha <= 0.0 {
        return;
    }

    // Straight-alpha compositing: the destination contributes according to its
    // own alpha, so annotations over a transparent freeform area do not turn
    // into opaque pixels.
    let mix = |source: u8, destination: u8| -> u8 {
        let source = f64::from(source) * source_alpha;
        let destination = f64::from(destination) * destination_alpha * (1.0 - source_alpha);
        ((source + destination) / out_alpha)
            .round()
            .clamp(0.0, 255.0) as u8
    };

    image.put_pixel(
        x,
        y,
        Rgba([
            mix(color[0], pixel[0]),
            mix(color[1], pixel[1]),
            mix(color[2], pixel[2]),
            (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8,
        ]),
    );
}

/// The dashed ruler would need cairo; a solid line is what the ruler draws.
pub const RULER_KIND: StrokeKind = StrokeKind::Ruler;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Color;

    fn stroke(kind: StrokeKind, color: Color, width: u32, points: Vec<(f64, f64)>) -> Stroke {
        Stroke {
            kind,
            color,
            width,
            points,
            opacity: if kind == StrokeKind::Highlighter {
                0.35
            } else {
                1.0
            },
        }
    }

    #[test]
    fn a_pen_stroke_paints_along_its_path() {
        let mut image = RgbaImage::from_pixel(20, 20, Rgba([255, 255, 255, 255]));
        let pen = stroke(
            StrokeKind::Pen,
            Color::rgb(0, 0, 0),
            4,
            vec![(2.0, 10.0), (18.0, 10.0)],
        );
        draw_stroke(&mut image, &pen);

        assert_eq!(*image.get_pixel(10, 10), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(10, 2), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn a_stroke_stays_inside_the_buffer() {
        let mut image = RgbaImage::from_pixel(10, 10, Rgba([0, 0, 0, 255]));
        // Deliberately off-canvas: the loop must clip, not panic.
        let pen = stroke(
            StrokeKind::Pen,
            Color::rgb(255, 255, 255),
            6,
            vec![(-50.0, -50.0), (50.0, 50.0)],
        );
        draw_stroke(&mut image, &pen);

        assert_eq!(*image.get_pixel(0, 0), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn the_highlighter_keeps_the_underlying_pixels_readable() {
        let mut image = RgbaImage::from_pixel(10, 10, Rgba([255, 255, 255, 255]));
        let stroke = stroke(
            StrokeKind::Highlighter,
            Color::rgb(255, 212, 0),
            10,
            vec![(0.0, 5.0), (10.0, 5.0)],
        );
        draw_stroke(&mut image, &stroke);

        let pixel = image.get_pixel(5, 5);
        // Yellow over white: still yellow-ish, but not fully saturated.
        assert!(pixel[2] > 100, "{pixel:?}");
        assert!(pixel[0] == 255);
    }

    #[test]
    fn a_single_point_stroke_draws_nothing() {
        let mut image = RgbaImage::from_pixel(4, 4, Rgba([0, 0, 0, 255]));
        let pen = stroke(StrokeKind::Pen, Color::rgb(9, 9, 9), 2, vec![(2.0, 2.0)]);
        draw_stroke(&mut image, &pen);
        assert_eq!(*image.get_pixel(2, 2), Rgba([0, 0, 0, 255]));
    }

    #[test]
    fn strokes_are_drawn_in_order() {
        let mut image = RgbaImage::from_pixel(10, 10, Rgba([255, 255, 255, 255]));
        let first = stroke(
            StrokeKind::Pen,
            Color::rgb(255, 0, 0),
            4,
            vec![(0.0, 5.0), (10.0, 5.0)],
        );
        let second = stroke(
            StrokeKind::Pen,
            Color::rgb(0, 0, 255),
            4,
            vec![(5.0, 0.0), (5.0, 10.0)],
        );

        draw_strokes(&mut image, &[first, second]);
        assert_eq!(*image.get_pixel(5, 5), Rgba([0, 0, 255, 255]));
    }
}
