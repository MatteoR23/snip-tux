//! The per-tool style popover and its persistence.
//!
//! Each drawing tool carries a small chevron next to its button; the popover it
//! opens edits that tool only, so the title and the values always belong to the
//! stroke about to be drawn. Nothing is always visible: the strip stays a strip.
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

/// Width of a colour chip, in pixels.
const SWATCH: i32 = 22;

/// Widths a stroke can take, in image pixels.
const MIN_WIDTH: f64 = 1.0;
const MAX_WIDTH: f64 = 48.0;

/// How long the last style change waits before it reaches the disk.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// Whether `tool` draws something whose style the user can edit.
pub fn has_style(tool: Tool) -> bool {
    matches!(
        tool,
        Tool::Pen | Tool::Highlighter | Tool::Ruler | Tool::Rectangle | Tool::Ellipse
    )
}

/// The style controls of one tool, inside a popover.
pub struct StylePopover {
    popover: gtk4::Popover,
    refresh: Rc<dyn Fn()>,
}

impl StylePopover {
    pub fn new<W: IsA<gtk4::Window>>(
        parent: &W,
        tool: Tool,
        config: Rc<RefCell<EditorConfig>>,
        on_commit: Rc<dyn Fn(EditorConfig)>,
    ) -> Self {
        let popover = gtk4::Popover::new();

        let content = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        content.add_css_class("snip-style-popover");
        // A fixed width keeps the popover compact; the slider and the pattern
        // row below are sized explicitly as well, so the popover never depends
        // on how much room the strip happens to have.
        content.set_size_request(224, -1);

        // --- header ----------------------------------------------------
        let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        let title = gtk4::Label::new(Some(tool_title(tool)));
        title.add_css_class("snip-style-title");
        title.set_halign(gtk4::Align::Start);
        title.set_hexpand(true);
        let close = ui::icon_button(ui::icons::Icon::Close, "Close");
        close.add_css_class("flat");
        close.add_css_class("snip-style-close");
        header.append(&title);
        header.append(&close);

        // --- colours ---------------------------------------------------
        let grid = gtk4::Grid::new();
        grid.set_row_spacing(3);
        grid.set_column_spacing(3);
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

        // --- width -----------------------------------------------------
        let width =
            gtk4::Scale::with_range(gtk4::Orientation::Horizontal, MIN_WIDTH, MAX_WIDTH, 1.0);
        width.set_draw_value(true);
        width.set_value_pos(gtk4::PositionType::Bottom);
        width.set_digits(0);
        width.set_size_request(200, -1);
        width.set_tooltip_text(Some("Stroke width"));

        // --- pattern ---------------------------------------------------
        let pattern_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
        pattern_row.set_homogeneous(true);
        pattern_row.set_size_request(200, -1);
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
            match &group {
                Some(first) => button.set_group(Some(first)),
                None => group = Some(button.clone()),
            }
            pattern_row.append(&button);
            pattern_buttons.push((pattern, button));
        }

        content.append(&header);
        content.append(&grid);
        content.append(&width);
        if has_pattern(tool) {
            content.append(&pattern_row);
        }
        popover.set_child(Some(&content));

        // --- state shared by the callbacks -----------------------------
        let syncing = Rc::new(Cell::new(false));

        let refresh: Rc<dyn Fn()> = {
            let config = Rc::clone(&config);
            let syncing = Rc::clone(&syncing);
            let swatches = swatches.clone();
            let custom = custom.clone();
            let custom_color = Rc::clone(&custom_color);
            let width = width.clone();
            let pattern_buttons = pattern_buttons.clone();

            Rc::new(move || {
                let config = config.borrow();
                let color = color_of(&config, tool);
                let width_value = width_of(&config, tool);
                let pattern = pattern_of(&config, tool);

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

        // --- callbacks --------------------------------------------------
        for (color, button) in &swatches {
            let color = *color;
            button.connect_clicked({
                let config = Rc::clone(&config);
                let on_commit = Rc::clone(&on_commit);
                // `refresh` owns the swatch buttons, so a strong reference from
                // a button back to it would make the popover subtree immortal.
                let refresh = Rc::downgrade(&refresh);
                move |_| {
                    let snapshot = {
                        let mut config = config.borrow_mut();
                        set_color(&mut config, tool, color);
                        config.clone()
                    };
                    on_commit(snapshot);
                    if let Some(refresh) = refresh.upgrade() {
                        refresh();
                    }
                }
            });
        }

        custom.connect_clicked({
            let config = Rc::clone(&config);
            let on_commit = Rc::clone(&on_commit);
            let refresh = Rc::downgrade(&refresh);
            let custom_color = Rc::clone(&custom_color);
            // The menu button that owns this popover lives inside `parent`, so
            // a strong reference here would keep the toplevel in a cycle and
            // the whole editor alive after close.
            let parent = parent.clone().upcast::<gtk4::Window>().downgrade();

            move |_| {
                let initial = color_of(&config.borrow(), tool);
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
                let on_commit = Rc::clone(&on_commit);
                let refresh = refresh.clone();
                let custom_color = Rc::clone(&custom_color);

                let parent = parent.upgrade();
                dialog.choose_rgba(
                    parent.as_ref(),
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
                            set_color(&mut config, tool, color);
                            config.clone()
                        };
                        on_commit(snapshot);
                        if let Some(refresh) = refresh.upgrade() {
                            refresh();
                        }
                    },
                );
            }
        });

        width.connect_value_changed({
            let config = Rc::clone(&config);
            let on_commit = Rc::clone(&on_commit);
            let syncing = Rc::clone(&syncing);
            move |scale| {
                if syncing.get() {
                    return;
                }
                let value = scale.value().round().clamp(MIN_WIDTH, MAX_WIDTH) as u32;
                let snapshot = {
                    let mut config = config.borrow_mut();
                    set_width(&mut config, tool, value);
                    config.clone()
                };
                on_commit(snapshot);
            }
        });

        for (pattern, button) in &pattern_buttons {
            let pattern = *pattern;
            button.connect_toggled({
                let config = Rc::clone(&config);
                let on_commit = Rc::clone(&on_commit);
                let syncing = Rc::clone(&syncing);
                move |button| {
                    if syncing.get() || !button.is_active() {
                        return;
                    }
                    let snapshot = {
                        let mut config = config.borrow_mut();
                        set_pattern(&mut config, tool, pattern);
                        config.clone()
                    };
                    on_commit(snapshot);
                }
            });
        }

        close.connect_clicked({
            // The button lives inside the popover: a strong reference here
            // would keep the popover (and its widgets) alive forever.
            let popover = popover.downgrade();
            move |_| {
                if let Some(popover) = popover.upgrade() {
                    popover.popdown();
                }
            }
        });

        // Values can change elsewhere (the ruler edits the pen style), so the
        // popover reloads them every time it is shown.
        popover.connect_map({
            let refresh = Rc::clone(&refresh);
            move |_| refresh()
        });

        Self { popover, refresh }
    }

    pub fn popover(&self) -> &gtk4::Popover {
        &self.popover
    }

    /// Reload the values from the shared configuration.
    pub fn refresh(&self) {
        (self.refresh)();
    }
}

/// The chevron that opens the style popover: a dot in the current colour and a
/// small arrow, so the style is readable without opening anything.
pub fn chevron(config: Rc<RefCell<EditorConfig>>, tool: Tool) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::new();
    area.set_content_width(17);
    area.set_content_height(16);

    area.set_draw_func(move |area, cr, _width, height| {
        let foreground = area.color();
        let color = color_of(&config.borrow(), tool);

        let middle = f64::from(height) / 2.0;
        let (red, green, blue) = color.components();
        cr.set_source_rgba(red, green, blue, 1.0);
        cr.arc(4.2, middle, 2.9, 0.0, std::f64::consts::TAU);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.30);
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        cr.set_source_rgba(
            f64::from(foreground.red()),
            f64::from(foreground.green()),
            f64::from(foreground.blue()),
            f64::from(foreground.alpha()),
        );
        cr.move_to(9.0, middle - 2.2);
        cr.line_to(14.5, middle - 2.2);
        cr.line_to(11.75, middle + 1.6);
        cr.close_path();
        let _ = cr.fill();
    });

    area
}

/// The tool whose style a tool edits. The ruler draws with the pen style.
fn style_owner(tool: Tool) -> Tool {
    match tool {
        Tool::Ruler => Tool::Pen,
        other => other,
    }
}

fn tool_title(tool: Tool) -> &'static str {
    match tool {
        Tool::Pen => "Pen",
        Tool::Highlighter => "Highlight",
        Tool::Ruler => "Line",
        Tool::Rectangle => "Rect",
        Tool::Ellipse => "Ellipse",
        Tool::Eraser => "Erase",
        Tool::Crop => "Crop",
    }
}

/// Whether the tool paints a dashed or dotted pattern.
fn has_pattern(tool: Tool) -> bool {
    matches!(
        tool,
        Tool::Pen | Tool::Ruler | Tool::Rectangle | Tool::Ellipse
    )
}

pub fn color_of(config: &EditorConfig, tool: Tool) -> Color {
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
        // The highlighter has no pattern: its popover has no pattern row.
        Tool::Highlighter => {}
        _ => config.pen_pattern = pattern,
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
    area.set_content_width(SWATCH);
    area.set_content_height(SWATCH);

    area.set_draw_func(move |_, cr, width, height| {
        let (red, green, blue) = color.components();
        cr.set_source_rgb(red, green, blue);
        ui::rounded_rectangle(
            cr,
            1.0,
            1.0,
            f64::from(width) - 2.0,
            f64::from(height) - 2.0,
            5.0,
        );
        let _ = cr.fill_preserve();
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.30);
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        if plus {
            let center = f64::from(width) / 2.0;
            let arm = 4.0;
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
