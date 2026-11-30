//! Selection state machine.
//!
//! The overlay's *what happened* lives here: pointer samples, the current
//! phase, the rectangle or freeform path, and the bounds of the virtual
//! desktop. GTK callbacks translate events into these calls and render from the
//! state; nothing here knows about windows or cairo, so the whole interaction
//! is unit-testable headlessly.
//!
//! Coordinates are logical and may be negative: they are the overlay's own
//! widget coordinates, which on X11 start at the canvas origin.

use crate::display::Rect;

/// Capture mode currently shown by the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    Rectangle,
    Window,
    Fullscreen,
    Freeform,
}

/// Where the interaction stands. `Idle` also covers "confirmed and consumed":
/// the caller takes the result once and then closes the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Dragging,
    Committed,
    Cancelled,
}

/// Freeform paths are decimated rather than stored point by point: a slow drag
/// can produce thousands of samples for a shape that needs tens.
const MIN_POINT_DISTANCE: f64 = 2.0;

/// Hard cap on stored vertices. When it is reached the path is halved, keeping
/// the endpoints, so a pathological drag cannot grow without bound.
const MAX_POINTS: usize = 4096;

/// A confirmed selection.
#[derive(Debug, Clone, PartialEq)]
pub struct Confirmed {
    /// Rectangle for rectangle/window/fullscreen, bounding box for freeform.
    pub rect: Rect,
    /// Closed path in logical coordinates, freeform only.
    pub path: Option<Vec<(i32, i32)>>,
}

impl Confirmed {
    pub fn is_empty(&self) -> bool {
        self.rect.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct Selection {
    mode: SelectionMode,
    phase: Phase,
    /// Desktop bounds the selection is clamped to, when known.
    bounds: Option<Rect>,
    start: Option<(i32, i32)>,
    current: Option<(i32, i32)>,
    points: Vec<(i32, i32)>,
    result: Option<Confirmed>,
}

impl Selection {
    pub fn new(mode: SelectionMode) -> Self {
        Self {
            mode,
            phase: Phase::Idle,
            bounds: None,
            start: None,
            current: None,
            points: Vec::new(),
            result: None,
        }
    }

    /// Clamp every sample to the virtual desktop, so a drag that leaves the
    /// canvas cannot produce a selection outside the captured pixels.
    pub fn with_bounds(mut self, bounds: Rect) -> Self {
        self.bounds = Some(bounds);
        self
    }

    pub fn mode(&self) -> SelectionMode {
        self.mode
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The confirmed result, if any. Takes it once: a second call returns
    /// `None`, so a double callback cannot capture twice.
    pub fn take_result(&mut self) -> Option<Confirmed> {
        self.result.take()
    }

    pub fn result(&self) -> Option<&Confirmed> {
        self.result.as_ref()
    }

    /// The current rectangle while dragging, or the confirmed one.
    pub fn rect(&self) -> Option<Rect> {
        if let Some(result) = &self.result {
            return Some(result.rect);
        }

        match self.mode {
            SelectionMode::Freeform => self.path_bounds(),
            _ => {
                let start = self.start?;
                let current = self.current?;
                let rect = Rect::from_corners(start, current);
                if rect.is_empty() { None } else { Some(rect) }
            }
        }
    }

    /// Freeform path so far, in logical coordinates.
    pub fn path(&self) -> &[(i32, i32)] {
        &self.points
    }

    /// Human-readable size label, also for freeform where it is the bounding
    /// box.
    pub fn label(&self) -> Option<String> {
        self.rect()
            .map(|rect| format!("{} x {}", rect.width, rect.height))
    }

    /// Pointer pressed.
    pub fn begin(&mut self, point: (i32, i32)) {
        let point = self.clamp(point);
        self.phase = Phase::Dragging;
        self.start = Some(point);
        self.current = Some(point);
        self.points.clear();
        self.points.push(point);
    }

    /// Pointer moved with the button down.
    pub fn update(&mut self, point: (i32, i32)) {
        if self.phase != Phase::Dragging {
            return;
        }

        let point = self.clamp(point);
        self.current = Some(point);

        if self.mode != SelectionMode::Freeform {
            return;
        }

        let Some(&last) = self.points.last() else {
            self.points.push(point);
            return;
        };

        let dx = f64::from(point.0 - last.0);
        let dy = f64::from(point.1 - last.1);
        if dx.hypot(dy) < MIN_POINT_DISTANCE {
            return;
        }

        if self.points.len() >= MAX_POINTS {
            // Keep the endpoints, drop every second sample in between.
            let mut reduced = Vec::with_capacity(MAX_POINTS / 2 + 1);
            reduced.push(self.points[0]);
            for (index, item) in self.points.iter().enumerate().skip(1) {
                if index % 2 == 1 {
                    reduced.push(*item);
                }
            }
            reduced.push(point);
            self.points = reduced;
        } else {
            self.points.push(point);
        }
    }

    /// Button released: confirm, or cancel an empty drag.
    pub fn finish(&mut self, point: (i32, i32)) -> Option<Confirmed> {
        if self.phase != Phase::Dragging {
            return None;
        }

        self.update(point);

        // A click with no movement is not a selection: keep waiting instead of
        // producing a zero-sized capture.
        let rect = match self.mode {
            SelectionMode::Freeform => {
                let bounds = self.path_bounds();
                match bounds {
                    Some(rect) if !rect.is_empty() && self.points.len() >= 3 => rect,
                    _ => {
                        self.phase = Phase::Dragging;
                        return None;
                    }
                }
            }
            _ => {
                let rect = self.rect()?;
                if rect.is_empty() {
                    self.phase = Phase::Dragging;
                    return None;
                }
                rect
            }
        };

        let path = match self.mode {
            SelectionMode::Freeform => Some(self.closed_path()),
            _ => None,
        };

        self.phase = Phase::Committed;
        let confirmed = Confirmed { rect, path };
        self.result = Some(confirmed.clone());
        Some(confirmed)
    }

    /// Esc, or the overlay losing the selection.
    pub fn cancel(&mut self) {
        self.phase = Phase::Cancelled;
        self.start = None;
        self.current = None;
        self.points.clear();
        self.result = None;
    }

    /// Freeform paths are closed at release: the first point is appended so
    /// rendering and rasterization do not need special cases, and it is
    /// deduplicated when the release happened on it.
    fn closed_path(&self) -> Vec<(i32, i32)> {
        let mut path = self.points.clone();
        if path.len() >= 3 && path.first() != path.last() {
            path.push(path[0]);
        }
        path
    }

    fn path_bounds(&self) -> Option<Rect> {
        polygon_bounds(&self.points)
    }

    fn clamp(&self, point: (i32, i32)) -> (i32, i32) {
        let Some(bounds) = self.bounds else {
            return point;
        };

        let x = point.0.clamp(bounds.x, bounds.x + bounds.width as i32 - 1);
        let y = point.1.clamp(bounds.y, bounds.y + bounds.height as i32 - 1);
        (x, y)
    }
}

/// Bounding box of a point set, as a half-open rectangle.
pub fn polygon_bounds(points: &[(i32, i32)]) -> Option<Rect> {
    let first = points.first()?;
    let mut min_x = first.0;
    let mut min_y = first.1;
    let mut max_x = first.0;
    let mut max_y = first.1;

    for (x, y) in points.iter().skip(1) {
        min_x = min_x.min(*x);
        min_y = min_y.min(*y);
        max_x = max_x.max(*x);
        max_y = max_y.max(*y);
    }

    Some(Rect::new(
        min_x,
        min_y,
        (max_x - min_x) as u32,
        (max_y - min_y) as u32,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: Rect = Rect::new(0, 0, 1920, 1080);

    #[test]
    fn a_click_without_movement_does_not_confirm() {
        let mut selection = Selection::new(SelectionMode::Rectangle);
        selection.begin((100, 100));
        assert_eq!(selection.finish((100, 100)), None);
        assert_eq!(selection.phase(), Phase::Dragging);
        assert!(selection.rect().is_none());
    }

    #[test]
    fn a_rectangle_is_confirmed_on_release() {
        let mut selection = Selection::new(SelectionMode::Rectangle);
        selection.begin((120, 80));
        selection.update((300, 200));
        let confirmed = selection.finish((300, 200)).expect("confirmed");

        assert_eq!(confirmed.rect, Rect::new(120, 80, 180, 120));
        assert!(confirmed.path.is_none());
        assert_eq!(selection.phase(), Phase::Committed);
        assert_eq!(selection.label().as_deref(), Some("180 x 120"));
    }

    #[test]
    fn a_rectangle_dragged_backwards_is_normalized() {
        let mut selection = Selection::new(SelectionMode::Rectangle);
        selection.begin((500, 400));
        let confirmed = selection.finish((100, 50)).expect("confirmed");
        assert_eq!(confirmed.rect, Rect::new(100, 50, 400, 350));
    }

    #[test]
    fn the_result_is_taken_once() {
        let mut selection = Selection::new(SelectionMode::Rectangle);
        selection.begin((0, 0));
        selection.finish((10, 10)).expect("confirmed");

        assert!(selection.take_result().is_some());
        assert!(selection.take_result().is_none());
    }

    #[test]
    fn escape_cancels_and_clears_the_result() {
        let mut selection = Selection::new(SelectionMode::Rectangle);
        selection.begin((10, 10));
        selection.update((90, 90));
        selection.cancel();

        assert_eq!(selection.phase(), Phase::Cancelled);
        assert!(selection.rect().is_none());
        assert!(selection.path().is_empty());
    }

    #[test]
    fn samples_are_clamped_to_the_desktop() {
        let mut selection = Selection::new(SelectionMode::Rectangle).with_bounds(DESKTOP);
        selection.begin((-40, -20));
        let confirmed = selection.finish((5000, 5000)).expect("confirmed");
        assert_eq!(confirmed.rect, Rect::new(0, 0, 1919, 1079));
    }

    #[test]
    fn freeform_collects_close_the_path_on_release() {
        let mut selection = Selection::new(SelectionMode::Freeform);
        selection.begin((100, 100));
        selection.update((200, 100));
        selection.update((200, 200));
        selection.update((100, 200));
        let confirmed = selection.finish((100, 200)).expect("confirmed");

        assert_eq!(confirmed.rect, Rect::new(100, 100, 100, 100));
        let path = confirmed.path.expect("freeform has a path");
        assert!(path.len() >= 4);
        assert_eq!(path.first(), path.last(), "the path is closed");
    }

    #[test]
    fn freeform_ignores_samples_below_the_minimum_distance() {
        let mut selection = Selection::new(SelectionMode::Freeform);
        selection.begin((100, 100));
        selection.update((100.0 as i32 + 1, 101));
        selection.update((101, 101));
        selection.update((102, 101));
        assert_eq!(selection.path().len(), 2, "{:?}", selection.path());
    }

    #[test]
    fn freeform_needs_three_points() {
        let mut selection = Selection::new(SelectionMode::Freeform);
        selection.begin((100, 100));
        selection.update((200, 200));
        assert_eq!(selection.finish((200, 200)), None);
        assert_eq!(selection.phase(), Phase::Dragging);
    }

    #[test]
    fn polygon_bounds_of_an_empty_path_is_none() {
        assert!(polygon_bounds(&[]).is_none());
        assert_eq!(
            polygon_bounds(&[(5, 7), (15, 3), (12, 20)]),
            Some(Rect::new(5, 3, 10, 17))
        );
    }

    #[test]
    fn the_vertex_budget_is_enforced() {
        let mut selection = Selection::new(SelectionMode::Freeform);
        selection.begin((0, 0));
        for step in 1..(MAX_POINTS as i32 + 10) {
            // A zig-zag far enough apart to be accepted.
            selection.update((step * 3, (step % 2) * 3));
        }
        assert!(
            selection.path().len() <= MAX_POINTS + 2,
            "{}",
            selection.path().len()
        );
    }

    #[test]
    fn update_outside_a_drag_is_ignored() {
        let mut selection = Selection::new(SelectionMode::Rectangle);
        selection.update((50, 50));
        assert_eq!(selection.phase(), Phase::Idle);
        assert!(selection.rect().is_none());
    }
}
