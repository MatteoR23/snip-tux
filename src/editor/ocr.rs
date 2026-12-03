//! Text recognition with tesseract.
//!
//! The image goes to tesseract as a PNG in memory: no temporary file, no
//! cleanup, and nothing to leak on a crash. Tesseract is reached through
//! `leptess`, which links the C library directly.
//!
//! Recognition is slow enough to freeze an editor, so [`spawn`] runs it on a
//! worker thread and delivers the result back on the main context. Every
//! failure that a user can act on — missing tessdata, missing language — is
//! turned into a message that names the package to install.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use image::{ImageFormat, RgbaImage};

/// Directories used when `TESSDATA_PREFIX` is unset.
///
/// Debian keeps tessdata under a major-version directory; the plain
/// `/usr/share/tessdata` is what upstream tesseract uses when built by hand.
const TESSDATA_CANDIDATES: &[&str] = &[
    "/usr/share/tesseract-ocr/5/tessdata",
    "/usr/share/tesseract-ocr/4.00/tessdata",
    "/usr/share/tessdata",
    "/usr/local/share/tessdata",
];

/// Find a directory that actually contains traineddata files.
///
/// `TESSDATA_PREFIX` is honoured first, and both shapes are accepted: the
/// directory itself, and the parent that tesseract older than 4 expected.
pub fn tessdata_dir() -> Option<PathBuf> {
    if let Some(prefix) = std::env::var_os("TESSDATA_PREFIX") {
        let prefix = PathBuf::from(prefix);
        if has_traineddata(&prefix) {
            return Some(prefix);
        }
        if has_traineddata(&prefix.join("tessdata")) {
            return Some(prefix.join("tessdata"));
        }
    }

    TESSDATA_CANDIDATES
        .iter()
        .map(PathBuf::from)
        .find(|candidate| has_traineddata(candidate))
}

fn has_traineddata(directory: &Path) -> bool {
    std::fs::read_dir(directory)
        .map(|entries| {
            entries.filter_map(Result::ok).any(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "traineddata")
            })
        })
        .unwrap_or(false)
}

/// The languages installed in `directory`, sorted, without the extension.
pub fn installed_languages(directory: &Path) -> Vec<String> {
    let mut languages: Vec<String> = std::fs::read_dir(directory)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let path = entry.path();
                    if path
                        .extension()
                        .is_some_and(|extension| extension == "traineddata")
                    {
                        path.file_stem()
                            .map(|stem| stem.to_string_lossy().into_owned())
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    languages.sort();
    languages
}

/// Languages from a `+`-separated list that are not installed.
pub fn missing_languages(directory: &Path, language: &str) -> Vec<String> {
    language
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .filter(|part| !directory.join(format!("{part}.traineddata")).is_file())
        .map(str::to_owned)
        .collect()
}

/// Recognise the text in `image` using `language` (`eng`, `ita+eng`, …).
///
/// Blocking: callers on the GUI thread should use [`spawn`].
pub fn recognize(image: &RgbaImage, language: &str) -> Result<String> {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        bail!("nothing to read: the image is empty");
    }

    let language = normalise_language(language);
    let directory = tessdata_dir().context(
        "tesseract data is missing: install the `tesseract-ocr` package and the \
         language packs (for example `tesseract-ocr-eng` and `tesseract-ocr-ita`)",
    )?;

    let missing = missing_languages(&directory, &language);
    if !missing.is_empty() {
        let packages: Vec<String> = missing
            .iter()
            .map(|part| format!("tesseract-ocr-{part}"))
            .collect();
        bail!(
            "the OCR language `{language}` is not installed in {}: \
             install {} or change [ocr].language in the configuration",
            directory.display(),
            packages.join(", ")
        );
    }

    let mut buffer = Vec::new();
    image::DynamicImage::ImageRgba8(image.clone())
        .write_to(&mut Cursor::new(&mut buffer), ImageFormat::Png)
        .context("encoding the capture as PNG for OCR")?;

    let data_path = directory.to_string_lossy().into_owned();
    let mut tess = leptess::LepTess::new(Some(&data_path), &language)
        .map_err(|error| anyhow::anyhow!("cannot start tesseract with `{language}`: {error}"))?;
    tess.set_image_from_mem(&buffer)
        .map_err(|error| anyhow::anyhow!("tesseract cannot read the capture: {error}"))?;
    // Captures rarely carry a resolution; without one tesseract warns and
    // guesses. 96 dpi matches the usual desktop scale.
    tess.set_source_resolution(96);

    let text = tess
        .get_utf8_text()
        .map_err(|error| anyhow::anyhow!("tesseract returned invalid UTF-8: {error}"))?;

    Ok(text.trim().to_owned())
}

/// Run [`recognize`] on a worker thread.
///
/// The result arrives on a channel instead of a callback: GTK widgets are not
/// `Send`, so the main thread polls the channel and touches them itself.
pub fn spawn(image: RgbaImage, language: String) -> std::sync::mpsc::Receiver<Result<String>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = recognize(&image, &language);
        // The receiver can disappear if the window was closed meanwhile.
        let _ = sender.send(result);
    });
    receiver
}

/// Trim and validate a language list without touching the filesystem.
fn normalise_language(language: &str) -> String {
    let cleaned = language
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("+");
    if cleaned.is_empty() {
        "eng".to_owned()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("snip-tux-ocr-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        dir
    }

    #[test]
    fn a_language_list_is_trimmed_and_normalised() {
        assert_eq!(normalise_language(" ita + eng "), "ita+eng");
        assert_eq!(normalise_language("eng"), "eng");
        assert_eq!(normalise_language("++"), "eng");
        assert_eq!(normalise_language(""), "eng");
    }

    #[test]
    fn missing_languages_names_the_absent_packs() {
        let dir = scratch_dir("missing");
        std::fs::write(dir.join("eng.traineddata"), b"").unwrap();

        assert!(missing_languages(&dir, "eng").is_empty());
        assert_eq!(missing_languages(&dir, "ita+eng"), vec!["ita".to_owned()]);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn installed_languages_ignores_other_files() {
        let dir = scratch_dir("installed");
        std::fs::write(dir.join("eng.traineddata"), b"").unwrap();
        std::fs::write(dir.join("ita.traineddata"), b"").unwrap();
        std::fs::write(dir.join("configs"), b"").unwrap();

        assert_eq!(
            installed_languages(&dir),
            vec!["eng".to_owned(), "ita".to_owned()]
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_empty_image_is_rejected_before_tesseract_starts() {
        let empty = RgbaImage::new(0, 0);
        let error = recognize(&empty, "eng").unwrap_err();
        assert!(error.to_string().contains("empty"));
    }

    /// End to end: render text with cairo, read it back with tesseract.
    ///
    /// Skipped, not failed, when the machine has no tessdata: a development
    /// host without tesseract must not break the suite. The build image
    /// installs English and Italian data, so CI always runs it.
    #[test]
    fn text_is_recognised_from_an_image() {
        let Some(directory) = tessdata_dir() else {
            eprintln!("skip: no tessdata found");
            return;
        };
        if !missing_languages(&directory, "eng").is_empty() {
            eprintln!("skip: English tessdata not installed");
            return;
        }

        let Some(image) = render_text("Snip Tux") else {
            eprintln!("skip: no font available for the OCR fixture");
            return;
        };

        let text = recognize(&image, "eng").expect("recognise the fixture");
        let lowercase = text.to_lowercase();
        assert!(
            lowercase.contains("snip") && lowercase.contains("tux"),
            "unexpected OCR result: {text:?}"
        );
    }

    /// Draw black text on white with cairo, so the fixture needs no binary
    /// asset in the repository.
    fn render_text(text: &str) -> Option<RgbaImage> {
        let mut surface =
            gtk4::cairo::ImageSurface::create(gtk4::cairo::Format::Rgb24, 480, 96).ok()?;
        let context = gtk4::cairo::Context::new(&surface).ok()?;

        context.set_source_rgb(1.0, 1.0, 1.0);
        context.paint().ok()?;
        context.set_source_rgb(0.0, 0.0, 0.0);
        context.select_font_face(
            "DejaVu Sans",
            gtk4::cairo::FontSlant::Normal,
            gtk4::cairo::FontWeight::Normal,
        );
        context.set_font_size(56.0);
        // Without a usable font the glyphs never hit the surface; make that a
        // declared skip instead of a flaky failure.
        if context.text_extents(text).ok()?.width() <= 0.0 {
            return None;
        }
        context.move_to(24.0, 64.0);
        context.show_text(text).ok()?;

        surface.flush();
        let width = surface.width() as u32;
        let height = surface.height() as u32;
        let stride = surface.stride() as usize;
        let data = surface.data().ok()?;

        let mut image = RgbaImage::new(width, height);
        for y in 0..height as usize {
            for x in 0..width as usize {
                let offset = y * stride + x * 4;
                let (b, g, r) = (data[offset], data[offset + 1], data[offset + 2]);
                image.put_pixel(x as u32, y as u32, image::Rgba([r, g, b, 255]));
            }
        }
        Some(image)
    }
}
