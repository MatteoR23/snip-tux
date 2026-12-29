//! The editor preview.
//!
//! One `DrawingArea` that shows the captured image, the annotations on top, and
//! the crop rectangle. Geometry is explicit: the widget-to-image mapping is a
//! single scale and offset computed from the zoom mode, and both drawing and
//! pointer handling use it, so a stroke lands where the pointer is.
//!
//! Annotations are drawn with cairo while editing and rasterized into the image
//! by [`super::render`] on export. Both paint a stroke once from the same
//! `outline`, so the two paths agree on geometry and transparency; only
//! antialiasing differs.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use anyhow::Result;
use gtk4::cairo::{Format, ImageSurface};
use gtk4::prelude::*;
use image::{RgbaImage, imageops};

use super::annotations::{Stroke, StrokeKind, outline};
use super::document::Document;
use super::export;
use super::ocr::{self, Recognized};
use crate::config::{Color, Config, EditorConfig, StrokePattern, Tool, Zoom};
use crate::display::Rect;

/// How the preview is scaled.
///
/// `Fit` shows the whole image and never upscales; `Percent` pins one image
/// pixel to `percent / 100` screen pixels and lets the canvas scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewZoom {
    Fit,
    Percent(u32),
}

/// The zoom steps Ctrl+wheel moves through.
const ZOOM_STEPS: [u32; 8] = [25, 50, 75, 100, 150, 200, 300, 400];

/// State shared by the widget and its callbacks.
struct State {
    document: Document,
    zoom: ViewZoom,
    tool: Tool,
    pen: (Color, u32),
    pen_pattern: StrokePattern,
    highlighter: (Color, u32),
    shape: (Color, u32),
    shape_pattern: StrokePattern,
    surface: Option<ImageSurface>,
    /// Drag anchor in image coordinates.
    drag_start: Option<(f64, f64)>,
    /// Crop rectangle being dragged, in image coordinates.
    crop_preview: Option<Rect>,
    pointer: Option<(f64, f64)>,
    /// Words from the last OCR pass, kept across annotation edits.
    text: Option<Recognized>,
    /// Whether the drag selects words instead of drawing.
    text_active: bool,
    /// One flag per word in `text`: which ones the current drag covers.
    text_selected: Vec<bool>,
    /// Drag anchor for the text selection, in image coordinates.
    text_start: Option<(f64, f64)>,
    /// Selection rectangle being dragged, for the outline.
    text_preview: Option<Rect>,
}

impl State {
    fn new(document: Document, editor: &EditorConfig) -> Self {
        Self {
            document,
            zoom: match editor.zoom {
                Zoom::Fit => ViewZoom::Fit,
                Zoom::Percent100 => ViewZoom::Percent(100),
            },
            tool: editor.default_tool,
            pen: (editor.pen_color, editor.pen_width),
            pen_pattern: editor.pen_pattern,
            highlighter: (editor.highlighter_color, editor.highlighter_width),
            shape: (editor.shape_color, editor.shape_width),
            shape_pattern: editor.shape_pattern,
            surface: None,
            drag_start: None,
            crop_preview: None,
            pointer: None,
            text: None,
            text_active: false,
            text_selected: Vec::new(),
            text_start: None,
            text_preview: None,
        }
    }

    fn image_size(&self) -> (u32, u32) {
        // Reading the size must never touch the pixels: this runs on every
        // draw and on every pointer event, and `cropped_base` clones the whole
        // image.
        self.document.output_size()
    }

    fn crop_origin(&self) -> (f64, f64) {
        match self.document.crop_rect() {
            Some(crop) => (f64::from(crop.x), f64::from(crop.y)),
            None => (0.0, 0.0),
        }
    }

    /// Build the surface from the base image, once per editor.
    ///
    /// Annotations are vectors drawn on top and the crop is a view, so the
    /// pixels never change while the editor is open.
    fn build_surface(&mut self) {
        self.surface = surface_from(&self.document);
    }

    fn has_text(&self) -> bool {
        self.text.is_some()
    }

    fn is_text_mode(&self) -> bool {
        self.text_active
    }

    /// Store a fresh OCR result and enter text selection mode.
    fn load_text(&mut self, recognized: Recognized) {
        self.text_selected = vec![false; recognized.words.len()];
        self.text = Some(recognized);
        self.text_active = true;
        self.text_start = None;
        self.text_preview = None;
    }

    /// Re-enter selection mode using the cached words.
    fn enter_text_mode(&mut self) -> bool {
        if self.text.is_none() {
            return false;
        }
        if !self.text_active {
            let count = self.text.as_ref().map_or(0, |text| text.words.len());
            self.text_active = true;
            self.text_selected = vec![false; count];
            self.text_start = None;
            self.text_preview = None;
        }
        true
    }

    /// Leave selection mode but keep the recognised words.
    fn exit_text_mode(&mut self) -> bool {
        let was_active = self.text_active;
        self.text_active = false;
        self.text_selected.clear();
        self.text_start = None;
        self.text_preview = None;
        was_active
    }

    /// Drop the cached words after the image geometry changed.
    fn invalidate_text(&mut self) -> bool {
        let had = self.text.take().is_some() || self.text_active;
        self.text_active = false;
        self.text_selected.clear();
        self.text_start = None;
        self.text_preview = None;
        had
    }

    fn text_selection(&self) -> Option<String> {
        if !self.text_active {
            return None;
        }
        let text = self.text.as_ref()?;
        if !self.text_selected.iter().any(|selected| *selected) {
            return None;
        }
        Some(text.selection(&self.text_selected))
    }

    fn text_all(&self) -> String {
        self.text
            .as_ref()
            .map(|text| text.text.clone())
            .unwrap_or_default()
    }

    fn select_all_text(&mut self) {
        if !self.text_active {
            return;
        }
        if let Some(text) = &self.text {
            let all = self.text_selected.iter().all(|selected| *selected);
            self.text_selected = vec![!all; text.words.len()];
        }
    }
}

/// A handle to the preview state, for callbacks that outlive the widgets.
///
/// A `Preview` stores its callbacks and keeps its widgets alive. A callback
/// that needs to read the document must hold this handle instead: the state
/// never references the callbacks, so the handle cannot form a reference
/// cycle that would keep the editor (and its image) alive after close.
#[derive(Clone)]
pub struct StateHandle {
    state: Rc<RefCell<State>>,
}

impl StateHandle {
    pub fn output_size(&self) -> (u32, u32) {
        self.state.borrow().document.output_size()
    }

    pub fn can_undo(&self) -> bool {
        self.state.borrow().document.annotations().can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.state.borrow().document.annotations().can_redo()
    }
}

/// Scale and offset of the image inside the widget.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub scale: f64,
    pub offset: (f64, f64),
}

/// Fit the image into the widget, or apply the requested percentage.
///
/// `Fit` never upscales: a small capture is more readable at 1:1 than blown up.
/// At a fixed percentage the widget is exactly the scaled image, so the
/// scrolling canvas owns the offset and this function returns zero.
pub fn geometry(image: (u32, u32), widget: (i32, i32), zoom: ViewZoom) -> Geometry {
    let (image_width, image_height) = (f64::from(image.0), f64::from(image.1));
    let (widget_width, widget_height) = (f64::from(widget.0), f64::from(widget.1));

    if image_width <= 0.0 || image_height <= 0.0 || widget_width <= 0.0 || widget_height <= 0.0 {
        return Geometry {
            scale: 1.0,
            offset: (0.0, 0.0),
        };
    }

    match zoom {
        ViewZoom::Fit => {
            let scale = (widget_width / image_width)
                .min(widget_height / image_height)
                .min(1.0);
            Geometry {
                scale,
                offset: (
                    (widget_width - image_width * scale) / 2.0,
                    (widget_height - image_height * scale) / 2.0,
                ),
            }
        }
        ViewZoom::Percent(percent) => Geometry {
            scale: f64::from(percent) / 100.0,
            offset: (0.0, 0.0),
        },
    }
}

/// Size the canvas to the zoomed image; `Fit` fills the viewport instead.
fn resize_for_zoom(area: &gtk4::DrawingArea, zoom: ViewZoom, image: (u32, u32)) {
    match zoom {
        ViewZoom::Fit => area.set_size_request(-1, -1),
        ViewZoom::Percent(percent) => {
            let scale = f64::from(percent) / 100.0;
            area.set_size_request(
                ((f64::from(image.0) * scale).round() as i32).max(1),
                ((f64::from(image.1) * scale).round() as i32).max(1),
            );
        }
    }
}

fn notify_zoom(on_zoom: &ZoomCallback, zoom: ViewZoom) {
    if let Some(callback) = on_zoom.borrow().as_ref() {
        callback(zoom);
    }
}

/// Move through [`ZOOM_STEPS`], keeping the image point under the pointer.
fn zoom_by(
    area: &gtk4::DrawingArea,
    scrolled: &gtk4::ScrolledWindow,
    state: &Rc<RefCell<State>>,
    pointer: &Rc<Cell<(f64, f64)>>,
    steps: i32,
) -> ViewZoom {
    let (image, current_zoom) = {
        let state = state.borrow();
        (state.image_size(), state.zoom)
    };
    let current_geometry = geometry(image, (area.width(), area.height()), current_zoom);
    let anchor = pointer.get();
    let image_point = (
        (anchor.0 - current_geometry.offset.0) / current_geometry.scale,
        (anchor.1 - current_geometry.offset.1) / current_geometry.scale,
    );

    let current = match current_zoom {
        ViewZoom::Fit => (current_geometry.scale * 100.0).round() as u32,
        ViewZoom::Percent(percent) => percent,
    };
    let index = ZOOM_STEPS
        .iter()
        .position(|step| *step >= current)
        .unwrap_or(ZOOM_STEPS.len() - 1);
    let next = if steps > 0 {
        (index + 1).min(ZOOM_STEPS.len() - 1)
    } else {
        index.saturating_sub(1)
    };

    let percent = ZOOM_STEPS[next];
    let zoom = ViewZoom::Percent(percent);
    {
        let mut state = state.borrow_mut();
        state.zoom = zoom;
        resize_for_zoom(area, zoom, image);
    }
    area.queue_draw();

    // Keep the image point under the pointer: once the new size is allocated,
    // move the scrollbars by the difference between where that point sits now
    // and where it was on screen before.
    let horizontal = scrolled.hadjustment();
    let vertical = scrolled.vadjustment();
    let old_scroll = (horizontal.value(), vertical.value());
    let scale = f64::from(percent) / 100.0;
    let target = (
        image_point.0 * scale - (anchor.0 - old_scroll.0),
        image_point.1 * scale - (anchor.1 - old_scroll.1),
    );

    glib::idle_add_local_once(move || {
        horizontal.set_value(target.0);
        vertical.set_value(target.1);
    });

    zoom
}

/// Convert RGBA to the premultiplied BGRA buffer cairo's ARGB32 expects.
pub fn to_argb32(image: &RgbaImage) -> Vec<u8> {
    let mut data = Vec::with_capacity(image.as_raw().len());

    for pixel in image.pixels() {
        let alpha = u32::from(pixel[3]);
        let premultiply = |channel: u8| -> u8 { ((u32::from(channel) * alpha + 127) / 255) as u8 };
        data.extend_from_slice(&[
            premultiply(pixel[2]),
            premultiply(pixel[1]),
            premultiply(pixel[0]),
            pixel[3],
        ]);
    }

    data
}

fn surface_from(document: &Document) -> Option<ImageSurface> {
    let image = document.base();
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return None;
    }

    ImageSurface::create_for_data(
        to_argb32(image),
        Format::ARgb32,
        width as i32,
        height as i32,
        (width * 4) as i32,
    )
    .ok()
}

/// Paint one stroke in image coordinates, the way the preview shows it.
///
/// Shared with the parity test below, so the preview cannot drift from the
/// rasterization in [`super::render`] without a test noticing.
fn paint_stroke(
    cr: &gtk4::cairo::Context,
    stroke: &Stroke,
    scale: f64,
    offset: (f64, f64),
    origin: (f64, f64),
) {
    let opacity = stroke.opacity;
    let (r, g, b) = stroke.color.components();
    cr.set_source_rgba(r, g, b, opacity);
    cr.set_line_width((f64::from(stroke.width) * scale).max(1.0));
    cr.set_line_cap(gtk4::cairo::LineCap::Round);
    cr.set_line_join(gtk4::cairo::LineJoin::Round);

    match stroke.pattern {
        StrokePattern::Solid => {
            cr.set_dash(&[], 0.0);
        }
        StrokePattern::Dashed => {
            let (dash, gap) = super::render::dash_lengths(stroke.width);
            cr.set_dash(&[dash * scale, gap * scale], 0.0);
        }
        StrokePattern::Dotted => {
            let step = super::render::dot_step(stroke.width);
            // A zero-length dash with round caps is a dot.
            cr.set_dash(&[0.01, step * scale], 0.0);
        }
    }

    for (index, (x, y)) in outline(stroke).iter().enumerate() {
        let px = offset.0 + (x - origin.0) * scale;
        let py = offset.1 + (y - origin.1) * scale;
        if index == 0 {
            cr.move_to(px, py);
        } else {
            cr.line_to(px, py);
        }
    }
    let _ = cr.stroke();
}

/// Callbacks invoked after an edit, so the window can refresh what depends on
/// the document: the size line, the undo/redo buttons, the style bar.
type ChangedCallback = Rc<RefCell<Vec<Box<dyn Fn()>>>>;

/// What Ctrl+C copies from the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopyTarget {
    Text(String),
    Image,
}

/// Ctrl+C copies selected text when there is a selection, otherwise the
/// flattened image (annotations and crop included).
pub fn copy_target(selection: Option<String>) -> CopyTarget {
    match selection.filter(|text| !text.is_empty()) {
        Some(text) => CopyTarget::Text(text),
        None => CopyTarget::Image,
    }
}

/// Callback invoked when text mode starts or ends.
type TextModeCallback = Rc<RefCell<Option<Box<dyn Fn(bool)>>>>;

/// Callback invoked when the zoom changes, so the window can update its label.
type ZoomCallback = Rc<RefCell<Option<Box<dyn Fn(ViewZoom)>>>>;

pub struct Preview {
    area: gtk4::DrawingArea,
    scrolled: gtk4::ScrolledWindow,
    state: Rc<RefCell<State>>,
    pointer: Rc<Cell<(f64, f64)>>,
    on_change: ChangedCallback,
    on_text: TextModeCallback,
    on_zoom: ZoomCallback,
}

impl Clone for Preview {
    fn clone(&self) -> Self {
        Self {
            area: self.area.clone(),
            scrolled: self.scrolled.clone(),
            state: Rc::clone(&self.state),
            pointer: Rc::clone(&self.pointer),
            on_change: Rc::clone(&self.on_change),
            on_text: Rc::clone(&self.on_text),
            on_zoom: Rc::clone(&self.on_zoom),
        }
    }
}

impl Preview {
    pub fn new(document: Document, editor: &EditorConfig) -> Self {
        let state = Rc::new(RefCell::new(State::new(document, editor)));
        state.borrow_mut().build_surface();

        let area = gtk4::DrawingArea::new();
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_focusable(true);

        let on_change: ChangedCallback = Rc::new(RefCell::new(Vec::new()));
        let on_text: TextModeCallback = Rc::new(RefCell::new(None));
        let on_zoom: ZoomCallback = Rc::new(RefCell::new(None));
        let pointer = Rc::new(Cell::new((0.0, 0.0)));

        let scrolled = gtk4::ScrolledWindow::new();
        scrolled.set_child(Some(&area));
        scrolled.set_hexpand(true);
        scrolled.set_vexpand(true);
        scrolled.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Automatic);

        area.set_draw_func({
            let state = Rc::clone(&state);
            move |_, cr, width, height| {
                let state = state.borrow();
                let image = state.image_size();
                let geometry = geometry(image, (width, height), state.zoom);

                // Editor background, so a transparent freeform export is
                // distinguishable from the window behind it.
                cr.set_source_rgba(0.12, 0.12, 0.12, 1.0);
                cr.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
                let _ = cr.fill();

                let (origin_x, origin_y) = state.crop_origin();
                if let Some(surface) = &state.surface {
                    let (out_width, out_height) = state.image_size();
                    let _ = cr.save();
                    cr.translate(geometry.offset.0, geometry.offset.1);
                    cr.scale(geometry.scale, geometry.scale);
                    // The surface holds the uncropped base: a crop is a view,
                    // so it is clipped and shifted here instead of copied.
                    cr.rectangle(0.0, 0.0, f64::from(out_width), f64::from(out_height));
                    cr.clip();
                    if cr.set_source_surface(surface, -origin_x, -origin_y).is_ok() {
                        let _ = cr.paint();
                    }
                    let _ = cr.restore();
                }

                // Annotations, translated by the crop origin. The path comes
                // from `outline`, the same function the exporter rasterizes,
                // and `paint_stroke` is shared with the parity test, so a
                // stroke looks identical in the preview and in the file.
                for stroke in state.document.annotations().items() {
                    paint_stroke(
                        cr,
                        stroke,
                        geometry.scale,
                        geometry.offset,
                        (origin_x, origin_y),
                    );
                }
                if let Some(stroke) = state.document.annotations().in_progress() {
                    paint_stroke(
                        cr,
                        stroke,
                        geometry.scale,
                        geometry.offset,
                        (origin_x, origin_y),
                    );
                }

                // Text layer: the words OCR found, highlighted where the drag
                // selected them. The boxes are in cropped-image coordinates,
                // so the crop origin does not apply.
                if let Some(recognized) = &state.text {
                    let to_widget = |rect: Rect| {
                        (
                            geometry.offset.0 + f64::from(rect.x) * geometry.scale,
                            geometry.offset.1 + f64::from(rect.y) * geometry.scale,
                            f64::from(rect.width) * geometry.scale,
                            f64::from(rect.height) * geometry.scale,
                        )
                    };

                    cr.set_source_rgba(0.0, 0.471, 0.831, 0.32);
                    for (word, selected) in recognized.words.iter().zip(state.text_selected.iter())
                    {
                        if !*selected {
                            continue;
                        }
                        let (x, y, w, h) = to_widget(word.rect);
                        cr.rectangle(x, y, w, h);
                    }
                    let _ = cr.fill();

                    if let Some(preview) = state.text_preview {
                        let (x, y, w, h) = to_widget(preview);
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.55);
                        cr.set_line_width(1.0);
                        cr.rectangle(x + 0.5, y + 0.5, w, h);
                        let _ = cr.stroke();
                    }
                }

                // Crop rectangle: white outline over a dimmed outside is too
                // much for a preview, so an outline and a size label suffice.
                if let Some(crop) = state.crop_preview {
                    let (x, y) = (f64::from(crop.x), f64::from(crop.y));
                    let (w, h) = (f64::from(crop.width), f64::from(crop.height));
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.9);
                    cr.set_line_width(1.0);
                    cr.rectangle(
                        geometry.offset.0 + (x - origin_x) * geometry.scale + 0.5,
                        geometry.offset.1 + (y - origin_y) * geometry.scale + 0.5,
                        w * geometry.scale,
                        h * geometry.scale,
                    );
                    let _ = cr.stroke();

                    cr.set_source_rgba(0.0, 0.0, 0.0, 0.45);
                    cr.rectangle(
                        geometry.offset.0 + (x - origin_x) * geometry.scale,
                        geometry.offset.1 + (y - origin_y) * geometry.scale,
                        w * geometry.scale,
                        h * geometry.scale,
                    );
                    // Only a hint; the crop is applied on release.
                    let _ = cr.stroke();
                }
            }
        });

        // --- pointer -------------------------------------------------
        let press: Rc<RefCell<Option<(f64, f64)>>> = Rc::new(RefCell::new(None));

        let drag = gtk4::GestureDrag::new();
        drag.connect_drag_begin({
            let state = Rc::clone(&state);
            let area = area.downgrade();
            let press = Rc::clone(&press);
            move |_, x, y| {
                let Some(area) = area.upgrade() else {
                    return;
                };
                let mut state = state.borrow_mut();
                let point = widget_to_image(&state, &area, x, y);
                tracing::debug!(?point, tool = ?state.tool, "drag begin");
                press.replace(Some((x, y)));
                state.drag_start = Some(point);

                // Text mode owns the drag: selecting words must not draw.
                if state.text_active {
                    let point = widget_to_rendered(&state, &area, x, y);
                    let count = state.text.as_ref().map_or(0, |text| text.words.len());
                    state.text_start = Some(point);
                    state.text_selected = vec![false; count];
                    state.text_preview = Some(Rect::new(point.0 as i32, point.1 as i32, 0, 0));
                    area.queue_draw();
                    return;
                }

                match state.tool {
                    Tool::Pen
                    | Tool::Highlighter
                    | Tool::Ruler
                    | Tool::Rectangle
                    | Tool::Ellipse => {
                        let (kind, color, width, pattern) = match state.tool {
                            Tool::Highlighter => (
                                StrokeKind::Highlighter,
                                state.highlighter.0,
                                state.highlighter.1,
                                StrokePattern::Solid,
                            ),
                            Tool::Ruler => (
                                StrokeKind::Ruler,
                                state.pen.0,
                                state.pen.1,
                                state.pen_pattern,
                            ),
                            Tool::Rectangle => (
                                StrokeKind::Rectangle,
                                state.shape.0,
                                state.shape.1,
                                state.shape_pattern,
                            ),
                            Tool::Ellipse => (
                                StrokeKind::Ellipse,
                                state.shape.0,
                                state.shape.1,
                                state.shape_pattern,
                            ),
                            _ => (StrokeKind::Pen, state.pen.0, state.pen.1, state.pen_pattern),
                        };
                        state
                            .document
                            .annotations_mut()
                            .begin(kind, color, width, pattern, point);
                    }
                    Tool::Crop => {
                        state.crop_preview = Some(Rect::new(point.0 as i32, point.1 as i32, 0, 0));
                    }
                    Tool::Eraser => {}
                }

                area.queue_draw();
            }
        });
        drag.connect_drag_update({
            let state = Rc::clone(&state);
            let area = area.downgrade();
            let press = Rc::clone(&press);
            move |_, offset_x, offset_y| {
                let Some(area) = area.upgrade() else {
                    return;
                };
                let mut state = state.borrow_mut();
                let Some((start_x, start_y)) = press.borrow().to_owned() else {
                    return;
                };
                let point = widget_to_image(&state, &area, start_x + offset_x, start_y + offset_y);

                if state.text_active {
                    let point =
                        widget_to_rendered(&state, &area, start_x + offset_x, start_y + offset_y);
                    let Some(start) = state.text_start else {
                        return;
                    };
                    let area_rect = Rect::from_corners(
                        (start.0.round() as i32, start.1.round() as i32),
                        (point.0.round() as i32, point.1.round() as i32),
                    );
                    let selected = {
                        let text = state
                            .text
                            .as_ref()
                            .expect("text mode requires recognised words");
                        ocr::select_words(&text.words, area_rect)
                    };
                    state.text_selected = selected;
                    state.text_preview = Some(area_rect);
                    state.pointer = Some(point);
                    area.queue_draw();
                    return;
                }

                match state.tool {
                    Tool::Pen
                    | Tool::Highlighter
                    | Tool::Ruler
                    | Tool::Rectangle
                    | Tool::Ellipse => {
                        state.document.annotations_mut().extend(point);
                    }
                    Tool::Eraser => {
                        if let Some(index) = state.document.annotations().hit_test(point, 6.0) {
                            state.document.annotations_mut().remove(index);
                        }
                    }
                    Tool::Crop => {
                        let start = state
                            .drag_start
                            .map(|(x, y)| (x.round() as i32, y.round() as i32))
                            .unwrap_or((point.0 as i32, point.1 as i32));
                        state.crop_preview =
                            Some(Rect::from_corners(start, (point.0 as i32, point.1 as i32)));
                    }
                }

                state.pointer = Some(point);
                area.queue_draw();
            }
        });
        drag.connect_drag_end({
            let state = Rc::clone(&state);
            let area = area.downgrade();
            let on_change = Rc::clone(&on_change);
            let on_text = Rc::clone(&on_text);
            let press = Rc::clone(&press);
            move |_, offset_x, offset_y| {
                let Some(area) = area.upgrade() else {
                    return;
                };
                let mut state = state.borrow_mut();
                let mut text_invalidated = false;
                let Some((start_x, start_y)) = press.borrow().to_owned() else {
                    return;
                };
                let point = widget_to_image(&state, &area, start_x + offset_x, start_y + offset_y);
                tracing::debug!(?point, tool = ?state.tool, "drag end");

                if state.text_active {
                    let point =
                        widget_to_rendered(&state, &area, start_x + offset_x, start_y + offset_y);
                    if let Some(start) = state.text_start.take() {
                        let area_rect = Rect::from_corners(
                            (start.0.round() as i32, start.1.round() as i32),
                            (point.0.round() as i32, point.1.round() as i32),
                        );
                        let count = state.text.as_ref().map_or(0, |text| text.words.len());
                        if area_rect.width <= 2 || area_rect.height <= 2 {
                            // A click selects the word under the pointer.
                            let index = state.text.as_ref().and_then(|text| {
                                ocr::word_at(&text.words, (point.0 as i32, point.1 as i32))
                            });
                            state.text_selected = vec![false; count];
                            if let Some(index) = index {
                                state.text_selected[index] = true;
                            }
                        } else {
                            let selected = {
                                let text = state
                                    .text
                                    .as_ref()
                                    .expect("text mode requires recognised words");
                                ocr::select_words(&text.words, area_rect)
                            };
                            state.text_selected = selected;
                        }
                    }
                    state.text_preview = None;
                    press.replace(None);
                    area.queue_draw();
                    return;
                }

                match state.tool {
                    Tool::Pen
                    | Tool::Highlighter
                    | Tool::Ruler
                    | Tool::Rectangle
                    | Tool::Ellipse => {
                        state.document.annotations_mut().extend(point);
                        let committed = state.document.annotations_mut().finish();
                        tracing::debug!(
                            committed,
                            strokes = state.document.annotations().items().len(),
                            "stroke finished"
                        );
                    }
                    Tool::Crop => {
                        if let Some(crop) = state.crop_preview.take() {
                            if !crop.is_empty() && state.document.set_crop(crop) {
                                resize_for_zoom(&area, state.zoom, state.image_size());
                                // A crop moves every pixel, so the text boxes
                                // no longer point at the same content.
                                text_invalidated = state.invalidate_text();
                            }
                        }
                    }
                    Tool::Eraser => {}
                }

                press.replace(None);
                state.drag_start = None;
                area.queue_draw();
                drop(state);

                if text_invalidated {
                    area.set_cursor_from_name(None);
                    if let Some(callback) = on_text.borrow().as_ref() {
                        callback(false);
                    }
                }
                notify_all(&on_change);
            }
        });
        area.add_controller(drag);

        // --- keys ----------------------------------------------------
        let keys = gtk4::EventControllerKey::new();
        keys.connect_key_pressed({
            let state = Rc::clone(&state);
            let area = area.downgrade();
            let on_change = Rc::clone(&on_change);
            move |_, key, _, modifier| {
                let Some(area) = area.upgrade() else {
                    return glib::Propagation::Proceed;
                };
                let ctrl = modifier.contains(gdk4::ModifierType::CONTROL_MASK);
                if ctrl && (key == gdk4::Key::z || key == gdk4::Key::Z) {
                    let undone = if modifier.contains(gdk4::ModifierType::SHIFT_MASK) {
                        state.borrow_mut().document.annotations_mut().redo()
                    } else {
                        state.borrow_mut().document.annotations_mut().undo()
                    };
                    area.queue_draw();
                    if undone {
                        notify_all(&on_change);
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        });
        area.add_controller(keys);

        {
            let pointer = Rc::clone(&pointer);
            let motion = gtk4::EventControllerMotion::new();
            motion.connect_motion(move |_, x, y| pointer.set((x, y)));
            area.add_controller(motion);
        }
        {
            let state = Rc::clone(&state);
            let target = area.downgrade();
            let scrolled = scrolled.downgrade();
            let pointer = Rc::clone(&pointer);
            let on_zoom = Rc::clone(&on_zoom);
            let scroll =
                gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::VERTICAL);
            scroll.connect_scroll(move |controller, _dx, dy| {
                if !controller
                    .current_event_state()
                    .contains(gdk4::ModifierType::CONTROL_MASK)
                {
                    return glib::Propagation::Proceed;
                }
                let (Some(target), Some(scrolled)) = (target.upgrade(), scrolled.upgrade()) else {
                    return glib::Propagation::Stop;
                };

                let steps = if dy < 0.0 { 1 } else { -1 };
                let zoom = zoom_by(&target, &scrolled, &state, &pointer, steps);
                notify_zoom(&on_zoom, zoom);
                glib::Propagation::Stop
            });
            area.add_controller(scroll);
        }
        {
            // Middle-drag pans the scrolling canvas without stealing the
            // primary button that draws.
            let pan_start: Rc<Cell<(f64, f64)>> = Rc::new(Cell::new((0.0, 0.0)));
            let pan = gtk4::GestureDrag::new();
            pan.set_button(2);
            pan.connect_drag_begin({
                let horizontal = scrolled.hadjustment();
                let vertical = scrolled.vadjustment();
                let pan_start = Rc::clone(&pan_start);
                move |_, _, _| pan_start.set((horizontal.value(), vertical.value()))
            });
            pan.connect_drag_update({
                let horizontal = scrolled.hadjustment();
                let vertical = scrolled.vadjustment();
                let pan_start = Rc::clone(&pan_start);
                move |_, dx, dy| {
                    let (start_x, start_y) = pan_start.get();
                    horizontal.set_value(start_x - dx);
                    vertical.set_value(start_y - dy);
                }
            });
            area.add_controller(pan);
        }

        Self {
            area,
            scrolled,
            state,
            pointer,
            on_change,
            on_text,
            on_zoom,
        }
    }

    pub fn widget(&self) -> &gtk4::ScrolledWindow {
        &self.scrolled
    }

    /// A handle to the state for callbacks that must not keep the widgets alive.
    pub fn handle(&self) -> StateHandle {
        StateHandle {
            state: Rc::clone(&self.state),
        }
    }

    pub fn set_tool(&self, tool: Tool) {
        // Picking a drawing tool leaves text selection: the two interactions
        // share the same drag and only one can own it. The OCR cache stays,
        // because annotations do not change the pixels under its boxes.
        self.exit_text_mode();
        self.state.borrow_mut().tool = tool;
        self.area.queue_draw();
    }

    pub fn zoom(&self) -> ViewZoom {
        self.state.borrow().zoom
    }

    /// Switch between fit and actual size. A manual zoom goes back to fit.
    pub fn toggle_zoom(&self) {
        let zoom = match self.zoom() {
            ViewZoom::Fit => ViewZoom::Percent(100),
            _ => ViewZoom::Fit,
        };
        self.set_zoom(zoom);
    }

    pub fn set_zoom(&self, zoom: ViewZoom) {
        {
            let mut state = self.state.borrow_mut();
            state.zoom = zoom;
            resize_for_zoom(&self.area, zoom, state.image_size());
        }
        self.area.queue_draw();
        notify_zoom(&self.on_zoom, zoom);
    }

    /// Called when the zoom changes, including Ctrl+wheel inside the canvas.
    pub fn connect_zoom(&self, callback: impl Fn(ViewZoom) + 'static) {
        *self.on_zoom.borrow_mut() = Some(Box::new(callback));
    }

    pub fn undo(&self) -> bool {
        self.exit_text_mode();
        let changed = self.state.borrow_mut().document.annotations_mut().undo();
        self.area.queue_draw();
        self.notify();
        changed
    }

    pub fn redo(&self) -> bool {
        self.exit_text_mode();
        let changed = self.state.borrow_mut().document.annotations_mut().redo();
        self.area.queue_draw();
        self.notify();
        changed
    }

    pub fn clear_crop(&self) -> bool {
        self.invalidate_text();
        let mut state = self.state.borrow_mut();
        let had = state.document.crop_rect().is_some();
        state.document.clear_crop();
        resize_for_zoom(&self.area, state.zoom, state.image_size());
        drop(state);
        self.area.queue_draw();
        self.notify();
        had
    }

    /// Remove every annotation, leaving the captured pixels and the crop.
    pub fn clear_annotations(&self) -> bool {
        self.exit_text_mode();
        let mut state = self.state.borrow_mut();
        let had = !state.document.annotations().is_empty();
        state.document.annotations_mut().clear();
        drop(state);
        self.area.queue_draw();
        self.notify();
        had
    }

    /// Tell the window that the document changed, so the title and any
    /// dependent control can refresh.
    fn notify(&self) {
        notify_all(&self.on_change);
    }

    /// Whether there is a stroke to undo.
    pub fn can_undo(&self) -> bool {
        self.state.borrow().document.annotations().can_undo()
    }

    /// Whether there is an undone stroke to bring back.
    pub fn can_redo(&self) -> bool {
        self.state.borrow().document.annotations().can_redo()
    }

    /// Replace the pen style. The next stroke uses it.
    pub fn set_pen(&self, color: Color, width: u32, pattern: StrokePattern) {
        let mut state = self.state.borrow_mut();
        state.pen = (color, width);
        state.pen_pattern = pattern;
    }

    /// Replace the highlighter style. The highlighter has no pattern.
    pub fn set_highlighter(&self, color: Color, width: u32) {
        self.state.borrow_mut().highlighter = (color, width);
    }

    /// Replace the shape style.
    pub fn set_shape(&self, color: Color, width: u32, pattern: StrokePattern) {
        let mut state = self.state.borrow_mut();
        state.shape = (color, width);
        state.shape_pattern = pattern;
    }

    pub fn document(&self) -> Document {
        self.state.borrow().document.clone()
    }

    /// Size of the exported image, crop applied.
    pub fn output_size(&self) -> (u32, u32) {
        self.state.borrow().document.output_size()
    }

    /// The image to copy or save: annotations and crop applied.
    pub fn rendered(&self) -> RgbaImage {
        self.state.borrow().document.render()
    }

    /// The image OCR reads: the captured pixels with crop applied, without
    /// annotations. A highlighter must not hide the text from tesseract.
    pub fn ocr_image(&self) -> RgbaImage {
        self.state.borrow().document.cropped_base()
    }

    pub fn copy_to_clipboard(&self) -> Result<()> {
        crate::clipboard::copy_image(self.rendered())
    }

    pub fn save(&self, config: &Config) -> Result<PathBuf> {
        let now = glib::DateTime::now_local()?;
        let rendered = self.rendered();
        let path = export::unique_path(&export::target_path(
            &config.save.directory_path(),
            &config.save.template,
            config.save.format,
            &now,
        ));

        export::save(
            &rendered,
            &path,
            config.save.format,
            config.save.jpeg_quality,
        )?;
        Ok(path)
    }

    /// Show a recognised text layer over the image.
    ///
    /// The boxes come from the cropped base image, which has the same size and
    /// origin as the rendered preview, so they stay aligned.
    pub fn set_text(&self, recognized: Recognized) {
        self.state.borrow_mut().load_text(recognized);
        self.area.set_cursor_from_name(Some("text"));
        self.area.grab_focus();
        self.area.queue_draw();
        self.notify_text(true);
    }

    /// Re-enter text selection mode using the cached words.
    pub fn enter_text_mode(&self) -> bool {
        let was_active = self.state.borrow().is_text_mode();
        if !self.state.borrow_mut().enter_text_mode() {
            return false;
        }
        if !was_active {
            self.area.set_cursor_from_name(Some("text"));
            self.area.grab_focus();
            self.area.queue_draw();
            self.notify_text(true);
        }
        true
    }

    /// Leave text selection mode, keeping the recognised words for later.
    pub fn exit_text_mode(&self) -> bool {
        let left = self.state.borrow_mut().exit_text_mode();
        if left {
            self.area.set_cursor_from_name(None);
            self.area.queue_draw();
            self.notify_text(false);
        }
        left
    }

    /// Forget the recognised words because the crop geometry changed.
    pub fn invalidate_text(&self) -> bool {
        let had = self.state.borrow_mut().invalidate_text();
        if had {
            self.area.set_cursor_from_name(None);
            self.area.queue_draw();
            self.notify_text(false);
        }
        had
    }

    /// Whether OCR words are cached for the current crop.
    pub fn has_text(&self) -> bool {
        self.state.borrow().has_text()
    }

    /// Whether the drag currently selects text instead of drawing.
    pub fn is_text_mode(&self) -> bool {
        self.state.borrow().is_text_mode()
    }

    pub fn text_word_count(&self) -> usize {
        self.state
            .borrow()
            .text
            .as_ref()
            .map_or(0, |text| text.words.len())
    }

    /// The selected words, or `None` when nothing is selected.
    pub fn text_selection(&self) -> Option<String> {
        self.state.borrow().text_selection()
    }

    /// Everything OCR found, as tesseract formatted it.
    pub fn text_all(&self) -> String {
        self.state.borrow().text_all()
    }

    /// Select every word, or clear the selection when it is already complete.
    pub fn select_all_text(&self) {
        self.state.borrow_mut().select_all_text();
        self.area.queue_draw();
    }

    /// Called when text mode starts or ends, so the window can show the
    /// "Copy text" action only while it makes sense.
    pub fn connect_text_mode(&self, callback: impl Fn(bool) + 'static) {
        *self.on_text.borrow_mut() = Some(Box::new(callback));
    }

    fn notify_text(&self, active: bool) {
        if let Some(callback) = self.on_text.borrow().as_ref() {
            callback(active);
        }
    }

    /// Called after any edit, so the window can update its status line and
    /// the controls that depend on the document.
    pub fn connect_changed(&self, callback: impl Fn() + 'static) {
        self.on_change.borrow_mut().push(Box::new(callback));
    }
}

fn notify_all(on_change: &ChangedCallback) {
    for callback in on_change.borrow().iter() {
        callback();
    }
}

/// Map a widget coordinate to the rendered (cropped) image, clamped.
///
/// Text boxes come from the cropped base image, which shares the rendered
/// image's size and origin, so the crop origin must not be added back:
/// [`widget_to_image`] works in the base image for annotations.
fn widget_to_rendered(state: &State, area: &gtk4::DrawingArea, x: f64, y: f64) -> (f64, f64) {
    let image = state.image_size();
    let geometry = geometry(image, (area.width(), area.height()), state.zoom);

    let image_x = (x - geometry.offset.0) / geometry.scale;
    let image_y = (y - geometry.offset.1) / geometry.scale;

    (
        image_x.clamp(0.0, f64::from(image.0.saturating_sub(1))),
        image_y.clamp(0.0, f64::from(image.1.saturating_sub(1))),
    )
}

/// Map a widget coordinate to image pixels, clamped to the image.
fn widget_to_image(state: &State, area: &gtk4::DrawingArea, x: f64, y: f64) -> (f64, f64) {
    let image = state.image_size();
    let geometry = geometry(image, (area.width(), area.height()), state.zoom);
    let (origin_x, origin_y) = state.crop_origin();

    let image_x = (x - geometry.offset.0) / geometry.scale + origin_x;
    let image_y = (y - geometry.offset.1) / geometry.scale + origin_y;

    (
        image_x.clamp(0.0, f64::from(image.0.saturating_sub(1))),
        image_y.clamp(0.0, f64::from(image.1.saturating_sub(1))),
    )
}

/// Crop an image to `rect`, used by tests and by future tooling.
pub fn crop(image: &RgbaImage, rect: Rect) -> RgbaImage {
    imageops::crop_imm(
        image,
        rect.x.max(0) as u32,
        rect.y.max(0) as u32,
        rect.width,
        rect.height,
    )
    .to_image()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn fit_scales_down_and_centres() {
        let geometry = geometry((1000, 500), (500, 500), ViewZoom::Fit);
        assert_eq!(geometry.scale, 0.5);
        assert_eq!(geometry.offset, (0.0, 125.0));
    }

    #[test]
    fn fit_never_upscales_small_captures() {
        let geometry = geometry((100, 100), (800, 600), ViewZoom::Fit);
        assert_eq!(geometry.scale, 1.0);
        assert_eq!(geometry.offset, (350.0, 250.0));
    }

    #[test]
    fn one_to_one_uses_the_real_pixels() {
        let geometry = geometry((4000, 3000), (4000, 3000), ViewZoom::Percent(100));
        assert_eq!(geometry.scale, 1.0);
        assert_eq!(geometry.offset, (0.0, 0.0));
    }

    #[test]
    fn a_manual_zoom_scales_the_canvas_without_centring() {
        let geometry = geometry((1000, 500), (2000, 1000), ViewZoom::Percent(200));
        assert_eq!(geometry.scale, 2.0);
        assert_eq!(geometry.offset, (0.0, 0.0));
    }

    #[test]
    fn a_degenerate_widget_does_not_divide_by_zero() {
        let geometry = geometry((100, 100), (0, 0), ViewZoom::Fit);
        assert_eq!(geometry.scale, 1.0);
        assert_eq!(geometry.offset, (0.0, 0.0));
    }

    #[test]
    fn argb32_conversion_swaps_channels_and_premultiplies() {
        let image = RgbaImage::from_raw(1, 1, vec![10, 20, 30, 255]).unwrap();
        assert_eq!(to_argb32(&image), vec![30, 20, 10, 255]);

        let half = RgbaImage::from_raw(1, 1, vec![200, 100, 50, 128]).unwrap();
        let data = to_argb32(&half);
        assert_eq!(data[3], 128);
        assert_eq!(data[0], ((50u32 * 128 + 127) / 255) as u8);
    }

    #[test]
    fn crop_keeps_the_requested_region() {
        let mut image = RgbaImage::from_pixel(10, 10, Rgba([0, 0, 0, 255]));
        image.put_pixel(5, 5, Rgba([255, 255, 255, 255]));

        let cropped = crop(&image, Rect::new(5, 5, 4, 4));
        assert_eq!(cropped.dimensions(), (4, 4));
        assert_eq!(cropped.get_pixel(0, 0).0, [255, 255, 255, 255]);
    }

    #[test]
    fn the_preview_and_the_export_paint_the_same_highlighter() {
        use gtk4::cairo::{Context, Format, ImageSurface};

        // A horizontal highlighter sampled every pixel, like a real drag.
        let stroke = Stroke {
            kind: StrokeKind::Highlighter,
            color: Color::rgb(255, 212, 0),
            width: 10,
            pattern: StrokePattern::Solid,
            points: (20..=100).map(|x| (f64::from(x), 20.0)).collect(),
            opacity: 0.35,
        };

        let mut exported = RgbaImage::from_pixel(120, 40, Rgba([255, 255, 255, 255]));
        crate::editor::render::draw_stroke(&mut exported, &stroke);

        let mut surface = ImageSurface::create(Format::ARgb32, 120, 40).expect("surface");
        {
            let cr = Context::new(&surface).expect("context");
            cr.set_source_rgb(1.0, 1.0, 1.0);
            let _ = cr.paint();
            paint_stroke(&cr, &stroke, 1.0, (0.0, 0.0), (0.0, 0.0));
        }
        surface.flush();

        let stride = surface.stride() as usize;
        let data = surface.data().expect("surface data");

        // The interior of the band, away from the caps and the antialiased edge.
        for y in 16..24u32 {
            for x in 30..90u32 {
                let offset = (y as usize) * stride + (x as usize) * 4;
                let preview = [data[offset + 2], data[offset + 1], data[offset]];
                let exported = exported.get_pixel(x, y).0;

                for channel in 0..3 {
                    let difference =
                        (i32::from(preview[channel]) - i32::from(exported[channel])).abs();
                    assert!(
                        difference <= 2,
                        "pixel ({x}, {y}) channel {channel}: preview {preview:?} vs export {exported:?}"
                    );
                }
            }
        }
    }

    fn recognized_fixture() -> Recognized {
        Recognized {
            text: "Snip Tux".to_owned(),
            words: vec![
                ocr::Word {
                    text: "Snip".to_owned(),
                    rect: Rect::new(0, 0, 10, 10),
                    line: 0,
                },
                ocr::Word {
                    text: "Tux".to_owned(),
                    rect: Rect::new(20, 0, 10, 10),
                    line: 0,
                },
            ],
        }
    }

    fn test_state() -> State {
        let document = Document::new(RgbaImage::from_pixel(20, 20, Rgba([255, 255, 255, 255])));
        State::new(document, &EditorConfig::default())
    }

    #[test]
    fn ctrl_c_copies_selection_text_or_the_image() {
        assert_eq!(
            copy_target(Some("Snip".to_owned())),
            CopyTarget::Text("Snip".to_owned())
        );
        assert_eq!(copy_target(Some(String::new())), CopyTarget::Image);
        assert_eq!(copy_target(None), CopyTarget::Image);
    }

    #[test]
    fn leaving_text_mode_keeps_the_ocr_cache_but_clears_the_selection() {
        let mut state = test_state();
        state.load_text(recognized_fixture());
        state.text_selected[0] = true;
        assert_eq!(state.text_selection(), Some("Snip".to_owned()));

        assert!(state.exit_text_mode());
        assert!(state.has_text());
        assert!(!state.is_text_mode());
        assert_eq!(state.text_selection(), None);

        assert!(state.enter_text_mode());
        assert!(state.is_text_mode());
        assert_eq!(state.text_selection(), None);
        assert_eq!(state.text_all(), "Snip Tux");
    }

    #[test]
    fn select_all_toggles_and_requires_text_mode() {
        let mut state = test_state();
        state.load_text(recognized_fixture());
        state.select_all_text();
        assert_eq!(state.text_selection(), Some("Snip Tux".to_owned()));
        state.select_all_text();
        assert_eq!(state.text_selection(), None);

        state.exit_text_mode();
        state.select_all_text();
        assert_eq!(state.text_selection(), None);
    }

    #[test]
    fn crop_invalidation_drops_the_cached_ocr() {
        let mut state = test_state();
        state.load_text(recognized_fixture());
        state.text_selected[0] = true;

        assert!(state.invalidate_text());
        assert!(!state.has_text());
        assert!(!state.is_text_mode());
        assert_eq!(state.text_selection(), None);
        assert!(!state.enter_text_mode());
        assert!(!state.invalidate_text());
    }
}
