//! Optional GNOME Shell extension bridge for GNOME Wayland.
//!
//! The extension freezes the stage in the compositor and hands Snip Tux one
//! raw desktop frame plus the monitor/window geometry. Snip Tux keeps its own
//! overlay and editor. When the extension is absent, disabled, incompatible or
//! fails before a capture starts, the app falls back to the interactive portal
//! path in [`super::portal`].

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use glib::variant::ToVariant;
use image::RgbaImage;

use crate::display::Rect;
use crate::windows::WindowInfo;

use super::Frame;
use super::portal::{self, MonitorInfo};

pub const PROTOCOL_VERSION: u32 = 1;
pub const SERVICE_NAME: &str = "io.github.MatteoR23.snip_tux.Gnome";
pub const OBJECT_PATH: &str = "/io/github/MatteoR23/snip_tux/Gnome";
pub const INTERFACE_NAME: &str = "io.github.MatteoR23.snip_tux.Gnome";

const FRAME_MAGIC: &[u8; 4] = b"STX1";
const FRAME_HEADER_LEN: usize = 16;
const PROBE_TIMEOUT_MS: i32 = 500;
const CALL_TIMEOUT_MS: i32 = 5000;

/// Whether this session should try the optional GNOME extension at all.
///
/// The harness test-frame path is deliberately excluded: it must exercise the
/// deterministic test source even when XDG_CURRENT_DESKTOP says GNOME.
pub fn should_try_extension() -> bool {
    std::env::var_os("SNIP_TUX_TEST_FRAME").is_none()
        && super::is_wayland_session()
        && portal::desktop_is_gnome(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionStatus {
    Unavailable,
    Ready(u32),
    Incompatible(u32),
}

/// Probe the extension's version without starting a capture.
pub fn status() -> ExtensionStatus {
    let Ok(connection) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return ExtensionStatus::Unavailable;
    };
    let Ok(reply_type) = glib::VariantTy::new("(u)") else {
        return ExtensionStatus::Unavailable;
    };
    let Ok(reply) = connection.call_sync(
        Some(SERVICE_NAME),
        OBJECT_PATH,
        INTERFACE_NAME,
        "Version",
        None,
        Some(reply_type),
        gio::DBusCallFlags::NONE,
        PROBE_TIMEOUT_MS,
        gio::Cancellable::NONE,
    ) else {
        return ExtensionStatus::Unavailable;
    };
    match reply.child_value(0).get::<u32>() {
        Some(version) if version == PROTOCOL_VERSION => ExtensionStatus::Ready(version),
        Some(version) => ExtensionStatus::Incompatible(version),
        None => ExtensionStatus::Unavailable,
    }
}

/// Human-readable state for `--doctor`.
pub fn doctor_line() -> String {
    if !should_try_extension() {
        return "gnome_extension: not-applicable".to_owned();
    }
    match status() {
        ExtensionStatus::Ready(version) => {
            format!("gnome_extension: ready (version {version}, path gnome-extension)")
        }
        ExtensionStatus::Incompatible(version) => format!(
            "gnome_extension: incompatible (version {version}, expected {PROTOCOL_VERSION}, path portal)"
        ),
        ExtensionStatus::Unavailable => {
            "gnome_extension: absent (path gnome-native-ui fallback)".to_owned()
        }
    }
}

/// One active extension capture. Dropping it sends `End` best effort, so the
/// compositor freeze is always released.
pub struct ExtensionCapture {
    connection: gio::DBusConnection,
    ended: bool,
    pub frames: Vec<Frame>,
    pub windows: Vec<WindowInfo>,
}

impl ExtensionCapture {
    /// Ask the extension to freeze the stage and return the frame and layout.
    pub fn start() -> Result<Self> {
        let connection = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
            .context("connecting to the session bus for the GNOME extension")?;
        let parameters = (std::process::id(),).to_variant();
        let reply_type = glib::VariantTy::new("(suua(iiuudubs)a(iiuuss))")
            .context("the GNOME extension reply signature is valid")?;
        let reply = connection
            .call_sync(
                Some(SERVICE_NAME),
                OBJECT_PATH,
                INTERFACE_NAME,
                "Begin",
                Some(&parameters),
                Some(reply_type),
                gio::DBusCallFlags::NONE,
                CALL_TIMEOUT_MS,
                gio::Cancellable::NONE,
            )
            .context("calling the Snip Tux GNOME extension")?;

        let parsed = parse_begin_reply(&reply);
        let result = parsed.and_then(|parsed| {
            let frame = read_frame_file(&parsed.frame_path)?;
            let (width, height, rgba) = decode_frame(&frame, parsed.width, parsed.height)?;
            let image = RgbaImage::from_raw(width, height, rgba)
                .context("the GNOME extension frame buffer size does not match its header")?;
            let frames = portal::frames_from_image(image, &parsed.monitors)
                .context("mapping the GNOME extension frame onto the monitor layout")?;
            Ok((frames, parsed.windows))
        });

        match result {
            Ok((frames, windows)) => Ok(Self {
                connection,
                ended: false,
                frames,
                windows,
            }),
            Err(error) => {
                send_end(&connection);
                Err(error)
            }
        }
    }

    /// Release the compositor freeze and remove any frame file left behind.
    pub fn end(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        send_end(&self.connection);
    }
}

impl Drop for ExtensionCapture {
    fn drop(&mut self) {
        self.end();
    }
}

fn send_end(connection: &gio::DBusConnection) {
    let _ = connection.call_sync(
        Some(SERVICE_NAME),
        OBJECT_PATH,
        INTERFACE_NAME,
        "End",
        None,
        None,
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
    );
}

struct ParsedBegin {
    frame_path: String,
    width: u32,
    height: u32,
    monitors: Vec<MonitorInfo>,
    windows: Vec<WindowInfo>,
}

type RawMonitor = (i32, i32, u32, u32, f64, u32, bool, String);
type RawWindow = (i32, i32, u32, u32, String, String);

fn parse_begin_reply(reply: &glib::Variant) -> Result<ParsedBegin> {
    if reply.type_().as_str() != "(suua(iiuudubs)a(iiuuss))" {
        bail!(
            "the GNOME extension returned an unexpected reply type {}",
            reply.type_()
        );
    }

    let frame_path = reply
        .child_value(0)
        .get::<String>()
        .context("the GNOME extension returned no frame path")?;
    let width = reply
        .child_value(1)
        .get::<u32>()
        .context("the GNOME extension returned no frame width")?;
    let height = reply
        .child_value(2)
        .get::<u32>()
        .context("the GNOME extension returned no frame height")?;

    let raw_monitors: Vec<RawMonitor> = reply
        .child_value(3)
        .get()
        .context("the GNOME extension returned an invalid monitor list")?;
    let monitors = raw_monitors
        .into_iter()
        .map(
            |(x, y, width, height, scale, _transform, _primary, name)| MonitorInfo {
                name,
                logical: Rect::new(x, y, width, height),
                scale,
            },
        )
        .collect();

    let raw_windows: Vec<RawWindow> = reply
        .child_value(4)
        .get()
        .context("the GNOME extension returned an invalid window list")?;
    let windows = raw_windows
        .into_iter()
        .map(|(x, y, width, height, title, class)| WindowInfo {
            title,
            class,
            rect: Rect::new(x, y, width, height),
        })
        .collect();

    Ok(ParsedBegin {
        frame_path,
        width,
        height,
        monitors,
        windows,
    })
}

fn read_frame_file(path: &str) -> Result<Vec<u8>> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let path = validate_frame_path(path, runtime.as_deref())?;
    let metadata = std::fs::symlink_metadata(&path)
        .with_context(|| format!("reading the GNOME extension frame at {}", path.display()))?;
    if !metadata.file_type().is_file() {
        bail!("the GNOME extension frame is not a regular file");
    }
    let data = std::fs::read(&path)
        .with_context(|| format!("reading the GNOME extension frame at {}", path.display()))?;
    let _ = std::fs::remove_file(&path);
    Ok(data)
}

fn validate_frame_path(path: &str, runtime: Option<&Path>) -> Result<PathBuf> {
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        bail!("the GNOME extension frame path is not absolute");
    }
    let runtime = runtime.context("XDG_RUNTIME_DIR is not set")?;
    let directory = runtime.join("snip-tux");
    if path.parent() != Some(directory.as_path()) {
        bail!("the GNOME extension frame path is outside the private runtime directory");
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .context("the GNOME extension frame path has no file name")?;
    if name.is_empty() || name.contains('/') || name.contains("..") {
        bail!("the GNOME extension frame path has an invalid file name");
    }
    Ok(path)
}

fn decode_frame(
    data: &[u8],
    expected_width: u32,
    expected_height: u32,
) -> Result<(u32, u32, Vec<u8>)> {
    if data.len() < FRAME_HEADER_LEN || &data[0..4] != FRAME_MAGIC {
        bail!("not a STX1 GNOME extension frame");
    }
    let field = |offset: usize| -> u32 {
        u32::from_le_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ])
    };
    let width = field(4);
    let height = field(8);
    let stride = field(12) as usize;
    if width == 0 || height == 0 {
        bail!("the GNOME extension frame has zero size");
    }
    if width != expected_width || height != expected_height {
        bail!(
            "the GNOME extension frame is {width}x{height}, expected {expected_width}x{expected_height}"
        );
    }
    let row = (width as usize)
        .checked_mul(4)
        .context("the GNOME extension frame is too large")?;
    if stride < row {
        bail!("the GNOME extension frame stride {stride} is below the row size {row}");
    }
    let needed = (height as usize - 1)
        .checked_mul(stride)
        .and_then(|value| value.checked_add(row))
        .context("the GNOME extension frame is too large")?;
    let body = &data[FRAME_HEADER_LEN..];
    if body.len() < needed {
        bail!(
            "the GNOME extension frame is truncated: {} bytes, expected {needed}",
            body.len()
        );
    }

    let total = row
        .checked_mul(height as usize)
        .context("the GNOME extension frame is too large")?;
    let mut rgba = Vec::with_capacity(total);
    for y in 0..height as usize {
        let start = y * stride;
        rgba.extend_from_slice(&body[start..start + row]);
    }
    Ok((width, height, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIXELS: [u8; 8] = [255, 0, 0, 255, 0, 128, 255, 64];

    fn frame(width: u32, height: u32, stride: u32, body: &[u8]) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(FRAME_MAGIC);
        data.extend_from_slice(&width.to_le_bytes());
        data.extend_from_slice(&height.to_le_bytes());
        data.extend_from_slice(&stride.to_le_bytes());
        data.extend_from_slice(body);
        data
    }

    #[test]
    fn a_padded_frame_is_compacted() {
        let data = frame(
            2,
            2,
            12,
            &[
                1, 2, 3, 4, 5, 6, 7, 8, 99, 99, 99, 99, 9, 10, 11, 12, 13, 14, 15, 16,
            ],
        );
        let (width, height, rgba) = decode_frame(&data, 2, 2).expect("frame");
        assert_eq!((width, height), (2, 2));
        assert_eq!(
            rgba,
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
        );
    }

    #[test]
    fn a_pixbuf_rowstride_frame_is_accepted() {
        let data = frame(2, 1, 8, &PIXELS);
        let (_, _, rgba) = decode_frame(&data, 2, 1).expect("frame");
        assert_eq!(rgba, PIXELS);
    }

    #[test]
    fn malformed_frames_are_rejected() {
        assert!(decode_frame(b"nope", 1, 1).is_err());
        assert!(decode_frame(&frame(2, 2, 4, &PIXELS), 2, 2).is_err());
        assert!(decode_frame(&frame(2, 2, 8, &PIXELS), 2, 2).is_err());
        assert!(decode_frame(&frame(2, 2, 8, &PIXELS), 3, 2).is_err());
    }

    #[test]
    fn frame_path_must_stay_in_the_private_runtime_directory() {
        let runtime = Path::new("/run/user/1000");
        assert!(validate_frame_path("/run/user/1000/snip-tux/frame.stx", Some(runtime)).is_ok());
        assert!(validate_frame_path("/run/user/1000/snip-tux/../x", Some(runtime)).is_err());
        assert!(validate_frame_path("/run/user/1000/other/frame.stx", Some(runtime)).is_err());
        assert!(validate_frame_path("relative.stx", Some(runtime)).is_err());
        assert!(validate_frame_path("/run/user/1000/snip-tux/frame.stx", None).is_err());
    }

    #[test]
    fn the_begin_reply_maps_monitors_and_windows() {
        let reply = (
            "/run/user/1000/snip-tux/frame.stx".to_owned(),
            3840u32,
            1080u32,
            vec![
                (
                    0i32,
                    0i32,
                    1920u32,
                    1080u32,
                    1.0f64,
                    0u32,
                    true,
                    "DP-1".to_owned(),
                ),
                (
                    1920i32,
                    0i32,
                    1920u32,
                    1080u32,
                    1.0f64,
                    0u32,
                    false,
                    "DP-2".to_owned(),
                ),
            ],
            vec![(
                10i32,
                20i32,
                300u32,
                200u32,
                "Title".to_owned(),
                "app".to_owned(),
            )],
        )
            .to_variant();
        let parsed = parse_begin_reply(&reply).expect("reply");
        assert_eq!(parsed.frame_path, "/run/user/1000/snip-tux/frame.stx");
        assert_eq!((parsed.width, parsed.height), (3840, 1080));
        assert_eq!(parsed.monitors.len(), 2);
        assert_eq!(parsed.monitors[1].logical, Rect::new(1920, 0, 1920, 1080));
        assert_eq!(parsed.windows.len(), 1);
        assert_eq!(parsed.windows[0].title, "Title");
        assert_eq!(parsed.windows[0].rect, Rect::new(10, 20, 300, 200));
    }

    #[test]
    fn gnome_wayland_detection_ignores_other_desktops() {
        assert!(portal::desktop_is_gnome("GNOME"));
        assert!(portal::desktop_is_gnome("ubuntu:GNOME"));
        assert!(!portal::desktop_is_gnome("KDE"));
        assert!(!portal::desktop_is_gnome(""));
    }
}
