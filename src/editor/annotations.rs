//! Vector annotations and undo/redo.
//!
//! Annotations are stored as operations, not pixels: the editor can undo,
//! redo, and re-render at export resolution. Rasterization happens once, in
//! [`super::render`], when the document is flattened.

use crate::config::{Color, StrokePattern};

/// What a stroke draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeKind {
    Pen,
    Highlighter,
    /// A straight line from the first point to the last.
    Ruler,
    /// The outline of the box between two opposite corners.
    Rectangle,
    /// The outline of the ellipse inscribed in the box between two corners.
    Ellipse,
}

impl StrokeKind {
    /// Whether the stroke keeps only its two endpoints while dragging.
    pub const fn is_shape(&self) -> bool {
        matches!(
            self,
            StrokeKind::Ruler | StrokeKind::Rectangle | StrokeKind::Ellipse
        )
    }
}

/// One stroke, in image pixel coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub kind: StrokeKind,
    pub color: Color,
    pub width: u32,
    pub pattern: StrokePattern,
    pub points: Vec<(f64, f64)>,
    /// 0.0–1.0; the highlighter is translucent so text stays readable.
    pub opacity: f64,
}

/// A minimal distance between accepted samples, in image pixels. A mouse at
/// 1000 Hz would otherwise store thousands of points for a short stroke.
const MIN_SAMPLE_DISTANCE: f64 = 1.0;

/// Maximum points per stroke; the path is decimated when it is reached.
const MAX_POINTS: usize = 2048;

#[derive(Debug, Default, Clone)]
pub struct Annotations {
    items: Vec<Stroke>,
    undone: Vec<Stroke>,
    current: Option<Stroke>,
}

impl Annotations {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn items(&self) -> &[Stroke] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn in_progress(&self) -> Option<&Stroke> {
        self.current.as_ref()
    }

    pub fn can_undo(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Start a stroke at `at`.
    pub fn begin(
        &mut self,
        kind: StrokeKind,
        color: Color,
        width: u32,
        pattern: StrokePattern,
        at: (f64, f64),
    ) {
        let opacity = match kind {
            StrokeKind::Highlighter => 0.35,
            _ => 1.0,
        };

        self.current = Some(Stroke {
            kind,
            color,
            width,
            pattern,
            points: vec![at],
            opacity,
        });
        // A new edit invalidates the redo stack, as in every editor.
        self.undone.clear();
    }

    /// Extend the stroke in progress. Rulers and shapes keep only the endpoints.
    pub fn extend(&mut self, at: (f64, f64)) {
        let Some(stroke) = self.current.as_mut() else {
            return;
        };

        if stroke.kind.is_shape() {
            if stroke.points.len() >= 2 {
                stroke.points[1] = at;
            } else {
                stroke.points.push(at);
            }
            return;
        }

        let Some(&last) = stroke.points.last() else {
            stroke.points.push(at);
            return;
        };

        if (at.0 - last.0).hypot(at.1 - last.1) < MIN_SAMPLE_DISTANCE {
            return;
        }

        if stroke.points.len() >= MAX_POINTS {
            // Keep every other sample, plus the new one.
            let mut reduced: Vec<(f64, f64)> = stroke
                .points
                .iter()
                .enumerate()
                .filter(|(index, _)| index % 2 == 0)
                .map(|(_, point)| *point)
                .collect();
            reduced.push(at);
            stroke.points = reduced;
        } else {
            stroke.points.push(at);
        }
    }

    /// Commit the stroke in progress. Strokes with a single point are dropped:
    /// a click without a drag should not leave a dot.
    pub fn finish(&mut self) -> bool {
        let Some(stroke) = self.current.take() else {
            return false;
        };

        if stroke.points.len() < 2 {
            return false;
        }

        // A click inside a shape tool, or a drag that never grew, leaves a
        // zero-height outline that only looks like a glitch.
        if matches!(stroke.kind, StrokeKind::Rectangle | StrokeKind::Ellipse) {
            let (a, b) = (stroke.points[0], stroke.points[1]);
            if (a.0 - b.0).abs() < 1.0 || (a.1 - b.1).abs() < 1.0 {
                return false;
            }
        }

        self.items.push(stroke);
        true
    }

    /// Alias used by the UI: a straight ruler segment is two points, so it is
    /// committed like any other stroke.
    pub fn finish_stroke(&mut self) -> bool {
        self.finish()
    }

    pub fn undo(&mut self) -> bool {
        match self.items.pop() {
            Some(stroke) => {
                self.undone.push(stroke);
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.undone.pop() {
            Some(stroke) => {
                self.items.push(stroke);
                true
            }
            None => false,
        }
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.items.len() {
            return false;
        }
        self.undone.push(self.items.remove(index));
        // Removal is not an undoable "redo" of the same stroke; keep the stack
        // consistent by clearing redo, as the eraser is a destructive edit.
        self.undone.clear();
        true
    }

    /// Index of the topmost stroke within `tolerance` of `point`, for the
    /// eraser. Topmost means the most recent stroke.
    pub fn hit_test(&self, point: (f64, f64), tolerance: f64) -> Option<usize> {
        self.items
            .iter()
            .enumerate()
            .rev()
            .find(|(_, stroke)| {
                let reach = tolerance + f64::from(stroke.width) / 2.0;
                polyline_distance(&outline(stroke), point) <= reach
            })
            .map(|(index, _)| index)
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.undone.clear();
        self.current = None;
    }
}

/// The path a stroke paints, in image pixels.
///
/// Freehand strokes are their samples; a rectangle becomes four corners and an
/// ellipse a closed polygon. Drawing, preview and hit testing all go through
/// this function, so they cannot disagree on where a shape is.
pub fn outline(stroke: &Stroke) -> Vec<(f64, f64)> {
    if !matches!(stroke.kind, StrokeKind::Rectangle | StrokeKind::Ellipse)
        || stroke.points.len() < 2
    {
        return stroke.points.clone();
    }

    let (a, b) = (stroke.points[0], stroke.points[1]);

    if stroke.kind == StrokeKind::Rectangle {
        let (left, right) = (a.0.min(b.0), a.0.max(b.0));
        let (top, bottom) = (a.1.min(b.1), a.1.max(b.1));
        return vec![
            (left, top),
            (right, top),
            (right, bottom),
            (left, bottom),
            (left, top),
        ];
    }

    const SEGMENTS: usize = 128;
    let center = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let radii = ((a.0 - b.0).abs() / 2.0, (a.1 - b.1).abs() / 2.0);
    let mut points = Vec::with_capacity(SEGMENTS + 1);

    for step in 0..SEGMENTS {
        let angle = std::f64::consts::TAU * step as f64 / SEGMENTS as f64;
        points.push((
            center.0 + radii.0 * angle.cos(),
            center.1 + radii.1 * angle.sin(),
        ));
    }
    // Close with the exact first point: cos(TAU) is 1 but sin(TAU) is not 0,
    // and a hairline gap would show at high zoom.
    points.push(points[0]);

    points
}

/// Shortest distance from `point` to a polyline, or infinity for an empty path.
pub fn polyline_distance(points: &[(f64, f64)], point: (f64, f64)) -> f64 {
    if points.is_empty() {
        return f64::INFINITY;
    }

    if points.len() == 1 {
        return (point.0 - points[0].0).hypot(point.1 - points[0].1);
    }

    points
        .windows(2)
        .map(|segment| segment_distance(segment[0], segment[1], point))
        .fold(f64::INFINITY, f64::min)
}

/// Distance from `point` to the segment `a`–`b`.
pub fn segment_distance(a: (f64, f64), b: (f64, f64), point: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length_squared = dx * dx + dy * dy;

    if length_squared <= f64::EPSILON {
        return (point.0 - a.0).hypot(point.1 - a.1);
    }

    let t = (((point.0 - a.0) * dx + (point.1 - a.1) * dy) / length_squared).clamp(0.0, 1.0);
    let closest = (a.0 + t * dx, a.1 + t * dy);
    (point.0 - closest.0).hypot(point.1 - closest.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn red() -> Color {
        Color::rgb(255, 0, 0)
    }

    #[test]
    fn a_finished_stroke_is_undoable_and_redoable() {
        let mut annotations = Annotations::new();
        annotations.begin(StrokeKind::Pen, red(), 3, StrokePattern::Solid, (0.0, 0.0));
        annotations.extend((10.0, 10.0));
        assert!(annotations.finish());

        assert_eq!(annotations.items().len(), 1);
        assert!(annotations.can_undo());
        assert!(!annotations.can_redo());

        assert!(annotations.undo());
        assert!(annotations.items().is_empty());
        assert!(annotations.can_redo());

        assert!(annotations.redo());
        assert_eq!(annotations.items().len(), 1);
        assert!(!annotations.can_redo());
    }

    #[test]
    fn a_click_without_drag_is_dropped() {
        let mut annotations = Annotations::new();
        annotations.begin(StrokeKind::Pen, red(), 3, StrokePattern::Solid, (5.0, 5.0));
        assert!(!annotations.finish());
        assert!(annotations.items().is_empty());
    }

    #[test]
    fn a_ruler_keeps_only_its_endpoints() {
        let mut annotations = Annotations::new();
        annotations.begin(
            StrokeKind::Ruler,
            red(),
            2,
            StrokePattern::Solid,
            (0.0, 0.0),
        );
        annotations.extend((10.0, 10.0));
        annotations.extend((20.0, 20.0));
        annotations.finish();

        let stroke = &annotations.items()[0];
        assert_eq!(stroke.points, vec![(0.0, 0.0), (20.0, 20.0)]);
    }

    #[test]
    fn the_highlighter_is_translucent() {
        let mut annotations = Annotations::new();
        annotations.begin(
            StrokeKind::Highlighter,
            red(),
            18,
            StrokePattern::Solid,
            (0.0, 0.0),
        );
        let stroke = annotations.in_progress().expect("in progress");
        assert!(stroke.opacity < 0.5);
    }

    #[test]
    fn a_new_stroke_clears_the_redo_stack() {
        let mut annotations = Annotations::new();
        annotations.begin(StrokeKind::Pen, red(), 3, StrokePattern::Solid, (0.0, 0.0));
        annotations.extend((10.0, 0.0));
        annotations.finish();
        annotations.undo();

        annotations.begin(StrokeKind::Pen, red(), 3, StrokePattern::Solid, (0.0, 5.0));
        annotations.extend((10.0, 5.0));
        annotations.finish();

        assert!(!annotations.can_redo());
    }

    #[test]
    fn samples_closer_than_the_threshold_are_ignored() {
        let mut annotations = Annotations::new();
        annotations.begin(StrokeKind::Pen, red(), 3, StrokePattern::Solid, (0.0, 0.0));
        annotations.extend((0.4, 0.4));
        annotations.extend((0.6, 0.6));
        annotations.extend((2.0, 0.0));

        let points = &annotations.in_progress().unwrap().points;
        assert_eq!(points.len(), 2, "{points:?}");
    }

    #[test]
    fn the_vertex_budget_is_enforced() {
        let mut annotations = Annotations::new();
        annotations.begin(StrokeKind::Pen, red(), 3, StrokePattern::Solid, (0.0, 0.0));
        for step in 1..(MAX_POINTS as i64 + 100) {
            annotations.extend((step as f64, (step % 2) as f64));
        }
        let points = &annotations.in_progress().unwrap().points;
        assert!(points.len() <= MAX_POINTS + 2, "{}", points.len());
    }

    #[test]
    fn clearing_removes_every_stroke_and_the_redo_stack() {
        let mut annotations = Annotations::new();
        annotations.begin(StrokeKind::Pen, red(), 3, StrokePattern::Solid, (0.0, 0.0));
        annotations.extend((10.0, 0.0));
        annotations.finish();
        annotations.undo();

        annotations.clear();

        assert!(annotations.items().is_empty());
        assert!(!annotations.can_undo());
        assert!(!annotations.can_redo());
        assert!(annotations.in_progress().is_none());
    }

    #[test]
    fn the_eraser_finds_the_topmost_stroke_near_the_pointer() {
        let mut annotations = Annotations::new();
        annotations.begin(StrokeKind::Pen, red(), 4, StrokePattern::Solid, (0.0, 0.0));
        annotations.extend((100.0, 0.0));
        annotations.finish();

        annotations.begin(
            StrokeKind::Pen,
            red(),
            4,
            StrokePattern::Solid,
            (0.0, 100.0),
        );
        annotations.extend((100.0, 100.0));
        annotations.finish();

        // Near the first stroke, well away from the second.
        let hit = annotations.hit_test((50.0, 2.0), 2.0).expect("a hit");
        assert_eq!(hit, 0);

        assert!(annotations.hit_test((50.0, 50.0), 2.0).is_none());

        assert!(annotations.remove(hit));
        assert_eq!(annotations.items().len(), 1);
        assert!(!annotations.can_redo(), "removal is destructive");
    }

    #[test]
    fn a_shape_needs_an_area_to_be_committed() {
        let mut annotations = Annotations::new();
        annotations.begin(
            StrokeKind::Rectangle,
            red(),
            3,
            StrokePattern::Solid,
            (10.0, 10.0),
        );
        annotations.extend((10.4, 10.4));
        assert!(!annotations.finish(), "a click must not leave a shape");
        assert!(annotations.items().is_empty());
    }

    #[test]
    fn a_shape_keeps_only_its_two_corners() {
        let mut annotations = Annotations::new();
        annotations.begin(
            StrokeKind::Ellipse,
            red(),
            3,
            StrokePattern::Dashed,
            (10.0, 20.0),
        );
        annotations.extend((30.0, 40.0));
        annotations.extend((50.0, 60.0));
        annotations.finish();

        let stroke = &annotations.items()[0];
        assert_eq!(stroke.points, vec![(10.0, 20.0), (50.0, 60.0)]);
        assert_eq!(stroke.pattern, StrokePattern::Dashed);
    }

    #[test]
    fn a_rectangle_outline_is_a_closed_box_in_any_direction() {
        let mut annotations = Annotations::new();
        annotations.begin(
            StrokeKind::Rectangle,
            red(),
            3,
            StrokePattern::Solid,
            (40.0, 30.0),
        );
        annotations.extend((10.0, 10.0));
        annotations.finish();

        let path = outline(&annotations.items()[0]);
        assert_eq!(path.len(), 5);
        assert_eq!(path[0], (10.0, 10.0));
        assert_eq!(path[1], (40.0, 10.0));
        assert_eq!(path[2], (40.0, 30.0));
        assert_eq!(path[3], (10.0, 30.0));
        assert_eq!(path[0], path[4], "the outline is closed");
    }

    #[test]
    fn an_ellipse_outline_touches_its_bounding_box() {
        let mut annotations = Annotations::new();
        annotations.begin(
            StrokeKind::Ellipse,
            red(),
            3,
            StrokePattern::Solid,
            (0.0, 0.0),
        );
        annotations.extend((100.0, 60.0));
        annotations.finish();

        let path = outline(&annotations.items()[0]);
        assert_eq!(path.len(), 129);
        assert_eq!(path[0], path[128], "the outline is closed");

        let xs: Vec<f64> = path.iter().map(|point| point.0).collect();
        let ys: Vec<f64> = path.iter().map(|point| point.1).collect();
        let min_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
        let max_y = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);

        assert!((min_x - 0.0).abs() < 1e-9);
        assert!((max_x - 100.0).abs() < 1e-9);
        assert!((min_y - 0.0).abs() < 1e-9);
        assert!((max_y - 60.0).abs() < 1e-9);
    }

    #[test]
    fn the_eraser_hits_a_shape_border_but_not_its_inside() {
        let mut annotations = Annotations::new();
        annotations.begin(
            StrokeKind::Rectangle,
            red(),
            4,
            StrokePattern::Solid,
            (10.0, 10.0),
        );
        annotations.extend((110.0, 70.0));
        annotations.finish();

        assert_eq!(annotations.hit_test((10.0, 40.0), 3.0), Some(0));
        assert_eq!(annotations.hit_test((60.0, 70.0), 3.0), Some(0));
        assert!(annotations.hit_test((60.0, 40.0), 3.0).is_none());
    }

    #[test]
    fn distance_to_a_segment_is_clamped_to_the_endpoints() {
        assert!((segment_distance((0.0, 0.0), (10.0, 0.0), (5.0, 3.0)) - 3.0).abs() < 1e-9);
        assert!((segment_distance((0.0, 0.0), (10.0, 0.0), (-5.0, 0.0)) - 5.0).abs() < 1e-9);
        assert!((segment_distance((0.0, 0.0), (10.0, 0.0), (15.0, 0.0)) - 5.0).abs() < 1e-9);
        // A degenerate segment is a point.
        assert!((segment_distance((2.0, 2.0), (2.0, 2.0), (2.0, 5.0)) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn distance_to_a_polyline_uses_the_closest_leg() {
        let points = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        assert!((polyline_distance(&points, (10.0, 5.0)) - 0.0).abs() < 1e-9);
        assert!((polyline_distance(&points, (0.0, 5.0)) - 5.0).abs() < 1e-9);
        assert!(polyline_distance(&[], (0.0, 0.0)).is_infinite());
    }
}
