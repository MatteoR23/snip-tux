//! Saving and encoding.
//!
//! File naming is a template interpreted by `glib::DateTime`, which is already
//! available: no date-time dependency is added. Encoding uses `image` only, so
//! the clipboard (which needs bytes) and the save path share one implementation.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use glib::DateTime;
use image::{ImageFormat, RgbaImage};

use crate::config::SaveFormat;

/// Characters that cannot appear in a file name on Linux, plus the separators a
/// template could accidentally introduce.
const FORBIDDEN: [char; 2] = ['/', '\0'];

/// Longest stem this application writes, so a template cannot break `PATH_MAX`.
const MAX_STEM: usize = 120;

/// Interpolate a `strftime`-style template against `now`.
pub fn render_template(template: &str, now: &DateTime) -> String {
    let rendered = now
        .format(template)
        .map(|value| value.to_string())
        .unwrap_or_else(|_| {
            // A malformed template must not fail a capture; fall back to the
            // default shape.
            now.format("Snip %Y-%m-%d %H-%M-%S")
                .map(|value| value.to_string())
                .unwrap_or_else(|_| "Snip".to_owned())
        });

    sanitize(&rendered)
}

/// Make a string safe to use as a file name stem.
pub fn sanitize(value: &str) -> String {
    let mut cleaned: String = value
        .chars()
        .map(|character| {
            if FORBIDDEN.contains(&character) || character.is_control() {
                '-'
            } else {
                character
            }
        })
        .collect();

    cleaned = cleaned.trim().trim_matches('.').to_owned();

    if cleaned.is_empty() {
        cleaned = "Snip".to_owned();
    }

    if cleaned.chars().count() > MAX_STEM {
        cleaned = cleaned.chars().take(MAX_STEM).collect();
        cleaned = cleaned.trim_end().to_owned();
    }

    cleaned
}

/// Full destination path for a new capture.
pub fn target_path(
    directory: &Path,
    template: &str,
    format: SaveFormat,
    now: &DateTime,
) -> PathBuf {
    let stem = render_template(template, now);
    directory.join(format!("{stem}.{}", format.extension()))
}

/// Avoid overwriting: append ` (1)`, ` (2)`, … to the stem.
pub fn unique_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }

    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let stem = path
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "Snip".to_owned());
    let extension = path
        .extension()
        .map(|value| value.to_string_lossy().to_string());

    for counter in 1..1000 {
        let name = match &extension {
            Some(extension) => format!("{stem} ({counter}).{extension}"),
            None => format!("{stem} ({counter})"),
        };
        let candidate = parent.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }

    path.to_path_buf()
}

/// Encode an image in memory, for the clipboard or a test.
pub fn encode(image: &RgbaImage, format: SaveFormat, quality: u8) -> Result<Vec<u8>> {
    let mut buffer = Cursor::new(Vec::new());

    match format {
        SaveFormat::Png => {
            image
                .write_to(&mut buffer, ImageFormat::Png)
                .context("encoding PNG")?;
        }
        SaveFormat::Jpeg => {
            // JPEG has no alpha: the caller flattens first.
            let flattened = crate::capture::flatten_on_white(image);
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(
                &mut buffer,
                quality.clamp(1, 100),
            );
            encoder.encode_image(&flattened).context("encoding JPEG")?;
        }
        SaveFormat::Webp => {
            let flattened = crate::capture::flatten_on_white(image);
            let encoder = image::codecs::webp::WebPEncoder::new_lossless(&mut buffer);
            encoder
                .encode(
                    flattened.as_raw(),
                    flattened.width(),
                    flattened.height(),
                    image::ExtendedColorType::Rgba8,
                )
                .context("encoding WebP")?;
        }
    }

    Ok(buffer.into_inner())
}

/// Encode and write, creating the directory.
pub fn save(image: &RgbaImage, path: &Path, format: SaveFormat, quality: u8) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
    }

    let bytes = encode(image, format, quality)?;
    std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glib::DateTime;
    use image::Rgba;
    use tempfile::TempDir;

    fn fixed_time() -> DateTime {
        DateTime::from_local(2026, 11, 30, 14, 5, 9.0).expect("a valid local time")
    }

    #[test]
    fn a_template_is_interpolated_with_the_capture_time() {
        let now = fixed_time();
        assert_eq!(
            render_template("Snip %Y-%m-%d %H-%M-%S", &now),
            "Snip 2026-11-30 14-05-09"
        );
    }

    #[test]
    fn a_malformed_template_falls_back_instead_of_failing() {
        let now = fixed_time();
        let rendered = render_template("Snip %Q", &now);
        // Unknown specifiers are emitted literally by glib, so the important
        // part is that a name came back and it is not empty.
        assert!(!rendered.trim().is_empty());
    }

    #[test]
    fn a_template_cannot_escape_the_directory() {
        let now = fixed_time();
        let stem = render_template("a/b%Y", &now);
        assert!(!stem.contains('/'));
        assert_eq!(stem, "a-b2026");

        let empty = render_template("   ", &fixed_time());
        assert_eq!(empty, "Snip");
    }

    #[test]
    fn the_target_path_uses_the_format_extension() {
        let now = fixed_time();
        let directory = Path::new("/tmp/shots");

        assert_eq!(
            target_path(directory, "Shot %Y", SaveFormat::Png, &now),
            PathBuf::from("/tmp/shots/Shot 2026.png")
        );
        assert_eq!(
            target_path(directory, "Shot", SaveFormat::Jpeg, &now)
                .extension()
                .unwrap(),
            "jpg"
        );
        assert_eq!(
            target_path(directory, "Shot", SaveFormat::Webp, &now)
                .extension()
                .unwrap(),
            "webp"
        );
    }

    #[test]
    fn an_existing_file_gets_a_counter_suffix() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("Snip.png");

        assert_eq!(unique_path(&path), path);

        std::fs::write(&path, b"x").unwrap();
        let second = unique_path(&path);
        assert_eq!(second, dir.path().join("Snip (1).png"));

        std::fs::write(&second, b"x").unwrap();
        assert_eq!(unique_path(&path), dir.path().join("Snip (2).png"));
    }

    #[test]
    fn png_encoding_round_trips() {
        let image = RgbaImage::from_pixel(3, 2, Rgba([1, 2, 3, 255]));
        let bytes = encode(&image, SaveFormat::Png, 92).expect("encodes");
        let decoded = image::load_from_memory(&bytes).expect("decodes").to_rgba8();
        assert_eq!(decoded.dimensions(), (3, 2));
        assert_eq!(decoded.get_pixel(0, 0).0, [1, 2, 3, 255]);
    }

    #[test]
    fn jpeg_and_webp_encode_without_alpha() {
        let image = RgbaImage::from_pixel(4, 4, Rgba([10, 20, 30, 128]));

        let jpeg = encode(&image, SaveFormat::Jpeg, 80).expect("jpeg");
        assert_eq!(&jpeg[..2], &[0xff, 0xd8], "JPEG magic");

        let webp = encode(&image, SaveFormat::Webp, 80).expect("webp");
        assert_eq!(&webp[..4], b"RIFF");
        assert_eq!(&webp[8..12], b"WEBP");
    }

    #[test]
    fn saving_creates_the_directory_and_the_file() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("nested").join("shot.png");
        let image = RgbaImage::from_pixel(2, 2, Rgba([0, 0, 0, 255]));

        save(&image, &path, SaveFormat::Png, 92).expect("saves");
        assert!(path.exists());
    }
}
