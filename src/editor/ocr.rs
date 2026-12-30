//! Text recognition with tesseract.
//!
//! The image goes to tesseract as a PNG in memory: no temporary file, no
//! cleanup, and nothing to leak on a crash. Tesseract is reached through
//! `leptess`, which links the C library directly.
//!
//! Recognition returns both the plain text and the words with their boxes. The
//! boxes are what lets the editor turn the recognised text into a selectable
//! layer: the text stays on the image, and a drag selects the words under it.
//!
//! Recognition is slow enough to freeze an editor, so [`spawn`] runs it on a
//! worker thread and delivers the result through a channel. Every failure that
//! a user can act on — missing tessdata, missing language — is turned into a
//! message that names the package to install.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use image::{ImageFormat, RgbaImage};

use crate::display::Rect;

/// Directories used when `TESSDATA_PREFIX` and `TESSDATA_CANDIDATES` are unset.
///
/// Debian keeps tessdata under a major-version directory; Fedora language
/// packs use `/usr/share/tesseract/tessdata`; the plain `/usr/share/tessdata`
/// is what upstream tesseract uses and what Arch and most source builds
/// provide.
const TESSDATA_CANDIDATES: &[&str] = &[
    "/usr/share/tesseract-ocr/5/tessdata",
    "/usr/share/tesseract-ocr/4.00/tessdata",
    "/usr/share/tesseract/tessdata",
    "/usr/share/tessdata",
    "/usr/local/share/tessdata",
];

/// One recognised word, with its box in image coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub rect: Rect,
    /// Words that share a line keep the same id, so copying can rebuild the
    /// line breaks instead of joining everything with spaces.
    pub line: u32,
}

/// What recognition found.
#[derive(Debug, Clone, Default)]
pub struct Recognized {
    /// The plain text, line breaks included, exactly as tesseract wrote it.
    pub text: String,
    /// The words in reading order.
    pub words: Vec<Word>,
}

impl Recognized {
    /// Rebuild the text of the selected words, keeping line breaks.
    pub fn selection(&self, selected: &[bool]) -> String {
        let mut lines: Vec<(u32, Vec<&str>)> = Vec::new();
        for (word, keep) in self.words.iter().zip(selected.iter().copied()) {
            if !keep {
                continue;
            }
            match lines.last_mut() {
                Some((line, words)) if *line == word.line => words.push(&word.text),
                _ => lines.push((word.line, vec![&word.text])),
            }
        }
        lines
            .into_iter()
            .map(|(_, words)| words.join(" "))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Find a directory that actually contains traineddata files.
///
/// `TESSDATA_PREFIX` is honoured first, and both shapes are accepted: the
/// directory itself, and the parent that tesseract older than 4 expected.
/// `TESSDATA_CANDIDATES` is a colon-separated list of candidate directories
/// that replaces the compiled defaults when set and non-empty.
pub fn tessdata_dir() -> Option<PathBuf> {
    let prefix = std::env::var_os("TESSDATA_PREFIX");
    let candidates = std::env::var_os("TESSDATA_CANDIDATES");
    tessdata_dir_from(prefix.as_deref(), candidates.as_deref())
}

fn tessdata_dir_from(prefix: Option<&OsStr>, candidates: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(prefix) = prefix {
        let prefix = PathBuf::from(prefix);
        if has_traineddata(&prefix) {
            return Some(prefix);
        }
        let nested = prefix.join("tessdata");
        if has_traineddata(&nested) {
            return Some(nested);
        }
    }

    candidate_paths(candidates)
        .into_iter()
        .find(|candidate| has_traineddata(candidate))
}

fn candidate_paths(candidates: Option<&OsStr>) -> Vec<PathBuf> {
    let configured: Vec<PathBuf> = candidates
        .map(|value| std::env::split_paths(value).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|path| !path.as_os_str().is_empty())
        .collect();

    if configured.is_empty() {
        TESSDATA_CANDIDATES.iter().map(PathBuf::from).collect()
    } else {
        configured
    }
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
pub fn recognize(image: &RgbaImage, language: &str) -> Result<Recognized> {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        bail!("nothing to read: the image is empty");
    }

    let language = normalise_language(language);
    let directory = tessdata_dir().context(
        "tesseract data is missing: install the tesseract runtime and language \
         packs (for example `tesseract-ocr-eng` on Debian or \
         `tesseract-langpack-eng` on Fedora)",
    )?;

    let missing = missing_languages(&directory, &language);
    if !missing.is_empty() {
        let packages: Vec<String> = missing
            .iter()
            .map(|part| {
                format!("`tesseract-ocr-{part}` on Debian or `tesseract-langpack-{part}` on Fedora")
            })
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
        .map_err(|error| anyhow::anyhow!("tesseract returned invalid UTF-8: {error}"))?
        .trim()
        .to_owned();

    // The TSV export carries one row per component with its box; level 5 is a
    // word. It is an extra call, but it is the only way to know where a word
    // sits without re-running recognition.
    let tsv = tess
        .get_tsv_text(0)
        .map_err(|error| anyhow::anyhow!("tesseract returned invalid UTF-8: {error}"))?;

    Ok(Recognized {
        text,
        words: parse_tsv(&tsv),
    })
}

/// Parse tesseract's TSV export into words with boxes.
///
/// The columns are: level, page, block, paragraph, line, word, left, top,
/// width, height, confidence, text. Only level 5 rows are words.
fn parse_tsv(tsv: &str) -> Vec<Word> {
    let mut line_ids: HashMap<(u32, u32, u32), u32> = HashMap::new();
    let mut words = Vec::new();

    for row in tsv.lines().skip(1) {
        let fields: Vec<&str> = row.split('\t').collect();
        if fields.len() < 12 || fields[0] != "5" {
            continue;
        }

        let text = fields[11..].join("\t").trim().to_owned();
        if text.is_empty() {
            continue;
        }

        let Ok(left) = fields[6].parse::<i32>() else {
            continue;
        };
        let Ok(top) = fields[7].parse::<i32>() else {
            continue;
        };
        let Ok(width) = fields[8].parse::<u32>() else {
            continue;
        };
        let Ok(height) = fields[9].parse::<u32>() else {
            continue;
        };
        if width == 0 || height == 0 {
            continue;
        }

        let key = (
            fields[2].parse().unwrap_or(0),
            fields[3].parse().unwrap_or(0),
            fields[4].parse().unwrap_or(0),
        );
        let next = line_ids.len() as u32;
        let line = *line_ids.entry(key).or_insert(next);

        words.push(Word {
            text,
            rect: Rect::new(left, top, width, height),
            line,
        });
    }

    words
}

/// Which words a selection rectangle covers.
///
/// A word is selected when its box intersects the rectangle, which is how a
/// drag across a block of text feels: everything it touches is included.
pub fn select_words(words: &[Word], area: Rect) -> Vec<bool> {
    words
        .iter()
        .map(|word| word.rect.intersection(&area).is_some())
        .collect()
}

/// The word under a point, if any.
pub fn word_at(words: &[Word], point: (i32, i32)) -> Option<usize> {
    words.iter().position(|word| word.rect.contains(point))
}

/// Run [`recognize`] on a worker thread.
///
/// The result arrives on a channel instead of a callback: GTK widgets are not
/// `Send`, so the main thread polls the channel and touches them itself.
pub fn spawn(image: RgbaImage, language: String) -> std::sync::mpsc::Receiver<Result<Recognized>> {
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
    use crate::config::{Color, StrokePattern};
    use crate::editor::Document;
    use crate::editor::annotations::StrokeKind;

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("snip-tux-ocr-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        dir
    }

    const TSV: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext
1\t1\t0\t0\t0\t0\t0\t0\t480\t96\t-1\t
4\t1\t1\t1\t1\t0\t20\t16\t200\t50\t95\t
5\t1\t1\t1\t1\t1\t20\t16\t60\t50\t96\tSnip
5\t1\t1\t1\t1\t2\t90\t16\t70\t50\t94\tTux
5\t1\t1\t1\t2\t1\t20\t70\t120\t26\t90\tsecond
5\t1\t1\t1\t2\t2\t150\t70\t80\t26\t90\tline
";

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
    fn fedora_tessdata_path_is_a_default_candidate() {
        assert!(TESSDATA_CANDIDATES.contains(&"/usr/share/tesseract/tessdata"));
    }

    #[test]
    fn tessdata_candidates_env_overrides_the_compiled_list() {
        let empty = scratch_dir("env-empty");
        let list = std::env::join_paths([PathBuf::new(), empty.clone(), PathBuf::new()])
            .expect("join candidate paths");

        assert_eq!(candidate_paths(Some(&list)), vec![empty.clone()]);
        // The configured list replaces the compiled one, even when it finds
        // nothing; it must not silently fall back to Debian or Fedora paths.
        assert_eq!(tessdata_dir_from(None, Some(&list)), None);

        std::fs::write(empty.join("eng.traineddata"), b"").unwrap();
        assert_eq!(tessdata_dir_from(None, Some(&list)), Some(empty.clone()));

        std::fs::remove_dir_all(&empty).ok();
    }

    #[test]
    fn an_empty_tessdata_candidates_env_uses_the_compiled_list() {
        let defaults: Vec<PathBuf> = TESSDATA_CANDIDATES.iter().map(PathBuf::from).collect();
        assert_eq!(candidate_paths(None), defaults);
        assert_eq!(candidate_paths(Some(OsStr::new(""))), defaults);
        assert_eq!(candidate_paths(Some(OsStr::new("::"))), defaults);
    }

    #[test]
    fn tessdata_prefix_takes_precedence_over_the_candidates_env() {
        let prefix = scratch_dir("prefix-wins");
        let candidate = scratch_dir("candidate-loses");
        std::fs::write(prefix.join("eng.traineddata"), b"").unwrap();
        std::fs::write(candidate.join("eng.traineddata"), b"").unwrap();
        let list = std::env::join_paths([&candidate]).expect("join candidate path");

        assert_eq!(
            tessdata_dir_from(Some(prefix.as_os_str()), Some(&list)),
            Some(prefix.clone())
        );

        std::fs::remove_dir_all(&prefix).ok();
        std::fs::remove_dir_all(&candidate).ok();
    }

    #[test]
    fn an_empty_image_is_rejected_before_tesseract_starts() {
        let empty = RgbaImage::new(0, 0);
        let error = recognize(&empty, "eng").unwrap_err();
        assert!(error.to_string().contains("empty"));
    }

    #[test]
    fn words_and_boxes_come_from_the_tsv() {
        let words = parse_tsv(TSV);

        assert_eq!(words.len(), 4);
        assert_eq!(words[0].text, "Snip");
        assert_eq!(words[0].rect, Rect::new(20, 16, 60, 50));
        assert_eq!(words[2].text, "second");
        // Two paragraphs, two lines: the first two words share a line and the
        // last two share another.
        assert_eq!(words[0].line, words[1].line);
        assert_ne!(words[1].line, words[2].line);
        assert_eq!(words[2].line, words[3].line);
    }

    #[test]
    fn a_selection_maps_to_the_words_it_touches() {
        let words = parse_tsv(TSV);

        let selected = select_words(&words, Rect::new(10, 10, 200, 40));
        assert_eq!(selected, vec![true, true, false, false]);

        let selected = select_words(&words, Rect::new(0, 70, 480, 26));
        assert_eq!(selected, vec![false, false, true, true]);

        assert_eq!(word_at(&words, (100, 30)), Some(1));
        assert_eq!(word_at(&words, (400, 30)), None);
    }

    #[test]
    fn selected_text_keeps_the_line_breaks() {
        let words = parse_tsv(TSV);
        let recognized = Recognized {
            text: String::new(),
            words,
        };

        assert_eq!(
            recognized.selection(&[true, true, false, false]),
            "Snip Tux"
        );
        assert_eq!(
            recognized.selection(&[true, false, true, false]),
            "Snip\nsecond"
        );
        assert_eq!(recognized.selection(&[false, false, false, false]), "");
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

        let recognized = recognize(&image, "eng").expect("recognise the fixture");
        let lowercase = recognized.text.to_lowercase();
        assert!(
            lowercase.contains("snip") && lowercase.contains("tux"),
            "unexpected OCR result: {:?}",
            recognized.text
        );

        // The boxes are what the text-selection layer draws: they must exist
        // and stay inside the image.
        assert!(!recognized.words.is_empty(), "no word boxes");
        let (width, height) = image.dimensions();
        for word in &recognized.words {
            assert!(word.rect.x >= 0 && word.rect.y >= 0, "{word:?}");
            assert!(
                word.rect.x as u32 + word.rect.width <= width
                    && word.rect.y as u32 + word.rect.height <= height,
                "box outside the image: {word:?}"
            );
        }

        // A highlighter over the text tints the rendered export, but OCR reads
        // the base image, so the same words stay recognisable.
        let mut document = Document::new(image.clone());
        let middle = f64::from(height) / 2.0;
        document.annotations_mut().begin(
            StrokeKind::Highlighter,
            Color::rgb(0xff, 0xd4, 0x00),
            24,
            StrokePattern::Solid,
            (0.0, middle),
        );
        document
            .annotations_mut()
            .extend((f64::from(width), middle));
        assert!(document.annotations_mut().finish());
        let clean = document.cropped_base();
        assert_ne!(
            clean.get_pixel(width / 2, height / 2),
            document.render().get_pixel(width / 2, height / 2),
            "the highlighter must change the export"
        );
        let from_clean = recognize(&clean, "eng").expect("recognise the OCR source");
        let lowercase = from_clean.text.to_lowercase();
        assert!(
            lowercase.contains("snip") && lowercase.contains("tux"),
            "unexpected OCR result on the clean source: {:?}",
            from_clean.text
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
