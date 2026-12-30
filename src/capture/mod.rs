//! Pixel sources and composition.
//!
//! A backend returns one frame per output at native resolution. Capture must
//! happen before any overlay window is mapped, so the overlay never appears in
//! the captured frames.
//!
//! Composition is pure: it takes frames plus the output layout and returns an
//! `image` buffer. That keeps the pixel pipeline testable without a display,
//! and it is the only place where the mixed-DPI and rotation rules from
//! `docs/architecture.md` are applied.

use anyhow::{Result, bail};
use image::{GenericImageView, Rgba, RgbaImage, imageops};

use crate::display::{Output, Rect, Transform, plan_export};

#[cfg(feature = "portal")]
pub mod gnome_extension;

#[cfg(feature = "portal")]
pub mod portal;

#[cfg(feature = "x11")]
pub mod x11;

/// Whether this process was launched in a Wayland session.
///
/// XWayland can set `DISPLAY` even in a Wayland session, so the session type
/// and the Wayland socket are checked before X11.
pub fn is_wayland_session() -> bool {
    std::env::var("XDG_SESSION_TYPE")
        .map(|value| value.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Whether a tray icon can be shown in this session.
///
/// X11 always has StatusNotifier hosts in the supported desktops; on Wayland
/// only KDE shows the icon without an extension. GNOME has no visible tray, so
/// a background keeper would be invisible and is never started.
pub fn tray_supported() -> bool {
    if !is_wayland_session() {
        return true;
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    desktop.contains("kde") || desktop.contains("plasma")
}

/// The pixel backend selected for this launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    X11,
    Portal,
    Test,
}

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Backend::X11 => "x11",
            Backend::Portal => "portal",
            Backend::Test => "test",
        }
    }
}

/// Pick the backend without capturing. Used by `--doctor` and before GTK.
pub fn backend() -> Result<Backend> {
    if std::env::var_os("SNIP_TUX_TEST_FRAME").is_some() {
        return Ok(Backend::Test);
    }

    if is_wayland_session() {
        #[cfg(feature = "portal")]
        {
            if portal::available() {
                return Ok(Backend::Portal);
            }
            bail!("Wayland session detected but xdg-desktop-portal is not available");
        }
        #[cfg(not(feature = "portal"))]
        bail!("Wayland session detected but this build has no portal backend");
    }

    #[cfg(feature = "x11")]
    if std::env::var_os("DISPLAY").is_some() && x11rb::connect(None).is_ok() {
        return Ok(Backend::X11);
    }

    #[cfg(feature = "portal")]
    if portal::available() {
        return Ok(Backend::Portal);
    }

    bail!("no usable display backend: no X11 display and no desktop portal")
}

/// Open the pixel source for the selected backend.
pub fn connect() -> Result<Box<dyn PixelSource>> {
    match backend()? {
        Backend::Test => Ok(Box::new(test::TestSource::new())),
        Backend::X11 => {
            #[cfg(feature = "x11")]
            {
                Ok(Box::new(x11::X11Source::connect()?))
            }
            #[cfg(not(feature = "x11"))]
            bail!("the X11 backend is not built in")
        }
        Backend::Portal => {
            #[cfg(feature = "portal")]
            {
                Ok(Box::new(portal::PortalSource::connect()?))
            }
            #[cfg(not(feature = "portal"))]
            bail!("the portal backend is not built in")
        }
    }
}

/// Harness-only pixel source, enabled by `SNIP_TUX_TEST_FRAME`.
///
/// It replaces the capture with a deterministic 1280×720 frame so the overlay,
/// the selection and the export can be exercised in a container without a
/// compositor screenshot API or a portal permission dialog.
mod test {
    use super::*;

    pub struct TestSource;

    impl TestSource {
        pub fn new() -> Self {
            Self
        }
    }

    impl PixelSource for TestSource {
        fn capture_all(&mut self) -> Result<Vec<Frame>> {
            const WIDTH: u32 = 1280;
            const HEIGHT: u32 = 720;

            let mut rgba = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
            for y in 0..HEIGHT {
                for x in 0..WIDTH {
                    rgba.push((x & 0xff) as u8);
                    rgba.push((y & 0xff) as u8);
                    rgba.push(0x80);
                    rgba.push(0xff);
                }
            }

            Ok(vec![Frame {
                output: Output {
                    name: "test".to_owned(),
                    logical: Rect::new(0, 0, WIDTH, HEIGHT),
                    scale: 1.0,
                    transform: Transform::Normal,
                    primary: true,
                },
                width: WIDTH,
                height: HEIGHT,
                rgba,
            }])
        }
    }
}

/// A captured output frame in RGBA8, in the backend's raw orientation.
#[derive(Debug, Clone)]
pub struct Frame {
    pub output: Output,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A source of screen pixels.
pub trait PixelSource {
    fn capture_all(&mut self) -> Result<Vec<Frame>>;
}

impl Frame {
    /// The frame after its rotation is applied, in device pixels.
    ///
    /// X11 delivers normal orientation, so this is a clone in practice, but
    /// the rotation path exists because the model and the Wayland backends
    /// carry a transform.
    pub fn upright(&self) -> Frame {
        let (width, height) = self.output.upright_size();

        if self.output.transform == Transform::Normal
            || (width, height) == (self.width, self.height)
        {
            return Frame {
                output: self.output.clone(),
                width: self.width,
                height: self.height,
                rgba: self.rgba.clone(),
            };
        }

        Frame {
            output: self.output.clone(),
            width,
            height,
            rgba: rotate_to_upright(&self.rgba, self.width, self.height, self.output.transform),
        }
    }
}

/// Rotate a raw framebuffer so it reads the right way up.
///
/// Every source pixel is read exactly once, which the tests check by counting.
fn rotate_to_upright(src: &[u8], raw_width: u32, raw_height: u32, transform: Transform) -> Vec<u8> {
    let (upright_width, upright_height) = if transform.rotates_axes() {
        (raw_height, raw_width)
    } else {
        (raw_width, raw_height)
    };

    let mut out = vec![0u8; upright_width as usize * upright_height as usize * 4];

    for y in 0..upright_height {
        for x in 0..upright_width {
            let (rx, ry) = transform.upright_to_raw((x, y), (upright_width, upright_height));
            let source = (ry as usize * raw_width as usize + rx as usize) * 4;
            let target = (y as usize * upright_width as usize + x as usize) * 4;
            out[target..target + 4].copy_from_slice(&src[source..source + 4]);
        }
    }

    out
}

/// Compose the frozen desktop for the overlay.
///
/// The result is in logical pixels, because the canvas is a logical-coordinate
/// widget; each output frame is resampled to its logical size. A 2x output is
/// therefore downscaled for display and exported later at native resolution.
pub fn compose_canvas(frames: &[Frame], bounds: Rect) -> RgbaImage {
    let mut canvas = RgbaImage::new(bounds.width.max(1), bounds.height.max(1));

    for frame in frames {
        let Some(image) = frame_image(frame) else {
            continue;
        };

        let target_width = frame.output.logical.width.max(1);
        let target_height = frame.output.logical.height.max(1);
        let scaled = if image.width() == target_width && image.height() == target_height {
            image
        } else {
            imageops::resize(
                &image,
                target_width,
                target_height,
                imageops::FilterType::Triangle,
            )
        };

        let x = i64::from(frame.output.logical.x) - i64::from(bounds.x);
        let y = i64::from(frame.output.logical.y) - i64::from(bounds.y);
        imageops::replace(&mut canvas, &scaled, x, y);
    }

    canvas
}

/// A composed selection plus the scale its pixels are at.
#[derive(Debug, Clone)]
pub struct Composition {
    pub image: RgbaImage,
    /// Device pixels per logical pixel, from [`plan_export`].
    pub scale: f64,
}

impl Composition {
    /// Punch a freeform path out of the alpha channel.
    ///
    /// `path` is in logical coordinates and `selection` is the selection that
    /// produced this composition, so the path is rebased and scaled to canvas
    /// pixels. Pixels outside the path become transparent; the caller decides
    /// whether that is visible (PNG) or must be flattened (JPEG, WebP).
    pub fn apply_freeform_path(&mut self, path: &[(i32, i32)], selection: Rect) {
        if path.len() < 3 {
            return;
        }

        let width = self.image.width();
        let height = self.image.height();
        let scaled: Vec<(i32, i32)> = path
            .iter()
            .map(|(x, y)| {
                (
                    ((f64::from(*x - selection.x)) * self.scale).round() as i32,
                    ((f64::from(*y - selection.y)) * self.scale).round() as i32,
                )
            })
            .collect();

        let bounds = Rect::new(0, 0, width, height);
        let Some((mask_width, mask_height, mask)) =
            crate::overlay::mask::for_bounds(&scaled, bounds)
        else {
            return;
        };

        if (mask_width, mask_height) != (width, height) {
            return;
        }

        crate::overlay::mask::apply(self.image.as_mut(), &mask);
    }
}

/// Compose a selection out of the per-output frames, at native resolution.
///
/// Returns `None` when the selection misses every output, so callers cannot
/// build an empty document.
pub fn compose_selection(
    frames: &[Frame],
    outputs: &[Output],
    selection: Rect,
) -> Option<Composition> {
    let plan = plan_export(selection, outputs)?;
    let mut canvas = RgbaImage::new(plan.size.0.max(1), plan.size.1.max(1));

    for tile in &plan.tiles {
        let frame = frames
            .iter()
            .find(|frame| frame.output.name == tile.output)?;
        let image = frame_image(frame)?;

        let source_x = tile.source.x.max(0) as u32;
        let source_y = tile.source.y.max(0) as u32;
        let source_width = tile
            .source
            .width
            .min(image.width().saturating_sub(source_x));
        let source_height = tile
            .source
            .height
            .min(image.height().saturating_sub(source_y));

        if source_width == 0 || source_height == 0 {
            continue;
        }

        // Keep the crop a view: turning it into an image here would copy the
        // whole tile for nothing.
        let cropped = imageops::crop_imm(&image, source_x, source_y, source_width, source_height);

        if (cropped.width(), cropped.height()) != (tile.dest.width, tile.dest.height) {
            let resized = imageops::resize(
                &*cropped,
                tile.dest.width.max(1),
                tile.dest.height.max(1),
                imageops::FilterType::Triangle,
            );
            imageops::replace(
                &mut canvas,
                &resized,
                i64::from(tile.dest.x),
                i64::from(tile.dest.y),
            );
        } else {
            imageops::replace(
                &mut canvas,
                &*cropped,
                i64::from(tile.dest.x),
                i64::from(tile.dest.y),
            );
        }
    }

    Some(Composition {
        image: canvas,
        scale: plan.scale,
    })
}

/// Flatten a transparent image onto white for formats without alpha.
pub fn flatten_on_white(image: &RgbaImage) -> RgbaImage {
    let mut flattened = image.clone();
    for pixel in flattened.pixels_mut() {
        let alpha = u32::from(pixel[3]);
        let blend = |channel: u8| -> u8 {
            ((u32::from(channel) * alpha + 255 * (255 - alpha)) / 255) as u8
        };
        *pixel = Rgba([blend(pixel[0]), blend(pixel[1]), blend(pixel[2]), 255]);
    }
    flattened
}

fn frame_image(frame: &Frame) -> Option<RgbaImage> {
    let upright = frame.upright();
    RgbaImage::from_raw(upright.width, upright.height, upright.rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::Transform;

    fn output(name: &str, x: i32, y: i32, width: u32, height: u32) -> Output {
        Output {
            name: name.to_owned(),
            logical: Rect::new(x, y, width, height),
            scale: 1.0,
            transform: Transform::Normal,
            primary: name == "A",
        }
    }

    /// A frame filled with a solid colour.
    fn solid(output: Output, color: [u8; 4]) -> Frame {
        let (width, height) = output.raw_size();
        Frame {
            output,
            width,
            height,
            rgba: color
                .iter()
                .copied()
                .cycle()
                .take(width as usize * height as usize * 4)
                .collect(),
        }
    }

    fn pixel(image: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
        image.get_pixel(x, y).0
    }

    #[test]
    fn canvas_places_one_output_at_its_logical_origin() {
        let bounds = Rect::new(0, 0, 8, 6);
        let frame = solid(output("A", 0, 0, 8, 6), [1, 2, 3, 255]);
        let canvas = compose_canvas(&[frame], bounds);

        assert_eq!(canvas.dimensions(), (8, 6));
        assert_eq!(pixel(&canvas, 0, 0), [1, 2, 3, 255]);
        assert_eq!(pixel(&canvas, 7, 5), [1, 2, 3, 255]);
    }

    #[test]
    fn canvas_offsets_a_second_output() {
        let bounds = Rect::new(0, 0, 8, 4);
        let left = solid(output("A", 0, 0, 4, 4), [255, 0, 0, 255]);
        let right = solid(output("B", 4, 0, 4, 4), [0, 255, 0, 255]);
        let canvas = compose_canvas(&[left, right], bounds);

        assert_eq!(pixel(&canvas, 1, 1), [255, 0, 0, 255]);
        assert_eq!(pixel(&canvas, 6, 1), [0, 255, 0, 255]);
    }

    #[test]
    fn canvas_resamples_a_hidpi_output_to_its_logical_size() {
        let mut hidpi = output("A", 0, 0, 4, 4);
        hidpi.scale = 2.0;
        let frame = solid(hidpi, [10, 20, 30, 255]);

        let canvas = compose_canvas(&[frame], Rect::new(0, 0, 4, 4));
        assert_eq!(canvas.dimensions(), (4, 4));
        assert_eq!(pixel(&canvas, 0, 0), [10, 20, 30, 255]);
        assert_eq!(pixel(&canvas, 3, 3), [10, 20, 30, 255]);
    }

    #[test]
    fn selection_is_cropped_at_native_resolution() {
        let outputs = vec![output("A", 0, 0, 20, 10)];
        let mut frame = solid(outputs[0].clone(), [0, 0, 0, 255]);
        // Mark the pixel at output coordinates (5, 6).
        let index = (6 * 20 + 5) * 4;
        frame.rgba[index..index + 4].copy_from_slice(&[200, 100, 50, 255]);

        let composition = compose_selection(&[frame], &outputs, Rect::new(4, 5, 6, 4))
            .expect("overlaps the output");

        assert_eq!(composition.image.dimensions(), (6, 4));
        assert_eq!(composition.scale, 1.0);
        // (5,6) is one to the right and one down from the selection origin.
        assert_eq!(pixel(&composition.image, 1, 1), [200, 100, 50, 255]);
        assert_eq!(pixel(&composition.image, 0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn selection_stitches_two_outputs_side_by_side() {
        let outputs = vec![output("A", 0, 0, 4, 4), output("B", 4, 0, 4, 4)];
        let frames = vec![
            solid(outputs[0].clone(), [255, 0, 0, 255]),
            solid(outputs[1].clone(), [0, 0, 255, 255]),
        ];

        let composition =
            compose_selection(&frames, &outputs, Rect::new(2, 0, 4, 4)).expect("composition");

        assert_eq!(composition.image.dimensions(), (4, 4));
        assert_eq!(pixel(&composition.image, 0, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&composition.image, 1, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&composition.image, 2, 0), [0, 0, 255, 255]);
    }

    #[test]
    fn a_selection_outside_every_output_is_none() {
        let outputs = vec![output("A", 0, 0, 4, 4)];
        assert!(compose_selection(&[], &outputs, Rect::new(10, 10, 4, 4)).is_none());
    }

    #[test]
    fn a_rotated_frame_is_turned_upright() {
        // 2x3 raw, 3x2 upright after a 90 degree rotation.
        let mut frame = Frame {
            output: output("A", 0, 0, 3, 2),
            width: 2,
            height: 3,
            rgba: vec![0; 2 * 3 * 4],
        };
        frame.output.transform = Transform::Rotate90;

        // Raw top-left becomes upright top-right, per upright_to_raw.
        frame.rgba[0..4].copy_from_slice(&[255, 0, 0, 255]);
        // Raw bottom-left becomes upright top-left.
        let bottom_left = ((3 - 1) * 2) * 4;
        frame.rgba[bottom_left..bottom_left + 4].copy_from_slice(&[0, 255, 0, 255]);

        let upright = frame.upright();
        assert_eq!((upright.width, upright.height), (3, 2));
        assert_eq!(
            pixel(&frame_image(&upright).unwrap(), 2, 0),
            [255, 0, 0, 255]
        );
        assert_eq!(
            pixel(&frame_image(&upright).unwrap(), 0, 0),
            [0, 255, 0, 255]
        );
    }

    #[test]
    fn rotation_reads_every_source_pixel_once() {
        for transform in [
            Transform::Normal,
            Transform::Rotate90,
            Transform::Rotate180,
            Transform::Rotate270,
        ] {
            let (width, height) = (4u32, 3u32);
            let mut data = Vec::with_capacity((width * height * 4) as usize);
            for index in 0..width * height {
                data.extend_from_slice(&[index as u8, 0, 0, 255]);
            }

            let rotated = rotate_to_upright(&data, width, height, transform);
            let mut seen: Vec<u8> = rotated.chunks_exact(4).map(|pixel| pixel[0]).collect();
            seen.sort_unstable();

            let expected: Vec<u8> = (0..(width * height) as u8).collect();
            assert_eq!(seen, expected, "{transform:?}");
        }
    }

    #[test]
    fn a_freeform_path_zeroes_alpha_outside() {
        let outputs = vec![output("A", 0, 0, 4, 4)];
        let frame = solid(outputs[0].clone(), [1, 2, 3, 255]);
        let mut composition =
            compose_selection(&[frame], &outputs, Rect::new(0, 0, 4, 4)).expect("composition");

        // A triangle covering the top-left half.
        let path = [(0, 0), (4, 0), (0, 4)];
        composition.apply_freeform_path(&path, Rect::new(0, 0, 4, 4));

        assert_eq!(composition.image.get_pixel(0, 0)[3], 255);
        assert_eq!(composition.image.get_pixel(3, 3)[3], 0);
    }

    #[test]
    fn flattening_puts_transparent_pixels_on_white() {
        let image = RgbaImage::from_raw(2, 1, vec![0, 0, 0, 0, 10, 20, 30, 255]).unwrap();
        let flat = flatten_on_white(&image);

        assert_eq!(pixel(&flat, 0, 0), [255, 255, 255, 255]);
        assert_eq!(pixel(&flat, 1, 0), [10, 20, 30, 255]);
    }
}
