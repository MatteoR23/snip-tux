//! Output layout and DPI math.
//!
//! This module is pure: no GTK, X11, or Wayland dependencies, and no I/O. The
//! rest of the application works in logical coordinates and converts to device
//! pixels per output here, so every rule below is unit-testable on any machine.
//!
//! Vocabulary:
//!
//! - **logical** coordinates: what the overlay draws and what the user selects.
//!   They may be negative on Wayland and in this model, and their origin is not
//!   necessarily `(0, 0)`.
//! - **device** pixels: an output's framebuffer. `device = logical * scale`.
//! - **upright** frame: an output's frame after its rotation has been applied,
//!   so it reads the right way up regardless of how it is physically mounted.
//!   This is what the editor consumes.

/// Rectangle in logical or device pixels.
///
/// The unit is implied by context: [`Output::logical`] is logical, while
/// [`Tile::source`] and [`Tile::dest`] are device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// A rectangle with no area. Such rectangles never contribute to a layout
    /// and never produce an export tile.
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Right edge, exclusive. `i64` so wide multi-monitor layouts cannot
    /// overflow.
    pub const fn right(&self) -> i64 {
        self.x as i64 + self.width as i64
    }

    /// Bottom edge, exclusive.
    pub const fn bottom(&self) -> i64 {
        self.y as i64 + self.height as i64
    }

    pub const fn area(&self) -> u64 {
        self.width as u64 * self.height as u64
    }

    pub fn contains(&self, point: (i32, i32)) -> bool {
        let (px, py) = (point.0 as i64, point.1 as i64);
        px >= self.x as i64 && px < self.right() && py >= self.y as i64 && py < self.bottom()
    }

    /// Normalize a drag between two corners.
    ///
    /// A selection may be dragged in any of the four directions; the resulting
    /// rectangle is always anchored at the top-left. A drag along a single axis
    /// produces an empty rectangle rather than a degenerate one.
    pub fn from_corners(a: (i32, i32), b: (i32, i32)) -> Self {
        let x = a.0.min(b.0);
        let y = a.1.min(b.1);
        let width = a.0.abs_diff(b.0);
        let height = a.1.abs_diff(b.1);
        Self::new(x, y, width, height)
    }

    /// Overlap between two rectangles, or `None` when they do not touch.
    pub fn intersection(&self, other: &Rect) -> Option<Rect> {
        if self.is_empty() || other.is_empty() {
            return None;
        }

        let left = (self.x as i64).max(other.x as i64);
        let top = (self.y as i64).max(other.y as i64);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());

        if left >= right || top >= bottom {
            return None;
        }

        Some(Rect::new(
            left as i32,
            top as i32,
            (right - left) as u32,
            (bottom - top) as u32,
        ))
    }

    /// Smallest rectangle containing both. Empty rectangles are ignored, so a
    /// detached output cannot stretch the desktop.
    pub fn union(&self, other: &Rect) -> Rect {
        match (self.is_empty(), other.is_empty()) {
            (true, true) => Rect::new(self.x, self.y, 0, 0),
            (true, false) => *other,
            (false, true) => *self,
            (false, false) => {
                let left = (self.x as i64).min(other.x as i64);
                let top = (self.y as i64).min(other.y as i64);
                let right = self.right().max(other.right());
                let bottom = self.bottom().max(other.bottom());
                Rect::new(
                    left as i32,
                    top as i32,
                    (right - left) as u32,
                    (bottom - top) as u32,
                )
            }
        }
    }
}

/// Rotation sent by the display server, clockwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
}

impl Transform {
    /// Whether the rotation swaps the frame's axes.
    pub const fn rotates_axes(&self) -> bool {
        matches!(self, Transform::Rotate90 | Transform::Rotate270)
    }

    /// Map a point from the upright frame to the raw framebuffer.
    ///
    /// `upright` is the size of the frame after rotation, `raw` the size before.
    /// The caller is expected to have derived them with
    /// [`Output::upright_size`] and [`Output::raw_size`], which guarantees the
    /// axes agree.
    pub fn upright_to_raw(&self, point: (u32, u32), upright: (u32, u32)) -> (u32, u32) {
        let (x, y) = point;
        let (uw, uh) = upright;
        match self {
            Transform::Normal => (x, y),
            Transform::Rotate180 => (uw - 1 - x, uh - 1 - y),
            // 90° clockwise: the raw frame is `(uh, uw)` and its bottom-left
            // column becomes the upright top row.
            Transform::Rotate90 => (y, uw - 1 - x),
            // 270° clockwise: the raw frame's top-right column becomes the
            // upright left column.
            Transform::Rotate270 => (uh - 1 - y, x),
        }
    }
}

/// One connected output.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub name: String,
    /// Position and size in logical coordinates, after rotation.
    pub logical: Rect,
    /// Device pixels per logical pixel. Fractional values are allowed.
    pub scale: f64,
    pub transform: Transform,
    pub primary: bool,
}

impl Output {
    /// Size of the frame after rotation is applied, in device pixels. This is
    /// the size the editor and the export planner work with.
    pub fn upright_size(&self) -> (u32, u32) {
        (
            scale_to_device(self.logical.width, self.scale),
            scale_to_device(self.logical.height, self.scale),
        )
    }

    /// Size of the framebuffer as delivered by the capture backend, before
    /// rotation. Rotated outputs deliver swapped axes.
    pub fn raw_size(&self) -> (u32, u32) {
        let (w, h) = self.upright_size();
        if self.transform.rotates_axes() {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// Convert a logical point inside this output into device pixels relative to
    /// the output's own top-left corner, in the upright frame.
    pub fn logical_to_upright(&self, point: (i32, i32)) -> (u32, u32) {
        let dx = (point.0 as i64 - self.logical.x as i64) as f64;
        let dy = (point.1 as i64 - self.logical.y as i64) as f64;
        let scale = self.effective_scale();
        (
            (dx * scale).round().max(0.0) as u32,
            (dy * scale).round().max(0.0) as u32,
        )
    }
}

/// A scale is only meaningful when positive and finite. Anything else is
/// treated as 1.0 so a malformed output cannot produce division by zero or a
/// zero-sized frame.
fn sanitized_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

impl Output {
    fn effective_scale(&self) -> f64 {
        sanitized_scale(self.scale)
    }
}

fn scale_to_device(value: u32, scale: f64) -> u32 {
    (value as f64 * sanitized_scale(scale)).round().max(0.0) as u32
}

/// Bounding box of the whole desktop, in logical coordinates.
///
/// Empty outputs are ignored, so an unconfigured connector cannot blow up the
/// canvas. Returns `None` when there is nothing to capture.
pub fn virtual_bounds(outputs: &[Output]) -> Option<Rect> {
    outputs
        .iter()
        .map(|output| output.logical)
        .filter(|rect| !rect.is_empty())
        .reduce(|acc, rect| acc.union(&rect))
}

/// One piece of an export, read from an output and written into the composed
/// image.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// Output this tile comes from, by connector name.
    pub output: String,
    /// Region to read from the output's upright frame, in device pixels.
    pub source: Rect,
    /// Where the region lands in the composed image, in device pixels.
    pub dest: Rect,
    /// The output's own scale, so a consumer knows whether the tile must be
    /// resampled (`source` and `dest` differ in size when it must).
    pub scale: f64,
}

/// How to compose a selection out of the per-output frames.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportPlan {
    /// Size of the composed image, in device pixels.
    pub size: (u32, u32),
    /// Scale of the composed image: the scale of the output with the largest
    /// intersection, per the mixed-DPI rule in `docs/architecture.md`.
    pub scale: f64,
    pub tiles: Vec<Tile>,
}

/// Plan the composition of `selection` out of `outputs`.
///
/// Returns `None` when the selection does not overlap any output, so callers
/// cannot accidentally produce a zero-sized image. The selection is clipped to
/// the virtual desktop first; a drag that leaves the layout is therefore safe.
///
/// Mirrored outputs share a logical rectangle. Only one of them is read, the
/// primary one when it is known, because they show the same pixels.
pub fn plan_export(selection: Rect, outputs: &[Output]) -> Option<ExportPlan> {
    let bounds = virtual_bounds(outputs)?;
    let selection = selection.intersection(&bounds)?;
    if selection.is_empty() {
        return None;
    }

    let mut hits: Vec<(&Output, Rect)> = Vec::new();
    for output in outputs {
        let Some(overlap) = selection.intersection(&output.logical) else {
            continue;
        };
        if overlap.is_empty() {
            continue;
        }

        if let Some(existing) = hits
            .iter_mut()
            .find(|(other, _)| other.logical == output.logical)
        {
            // Mirrored pair: keep the primary output's name and scale.
            if output.primary && !existing.0.primary {
                *existing = (output, overlap);
            }
            continue;
        }

        hits.push((output, overlap));
    }

    if hits.is_empty() {
        return None;
    }

    // Largest intersection wins. Ties keep the first output seen so the result
    // does not depend on iteration order.
    let mut dominant = hits[0].0.effective_scale();
    let mut dominant_area = hits[0].1.area();
    for (output, overlap) in &hits[1..] {
        if overlap.area() > dominant_area {
            dominant_area = overlap.area();
            dominant = output.effective_scale();
        }
    }

    let mut tiles = Vec::with_capacity(hits.len());
    for (output, overlap) in &hits {
        let scale = output.effective_scale();
        let dest = Rect::new(
            ((overlap.x as i64 - selection.x as i64) as f64 * dominant).round() as i32,
            ((overlap.y as i64 - selection.y as i64) as f64 * dominant).round() as i32,
            scale_to_device(overlap.width, dominant),
            scale_to_device(overlap.height, dominant),
        );
        let source = Rect::new(
            ((overlap.x as i64 - output.logical.x as i64) as f64 * scale).round() as i32,
            ((overlap.y as i64 - output.logical.y as i64) as f64 * scale).round() as i32,
            scale_to_device(overlap.width, scale),
            scale_to_device(overlap.height, scale),
        );
        tiles.push(Tile {
            output: output.name.clone(),
            source,
            dest,
            scale,
        });
    }

    Some(ExportPlan {
        size: (
            scale_to_device(selection.width, dominant),
            scale_to_device(selection.height, dominant),
        ),
        scale: dominant,
        tiles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(name: &str, x: i32, y: i32, w: u32, h: u32, scale: f64) -> Output {
        Output {
            name: name.to_owned(),
            logical: Rect::new(x, y, w, h),
            scale,
            transform: Transform::Normal,
            primary: false,
        }
    }

    fn rotated(name: &str, w: u32, h: u32, scale: f64, transform: Transform) -> Output {
        Output {
            name: name.to_owned(),
            logical: Rect::new(0, 0, w, h),
            scale,
            transform,
            primary: false,
        }
    }

    // --- Rect ---------------------------------------------------------

    #[test]
    fn from_corners_normalizes_every_drag_direction() {
        let expected = Rect::new(10, 20, 30, 40);
        let corners = [
            ((10, 20), (40, 60)),
            ((40, 60), (10, 20)),
            ((40, 20), (10, 60)),
            ((10, 60), (40, 20)),
        ];

        for (a, b) in corners {
            assert_eq!(Rect::from_corners(a, b), expected, "drag {a:?} -> {b:?}");
        }
    }

    #[test]
    fn from_corners_along_one_axis_is_empty() {
        assert!(Rect::from_corners((5, 5), (5, 40)).is_empty());
        assert!(Rect::from_corners((5, 5), (40, 5)).is_empty());
        assert!(Rect::from_corners((5, 5), (5, 5)).is_empty());
    }

    #[test]
    fn intersection_is_none_when_disjoint() {
        let a = Rect::new(0, 0, 10, 10);
        assert_eq!(a.intersection(&Rect::new(10, 0, 10, 10)), None);
        assert_eq!(a.intersection(&Rect::new(0, 10, 10, 10)), None);
        assert_eq!(a.intersection(&Rect::new(100, 100, 10, 10)), None);
    }

    #[test]
    fn intersection_clips_to_the_overlap() {
        let a = Rect::new(0, 0, 100, 100);
        let b = Rect::new(60, 70, 100, 100);
        assert_eq!(a.intersection(&b), Some(Rect::new(60, 70, 40, 30)));
    }

    #[test]
    fn contains_uses_a_half_open_interval() {
        let rect = Rect::new(10, 10, 5, 5);
        assert!(rect.contains((10, 10)));
        assert!(rect.contains((14, 14)));
        assert!(!rect.contains((15, 15)));
        assert!(!rect.contains((9, 10)));
    }

    // --- virtual_bounds -----------------------------------------------

    #[test]
    fn virtual_bounds_of_side_by_side_outputs() {
        let outputs = [
            output("HDMI-1", 0, 0, 1920, 1080, 1.0),
            output("DP-1", 1920, 0, 2560, 1440, 1.0),
        ];
        assert_eq!(virtual_bounds(&outputs), Some(Rect::new(0, 0, 4480, 1440)));
    }

    #[test]
    fn virtual_bounds_handles_negative_origin() {
        // Wayland places the left monitor at a negative x. The model must keep
        // the origin negative instead of clamping it to zero.
        let outputs = [
            output("DP-1", 0, 0, 1920, 1080, 1.0),
            output("DP-2", -1920, 0, 1920, 1080, 1.0),
        ];
        assert_eq!(
            virtual_bounds(&outputs),
            Some(Rect::new(-1920, 0, 3840, 1080))
        );
    }

    #[test]
    fn virtual_bounds_handles_a_stacked_layout() {
        let outputs = [
            output("eDP-1", 0, 0, 1920, 1080, 1.0),
            output("DP-1", 0, 1080, 1920, 1080, 1.0),
        ];
        assert_eq!(virtual_bounds(&outputs), Some(Rect::new(0, 0, 1920, 2160)));
    }

    #[test]
    fn virtual_bounds_ignores_empty_outputs() {
        let outputs = [
            output("eDP-1", 0, 0, 1920, 1080, 1.0),
            output("DP-9", 5000, 5000, 0, 0, 1.0),
        ];
        assert_eq!(virtual_bounds(&outputs), Some(Rect::new(0, 0, 1920, 1080)));
    }

    #[test]
    fn virtual_bounds_is_none_without_outputs() {
        assert_eq!(virtual_bounds(&[]), None);
    }

    // --- DPI and rotation ---------------------------------------------

    #[test]
    fn upright_size_follows_the_scale() {
        assert_eq!(
            rotated("eDP-1", 1920, 1080, 1.0, Transform::Normal).upright_size(),
            (1920, 1080)
        );
        assert_eq!(
            rotated("eDP-1", 1920, 1080, 2.0, Transform::Normal).upright_size(),
            (3840, 2160)
        );
        // Fractional scales round to the nearest device pixel.
        assert_eq!(
            rotated("eDP-1", 1280, 720, 1.5, Transform::Normal).upright_size(),
            (1920, 1080)
        );
    }

    #[test]
    fn raw_size_swaps_axes_only_when_rotated() {
        let upright = |t| rotated("eDP-1", 1920, 1080, 1.0, t);
        assert_eq!(upright(Transform::Normal).raw_size(), (1920, 1080));
        assert_eq!(upright(Transform::Rotate180).raw_size(), (1920, 1080));
        assert_eq!(upright(Transform::Rotate90).raw_size(), (1080, 1920));
        assert_eq!(upright(Transform::Rotate270).raw_size(), (1080, 1920));
    }

    #[test]
    fn invalid_scale_falls_back_to_one() {
        let broken = rotated("eDP-1", 1280, 720, 0.0, Transform::Normal);
        assert_eq!(broken.upright_size(), (1280, 720));

        let nan = rotated("eDP-1", 1280, 720, f64::NAN, Transform::Normal);
        assert_eq!(nan.upright_size(), (1280, 720));
    }

    #[test]
    fn upright_to_raw_matches_the_rotation() {
        // 4x2 upright, so the raw frame is 2x4 for the quarter turns.
        let upright = (4, 2);

        assert_eq!(Transform::Normal.upright_to_raw((0, 0), upright), (0, 0));
        assert_eq!(Transform::Rotate180.upright_to_raw((0, 0), upright), (3, 1));
        // 90° clockwise: upright top-left comes from the raw bottom-left.
        assert_eq!(Transform::Rotate90.upright_to_raw((0, 0), upright), (0, 3));
        // 270° clockwise: upright top-left comes from the raw top-right.
        assert_eq!(Transform::Rotate270.upright_to_raw((0, 0), upright), (1, 0));
    }

    #[test]
    fn logical_to_upright_is_relative_to_the_output() {
        let monitor = output("DP-2", -1920, 0, 1920, 1080, 2.0);
        assert_eq!(monitor.logical_to_upright((-1920, 0)), (0, 0));
        assert_eq!(monitor.logical_to_upright((-1919, 10)), (2, 20));
        assert_eq!(monitor.logical_to_upright((0, 1080)), (3840, 2160));
    }

    // --- plan_export ---------------------------------------------------

    #[test]
    fn plan_export_is_none_without_overlap() {
        let outputs = [output("eDP-1", 0, 0, 1920, 1080, 1.0)];
        assert_eq!(plan_export(Rect::new(5000, 5000, 100, 100), &outputs), None);
    }

    #[test]
    fn plan_export_is_none_for_an_empty_selection() {
        let outputs = [output("eDP-1", 0, 0, 1920, 1080, 1.0)];
        assert_eq!(plan_export(Rect::new(10, 10, 0, 40), &outputs), None);
    }

    #[test]
    fn plan_export_on_one_output_is_pixel_exact() {
        let outputs = [output("eDP-1", 0, 0, 1920, 1080, 1.0)];
        let plan = plan_export(Rect::new(100, 200, 300, 400), &outputs).expect("overlap");

        assert_eq!(plan.size, (300, 400));
        assert_eq!(plan.scale, 1.0);
        assert_eq!(
            plan.tiles,
            vec![Tile {
                output: "eDP-1".to_owned(),
                source: Rect::new(100, 200, 300, 400),
                dest: Rect::new(0, 0, 300, 400),
                scale: 1.0,
            }]
        );
    }

    #[test]
    fn plan_export_doubles_everything_at_scale_two() {
        let outputs = [output("eDP-1", 0, 0, 960, 540, 2.0)];
        let plan = plan_export(Rect::new(10, 20, 100, 50), &outputs).expect("overlap");

        assert_eq!(plan.size, (200, 100));
        assert_eq!(plan.tiles[0].source, Rect::new(20, 40, 200, 100));
        assert_eq!(plan.tiles[0].dest, Rect::new(0, 0, 200, 100));
    }

    #[test]
    fn plan_export_stitches_two_outputs_at_the_same_scale() {
        let outputs = [
            output("DP-1", 0, 0, 1920, 1080, 1.0),
            output("DP-2", 1920, 0, 1920, 1080, 1.0),
        ];
        let plan = plan_export(Rect::new(1000, 0, 1800, 1080), &outputs).expect("overlap");

        assert_eq!(plan.size, (1800, 1080));
        assert_eq!(plan.tiles.len(), 2);

        let left = &plan.tiles[0];
        assert_eq!(left.source, Rect::new(1000, 0, 920, 1080));
        assert_eq!(left.dest, Rect::new(0, 0, 920, 1080));

        let right = &plan.tiles[1];
        assert_eq!(right.source, Rect::new(0, 0, 880, 1080));
        assert_eq!(right.dest, Rect::new(920, 0, 880, 1080));
    }

    #[test]
    fn plan_export_handles_a_negative_origin() {
        let outputs = [
            output("DP-2", -1920, 0, 1920, 1080, 1.0),
            output("DP-1", 0, 0, 1920, 1080, 1.0),
        ];
        let plan = plan_export(Rect::new(-1920, 0, 3840, 1080), &outputs).expect("overlap");

        assert_eq!(plan.size, (3840, 1080));
        assert_eq!(plan.tiles[0].source, Rect::new(0, 0, 1920, 1080));
        assert_eq!(plan.tiles[0].dest, Rect::new(0, 0, 1920, 1080));
        assert_eq!(plan.tiles[1].dest, Rect::new(1920, 0, 1920, 1080));
    }

    #[test]
    fn plan_export_uses_the_dominant_scale_on_mixed_dpi() {
        // 1920x1080 at 1x next to 1280x720 at 1.5x, which is 1920x1080 device.
        let outputs = [
            output("DP-1", 0, 0, 1920, 1080, 1.0),
            output("DP-2", 1920, 0, 1280, 720, 1.5),
        ];
        let plan = plan_export(Rect::new(0, 0, 3200, 1080), &outputs).expect("overlap");

        // The 1x output covers more area, so the composed image stays at 1x.
        assert_eq!(plan.scale, 1.0);
        assert_eq!(plan.size, (3200, 1080));

        let hd = &plan.tiles[0];
        assert_eq!(hd.source, Rect::new(0, 0, 1920, 1080));
        assert_eq!(hd.dest, Rect::new(0, 0, 1920, 1080));

        // The HiDPI tile is read at full device resolution but written 1:1
        // with the logical layout, so it must be downscaled by the consumer.
        // Its height is clipped to the output: the monitor is only 720 logical
        // pixels tall even though the 1x one is 1080.
        let hidpi = &plan.tiles[1];
        assert_eq!(hidpi.scale, 1.5);
        assert_eq!(hidpi.source, Rect::new(0, 0, 1920, 1080));
        assert_eq!(hidpi.dest, Rect::new(1920, 0, 1280, 720));
    }

    #[test]
    fn plan_export_keeps_the_hidpi_scale_when_it_covers_more() {
        let outputs = [
            output("DP-1", 0, 0, 640, 360, 1.0),
            output("DP-2", 640, 0, 2560, 1440, 2.0),
        ];
        let plan = plan_export(Rect::new(0, 0, 3200, 1440), &outputs).expect("overlap");

        assert_eq!(plan.scale, 2.0);
        assert_eq!(plan.size, (6400, 2880));
        // The small 1x output is upscaled into the 2x composition.
        assert_eq!(plan.tiles[0].source, Rect::new(0, 0, 640, 360));
        assert_eq!(plan.tiles[0].dest, Rect::new(0, 0, 1280, 720));
    }

    #[test]
    fn plan_export_reads_mirrored_outputs_once() {
        let mut primary = output("DP-1", 0, 0, 1920, 1080, 1.0);
        primary.primary = true;
        let mirror = output("HDMI-1", 0, 0, 1920, 1080, 1.0);

        let outputs = [mirror, primary];
        let plan = plan_export(Rect::new(0, 0, 1920, 1080), &outputs).expect("overlap");

        assert_eq!(plan.tiles.len(), 1);
        assert_eq!(plan.tiles[0].output, "DP-1");
        assert_eq!(plan.size, (1920, 1080));
    }

    #[test]
    fn plan_export_clips_a_selection_larger_than_the_desktop() {
        let outputs = [output("eDP-1", 0, 0, 1920, 1080, 1.0)];
        let plan = plan_export(Rect::new(-500, -500, 3000, 3000), &outputs).expect("overlap");

        assert_eq!(plan.size, (1920, 1080));
        assert_eq!(plan.tiles[0].dest, Rect::new(0, 0, 1920, 1080));
    }

    #[test]
    fn plan_export_skips_outputs_the_selection_misses() {
        let outputs = [
            output("DP-1", 0, 0, 1920, 1080, 1.0),
            output("DP-2", 1920, 0, 1920, 1080, 1.0),
        ];
        let plan = plan_export(Rect::new(100, 100, 200, 200), &outputs).expect("overlap");

        assert_eq!(plan.tiles.len(), 1);
        assert_eq!(plan.tiles[0].output, "DP-1");
    }
}
