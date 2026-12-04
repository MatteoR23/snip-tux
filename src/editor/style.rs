//! The editor style bar and its persistence.
//!
//! Colour, width and pattern belong to a tool, not to a stroke: the bar shows
//! the values of whichever drawing tool is active and writes them back to the
//! shared configuration, so the next capture starts where this one left off.
//!
//! Persistence is debounced. Dragging the width slider would otherwise rewrite
//! `config.toml` on every pixel; half a second after the last change is enough,
//! and the window flushes on close so a quick quit cannot lose the choice.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;

use crate::config::{Color, Config, EditorConfig, StrokePattern, Tool};
use crate::ui;

/// The fixed palette: enough contrast for annotations, no colour picker needed
/// in the common case.
const PALETTE: [(&str, Color); 8] = [
    ("Black", Color::rgb(0x1a, 0x1a, 0x1a)),
    ("White", Color::rgb(0xff, 0xff, 0xff)),
    ("Red", Color::rgb(0xe0, 0x1b, 0x24)),
    ("Orange", Color::rgb(0xff, 0x78, 0x00)),
    ("Yellow", Color::rgb(0xff, 0xd4, 0x00)),
    ("Green", Color::rgb(0x2e, 0xc2, 0x7e)),
    ("Blue", Color::rgb(0x1c, 0x71, 0xd8)),
    ("Purple", Color::rgb(0x91, 0x41, 0xac)),
];

/// Widths a stroke can take, in image pixels.
const MIN_WIDTH: f64 = 1.0;
const MAX_WIDTH: f64 = 48.0;

/// How long the last style change waits before it reaches the disk.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// The style controls under the tool strip.
pub struct StyleBar {
    root: gtk4::Box,
    refresh: Rc<dyn Fn(Tool)>,
}

impl StyleBar {
    pub fn new<W: IsA<gtk4::Window>>(
        parent: &W,
        config: Rc<RefCell<EditorConfig>>,
        on_commit: Rc<dyn Fn(EditorConfig)>,
    ) -> Self {
        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
        root.add_css_class("snip-stylebar");
        root.set_margin_start(6);
        root.set_margin_end(6);
        root.set_margin_top(4);
        root.set_size_request(104, -1);

        // --- colours -------------------------------------------------
        let grid = gtk4::Grid::new();
        grid.set_row_spacing(2);
        grid.set_column_spacing(2);
        grid.set_halign(gtk4::Align::Start);

        let mut swatches = Vec::with_capacity(PALETTE.len());
        for (index, (name, color)) in PALETTE.iter().enumerate() {
            let button = swatch_button(*color);
            button.set_tooltip_text(Some(name));
            grid.attach(&button, (index % 4) as i32, (index / 4) as i32, 1, 1);
            swatches.push((*color, button));
        }

        let custom_color = Rc::new(RefCell::new(Color::rgb(0x1a, 0x1a, 0x1a)));
        let custom = swatch_button(*custom_color.borrow());
        custom.set_tooltip_text(Some("Custom colour"));
        custom.set_child(Some(&paint_swatch(*custom_color.borrow(), true)));
        grid.attach(&custom, 0, 2, 4, 1);
        custom.set_halign(gtk4::Align::Start);

        // --- width ---------------------------------------------------
        let width =
            gtk4::Scale::with_range(gtk4::Orientation::Horizontal, MIN_WIDTH, MAX_WIDTH, 1.0);
        width.set_draw_value(true);
        width.set_value_pos(gtk4::PositionType::Bottom);
        width.set_digits(0);
        width.set_hexpand(true);
        width.set_tooltip_text(Some("Stroke width"));

        // --- pattern -------------------------------------------------
        let pattern_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
        pattern_row.set_homogeneous(true);
        let mut pattern_buttons = Vec::with_capacity(3);
        let mut group: Option<gtk4::ToggleButton> = None;

        for (pattern, icon, label) in [
            (StrokePattern::Solid, ui::icons::Icon::PatternSolid, "Solid"),
            (
                StrokePattern::Dashed,
                ui::icons::Icon::PatternDashed,
                "Dashed",
            ),
            (
                StrokePattern::Dotted,
                ui::icons::Icon::PatternDotted,
                "Dotted",
            ),
        ] {
            let button = gtk4::ToggleButton::new();
            button.set_child(Some(&ui::icons::widget(icon)));
            button.set_tooltip_text(Some(label));
            button.add_css_class("flat");
            button.set_hexpand(true);
            match &group {
                Some(first) => button.set_group(Some(first)),
                None => group = Some(button.clone()),
            }
            pattern_row.append(&button);
            pattern_buttons.push((pattern, button));
        }

        root.append(&grid);
        root.append(&width);
        root.append(&pattern_row);

        // --- state shared by the callbacks ---------------------------
        let tool = Rc::new(Cell::new(Tool::Pen));
        let syncing = Rc::new(Cell::new(false));

        let refresh: Rc<dyn Fn(Tool)> = {
            let config = Rc::clone(&config);
            let tool = Rc::clone(&tool);
            let syncing = Rc::clone(&syncing);
            let swatches = swatches.clone();
            let custom = custom.clone();
            let custom_color = Rc::clone(&custom_color);
            let width = width.clone();
            let pattern_row = pattern_row.clone();
            let pattern_buttons = pattern_buttons.clone();
            let root = root.clone();

            Rc::new(move |next: Tool| {
                tool.set(next);

                let visible = matches!(
                    next,
                    Tool::Pen | Tool::Highlighter | Tool::Ruler | Tool::Rectangle | Tool::Ellipse
                );
                root.set_visible(visible);
                if !visible {
                    return;
                }

                let config = config.borrow();
                let color = color_of(&config, next);
                let width_value = width_of(&config, next);
                let pattern = pattern_of(&config, next);
                let has_pattern = matches!(
                    next,
                    Tool::Pen | Tool::Ruler | Tool::Rectangle | Tool::Ellipse
                );
                pattern_row.set_visible(has_pattern);

                syncing.set(true);
                width.set_value(f64::from(width_value));
                for (value, button) in &pattern_buttons {
                    button.set_active(*value == pattern);
                }
                syncing.set(false);

                for (value, button) in &swatches {
                    if *value == color {
                        button.add_css_class("snip-swatch-selected");
                    } else {
                        button.remove_css_class("snip-swatch-selected");
                    }
                }

                let in_palette = PALETTE.iter().any(|(_, value)| *value == color);
                if in_palette {
                    custom.remove_css_class("snip-swatch-selected");
                } else {
                    *custom_color.borrow_mut() = color;
                    custom.set_child(Some(&paint_swatch(color, true)));
                    custom.add_css_class("snip-swatch-selected");
                }
            })
        };

        // --- callbacks ------------------------------------------------
        for (color, button) in &swatches {
            let color = *color;
            button.connect_clicked({
                let config = Rc::clone(&config);
                let tool = Rc::clone(&tool);
                let on_commit = Rc::clone(&on_commit);
                let refresh = Rc::clone(&refresh);
                move |_| {
                    let snapshot = {
                        let mut config = config.borrow_mut();
                        set_color(&mut config, tool.get(), color);
                        config.clone()
                    };
                    on_commit(snapshot);
                    refresh(tool.get());
                }
            });
        }

        custom.connect_clicked({
            let config = Rc::clone(&config);
            let tool = Rc::clone(&tool);
            let on_commit = Rc::clone(&on_commit);
            let refresh = Rc::clone(&refresh);
            let custom_color = Rc::clone(&custom_color);
            let parent = parent.clone().upcast::<gtk4::Window>();

            move |_| {
                let initial = color_of(&config.borrow(), tool.get());
                let dialog = gtk4::ColorDialog::builder()
                    .with_alpha(false)
                    .modal(true)
                    .title("Stroke colour")
                    .build();
                let initial = gtk4::gdk::RGBA::new(
                    f32::from(initial.r) / 255.0,
                    f32::from(initial.g) / 255.0,
                    f32::from(initial.b) / 255.0,
                    1.0,
                );

                let config = Rc::clone(&config);
                let tool = Rc::clone(&tool);
                let on_commit = Rc::clone(&on_commit);
                let refresh = Rc::clone(&refresh);
                let custom_color = Rc::clone(&custom_color);

                dialog.choose_rgba(
                    Some(&parent),
                    Some(&initial),
                    None::<&gio::Cancellable>,
                    move |result| {
                        let Ok(rgba) = result else {
                            return;
                        };
                        let color = Color::rgb(
                            (rgba.red() * 255.0).round() as u8,
                            (rgba.green() * 255.0).round() as u8,
                            (rgba.blue() * 255.0).round() as u8,
                        );
                        *custom_color.borrow_mut() = color;

                        let snapshot = {
                            let mut config = config.borrow_mut();
                            set_color(&mut config, tool.get(), color);
                            config.clone()
                        };
                        on_commit(snapshot);
                        refresh(tool.get());
                    },
                );
            }
        });

        width.connect_value_changed({
            let config = Rc::clone(&config);
            let tool = Rc::clone(&tool);
            let on_commit = Rc::clone(&on_commit);
            let syncing = Rc::clone(&syncing);
            move |scale| {
                if syncing.get() {
                    return;
                }
                let value = scale.value().round().clamp(MIN_WIDTH, MAX_WIDTH) as u32;
                let snapshot = {
                    let mut config = config.borrow_mut();
                    set_width(&mut config, tool.get(), value);
                    config.clone()
                };
                on_commit(snapshot);
            }
        });

        for (pattern, button) in &pattern_buttons {
            let pattern = *pattern;
            button.connect_toggled({
                let config = Rc::clone(&config);
                let tool = Rc::clone(&tool);
                let on_commit = Rc::clone(&on_commit);
                let syncing = Rc::clone(&syncing);
                move |button| {
                    if syncing.get() || !button.is_active() {
                        return;
                    }
                    let snapshot = {
                        let mut config = config.borrow_mut();
                        set_pattern(&mut config, tool.get(), pattern);
                        config.clone()
                    };
                    on_commit(snapshot);
                }
            });
        }

        Self { root, refresh }
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    /// Load the values of `tool` into the bar, and show only its rows.
    pub fn show_for(&self, tool: Tool) {
        (self.refresh)(tool);
    }
}

fn swatch_button(color: Color) -> gtk4::Button {
    let button = gtk4::Button::new();
    button.add_css_class("flat");
    button.add_css_class("snip-swatch");
    button.set_child(Some(&paint_swatch(color, false)));
    button
}

/// A rounded colour chip; `plus` marks the custom-colour entry.
fn paint_swatch(color: Color, plus: bool) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::new();
    area.set_content_width(18);
    area.set_content_height(18);

    area.set_draw_func(move |_, cr, width, height| {
        let (red, green, blue) = color.components();
        cr.set_source_rgb(red, green, blue);
        ui::rounded_rectangle(
            cr,
            1.0,
            1.0,
            f64::from(width) - 2.0,
            f64::from(height) - 2.0,
            4.0,
        );
        let _ = cr.fill_preserve();
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.30);
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        if plus {
            let center = f64::from(width) / 2.0;
            let arm = 3.5;
            cr.set_line_width(1.8);
            cr.set_line_cap(gtk4::cairo::LineCap::Round);
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.35);
            cr.move_to(center - arm, center);
            cr.line_to(center + arm, center);
            cr.move_to(center, center - arm);
            cr.line_to(center, center + arm);
            let _ = cr.stroke();

            cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
            cr.set_line_width(1.2);
            cr.move_to(center - arm, center);
            cr.line_to(center + arm, center);
            cr.move_to(center, center - arm);
            cr.line_to(center, center + arm);
            let _ = cr.stroke();
        }
    });

    area
}

/// The tool whose style the bar edits. The ruler draws with the pen style.
fn style_owner(tool: Tool) -> Tool {
    match tool {
        Tool::Ruler => Tool::Pen,
        other => other,
    }
}

fn color_of(config: &EditorConfig, tool: Tool) -> Color {
    match style_owner(tool) {
        Tool::Highlighter => config.highlighter_color,
        Tool::Rectangle | Tool::Ellipse => config.shape_color,
        _ => config.pen_color,
    }
}

fn set_color(config: &mut EditorConfig, tool: Tool, color: Color) {
    match style_owner(tool) {
        Tool::Highlighter => config.highlighter_color = color,
        Tool::Rectangle | Tool::Ellipse => config.shape_color = color,
        _ => config.pen_color = color,
    }
}

fn width_of(config: &EditorConfig, tool: Tool) -> u32 {
    match style_owner(tool) {
        Tool::Highlighter => config.highlighter_width,
        Tool::Rectangle | Tool::Ellipse => config.shape_width,
        _ => config.pen_width,
    }
}

fn set_width(config: &mut EditorConfig, tool: Tool, width: u32) {
    let width = width.max(1);
    match style_owner(tool) {
        Tool::Highlighter => config.highlighter_width = width,
        Tool::Rectangle | Tool::Ellipse => config.shape_width = width,
        _ => config.pen_width = width,
    }
}

fn pattern_of(config: &EditorConfig, tool: Tool) -> StrokePattern {
    match style_owner(tool) {
        Tool::Rectangle | Tool::Ellipse => config.shape_pattern,
        Tool::Highlighter => StrokePattern::Solid,
        _ => config.pen_pattern,
    }
}

fn set_pattern(config: &mut EditorConfig, tool: Tool, pattern: StrokePattern) {
    match style_owner(tool) {
        Tool::Rectangle | Tool::Ellipse => config.shape_pattern = pattern,
        // The highlighter has no pattern: the bar hides the row.
        Tool::Highlighter => {}
        _ => config.pen_pattern = pattern,
    }
}

/// Writes the editor style into `config.toml`, once the user stops dragging.
pub struct StyleSaver {
    path: PathBuf,
    pending: RefCell<Option<glib::SourceId>>,
    last: RefCell<Option<EditorConfig>>,
}

impl StyleSaver {
    pub fn new(path: PathBuf) -> Rc<Self> {
        Rc::new(Self {
            path,
            pending: RefCell::new(None),
            last: RefCell::new(None),
        })
    }

    /// Remember `editor` and write it after a short pause.
    pub fn schedule(self: &Rc<Self>, editor: EditorConfig) {
        *self.last.borrow_mut() = Some(editor.clone());

        if let Some(pending) = self.pending.borrow_mut().take() {
            pending.remove();
        }

        let this = Rc::clone(self);
        let id = glib::timeout_add_local_once(SAVE_DELAY, move || {
            this.pending.borrow_mut().take();
            this.write(&editor);
        });
        *self.pending.borrow_mut() = Some(id);
    }

    /// Write the last style now, cancelling the pending timer.
    pub fn flush(&self) {
        if let Some(pending) = self.pending.borrow_mut().take() {
            pending.remove();
        }
        if let Some(editor) = self.last.borrow().clone() {
            self.write(&editor);
        }
    }

    fn write(&self, editor: &EditorConfig) {
        let result = Config::load(&self.path).and_then(|mut config| {
            config.editor = editor.clone();
            config.save(&self.path)
        });

        if let Err(error) = result {
            tracing::warn!("could not save the editor style: {error:#}");
        }
    }
}
