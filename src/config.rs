//! TOML configuration.
//!
//! Path: `${XDG_CONFIG_HOME:-$HOME/.config}/snip-tux/config.toml`.
//!
//! The file is parsed with `serde` defaults, so a missing or partial file still
//! produces a complete configuration. Unknown keys are ignored on load and
//! preserved on save: updates go through `toml_edit`, which keeps comments,
//! ordering, and keys this version does not know about. A file that does not
//! parse is never rewritten.
//!
//! There is no GSettings or dconf dependency, by design.

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, Table, Value};

/// Schema version written to the file. Bumping it means a migration.
pub const SCHEMA_VERSION: u32 = 1;

/// `${XDG_CONFIG_HOME:-$HOME/.config}/snip-tux/config.toml`.
pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));

    base.join("snip-tux").join("config.toml")
}

/// Expand a leading `~` or `$HOME` against the current home directory.
///
/// Only a leading component is expanded, as in a shell: `~foo` stays literal
/// because this application has no user database lookup.
pub fn expand_tilde(value: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);

    if value == "~" {
        return home.unwrap_or_else(|| PathBuf::from("~"));
    }

    if let Some(rest) = value.strip_prefix("~/") {
        return match home {
            Some(home) => home.join(rest),
            None => PathBuf::from(value),
        };
    }

    PathBuf::from(value)
}

/// An `#rrggbb` colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// `(r, g, b)` as the 0.0–1.0 components cairo expects.
    pub fn components(&self) -> (f64, f64, f64) {
        (
            f64::from(self.r) / 255.0,
            f64::from(self.g) / 255.0,
            f64::from(self.b) / 255.0,
        )
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl FromStr for Color {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        let hex = value
            .strip_prefix('#')
            .ok_or_else(|| anyhow!("expected #rrggbb, got {value:?}"))?;

        if hex.len() != 6 {
            bail!("expected #rrggbb, got {value:?}");
        }

        let parse = |range: std::ops::Range<usize>| -> Result<u8> {
            u8::from_str_radix(&hex[range], 16).with_context(|| format!("invalid hex in {value:?}"))
        };

        Ok(Self {
            r: parse(0..2)?,
            g: parse(2..4)?,
            b: parse(4..6)?,
        })
    }
}

impl Serialize for Color {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        raw.parse::<Color>().map_err(serde::de::Error::custom)
    }
}

/// One of the four capture modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureMode {
    #[default]
    Rectangle,
    Window,
    Fullscreen,
    Freeform,
}

/// Which outputs fullscreen mode covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FullscreenScope {
    #[default]
    All,
    Active,
}

/// Output format for saved captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SaveFormat {
    #[default]
    Png,
    Jpeg,
    Webp,
}

impl SaveFormat {
    /// Extension without the dot, as `image` expects it.
    pub const fn extension(&self) -> &'static str {
        match self {
            SaveFormat::Png => "png",
            SaveFormat::Jpeg => "jpg",
            SaveFormat::Webp => "webp",
        }
    }

    /// Whether the format keeps an alpha channel. Only PNG does, so the
    /// freeform export must flatten for JPEG and WebP.
    pub const fn supports_alpha(&self) -> bool {
        matches!(self, SaveFormat::Png)
    }
}

/// Initial zoom of the editor preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Zoom {
    #[default]
    #[serde(rename = "fit")]
    Fit,
    #[serde(rename = "100")]
    Percent100,
}

/// How the outline of an annotation is painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StrokePattern {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

/// Annotation tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    #[default]
    Pen,
    Highlighter,
    Eraser,
    Ruler,
    Rectangle,
    Ellipse,
    Crop,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureConfig {
    pub mode: CaptureMode,
    pub delay: u64,
    pub fullscreen_scope: FullscreenScope,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            mode: CaptureMode::Rectangle,
            delay: 0,
            fullscreen_scope: FullscreenScope::All,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AfterCaptureConfig {
    pub copy: bool,
    pub open_editor: bool,
    pub auto_save: bool,
}

impl Default for AfterCaptureConfig {
    fn default() -> Self {
        Self {
            copy: true,
            open_editor: true,
            auto_save: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveConfig {
    pub directory: String,
    pub template: String,
    pub format: SaveFormat,
    pub jpeg_quality: u8,
}

impl Default for SaveConfig {
    fn default() -> Self {
        Self {
            directory: "~/Pictures/Screenshots".to_owned(),
            template: "Snip %Y-%m-%d %H-%M-%S".to_owned(),
            format: SaveFormat::Png,
            jpeg_quality: 92,
        }
    }
}

impl SaveConfig {
    /// The configured directory with `~` expanded.
    pub fn directory_path(&self) -> PathBuf {
        expand_tilde(&self.directory)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorConfig {
    pub default_tool: Tool,
    pub pen_color: Color,
    pub pen_width: u32,
    pub pen_pattern: StrokePattern,
    pub highlighter_color: Color,
    pub highlighter_width: u32,
    pub shape_color: Color,
    pub shape_width: u32,
    pub shape_pattern: StrokePattern,
    pub zoom: Zoom,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            default_tool: Tool::Pen,
            pen_color: Color::rgb(0xe0, 0x1b, 0x24),
            pen_width: 4,
            pen_pattern: StrokePattern::Solid,
            highlighter_color: Color::rgb(0xff, 0xd4, 0x00),
            highlighter_width: 18,
            shape_color: Color::rgb(0xe0, 0x1b, 0x24),
            shape_width: 4,
            shape_pattern: StrokePattern::Solid,
            zoom: Zoom::Fit,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    pub enabled: bool,
    pub accelerator: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            accelerator: "<Super><Shift>s".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrayConfig {
    pub enabled: bool,
}

impl Default for TrayConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OcrConfig {
    pub language: String,
}

impl Default for OcrConfig {
    fn default() -> Self {
        Self {
            language: "ita+eng".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub capture: CaptureConfig,
    pub after_capture: AfterCaptureConfig,
    pub save: SaveConfig,
    pub editor: EditorConfig,
    pub hotkey: HotkeyConfig,
    pub tray: TrayConfig,
    pub ocr: OcrConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: SCHEMA_VERSION,
            capture: CaptureConfig::default(),
            after_capture: AfterCaptureConfig::default(),
            save: SaveConfig::default(),
            editor: EditorConfig::default(),
            hotkey: HotkeyConfig::default(),
            tray: TrayConfig::default(),
            ocr: OcrConfig::default(),
        }
    }
}

impl Config {
    /// Load a file. A missing file yields defaults, which is what an
    /// installation without `config.toml` should behave like. A file that does
    /// not parse is an error: silently falling back would hide a typo and the
    /// next save would overwrite the user's intent.
    pub fn load(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", path.display()));
            }
        };

        let config: Config = toml_edit::de::from_str(&text)
            .with_context(|| format!("parsing {}", path.display()))?;
        config.validate()?;
        Ok(config)
    }

    /// Load, or write the defaults so the user has a file to edit.
    pub fn load_or_create(path: &Path) -> Result<Self> {
        let exists = path.exists();
        let config = Self::load(path)?;
        if !exists {
            config.save(path)?;
        }
        Ok(config)
    }

    /// Semantic checks that serde cannot express.
    pub fn validate(&self) -> Result<()> {
        if self.version > SCHEMA_VERSION {
            bail!(
                "config version {} is newer than this build ({SCHEMA_VERSION}); \
                 upgrade snip-tux instead of rewriting the file",
                self.version
            );
        }

        if self.save.template.trim().is_empty() {
            bail!("save.template must not be empty");
        }

        if self.save.jpeg_quality == 0 || self.save.jpeg_quality > 100 {
            bail!(
                "save.jpeg_quality must be between 1 and 100, got {}",
                self.save.jpeg_quality
            );
        }

        if self.editor.pen_width == 0 {
            bail!("editor.pen_width must be greater than zero");
        }

        if self.editor.highlighter_width == 0 {
            bail!("editor.highlighter_width must be greater than zero");
        }

        if self.editor.shape_width == 0 {
            bail!("editor.shape_width must be greater than zero");
        }

        if self.hotkey.enabled {
            crate::hotkey::Accelerator::parse(&self.hotkey.accelerator)
                .context("invalid hotkey.accelerator")?;
        }

        Ok(())
    }

    /// Rewrite the file in place, preserving comments, ordering, and unknown
    /// keys. Only the keys this build knows are touched.
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;

        let mut document = match std::fs::read_to_string(path) {
            Ok(text) => text
                .parse::<DocumentMut>()
                .with_context(|| format!("parsing {}", path.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => DocumentMut::new(),
            Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
        };

        self.merge_into(&mut document);

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }

        // Write to a sibling and rename, so a crash cannot leave a half file.
        let temporary = path.with_extension("toml.new");
        std::fs::write(&temporary, document.to_string())
            .with_context(|| format!("writing {}", temporary.display()))?;
        std::fs::rename(&temporary, path)
            .with_context(|| format!("replacing {}", path.display()))?;
        Ok(())
    }

    fn merge_into(&self, document: &mut DocumentMut) {
        set_integer(document, &["version"], i64::from(self.version));

        set_string(document, &["capture", "mode"], mode_name(self.capture.mode));
        set_integer(document, &["capture", "delay"], self.capture.delay as i64);
        set_string(
            document,
            &["capture", "fullscreen_scope"],
            match self.capture.fullscreen_scope {
                FullscreenScope::All => "all",
                FullscreenScope::Active => "active",
            },
        );

        set_boolean(
            document,
            &["after_capture", "copy"],
            self.after_capture.copy,
        );
        set_boolean(
            document,
            &["after_capture", "open_editor"],
            self.after_capture.open_editor,
        );
        set_boolean(
            document,
            &["after_capture", "auto_save"],
            self.after_capture.auto_save,
        );

        set_string(document, &["save", "directory"], &self.save.directory);
        set_string(document, &["save", "template"], &self.save.template);
        set_string(
            document,
            &["save", "format"],
            match self.save.format {
                SaveFormat::Png => "png",
                SaveFormat::Jpeg => "jpeg",
                SaveFormat::Webp => "webp",
            },
        );
        set_integer(
            document,
            &["save", "jpeg_quality"],
            i64::from(self.save.jpeg_quality),
        );

        set_string(
            document,
            &["editor", "default_tool"],
            tool_name(self.editor.default_tool),
        );
        set_string(
            document,
            &["editor", "pen_color"],
            &self.editor.pen_color.to_string(),
        );
        set_integer(
            document,
            &["editor", "pen_width"],
            i64::from(self.editor.pen_width),
        );
        set_string(
            document,
            &["editor", "pen_pattern"],
            pattern_name(self.editor.pen_pattern),
        );
        set_string(
            document,
            &["editor", "highlighter_color"],
            &self.editor.highlighter_color.to_string(),
        );
        set_integer(
            document,
            &["editor", "highlighter_width"],
            i64::from(self.editor.highlighter_width),
        );
        set_string(
            document,
            &["editor", "shape_color"],
            &self.editor.shape_color.to_string(),
        );
        set_integer(
            document,
            &["editor", "shape_width"],
            i64::from(self.editor.shape_width),
        );
        set_string(
            document,
            &["editor", "shape_pattern"],
            pattern_name(self.editor.shape_pattern),
        );
        set_string(
            document,
            &["editor", "zoom"],
            match self.editor.zoom {
                Zoom::Fit => "fit",
                Zoom::Percent100 => "100",
            },
        );

        set_boolean(document, &["hotkey", "enabled"], self.hotkey.enabled);
        set_string(
            document,
            &["hotkey", "accelerator"],
            &self.hotkey.accelerator,
        );

        set_boolean(document, &["tray", "enabled"], self.tray.enabled);

        set_string(document, &["ocr", "language"], &self.ocr.language);
    }
}

fn mode_name(mode: CaptureMode) -> &'static str {
    match mode {
        CaptureMode::Rectangle => "rectangle",
        CaptureMode::Window => "window",
        CaptureMode::Fullscreen => "fullscreen",
        CaptureMode::Freeform => "freeform",
    }
}

fn pattern_name(pattern: StrokePattern) -> &'static str {
    match pattern {
        StrokePattern::Solid => "solid",
        StrokePattern::Dashed => "dashed",
        StrokePattern::Dotted => "dotted",
    }
}

fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Pen => "pen",
        Tool::Highlighter => "highlighter",
        Tool::Eraser => "eraser",
        Tool::Ruler => "ruler",
        Tool::Rectangle => "rectangle",
        Tool::Ellipse => "ellipse",
        Tool::Crop => "crop",
    }
}

/// Get or create a sub-table for a dotted path.
fn table_at<'a>(document: &'a mut DocumentMut, path: &[&str]) -> &'a mut Table {
    // The root document is a table; walk it, creating intermediate tables.
    let mut table = document.as_table_mut();
    for key in path {
        if !table.contains_key(key) {
            table.insert(key, Item::Table(Table::new()));
        }
        // An explicit table is the common case; a dotted-key table is
        // converted in place so values keep their position.
        if !table[key].is_table() {
            table.insert(key, Item::Table(Table::new()));
        }
        table = table[key].as_table_mut().expect("just inserted");
    }
    table
}

fn set_string(document: &mut DocumentMut, path: &[&str], value: &str) {
    set_item(document, path, Item::Value(Value::from(value)));
}

fn set_integer(document: &mut DocumentMut, path: &[&str], value: i64) {
    set_item(document, path, Item::Value(Value::from(value)));
}

fn set_boolean(document: &mut DocumentMut, path: &[&str], value: bool) {
    set_item(document, path, Item::Value(Value::from(value)));
}

fn set_item(document: &mut DocumentMut, path: &[&str], item: Item) {
    let (last, parents) = path.split_last().expect("a non-empty key path");
    let table = table_at(document, parents);
    // `insert` reformats the key and drops its decor, comments included.
    // Reusing the existing key through `insert_formatted` keeps them.
    match table.key(last).cloned() {
        Some(key) => {
            table.insert_formatted(&key, item);
        }
        None => {
            table.insert(last, item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn temp_config(text: &str) -> (TempDir, PathBuf) {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("snip-tux").join("config.toml");
        fs::create_dir_all(path.parent().unwrap()).expect("create dir");
        fs::write(&path, text).expect("write");
        (dir, path)
    }

    #[test]
    fn defaults_match_the_documented_example() {
        let config = Config::default();
        assert_eq!(config.version, 1);
        assert_eq!(config.capture.mode, CaptureMode::Rectangle);
        assert_eq!(config.capture.delay, 0);
        assert_eq!(config.capture.fullscreen_scope, FullscreenScope::All);
        assert!(config.after_capture.copy);
        assert!(config.after_capture.open_editor);
        assert!(!config.after_capture.auto_save);
        assert_eq!(config.save.directory, "~/Pictures/Screenshots");
        assert_eq!(config.save.template, "Snip %Y-%m-%d %H-%M-%S");
        assert_eq!(config.save.format, SaveFormat::Png);
        assert_eq!(config.save.jpeg_quality, 92);
        assert_eq!(config.editor.default_tool, Tool::Pen);
        assert_eq!(config.editor.pen_color.to_string(), "#e01b24");
        assert_eq!(config.editor.pen_width, 4);
        assert_eq!(config.editor.pen_pattern, StrokePattern::Solid);
        assert_eq!(config.editor.highlighter_color.to_string(), "#ffd400");
        assert_eq!(config.editor.highlighter_width, 18);
        assert_eq!(config.editor.shape_color.to_string(), "#e01b24");
        assert_eq!(config.editor.shape_width, 4);
        assert_eq!(config.editor.shape_pattern, StrokePattern::Solid);
        assert_eq!(config.editor.zoom, Zoom::Fit);
        assert!(config.hotkey.enabled);
        assert_eq!(config.hotkey.accelerator, "<Super><Shift>s");
        assert!(config.tray.enabled);
        assert_eq!(config.ocr.language, "ita+eng");
    }

    #[test]
    fn the_example_file_in_the_repository_parses() {
        let config = Config::load(Path::new("data/config.toml.example")).expect("parses");
        assert!(config.validate().is_ok());
        assert_eq!(config.save.format, SaveFormat::Png);
    }

    #[test]
    fn a_missing_file_yields_defaults() {
        let dir = TempDir::new().expect("tempdir");
        let config = Config::load(&dir.path().join("absent.toml")).expect("defaults");
        assert_eq!(config, Config::default());
    }

    #[test]
    fn a_partial_file_fills_the_gaps() {
        let (_dir, path) = temp_config("[save]\nformat = \"jpeg\"\n");
        let config = Config::load(&path).expect("parses");
        assert_eq!(config.save.format, SaveFormat::Jpeg);
        // Untouched keys keep their defaults.
        assert_eq!(config.save.jpeg_quality, 92);
        assert_eq!(config.capture.mode, CaptureMode::Rectangle);
    }

    #[test]
    fn invalid_toml_is_an_error() {
        let (_dir, path) = temp_config("[save\nformat = \"png\"\n");
        let error = Config::load(&path).expect_err("must fail");
        assert!(format!("{error:#}").contains("config.toml"));
    }

    #[test]
    fn an_invalid_colour_is_an_error() {
        let (_dir, path) = temp_config("[editor]\npen_color = \"red\"\n");
        let error = Config::load(&path).expect_err("must fail");
        assert!(
            format!("{error:#}").contains("pen_color") || format!("{error:#}").contains("#rrggbb")
        );
    }

    #[test]
    fn a_newer_schema_is_refused_and_not_rewritten() {
        let text = "version = 99\n[save]\ntemplate = \"keep me\"\n";
        let (_dir, path) = temp_config(text);
        let error = Config::load(&path).expect_err("must refuse");
        assert!(format!("{error:#}").contains("newer"));

        // Nothing touched the file.
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn semantic_validation_rejects_out_of_range_values() {
        let mut config = Config::default();
        config.save.jpeg_quality = 101;
        assert!(config.validate().is_err());

        config = Config::default();
        config.editor.pen_width = 0;
        assert!(config.validate().is_err());

        config = Config::default();
        config.save.template = "   ".to_owned();
        assert!(config.validate().is_err());

        config = Config::default();
        config.hotkey.accelerator.clear();
        assert!(config.validate().is_err());

        config = Config::default();
        config.hotkey.accelerator = "<Hyper>s".to_owned();
        assert!(config.validate().is_err());

        config = Config::default();
        config.hotkey.enabled = false;
        config.hotkey.accelerator.clear();
        assert!(config.validate().is_ok());
    }

    #[test]
    fn saving_preserves_comments_unknown_keys_and_order() {
        let text = "\
# my private notes
version = 1

[save]
# where screenshots land
directory = \"/tmp\"
format = \"png\"
unknown_from_the_future = \"keep me\"

[totally_unknown]
answer = 42
";
        let (_dir, path) = temp_config(text);

        let mut config = Config::load(&path).expect("parses");
        config.save.directory = "/home/matteo/shots".to_owned();
        config.editor.pen_width = 7;
        config.save(&path).expect("saves");

        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("# my private notes"), "{saved}");
        assert!(saved.contains("# where screenshots land"), "{saved}");
        assert!(
            saved.contains("unknown_from_the_future = \"keep me\""),
            "{saved}"
        );
        assert!(saved.contains("[totally_unknown]"), "{saved}");
        assert!(saved.contains("answer = 42"), "{saved}");
        assert!(
            saved.contains("directory = \"/home/matteo/shots\""),
            "{saved}"
        );
        // The new section is appended, and the value is there.
        assert!(saved.contains("[editor]"), "{saved}");
        assert!(saved.contains("pen_width = 7"), "{saved}");

        // The round trip is stable.
        let reloaded = Config::load(&path).expect("parses again");
        assert_eq!(reloaded, config);
    }

    #[test]
    fn saving_into_a_missing_directory_creates_it() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("nested").join("deeper").join("config.toml");

        Config::default().save(&path).expect("saves");
        assert!(path.exists());

        let config = Config::load(&path).expect("parses");
        assert_eq!(config, Config::default());
    }

    #[test]
    fn load_or_create_writes_defaults_once() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("config.toml");

        let created = Config::load_or_create(&path).expect("creates");
        assert_eq!(created, Config::default());
        assert!(path.exists());

        fs::write(&path, "version = 1\n[save]\nformat = \"webp\"\n").unwrap();
        let loaded = Config::load_or_create(&path).expect("loads");
        assert_eq!(loaded.save.format, SaveFormat::Webp);
    }

    #[test]
    fn colors_parse_and_render_in_both_directions() {
        let color: Color = "#E01B24".parse().expect("parses");
        assert_eq!(color, Color::rgb(0xe0, 0x1b, 0x24));
        assert_eq!(color.to_string(), "#e01b24");

        let (r, g, b) = Color::rgb(255, 0, 0).components();
        assert_eq!((r, g, b), (1.0, 0.0, 0.0));

        assert!("#12345".parse::<Color>().is_err());
        assert!("#gggggg".parse::<Color>().is_err());
        assert!("e01b24".parse::<Color>().is_err());
    }

    #[test]
    fn tilde_expansion_handles_the_leading_component_only() {
        let home = std::env::var("HOME").expect("HOME in the test environment");

        assert_eq!(expand_tilde("~"), PathBuf::from(&home));
        assert_eq!(
            expand_tilde("~/Pictures/Shots"),
            PathBuf::from(&home).join("Pictures/Shots")
        );
        assert_eq!(expand_tilde("/var/shots"), PathBuf::from("/var/shots"));
        assert_eq!(
            expand_tilde("~someone/shots"),
            PathBuf::from("~someone/shots")
        );
    }

    #[test]
    fn save_format_extensions_and_alpha_support() {
        assert_eq!(SaveFormat::Png.extension(), "png");
        assert_eq!(SaveFormat::Jpeg.extension(), "jpg");
        assert_eq!(SaveFormat::Webp.extension(), "webp");

        assert!(SaveFormat::Png.supports_alpha());
        assert!(!SaveFormat::Jpeg.supports_alpha());
        assert!(!SaveFormat::Webp.supports_alpha());
    }
}
