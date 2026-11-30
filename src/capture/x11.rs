//! X11 pixel source.
//!
//! One `GetImage` over the whole virtual desktop, then a crop per output. The
//! overlay canvas uses the same virtual bounds, so capture and overlay always
//! agree on geometry.
//!
//! On X11 the server has already applied RANDR rotation to the root window, so
//! every output is reported as [`Transform::Normal`]. Per-output scale does not
//! exist either: a session-wide scale factor is a GDK concern handled by the
//! overlay, not by the pixel source.
//!
//! XShm is not used yet. `GetImage` costs a server round trip and a copy, which
//! is acceptable for a screenshot; XShm is a later optimisation and would add
//! the only `unsafe` block in the crate.

use anyhow::{Context, Result};
use x11rb::connection::Connection;
use x11rb::image::{Image, PixelLayout};
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{ConnectionExt as _, Setup, Visualid, Visualtype, Window};
use x11rb::rust_connection::RustConnection;

use super::{Frame, PixelSource};
use crate::display::{Output, Rect, Transform, virtual_bounds};

/// A connection to the X server, used as a pixel source.
pub struct X11Source {
    conn: RustConnection,
    screen_num: usize,
}

impl X11Source {
    /// Open a connection using `$DISPLAY`.
    pub fn connect() -> Result<Self> {
        let (conn, screen_num) =
            x11rb::connect(None).context("connecting to the X server from $DISPLAY")?;

        Ok(Self { conn, screen_num })
    }

    fn root(&self) -> Window {
        self.conn.setup().roots[self.screen_num].root
    }

    /// Connected outputs, in server pixel coordinates.
    ///
    /// RandR monitors are preferred because they describe the layout the user
    /// configured, including mirrored and spanning setups. A server without
    /// RandR falls back to the single root window.
    pub fn outputs(&self) -> Result<Vec<Output>> {
        match self.randr_monitors() {
            Ok(monitors) if !monitors.is_empty() => Ok(monitors),
            _ => Ok(vec![self.root_output()]),
        }
    }

    fn randr_monitors(&self) -> Result<Vec<Output>> {
        let reply = self
            .conn
            .randr_get_monitors(self.root(), true)
            .context("RandR GetMonitors request")?
            .reply()
            .context("RandR GetMonitors reply")?;

        let mut outputs = Vec::with_capacity(reply.monitors.len());
        for (index, monitor) in reply.monitors.iter().enumerate() {
            let name = self
                .atom_name(monitor.name)
                .unwrap_or_else(|_| format!("monitor-{index}"));

            outputs.push(Output {
                name,
                logical: Rect::new(
                    i32::from(monitor.x),
                    i32::from(monitor.y),
                    u32::from(monitor.width),
                    u32::from(monitor.height),
                ),
                scale: 1.0,
                transform: Transform::Normal,
                primary: monitor.primary,
            });
        }

        Ok(outputs)
    }

    fn root_output(&self) -> Output {
        let screen = &self.conn.setup().roots[self.screen_num];
        Output {
            name: "root".to_owned(),
            logical: Rect::new(
                0,
                0,
                u32::from(screen.width_in_pixels),
                u32::from(screen.height_in_pixels),
            ),
            scale: 1.0,
            transform: Transform::Normal,
            primary: true,
        }
    }

    fn atom_name(&self, atom: u32) -> Result<String> {
        let reply = self
            .conn
            .get_atom_name(atom)
            .context("GetAtomName request")?
            .reply()
            .context("GetAtomName reply")?;

        Ok(String::from_utf8_lossy(&reply.name).into_owned())
    }

    /// Capture `bounds` from the root window as RGBA8.
    fn capture_bounds(&self, bounds: Rect) -> Result<(u32, u32, Vec<u8>)> {
        let width = u16::try_from(bounds.width).context("desktop is wider than 65535 pixels")?;
        let height = u16::try_from(bounds.height).context("desktop is taller than 65535 pixels")?;
        let x = i16::try_from(bounds.x).context("desktop origin x is out of range")?;
        let y = i16::try_from(bounds.y).context("desktop origin y is out of range")?;

        let (image, visual_id) = Image::get(&self.conn, self.root(), x, y, width, height)
            .context("GetImage on the root window")?;

        let visual = visual_for(self.conn.setup(), visual_id)
            .context("the server returned an unknown visual")?;
        let layout = PixelLayout::from_visual_type(visual).context(
            "unsupported visual: only true-colour and direct-colour visuals can be captured",
        )?;

        Ok(decode_rgba(&image, layout))
    }
}

impl PixelSource for X11Source {
    fn capture_all(&mut self) -> Result<Vec<Frame>> {
        let outputs = self.outputs()?;
        let bounds = virtual_bounds(&outputs).context("no outputs to capture")?;
        let (desktop_width, _, desktop) = self.capture_bounds(bounds)?;

        let mut frames = Vec::with_capacity(outputs.len());
        for output in outputs {
            let Some(visible) = bounds.intersection(&output.logical) else {
                continue;
            };

            // Coordinates relative to the captured desktop.
            let local = Rect::new(
                visible.x - bounds.x,
                visible.y - bounds.y,
                visible.width,
                visible.height,
            );

            frames.push(Frame {
                output,
                width: visible.width,
                height: visible.height,
                rgba: crop_rgba(&desktop, desktop_width, local),
            });
        }

        Ok(frames)
    }
}

/// Find a visual by id anywhere in the server setup.
fn visual_for(setup: &Setup, id: Visualid) -> Option<Visualtype> {
    setup
        .roots
        .iter()
        .flat_map(|root| root.allowed_depths.iter())
        .flat_map(|depth| depth.visuals.iter())
        .find(|visual| visual.visual_id == id)
        .cloned()
}

/// Convert a server image to straight RGBA8.
///
/// The component masks come from the visual, so 24-bit and 30-bit TrueColor
/// both work without a hard-coded byte order.
fn decode_rgba(image: &Image<'_>, layout: PixelLayout) -> (u32, u32, Vec<u8>) {
    let width = u32::from(image.width());
    let height = u32::from(image.height());
    let mut data = vec![0u8; width as usize * height as usize * 4];

    let mut offset = 0;
    for y in 0..image.height() {
        for x in 0..image.width() {
            let (red, green, blue) = layout.decode(image.get_pixel(x, y));
            data[offset] = (red >> 8) as u8;
            data[offset + 1] = (green >> 8) as u8;
            data[offset + 2] = (blue >> 8) as u8;
            data[offset + 3] = 0xff;
            offset += 4;
        }
    }

    (width, height, data)
}

/// Copy `rect` out of an RGBA buffer that is `source_width` pixels wide.
fn crop_rgba(source: &[u8], source_width: u32, rect: Rect) -> Vec<u8> {
    let source_stride = source_width as usize * 4;
    let row_bytes = rect.width as usize * 4;
    let mut out = Vec::with_capacity(row_bytes * rect.height as usize);

    for row in 0..rect.height as usize {
        let start = (rect.y as usize + row) * source_stride + rect.x as usize * 4;
        out.extend_from_slice(&source[start..start + row_bytes]);
    }

    out
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use x11rb::image::{BitsPerPixel, ColorComponent, ImageOrder, ScanlinePad};
    use x11rb::protocol::xproto::VisualClass;

    use super::*;

    /// A 32-bit little-endian TrueColor image with the usual 8/8/8 masks.
    fn layout() -> PixelLayout {
        PixelLayout::new(
            ColorComponent::new(8, 16).expect("red"),
            ColorComponent::new(8, 8).expect("green"),
            ColorComponent::new(8, 0).expect("blue"),
        )
    }

    fn image_from(pixels: &[u32], width: u16, height: u16) -> Image<'static> {
        let mut bytes = Vec::with_capacity(pixels.len() * 4);
        for pixel in pixels {
            bytes.extend_from_slice(&pixel.to_le_bytes());
        }

        Image::new(
            width,
            height,
            ScanlinePad::Pad32,
            24,
            BitsPerPixel::B32,
            ImageOrder::LsbFirst,
            Cow::Owned(bytes),
        )
        .expect("valid image")
    }

    #[test]
    fn decode_uses_the_visual_masks_and_ignores_the_padding_byte() {
        // 0x00RRGGBB, so the padding byte must not leak into alpha.
        let image = image_from(&[0x00ff_8000], 1, 1);
        let (width, height, rgba) = decode_rgba(&image, layout());

        assert_eq!((width, height), (1, 1));
        assert_eq!(rgba, vec![0xff, 0x80, 0x00, 0xff]);
    }

    #[test]
    fn decode_preserves_row_order() {
        let image = image_from(&[0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0x00ff_ffff], 2, 2);
        let (_, _, rgba) = decode_rgba(&image, layout());

        assert_eq!(
            rgba,
            vec![
                0xff, 0x00, 0x00, 0xff, // top left: red
                0x00, 0xff, 0x00, 0xff, // top right: green
                0x00, 0x00, 0xff, 0xff, // bottom left: blue
                0xff, 0xff, 0xff, 0xff, // bottom right: white
            ]
        );
    }

    #[test]
    fn layout_from_a_truecolour_visual_matches_the_manual_one() {
        let visual = Visualtype {
            visual_id: 0x21,
            class: VisualClass::TRUE_COLOR,
            bits_per_rgb_value: 8,
            colormap_entries: 256,
            red_mask: 0x00ff_0000,
            green_mask: 0x0000_ff00,
            blue_mask: 0x0000_00ff,
        };

        let derived = PixelLayout::from_visual_type(visual).expect("truecolour visual");
        assert_eq!(derived, layout());
    }

    #[test]
    fn crop_extracts_the_requested_window() {
        // 3x2, one distinct byte pattern per pixel.
        let source: Vec<u8> = (0..6u8).flat_map(|n| [n, n, n, 0xff]).collect();

        let cropped = crop_rgba(&source, 3, Rect::new(1, 0, 2, 2));

        assert_eq!(
            cropped,
            vec![
                1, 1, 1, 0xff, 2, 2, 2, 0xff, // row 0, columns 1..3
                4, 4, 4, 0xff, 5, 5, 5, 0xff, // row 1, columns 1..3
            ]
        );
    }

    #[test]
    fn crop_of_the_whole_image_is_identity() {
        let source: Vec<u8> = (0..4u8).flat_map(|n| [n, n, n, 0xff]).collect();
        assert_eq!(crop_rgba(&source, 2, Rect::new(0, 0, 2, 2)), source);
    }
}
