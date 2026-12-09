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
//!
//! The coverage of a whole stroke is accumulated in a mask and composited
//! **once**: the round caps of consecutive segments overlap, and blending each
//! segment separately would make a translucent stroke darker at every sample.
//! Cairo, in the preview, strokes the path in one go; this is the same result
//! without cairo.

use image::{Rgba, RgbaImage};

use super::annotations::{Stroke, StrokeKind, outline};
use crate::config::StrokePattern;

/// Draw one stroke onto the image.
pub fn draw_stroke(image: &mut RgbaImage, stroke: &Stroke) {
    let path = outline(stroke);
    if path.len() < 2 {
        return;
    }

    let color = [stroke.color.r, stroke.color.g, stroke.color.b];
    let radius = f64::from(stroke.width.max(1)) / 2.0;
    let opacity = stroke.opacity.clamp(0.0, 1.0);

    let Some(mut coverage) = Coverage::new(image.dimensions(), &path, radius) else {
        return;
    };

    match stroke.pattern {
        StrokePattern::Solid => {
            for segment in path.windows(2) {
                coverage.add_segment(segment[0], segment[1], radius);
            }
        }
        StrokePattern::Dashed => {
            draw_dashed(&mut coverage, &path, radius, stroke.width);
        }
        StrokePattern::Dotted => {
            draw_dotted(&mut coverage, &path, radius, stroke.width);
        }
    }

    coverage.blend_into(image, color, opacity);
}

/// Dash and gap lengths, derived from the stroke width so the pattern stays
/// readable at every size.
pub fn dash_lengths(width: u32) -> (f64, f64) {
    let width = f64::from(width.max(1));
    ((width * 3.0).max(6.0), (width * 2.0).max(4.0))
}

/// Paint alternating dashes and gaps along the path.
fn draw_dashed(coverage: &mut Coverage, path: &[(f64, f64)], radius: f64, width: u32) {
    let (dash, gap) = dash_lengths(width);
    let cycle = dash + gap;
    let mut phase = 0.0;

    for segment in path.windows(2) {
        let (a, b) = (segment[0], segment[1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dy);
        if length <= f64::EPSILON {
            continue;
        }

        let (ux, uy) = (dx / length, dy / length);
        let mut offset = 0.0;

        while offset < length {
            let remaining = if phase < dash {
                dash - phase
            } else {
                cycle - phase
            };
            let step = remaining.min(length - offset).max(0.0);

            if phase < dash && step > f64::EPSILON {
                coverage.add_segment(
                    (a.0 + ux * offset, a.1 + uy * offset),
                    (a.0 + ux * (offset + step), a.1 + uy * (offset + step)),
                    radius,
                );
            }

            offset += step;
            phase += step;
            if phase >= cycle {
                phase -= cycle;
            }
        }
    }
}

/// Distance between the dots of a dotted stroke.
pub fn dot_step(width: u32) -> f64 {
    (f64::from(width.max(1)) * 2.0).max(4.0)
}

/// Paint round dots at a regular arc-length step.
fn draw_dotted(coverage: &mut Coverage, path: &[(f64, f64)], radius: f64, width: u32) {
    let step = dot_step(width);
    let mut travelled = 0.0;
    let mut next = 0.0;

    for segment in path.windows(2) {
        let (a, b) = (segment[0], segment[1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dy);
        if length <= f64::EPSILON {
            continue;
        }

        while next <= travelled + length {
            let t = (next - travelled) / length;
            let point = (a.0 + dx * t, a.1 + dy * t);
            // A zero-length segment is a disc of the stroke radius.
            coverage.add_segment(point, point, radius);
            next += step;
        }

        travelled += length;
    }
}

/// Draw every committed stroke, in order.
pub fn draw_strokes(image: &mut RgbaImage, strokes: &[Stroke]) {
    for stroke in strokes {
        draw_stroke(image, stroke);
    }
}

/// Antialiased coverage of one stroke, in a box around its path.
///
/// Every segment writes the maximum coverage it reaches; the colour is
/// composited once, by [`Coverage::blend_into`]. That is what cairo does with
/// a single stroked path, and it keeps a translucent stroke translucent where
/// its own segments, caps, or later parts overlap.
struct Coverage {
    x0: u32,
    y0: u32,
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Coverage {
    /// Allocate a mask around `path`, clipped to the image.
    fn new(image: (u32, u32), path: &[(f64, f64)], radius: f64) -> Option<Self> {
        let reach = radius + 1.0;
        let (image_width, image_height) = image;
        let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
        let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);

        for &(x, y) in path {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }

        let left = (min_x - reach).floor().clamp(0.0, f64::from(image_width)) as u32;
        let top = (min_y - reach).floor().clamp(0.0, f64::from(image_height)) as u32;
        let right = ((max_x + reach).ceil().clamp(0.0, f64::from(image_width)) as u32).max(left);
        let bottom = ((max_y + reach).ceil().clamp(0.0, f64::from(image_height)) as u32).max(top);

        if left >= right || top >= bottom {
            return None;
        }

        let (width, height) = (right - left, bottom - top);
        Some(Self {
            x0: left,
            y0: top,
            width,
            height,
            data: vec![0; (width * height) as usize],
        })
    }

    /// Union the coverage of one segment (a zero-length segment is a disc).
    fn add_segment(&mut self, a: (f64, f64), b: (f64, f64), radius: f64) {
        let reach = radius + 1.0;
        let right_edge = self.x0 + self.width;
        let bottom_edge = self.y0 + self.height;
        let (origin_x, origin_y) = (f64::from(self.x0), f64::from(self.y0));

        let min_x = a.0.min(b.0) - reach;
        let max_x = a.0.max(b.0) + reach;
        let min_y = a.1.min(b.1) - reach;
        let max_y = a.1.max(b.1) + reach;

        let left = (min_x.floor().max(origin_x) as u32).min(right_edge);
        let right = (max_x.ceil().max(origin_x) as u32).min(right_edge);
        let top = (min_y.floor().max(origin_y) as u32).min(bottom_edge);
        let bottom = (max_y.ceil().max(origin_y) as u32).min(bottom_edge);

        if left >= right || top >= bottom {
            return;
        }

        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length_squared = dx * dx + dy * dy;

        for y in top..bottom {
            let row = (y - self.y0) * self.width;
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

                let value = (coverage * 255.0).round() as u8;
                let index = (row + (x - self.x0)) as usize;
                self.data[index] = self.data[index].max(value);
            }
        }
    }

    /// Composite the mask onto the image with one alpha per pixel.
    fn blend_into(&self, image: &mut RgbaImage, color: [u8; 3], opacity: f64) {
        for y in 0..self.height {
            let row = y * self.width;
            for x in 0..self.width {
                let coverage = self.data[(row + x) as usize];
                if coverage == 0 {
                    continue;
                }

                let alpha = f64::from(coverage) / 255.0 * opacity;
                blend(image, self.x0 + x, self.y0 + y, color, alpha);
            }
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
        patterned(kind, color, width, StrokePattern::Solid, points)
    }

    fn patterned(
        kind: StrokeKind,
        color: Color,
        width: u32,
        pattern: StrokePattern,
        points: Vec<(f64, f64)>,
    ) -> Stroke {
        Stroke {
            kind,
            color,
            width,
            pattern,
            points,
            opacity: if kind == StrokeKind::Highlighter {
                0.35
            } else {
                1.0
            },
        }
    }

    fn white(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]))
    }

    /// The test colour has blue = 0, so the blue channel measures the alpha
    /// composited over white.
    fn alpha_at(image: &RgbaImage, x: u32, y: u32) -> f64 {
        (255.0 - f64::from(image.get_pixel(x, y)[2])) / 255.0
    }

    fn max_alpha(image: &RgbaImage) -> f64 {
        image
            .pixels()
            .map(|pixel| (255.0 - f64::from(pixel[2])) / 255.0)
            .fold(0.0, f64::max)
    }

    /// A translucent yellow highlighter, among `points`.
    fn highlighter(points: Vec<(f64, f64)>, width: u32, opacity: f64) -> Stroke {
        Stroke {
            kind: StrokeKind::Highlighter,
            color: Color::rgb(255, 212, 0),
            width,
            pattern: StrokePattern::Solid,
            points,
            opacity,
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
    fn a_dense_highlighter_is_composited_once() {
        let mut image = white(40, 20);
        let points: Vec<(f64, f64)> = (0..=38).map(|x| (f64::from(x), 10.0)).collect();
        draw_stroke(&mut image, &highlighter(points, 10, 0.35));

        // Neighbouring capsules overlap along the whole path: the alpha must
        // stay at the stroke's own 0.35, not climb towards opaque.
        assert!((alpha_at(&image, 10, 10) - 0.35).abs() < 0.01);
        assert!((alpha_at(&image, 30, 10) - 0.35).abs() < 0.01);
        assert!(max_alpha(&image) < 0.36);
    }

    #[test]
    fn a_sparse_highlighter_has_no_beads() {
        let mut image = white(44, 20);
        let points = vec![(2.0, 10.0), (14.0, 10.0), (26.0, 10.0), (38.0, 10.0)];
        draw_stroke(&mut image, &highlighter(points, 10, 0.35));

        // A sample point and the middle between two samples must be identical:
        // the old rasterizer blended every segment and made the samples darker.
        assert!((alpha_at(&image, 14, 10) - alpha_at(&image, 20, 10)).abs() < 0.005);
        assert!((alpha_at(&image, 20, 10) - 0.35).abs() < 0.01);
    }

    #[test]
    fn a_self_crossing_highlighter_does_not_darken() {
        let mut image = white(48, 40);
        let points = vec![
            (5.0, 20.0),
            (43.0, 20.0),
            (43.0, 8.0),
            (12.0, 8.0),
            (12.0, 34.0),
        ];
        draw_stroke(&mut image, &highlighter(points, 8, 0.35));

        // The last segment crosses the first at (12, 20): one stroke, one blend.
        assert!((alpha_at(&image, 12, 20) - alpha_at(&image, 30, 20)).abs() < 0.005);
        assert!(max_alpha(&image) < 0.36);
    }

    #[test]
    fn a_translucent_ellipse_does_not_darken_at_its_vertices() {
        let mut image = white(80, 60);
        let ellipse = Stroke {
            kind: StrokeKind::Ellipse,
            color: Color::rgb(255, 212, 0),
            width: 6,
            pattern: StrokePattern::Solid,
            points: vec![(10.0, 10.0), (70.0, 50.0)],
            opacity: 0.4,
        };
        draw_stroke(&mut image, &ellipse);

        // 128 segments meet at every vertex; blending each one would push the
        // alpha towards 0.9 instead of the 0.4 the stroke declares.
        assert!(max_alpha(&image) < 0.41);
    }

    #[test]
    fn a_single_point_stroke_draws_nothing() {
        let mut image = RgbaImage::from_pixel(4, 4, Rgba([0, 0, 0, 255]));
        let pen = stroke(StrokeKind::Pen, Color::rgb(9, 9, 9), 2, vec![(2.0, 2.0)]);
        draw_stroke(&mut image, &pen);
        assert_eq!(*image.get_pixel(2, 2), Rgba([0, 0, 0, 255]));
    }

    #[test]
    fn a_dashed_stroke_leaves_gaps() {
        let mut image = RgbaImage::from_pixel(100, 12, Rgba([255, 255, 255, 255]));
        let dashed = patterned(
            StrokeKind::Pen,
            Color::rgb(0, 0, 0),
            4,
            StrokePattern::Dashed,
            vec![(0.0, 6.0), (100.0, 6.0)],
        );
        draw_stroke(&mut image, &dashed);

        // dash = 12, gap = 8: x=5 is painted, x=16 falls in the first gap.
        assert_eq!(*image.get_pixel(5, 6), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(16, 6), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn a_dotted_stroke_paints_discs_with_spaces_between() {
        let mut image = RgbaImage::from_pixel(100, 12, Rgba([255, 255, 255, 255]));
        let dotted = patterned(
            StrokeKind::Pen,
            Color::rgb(0, 0, 0),
            4,
            StrokePattern::Dotted,
            vec![(0.0, 6.0), (100.0, 6.0)],
        );
        draw_stroke(&mut image, &dotted);

        // step = 8: the first dot sits at x=0, the middle of the gap at x=4.
        assert_eq!(*image.get_pixel(0, 6), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(4, 6), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn a_rectangle_paints_its_border_only() {
        let mut image = RgbaImage::from_pixel(40, 30, Rgba([255, 255, 255, 255]));
        let rectangle = stroke(
            StrokeKind::Rectangle,
            Color::rgb(0, 0, 0),
            4,
            vec![(5.0, 5.0), (35.0, 25.0)],
        );
        draw_stroke(&mut image, &rectangle);

        assert_eq!(*image.get_pixel(5, 15), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(20, 5), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(20, 15), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn an_ellipse_paints_its_arc_only() {
        let mut image = RgbaImage::from_pixel(60, 40, Rgba([255, 255, 255, 255]));
        let ellipse = stroke(
            StrokeKind::Ellipse,
            Color::rgb(0, 0, 0),
            4,
            vec![(10.0, 10.0), (50.0, 30.0)],
        );
        draw_stroke(&mut image, &ellipse);

        // Left extreme of the ellipse, on the horizontal diameter.
        assert_eq!(*image.get_pixel(10, 20), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(30, 20), Rgba([255, 255, 255, 255]));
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
