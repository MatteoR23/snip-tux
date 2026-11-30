//! Freeform selection masks.
//!
//! The freeform path is a closed polygon in logical coordinates. The captured
//! image is in device pixels, so the mask is rasterized at the target size with
//! the even-odd rule and then multiplied into the composed image's alpha
//! channel. Rasterizing instead of clipping keeps the export in `image` types,
//! which keeps the pipeline testable without GTK or cairo.
//!
//! A pixel is inside when its centre is inside the polygon. That is the same
//! convention cairo uses for antialiasing off, so a mask and a rendered overlay
//! agree on which pixels are selected.

use crate::display::Rect;

/// Rasterize a closed polygon into an 8-bit coverage mask.
///
/// The polygon must already be in the mask's coordinate space. Fewer than three
/// points, or a zero-sized mask, yields an all-zero mask: nothing is selected
/// rather than everything.
pub fn rasterize(polygon: &[(i32, i32)], width: u32, height: u32) -> Vec<u8> {
    let mut mask = vec![0u8; width as usize * height as usize];

    if polygon.len() < 3 || width == 0 || height == 0 {
        return mask;
    }

    let mut crossings: Vec<f64> = Vec::with_capacity(polygon.len());

    for row in 0..height {
        // Pixel centre, matching the renderer's convention.
        let scan = f64::from(row) + 0.5;
        crossings.clear();

        for index in 0..polygon.len() {
            let (x0, y0) = polygon[index];
            let (x1, y1) = polygon[(index + 1) % polygon.len()];
            let (x0, y0) = (f64::from(x0), f64::from(y0));
            let (x1, y1) = (f64::from(x1), f64::from(y1));

            // Half-open edges: a vertex shared by two edges is counted once.
            let crosses = (y0 <= scan && y1 > scan) || (y1 <= scan && y0 > scan);
            if !crosses {
                continue;
            }

            let t = (scan - y0) / (y1 - y0);
            crossings.push(x0 + t * (x1 - x0));
        }

        if crossings.len() < 2 {
            continue;
        }

        crossings.sort_by(f64::total_cmp);

        let row_start = row as usize * width as usize;
        for pair in crossings.chunks_exact(2) {
            let left = (pair[0] - 0.5).ceil().max(0.0) as usize;
            let right = (pair[1] - 0.5).ceil().clamp(0.0, f64::from(width)) as usize;

            for column in left..right {
                mask[row_start + column] = 255;
            }
        }
    }

    mask
}

/// Multiply a coverage mask into the alpha channel of RGBA pixels.
///
/// Both slices describe the same image; lengths are asserted rather than
/// silently truncating a capture.
pub fn apply(rgba: &mut [u8], mask: &[u8]) {
    assert_eq!(
        rgba.len(),
        mask.len() * 4,
        "a mask must have one byte per RGBA pixel"
    );

    for (pixel, coverage) in rgba.chunks_exact_mut(4).zip(mask) {
        if *coverage == 255 {
            continue;
        }
        let alpha = u16::from(pixel[3]) * u16::from(*coverage) / 255;
        pixel[3] = alpha as u8;
    }
}

/// Scale a polygon from logical to device pixels, rounding each vertex.
pub fn scale_polygon(points: &[(i32, i32)], scale: f64) -> Vec<(i32, i32)> {
    if !(scale.is_finite() && scale > 0.0) {
        return points.to_vec();
    }

    points
        .iter()
        .map(|(x, y)| {
            (
                (f64::from(*x) * scale).round() as i32,
                (f64::from(*y) * scale).round() as i32,
            )
        })
        .collect()
}

/// Mask for a path already in mask coordinates, sized from its bounding box.
///
/// Returns `None` when the path has no area to fill.
pub fn for_bounds(polygon: &[(i32, i32)], bounds: Rect) -> Option<(u32, u32, Vec<u8>)> {
    if bounds.is_empty() || polygon.len() < 3 {
        return None;
    }

    // Shift the polygon into mask space: the mask covers the bounding box, so
    // its first pixel is the box origin.
    let local: Vec<(i32, i32)> = polygon
        .iter()
        .map(|(x, y)| (x - bounds.x, y - bounds.y))
        .collect();

    let mask = rasterize(&local, bounds.width, bounds.height);
    Some((bounds.width, bounds.height, mask))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(mask: &[u8], width: u32, x: u32, y: u32) -> u8 {
        mask[(y * width + x) as usize]
    }

    #[test]
    fn a_square_fills_exactly_its_pixels() {
        let polygon = [(0, 0), (10, 0), (10, 10), (0, 10)];
        let mask = rasterize(&polygon, 12, 12);

        for y in 0..10 {
            for x in 0..10 {
                assert_eq!(at(&mask, 12, x, y), 255, "inside ({x},{y})");
            }
        }

        for (x, y) in [(10, 10), (11, 0), (0, 11), (11, 11)] {
            assert_eq!(at(&mask, 12, x, y), 0, "outside ({x},{y})");
        }
    }

    #[test]
    fn a_triangle_leaves_the_rest_empty() {
        let polygon = [(0, 0), (10, 0), (0, 10)];
        let mask = rasterize(&polygon, 10, 10);

        assert_eq!(at(&mask, 10, 1, 1), 255);
        assert_eq!(at(&mask, 10, 8, 8), 0);
        assert_eq!(at(&mask, 10, 0, 9), 0);
    }

    #[test]
    fn the_even_odd_rule_keeps_a_hole_empty() {
        // A ring: outer square clockwise, inner square counter-clockwise.
        let polygon = [
            (0, 0),
            (20, 0),
            (20, 20),
            (0, 20),
            (0, 0),
            (5, 5),
            (5, 15),
            (15, 15),
            (15, 5),
            (5, 5),
        ];
        let mask = rasterize(&polygon, 20, 20);

        assert_eq!(at(&mask, 20, 1, 1), 255, "the ring is filled");
        assert_eq!(at(&mask, 20, 10, 10), 0, "the hole is empty");
        assert_eq!(at(&mask, 20, 12, 3), 255, "the ring top is filled");
    }

    #[test]
    fn degenerate_paths_select_nothing() {
        let mask = rasterize(&[(1, 1), (2, 2)], 4, 4);
        assert!(mask.iter().all(|value| *value == 0));

        let empty = rasterize(&[], 0, 0);
        assert!(empty.is_empty());
    }

    #[test]
    fn applying_a_mask_zeroes_the_alpha_outside() {
        let mut rgba = vec![10u8, 20, 30, 255];
        let mask = vec![0u8];
        apply(&mut rgba, &mask);
        assert_eq!(rgba, vec![10, 20, 30, 0]);

        let mut rgba = vec![10u8, 20, 30, 255];
        apply(&mut rgba, &[255u8]);
        assert_eq!(rgba, vec![10, 20, 30, 255]);

        // Half coverage halves the alpha and leaves the colour alone.
        let mut rgba = vec![10u8, 20, 30, 200];
        apply(&mut rgba, &[128u8]);
        assert_eq!(&rgba[..3], &[10, 20, 30]);
        assert!(rgba[3] > 95 && rgba[3] < 105, "{}", rgba[3]);
    }

    #[test]
    fn scaling_follows_the_scale_factor() {
        assert_eq!(scale_polygon(&[(1, 2), (3, 4)], 2.0), vec![(2, 4), (6, 8)]);
        assert_eq!(scale_polygon(&[(1, 1)], 1.5), vec![(2, 2)]);
        // An invalid scale leaves the input untouched instead of collapsing it.
        assert_eq!(scale_polygon(&[(1, 2)], 0.0), vec![(1, 2)]);
        assert_eq!(scale_polygon(&[(1, 2)], f64::NAN), vec![(1, 2)]);
    }

    #[test]
    fn a_mask_for_bounds_is_shifted_into_mask_space() {
        let bounds = Rect::new(100, 50, 10, 10);
        // A square covering the whole bounding box, in logical coordinates.
        let polygon = [(100, 50), (110, 50), (110, 60), (100, 60)];

        let (width, height, mask) = for_bounds(&polygon, bounds).expect("a mask");
        assert_eq!((width, height), (10, 10));
        assert!(mask.iter().all(|value| *value == 255));

        assert!(for_bounds(&[], bounds).is_none());
        assert!(for_bounds(&polygon, Rect::new(0, 0, 0, 0)).is_none());
    }
}
