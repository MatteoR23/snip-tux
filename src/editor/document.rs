//! The editor's document.
//!
//! One thing the editor knows: the captured pixels as a base image, the
//! annotations on top, and an optional crop. No GTK, no X11, no filesystem
//! decisions. That is what makes crop and annotation behaviour testable.

use image::{RgbaImage, imageops};

use crate::capture::Composition;
use crate::display::Rect;

use super::annotations::Annotations;
use super::render::draw_strokes;

#[derive(Debug, Clone)]
pub struct Document {
    base: RgbaImage,
    annotations: Annotations,
    crop: Option<Rect>,
}

impl Document {
    pub fn new(base: RgbaImage) -> Self {
        Self {
            base,
            annotations: Annotations::new(),
            crop: None,
        }
    }

    pub fn from_composition(composition: Composition) -> Self {
        Self::new(composition.image)
    }

    pub fn width(&self) -> u32 {
        self.base.width()
    }

    pub fn height(&self) -> u32 {
        self.base.height()
    }

    pub fn size(&self) -> (u32, u32) {
        self.base.dimensions()
    }

    /// Size of the image the user will export, crop applied.
    pub fn output_size(&self) -> (u32, u32) {
        match self.crop {
            Some(crop) => (crop.width, crop.height),
            None => self.size(),
        }
    }

    pub fn base(&self) -> &RgbaImage {
        &self.base
    }

    pub fn annotations(&self) -> &Annotations {
        &self.annotations
    }

    pub fn annotations_mut(&mut self) -> &mut Annotations {
        &mut self.annotations
    }

    pub fn crop_rect(&self) -> Option<Rect> {
        self.crop
    }

    /// Set the crop, clipped to the image. Returns `false` and leaves the
    /// document untouched when the rectangle has no overlap.
    pub fn set_crop(&mut self, rect: Rect) -> bool {
        let image = Rect::new(0, 0, self.width(), self.height());
        let Some(clipped) = rect.intersection(&image) else {
            return false;
        };

        if clipped == image {
            self.crop = None;
        } else {
            self.crop = Some(clipped);
        }
        true
    }

    pub fn clear_crop(&mut self) {
        self.crop = None;
    }

    /// The pixel source for OCR and the preview: base with crop applied,
    /// annotations excluded. A highlight must not hide text from recognition.
    pub fn cropped_base(&self) -> RgbaImage {
        match self.crop {
            Some(crop) => imageops::crop_imm(
                &self.base,
                crop.x.max(0) as u32,
                crop.y.max(0) as u32,
                crop.width,
                crop.height,
            )
            .to_image(),
            None => self.base.clone(),
        }
    }

    /// The image the user sees and exports: annotations flattened onto the
    /// base, then cropped.
    pub fn render(&self) -> RgbaImage {
        let mut image = self.base.clone();
        draw_strokes(&mut image, self.annotations.items());

        match self.crop {
            Some(crop) => imageops::crop_imm(
                &image,
                crop.x.max(0) as u32,
                crop.y.max(0) as u32,
                crop.width,
                crop.height,
            )
            .to_image(),
            None => image,
        }
    }

    /// Colour of one pixel of the rendered document, for tests and the
    /// eyedropper-style checks.
    pub fn rendered_pixel(&self, x: u32, y: u32) -> [u8; 4] {
        self.render().get_pixel(x, y).0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Color;
    use crate::config::StrokePattern;
    use crate::editor::annotations::StrokeKind;
    use image::Rgba;

    fn document(width: u32, height: u32) -> Document {
        Document::new(RgbaImage::from_pixel(
            width,
            height,
            Rgba([255, 255, 255, 255]),
        ))
    }

    #[test]
    fn a_new_document_has_no_crop_and_no_annotations() {
        let document = document(10, 8);
        assert_eq!(document.size(), (10, 8));
        assert!(document.crop_rect().is_none());
        assert!(document.annotations().is_empty());
        assert_eq!(document.render().dimensions(), (10, 8));
    }

    #[test]
    fn a_crop_is_clipped_to_the_image() {
        let mut document = document(10, 8);

        assert!(document.set_crop(Rect::new(2, 1, 4, 3)));
        assert_eq!(document.crop_rect(), Some(Rect::new(2, 1, 4, 3)));
        assert_eq!(document.render().dimensions(), (4, 3));

        // Partially outside: clipped, not rejected.
        assert!(document.set_crop(Rect::new(-4, -4, 6, 6)));
        assert_eq!(document.crop_rect(), Some(Rect::new(0, 0, 2, 2)));

        // Entirely outside: rejected, previous crop kept.
        assert!(!document.set_crop(Rect::new(50, 50, 4, 4)));
        assert_eq!(document.crop_rect(), Some(Rect::new(0, 0, 2, 2)));
    }

    #[test]
    fn a_crop_covering_the_whole_image_is_no_crop() {
        let mut document = document(10, 8);
        assert!(document.set_crop(Rect::new(0, 0, 10, 8)));
        assert!(document.crop_rect().is_none());
    }

    #[test]
    fn annotations_are_flattened_into_the_rendered_image() {
        let mut document = document(20, 20);
        document.annotations_mut().begin(
            StrokeKind::Pen,
            Color::rgb(255, 0, 0),
            4,
            StrokePattern::Solid,
            (0.0, 10.0),
        );
        document.annotations_mut().extend((20.0, 10.0));
        assert!(document.annotations_mut().finish());

        assert_eq!(document.rendered_pixel(10, 10), [255, 0, 0, 255]);
        assert_eq!(document.rendered_pixel(10, 0), [255, 255, 255, 255]);
    }

    #[test]
    fn the_render_follows_the_crop_origin() {
        let mut document = document(20, 20);
        document.annotations_mut().begin(
            StrokeKind::Pen,
            Color::rgb(0, 0, 0),
            3,
            StrokePattern::Solid,
            (5.0, 13.0),
        );
        document.annotations_mut().extend((15.0, 13.0));
        document.annotations_mut().finish();

        document.set_crop(Rect::new(5, 5, 10, 10));
        let rendered = document.render();
        assert_eq!(rendered.dimensions(), (10, 10));
        // The stroke was at y = 13, which is y = 8 after the crop.
        assert_eq!(rendered.get_pixel(5, 8).0, [0, 0, 0, 255]);
    }

    #[test]
    fn clearing_the_crop_restores_the_full_image() {
        let mut document = document(10, 8);
        document.set_crop(Rect::new(2, 2, 3, 3));
        assert_eq!(document.render().dimensions(), (3, 3));

        document.clear_crop();
        assert_eq!(document.render().dimensions(), (10, 8));
    }

    #[test]
    fn the_ocr_source_follows_the_crop_and_ignores_annotations() {
        let mut document = document(20, 20);
        document.annotations_mut().begin(
            StrokeKind::Highlighter,
            Color::rgb(255, 212, 0),
            8,
            StrokePattern::Solid,
            (0.0, 10.0),
        );
        document.annotations_mut().extend((20.0, 10.0));
        assert!(document.annotations_mut().finish());
        document.set_crop(Rect::new(2, 2, 10, 10));

        let clean = document.cropped_base();
        assert_eq!(clean.dimensions(), (10, 10));
        // The highlighter crossed y=10 in the base, which is y=8 after the crop:
        // it tints the rendered export but never the OCR source.
        assert_eq!(clean.get_pixel(5, 8).0, [255, 255, 255, 255]);
        assert_ne!(document.render().get_pixel(5, 8).0, [255, 255, 255, 255]);
    }
}
