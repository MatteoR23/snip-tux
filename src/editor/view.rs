//! The editor preview.
//!
//! One `DrawingArea` that shows the captured image, the annotations on top, and
//! the crop rectangle. Geometry is explicit: the widget-to-image mapping is a
//! single scale and offset computed from the zoom mode, and both drawing and
//! pointer handling use it, so a stroke lands where the pointer is.
//!
//! Annotations are drawn with cairo while editing and rasterized into the image
//! by [`super::render`] on export. They describe the same strokes, so the two
//! paths agree on geometry; only antialiasing differs.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use anyhow::Result;
use gtk4::cairo::{Format, ImageSurface};
use gtk4::prelude::*;
use image::{RgbaImage, imageops};

use super::annotations::{Stroke, StrokeKind};
use super::document::Document;
use super::export;
use crate::config::{Color, Config, EditorConfig, Tool, Zoom};
use crate::display::Rect;

/// State shared by the widget and its callbacks.
struct State {
    document: Document,
    zoom: Zoom,
    tool: Tool,
    pen: (Color, u32),
    highlighter: (Color, u32),
    surface: Option<ImageSurface>,
    /// Drag anchor in image coordinates.
    drag_start: Option<(f64, f64)>,
    /// Crop rectangle being dragged, in image coordinates.
    crop_preview: Option<Rect>,
    pointer: Option<(f64, f64)>,
}

impl State {
    fn image_size(&self) -> (u32, u32) {
        let base = self.document.cropped_base();
        base.dimensions()
    }

    fn crop_origin(&self) -> (f64, f64) {
        match self.document.crop_rect() {
            Some(crop) => (f64::from(crop.x), f64::from(crop.y)),
            None => (0.0, 0.0),
        }
    }

    /// Rebuild the cached surface after any pixel change (crop, undo, …).
    fn refresh_surface(&mut self) {
        let base = self.document.cropped_base();
        self.surface = surface_from(&base);
    }
}

/// Scale and offset of the image inside the widget.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub scale: f64,
    pub offset: (f64, f64),
}

/// Fit the image into the widget, or show it at 100%.
///
/// `Fit` never upscales: a small capture is more readable at 1:1 than blown up.
pub fn geometry(image: (u32, u32), widget: (i32, i32), zoom: Zoom) -> Geometry {
    let (image_width, image_height) = (f64::from(image.0), f64::from(image.1));
    let (widget_width, widget_height) = (f64::from(widget.0), f64::from(widget.1));

    if image_width <= 0.0 || image_height <= 0.0 || widget_width <= 0.0 || widget_height <= 0.0 {
        return Geometry {
            scale: 1.0,
            offset: (0.0, 0.0),
        };
    }

    let scale = match zoom {
        Zoom::Fit => (widget_width / image_width)
            .min(widget_height / image_height)
            .min(1.0),
        Zoom::Percent100 => 1.0,
    };

    Geometry {
        scale,
        offset: (
            (widget_width - image_width * scale) / 2.0,
            (widget_height - image_height * scale) / 2.0,
        ),
    }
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

fn surface_from(image: &RgbaImage) -> Option<ImageSurface> {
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

/// Callback invoked after an edit, so the window can update its status line.
type ChangedCallback = Rc<RefCell<Option<Box<dyn Fn()>>>>;

pub struct Preview {
    area: gtk4::DrawingArea,
    state: Rc<RefCell<State>>,
    on_change: ChangedCallback,
}

impl Clone for Preview {
    fn clone(&self) -> Self {
        Self {
            area: self.area.clone(),
            state: Rc::clone(&self.state),
            on_change: Rc::clone(&self.on_change),
        }
    }
}

impl Preview {
    pub fn new(document: Document, editor: &EditorConfig) -> Self {
        let state = Rc::new(RefCell::new(State {
            document,
            zoom: editor.zoom,
            tool: editor.default_tool,
            pen: (editor.pen_color, editor.pen_width),
            highlighter: (editor.highlighter_color, editor.highlighter_width),
            surface: None,
            drag_start: None,
            crop_preview: None,
            pointer: None,
        }));
        state.borrow_mut().refresh_surface();

        let area = gtk4::DrawingArea::new();
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_focusable(true);

        let on_change: ChangedCallback = Rc::new(RefCell::new(None));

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

                if let Some(surface) = &state.surface {
                    let _ = cr.save();
                    cr.translate(geometry.offset.0, geometry.offset.1);
                    cr.scale(geometry.scale, geometry.scale);
                    if cr.set_source_surface(surface, 0.0, 0.0).is_ok() {
                        let _ = cr.paint();
                    }
                    let _ = cr.restore();
                }

                // Annotations, translated by the crop origin.
                let (origin_x, origin_y) = state.crop_origin();
                let draw = |stroke: &Stroke| {
                    let opacity = stroke.opacity;
                    let (r, g, b) = stroke.color.components();
                    cr.set_source_rgba(r, g, b, opacity);
                    cr.set_line_width(f64::from(stroke.width) * geometry.scale);
                    cr.set_line_cap(gtk4::cairo::LineCap::Round);
                    cr.set_line_join(gtk4::cairo::LineJoin::Round);

                    for (index, (x, y)) in stroke.points.iter().enumerate() {
                        let px = geometry.offset.0 + (x - origin_x) * geometry.scale;
                        let py = geometry.offset.1 + (y - origin_y) * geometry.scale;
                        if index == 0 {
                            cr.move_to(px, py);
                        } else {
                            cr.line_to(px, py);
                        }
                    }
                    let _ = cr.stroke();
                };

                for stroke in state.document.annotations().items() {
                    draw(stroke);
                }
                if let Some(stroke) = state.document.annotations().in_progress() {
                    draw(stroke);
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
            let area = area.clone();
            let press = Rc::clone(&press);
            move |_, x, y| {
                let mut state = state.borrow_mut();
                let point = widget_to_image(&state, &area, x, y);
                tracing::debug!(?point, tool = ?state.tool, "drag begin");
                press.replace(Some((x, y)));
                state.drag_start = Some(point);

                match state.tool {
                    Tool::Pen | Tool::Highlighter | Tool::Ruler => {
                        let (kind, color, width) = match state.tool {
                            Tool::Pen => (StrokeKind::Pen, state.pen.0, state.pen.1),
                            Tool::Highlighter => (
                                StrokeKind::Highlighter,
                                state.highlighter.0,
                                state.highlighter.1,
                            ),
                            _ => (StrokeKind::Ruler, state.pen.0, state.pen.1),
                        };
                        state
                            .document
                            .annotations_mut()
                            .begin(kind, color, width, point);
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
            let area = area.clone();
            let press = Rc::clone(&press);
            move |_, offset_x, offset_y| {
                let mut state = state.borrow_mut();
                let Some((start_x, start_y)) = press.borrow().to_owned() else {
                    return;
                };
                let point = widget_to_image(&state, &area, start_x + offset_x, start_y + offset_y);

                match state.tool {
                    Tool::Pen | Tool::Highlighter | Tool::Ruler => {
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
            let area = area.clone();
            let on_change = Rc::clone(&on_change);
            let press = Rc::clone(&press);
            move |_, offset_x, offset_y| {
                let mut state = state.borrow_mut();
                let Some((start_x, start_y)) = press.borrow().to_owned() else {
                    return;
                };
                let point = widget_to_image(&state, &area, start_x + offset_x, start_y + offset_y);
                tracing::debug!(?point, tool = ?state.tool, "drag end");

                match state.tool {
                    Tool::Pen | Tool::Highlighter | Tool::Ruler => {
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
                                state.refresh_surface();
                            }
                        }
                    }
                    Tool::Eraser => {}
                }

                press.replace(None);
                state.drag_start = None;
                area.queue_draw();
                drop(state);

                if let Some(callback) = on_change.borrow().as_ref() {
                    callback();
                }
            }
        });
        area.add_controller(drag);

        // --- keys ----------------------------------------------------
        let keys = gtk4::EventControllerKey::new();
        keys.connect_key_pressed({
            let state = Rc::clone(&state);
            let area = area.clone();
            let on_change = Rc::clone(&on_change);
            move |_, key, _, modifier| {
                let ctrl = modifier.contains(gdk4::ModifierType::CONTROL_MASK);
                if ctrl && (key == gdk4::Key::z || key == gdk4::Key::Z) {
                    let undone = if modifier.contains(gdk4::ModifierType::SHIFT_MASK) {
                        state.borrow_mut().document.annotations_mut().redo()
                    } else {
                        state.borrow_mut().document.annotations_mut().undo()
                    };
                    state.borrow_mut().refresh_surface();
                    area.queue_draw();
                    if undone {
                        if let Some(callback) = on_change.borrow().as_ref() {
                            callback();
                        }
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        });
        area.add_controller(keys);

        Self {
            area,
            state,
            on_change,
        }
    }

    pub fn widget(&self) -> &gtk4::DrawingArea {
        &self.area
    }

    pub fn set_tool(&self, tool: Tool) {
        self.state.borrow_mut().tool = tool;
        self.area.queue_draw();
    }

    pub fn zoom(&self) -> Zoom {
        self.state.borrow().zoom
    }

    pub fn toggle_zoom(&self) {
        let mut state = self.state.borrow_mut();
        state.zoom = match state.zoom {
            Zoom::Fit => Zoom::Percent100,
            Zoom::Percent100 => Zoom::Fit,
        };
        drop(state);
        self.area.queue_draw();
    }

    pub fn undo(&self) -> bool {
        let changed = self.state.borrow_mut().document.annotations_mut().undo();
        self.state.borrow_mut().refresh_surface();
        self.area.queue_draw();
        self.notify();
        changed
    }

    pub fn redo(&self) -> bool {
        let changed = self.state.borrow_mut().document.annotations_mut().redo();
        self.state.borrow_mut().refresh_surface();
        self.area.queue_draw();
        self.notify();
        changed
    }

    pub fn clear_crop(&self) -> bool {
        let mut state = self.state.borrow_mut();
        let had = state.document.crop_rect().is_some();
        state.document.clear_crop();
        state.refresh_surface();
        drop(state);
        self.area.queue_draw();
        self.notify();
        had
    }

    /// Remove every annotation, leaving the captured pixels and the crop.
    pub fn clear_annotations(&self) -> bool {
        let mut state = self.state.borrow_mut();
        let had = !state.document.annotations().is_empty();
        state.document.annotations_mut().clear();
        state.refresh_surface();
        drop(state);
        self.area.queue_draw();
        self.notify();
        had
    }

    /// Tell the window that the document changed, so the title and any
    /// dependent control can refresh.
    fn notify(&self) {
        if let Some(callback) = self.on_change.borrow().as_ref() {
            callback();
        }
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

    pub fn copy_to_clipboard(&self) -> Result<()> {
        crate::clipboard::copy_image(&self.rendered())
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

    /// Called after any edit, so the window can update its status line.
    pub fn connect_changed(&self, callback: impl Fn() + 'static) {
        *self.on_change.borrow_mut() = Some(Box::new(callback));
    }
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
        let geometry = geometry((1000, 500), (500, 500), Zoom::Fit);
        assert_eq!(geometry.scale, 0.5);
        assert_eq!(geometry.offset, (0.0, 125.0));
    }

    #[test]
    fn fit_never_upscales_small_captures() {
        let geometry = geometry((100, 100), (800, 600), Zoom::Fit);
        assert_eq!(geometry.scale, 1.0);
        assert_eq!(geometry.offset, (350.0, 250.0));
    }

    #[test]
    fn one_to_one_uses_the_real_pixels() {
        let geometry = geometry((4000, 3000), (800, 600), Zoom::Percent100);
        assert_eq!(geometry.scale, 1.0);
        assert_eq!(geometry.offset, (-1600.0, -1200.0));
    }

    #[test]
    fn a_degenerate_widget_does_not_divide_by_zero() {
        let geometry = geometry((100, 100), (0, 0), Zoom::Fit);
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
}
