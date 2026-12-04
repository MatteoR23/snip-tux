//! Clipboard integration.
//!
//! Images are offered as `texture/png` through the GDK clipboard. On X11 the
//! application must stay alive to own the selection unless a clipboard manager
//! is running, which is why the resident mode exists; until it lands (M8),
//! copying only holds while the editor window is open.

use anyhow::{Context, Result, bail};
use gtk4::prelude::*;
use image::RgbaImage;

/// Put an RGBA image on the clipboard.
///
/// The image is taken by value so its buffer can back the texture without a
/// second full-size copy.
pub fn copy_image(image: RgbaImage) -> Result<()> {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        bail!("nothing to copy: the image is empty");
    }

    let display = gdk4::Display::default().context("no display: cannot reach the clipboard")?;

    let texture = gdk4::MemoryTexture::new(
        width as i32,
        height as i32,
        gdk4::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(image.into_raw()),
        width as usize * 4,
    );

    display.clipboard().set_texture(&texture);
    Ok(())
}

/// Put plain text on the clipboard, used by OCR results.
pub fn copy_text(text: &str) {
    if let Some(display) = gdk4::Display::default() {
        display.clipboard().set_text(text);
    }
}
