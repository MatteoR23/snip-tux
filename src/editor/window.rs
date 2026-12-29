//! The editor window.
//!
//! An Adwaita window: header bar with the document size and the two exits
//! (`Copy`, `Save`), a vertical tool strip with readable labels on the left, the
//! preview in the middle, and toasts for feedback. Destructive or rarely used
//! actions live in an overflow menu with explicit names, because an icon alone
//! cannot say "reset crop".
//!
//! The window owns no state of its own beyond widgets: every edit goes through
//! [`view::Preview`], so the model stays testable without a display.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use super::Document;
use super::ocr;
use super::style::{self, StylePopover, StyleSaver};
use super::view::{CopyTarget, Preview, ViewZoom, copy_target};
use crate::clipboard;
use crate::config::{Config, EditorConfig, Tool};
use crate::ui;

/// Tools in the strip, in interaction order.
const TOOLS: &[(Tool, ui::icons::Icon, &str)] = &[
    (Tool::Pen, ui::icons::Icon::Pen, "Pen"),
    (Tool::Highlighter, ui::icons::Icon::Highlighter, "Highlight"),
    (Tool::Eraser, ui::icons::Icon::Eraser, "Erase"),
    (Tool::Ruler, ui::icons::Icon::Ruler, "Line"),
    (Tool::Rectangle, ui::icons::Icon::Rectangle, "Rect"),
    (Tool::Ellipse, ui::icons::Icon::Ellipse, "Ellipse"),
    (Tool::Crop, ui::icons::Icon::Crop, "Crop"),
];

#[derive(Clone)]
struct Toast(Rc<dyn Fn(String)>);

impl Toast {
    fn show(&self, text: String) {
        (self.0)(text);
    }
}

struct ActiveEditor {
    preview: Preview,
    toast: Toast,
}

/// The single editor window, reused when a new capture replaces the current
/// document. The window-level key controller dispatches shortcuts to the
/// active preview without accumulating controllers across captures.
#[derive(Clone)]
pub struct EditorWindow {
    window: adw::ApplicationWindow,
    active: Rc<RefCell<Option<ActiveEditor>>>,
}

/// Build the single editor window. It is created once and reused when a new
/// capture replaces the current document.
pub fn create(application: &adw::Application) -> EditorWindow {
    let window = adw::ApplicationWindow::builder()
        .application(application)
        .title("Snip Tux")
        .default_width(1100)
        .default_height(720)
        .build();

    ui::apply_window_icon(&window);

    let active: Rc<RefCell<Option<ActiveEditor>>> = Rc::new(RefCell::new(None));
    let keys = gtk4::EventControllerKey::new();
    keys.connect_key_pressed({
        let active = Rc::clone(&active);
        let window = window.downgrade();
        move |_, key, _, modifier| {
            let ctrl = modifier.contains(gdk4::ModifierType::CONTROL_MASK);
            let escape = key == gdk4::Key::Escape;
            let select_all = ctrl && (key == gdk4::Key::a || key == gdk4::Key::A);
            let copy = ctrl && (key == gdk4::Key::c || key == gdk4::Key::C);
            if !escape && !select_all && !copy {
                return glib::Propagation::Proceed;
            }

            let Some(window) = window.upgrade() else {
                return glib::Propagation::Proceed;
            };
            // Let an editable field (for example the hex colour entry) keep
            // its native copy/paste and Escape handling.
            let gtk_window: &gtk4::Window = window.upcast_ref();
            if let Some(focus) = gtk4::prelude::RootExt::focus(gtk_window) {
                if focus.is::<gtk4::Entry>() || focus.is::<gtk4::Text>() {
                    return glib::Propagation::Proceed;
                }
            }

            let Some((preview, toast)) = active
                .borrow()
                .as_ref()
                .map(|editor| (editor.preview.clone(), editor.toast.clone()))
            else {
                return glib::Propagation::Proceed;
            };

            if escape {
                if preview.is_text_mode() {
                    preview.exit_text_mode();
                    return glib::Propagation::Stop;
                }
                return glib::Propagation::Proceed;
            }
            if select_all {
                if preview.is_text_mode() {
                    preview.select_all_text();
                    return glib::Propagation::Stop;
                }
                return glib::Propagation::Proceed;
            }

            match copy_target(preview.text_selection()) {
                CopyTarget::Text(text) => {
                    clipboard::copy_text(&text);
                    toast.show("Text copied to the clipboard".to_owned());
                }
                CopyTarget::Image => match preview.copy_to_clipboard() {
                    Ok(()) => toast.show("Copied to the clipboard".to_owned()),
                    Err(error) => toast.show(format!("Copy failed: {error:#}")),
                },
            }
            glib::Propagation::Stop
        }
    });
    window.add_controller(keys);

    EditorWindow { window, active }
}

impl EditorWindow {
    pub fn gtk_window(&self) -> &adw::ApplicationWindow {
        &self.window
    }

    pub fn close(&self) {
        self.window.close();
    }
}

/// Drop the current document and hide the window without saving or copying.
pub fn discard(window: &EditorWindow) {
    window.active.borrow_mut().take();
    window.window.set_content(None::<&gtk4::Widget>);
    window.window.set_visible(false);
}

/// Replace the window content with the editor for `document`.
pub fn show(
    window: &EditorWindow,
    document: Document,
    config: Config,
    style: Rc<RefCell<EditorConfig>>,
    saver: Rc<StyleSaver>,
) {
    window.active.borrow_mut().take();
    let editor = window;
    let window = &editor.window;
    let preview = Preview::new(document, &style.borrow());
    let (initial_width, initial_height) = preview.output_size();

    // The shared commit closure is built here, before the strip, so every
    // style popover reports changes through the same path.
    let chevrons: Rc<RefCell<Vec<gtk4::DrawingArea>>> = Rc::new(RefCell::new(Vec::new()));
    let on_commit: Rc<dyn Fn(EditorConfig)> = {
        let preview = preview.clone();
        let saver = Rc::clone(&saver);
        let chevrons = Rc::clone(&chevrons);
        Rc::new(move |editor| {
            preview.set_pen(editor.pen_color, editor.pen_width, editor.pen_pattern);
            preview.set_highlighter(editor.highlighter_color, editor.highlighter_width);
            preview.set_shape(editor.shape_color, editor.shape_width, editor.shape_pattern);
            saver.schedule(editor);
            // The chevron carries the current colour: keep it in step.
            for area in chevrons.borrow().iter() {
                area.queue_draw();
            }
        })
    };

    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(
        "Snip Tux",
        &format!("{initial_width} × {initial_height} px"),
    );
    header.set_title_widget(Some(&title));

    let undo = ui::icon_button(ui::icons::Icon::Undo, "Undo the last stroke (Ctrl+Z)");
    let redo = ui::icon_button(ui::icons::Icon::Redo, "Redo (Ctrl+Shift+Z)");
    let zoom = ui::icon_button(ui::icons::Icon::Zoom, "Toggle fit / 100%");
    let zoom_label_widget = gtk4::Label::new(Some(&zoom_label(preview.zoom())));
    let zoom_content = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    zoom_content.set_valign(gtk4::Align::Center);
    zoom_content.append(&ui::icons::widget(ui::icons::Icon::Zoom));
    zoom_content.append(&zoom_label_widget);
    zoom.set_child(Some(&zoom_content));
    let copy = ui::icon_button(ui::icons::Icon::Copy, "Copy the image to the clipboard");
    let save = ui::button(ui::icons::Icon::Save, "Save");
    save.add_css_class("suggested-action");
    save.set_tooltip_text(Some("Save to the configured directory"));

    // pack_end prepends, so this order reads undo, redo, zoom, copy, save.
    for button in [&save, &copy, &zoom, &redo, &undo] {
        header.pack_end(button);
    }

    // --- tool strip ---------------------------------------------------
    let tools = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    tools.add_css_class("snip-tools");
    tools.set_valign(gtk4::Align::Start);
    tools.set_margin_top(8);
    tools.set_margin_start(6);
    tools.set_margin_end(6);
    // Wide enough for the longest label plus the chevron on its right edge.
    tools.set_size_request(132, -1);

    let mut first: Option<gtk4::ToggleButton> = None;
    for (tool, icon, label) in TOOLS {
        let button = ui::icon_toggle(*icon, label);
        button.add_css_class("flat");
        button.set_halign(gtk4::Align::Fill);
        button.set_active(*tool == config.editor.default_tool);

        match &first {
            Some(first) => button.set_group(Some(first)),
            None => first = Some(button.clone()),
        }

        button.connect_toggled({
            let preview = preview.clone();
            let tool = *tool;
            move |button| {
                if button.is_active() {
                    preview.set_tool(tool);
                }
            }
        });

        if style::has_style(*tool) {
            // The button fills the strip; the chevron floats over its right
            // edge. An Overlay keeps the chevron out of the measurement, and
            // nothing inside the strip asks to expand: `GtkBox` would make the
            // whole column share the window with the preview.
            button.add_css_class("snip-tool-styled");
            let overlay = gtk4::Overlay::new();
            overlay.set_child(Some(&button));

            let popover = StylePopover::new(*tool, Rc::clone(&style), Rc::clone(&on_commit));
            let chevron = style::chevron(Rc::clone(&style), *tool);
            let menu = gtk4::MenuButton::new();
            menu.set_child(Some(&chevron));
            menu.set_popover(Some(popover.popover()));
            menu.set_always_show_arrow(false);
            menu.add_css_class("flat");
            menu.add_css_class("snip-style-chevron");
            menu.set_tooltip_text(Some("Style"));
            menu.set_halign(gtk4::Align::End);
            menu.set_valign(gtk4::Align::Center);
            menu.set_margin_end(2);
            overlay.add_overlay(&menu);

            // Opening the style selects the tool, so the stroke that follows
            // uses the values being edited.
            let button_for_open = button.clone();
            menu.connect_active_notify(move |menu| {
                if menu.is_active() && !button_for_open.is_active() {
                    button_for_open.set_active(true);
                }
            });

            chevrons.borrow_mut().push(chevron);
            tools.append(&overlay);
        } else {
            tools.append(&button);
        }
    }

    tools.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));

    // --- overflow menu ------------------------------------------------
    let more = gtk4::MenuButton::new();
    more.set_child(Some(&ui::content(ui::icons::Icon::Menu, Some("More"))));
    more.set_tooltip_text(Some("More actions"));
    more.set_halign(gtk4::Align::Fill);
    more.set_margin_top(10);
    more.add_css_class("flat");

    let menu_box = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    menu_box.add_css_class("snip-menu");
    menu_box.set_margin_top(6);
    menu_box.set_margin_bottom(6);
    menu_box.set_margin_start(6);
    menu_box.set_margin_end(6);

    let reset_crop = menu_item("Reset crop");
    let clear_annotations = menu_item("Clear annotations");
    menu_box.append(&reset_crop);
    menu_box.append(&clear_annotations);

    // Text actions are a first-class action, not a menu entry: they stay one
    // click away in this strip.
    tools.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
    let text_action = ui::button(ui::icons::Icon::Text, "Text");
    text_action.add_css_class("flat");
    text_action.set_halign(gtk4::Align::Fill);
    text_action.set_tooltip_text(Some("Read the text in the capture (OCR)"));
    tools.append(&text_action);

    let copy_text = ui::button(ui::icons::Icon::Copy, "Copy text");
    copy_text.add_css_class("flat");
    copy_text.set_halign(gtk4::Align::Fill);
    copy_text.set_tooltip_text(Some("Copy the selected text, or all of it"));
    copy_text.set_visible(false);
    tools.append(&copy_text);

    let popover = gtk4::Popover::new();
    popover.set_child(Some(&menu_box));
    more.set_popover(Some(&popover));
    tools.append(&more);

    let body = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    body.append(&tools);
    body.append(preview.widget());

    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&body));

    let toolbar_view = adw::ToolbarView::new();
    toolbar_view.add_top_bar(&header);
    toolbar_view.set_content(Some(&toasts));
    window.set_content(Some(&toolbar_view));

    // --- wiring ------------------------------------------------------
    let toast = {
        // The buttons that show a toast are children of this overlay. A strong
        // reference would make the whole body (and the preview) immortal.
        let toasts = toasts.downgrade();
        let show: Rc<dyn Fn(String)> = Rc::new(move |text: String| {
            let Some(toasts) = toasts.upgrade() else {
                return;
            };
            let toast = adw::Toast::new(&text);
            toast.set_timeout(2);
            toasts.add_toast(toast);
        });
        Toast(show)
    };

    {
        let preview = preview.clone();
        undo.connect_clicked(move |_| {
            preview.undo();
        });
    }
    {
        let preview = preview.clone();
        redo.connect_clicked(move |_| {
            preview.redo();
        });
    }
    {
        let preview = preview.clone();
        let zoom_label_widget = zoom_label_widget.clone();
        zoom.connect_clicked(move |_| {
            preview.toggle_zoom();
            zoom_label_widget.set_text(&zoom_label(preview.zoom()));
        });
    }
    {
        // Ctrl+wheel changes the zoom inside the canvas; the header label has
        // to follow it, not only the button.
        let zoom_label_widget = zoom_label_widget.clone();
        preview.connect_zoom(move |zoom| {
            zoom_label_widget.set_text(&zoom_label(zoom));
        });
    }
    {
        let preview = preview.clone();
        let toast = toast.clone();
        // Reset crop is inside the popover: the reference must be weak.
        let popover = popover.downgrade();
        reset_crop.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            if preview.clear_crop() {
                toast.show("Crop reset".to_owned());
            } else {
                toast.show("No crop to reset".to_owned());
            }
        });
    }
    {
        let preview = preview.clone();
        let toast = toast.clone();
        // Clear annotations is inside the popover: the reference must be weak.
        let popover = popover.downgrade();
        clear_annotations.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            if preview.clear_annotations() {
                toast.show("Annotations cleared".to_owned());
            } else {
                toast.show("Nothing to clear".to_owned());
            }
        });
    }
    {
        let preview = preview.clone();
        let toast = toast.clone();
        let language = config.ocr.language.clone();
        let running = Rc::new(Cell::new(false));
        // The handler is stored on the button itself: holding it strongly
        // would make the button (and the whole preview) immortal.
        let button = text_action.downgrade();
        text_action.connect_clicked(move |_| {
            if preview.is_text_mode() {
                preview.exit_text_mode();
                return;
            }
            if preview.has_text() {
                preview.enter_text_mode();
                return;
            }
            if running.replace(true) {
                return;
            }

            // OCR reads the capture with the crop applied but without
            // annotations: a highlight or pen stroke must not hide the text.
            if let Some(button) = button.upgrade() {
                button.set_sensitive(false);
            }
            toast.show("Reading text…".to_owned());
            let receiver = ocr::spawn(preview.ocr_image(), language.clone());
            glib::timeout_add_local(Duration::from_millis(40), {
                let preview = preview.clone();
                let toast = toast.clone();
                let button = button.clone();
                let running = Rc::clone(&running);
                move || match receiver.try_recv() {
                    Ok(Ok(recognized)) if recognized.words.is_empty() => {
                        running.set(false);
                        if let Some(button) = button.upgrade() {
                            button.set_sensitive(true);
                        }
                        toast.show("No text found".to_owned());
                        glib::ControlFlow::Break
                    }
                    Ok(Ok(recognized)) => {
                        running.set(false);
                        if let Some(button) = button.upgrade() {
                            button.set_sensitive(true);
                        }
                        let words = recognized.words.len();
                        preview.set_text(recognized);
                        toast.show(format!("{words} words · drag to select"));
                        glib::ControlFlow::Break
                    }
                    Ok(Err(error)) => {
                        running.set(false);
                        if let Some(button) = button.upgrade() {
                            button.set_sensitive(true);
                        }
                        toast.show(format!("OCR failed: {error:#}"));
                        glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        running.set(false);
                        if let Some(button) = button.upgrade() {
                            button.set_sensitive(true);
                        }
                        toast.show("OCR stopped unexpectedly".to_owned());
                        glib::ControlFlow::Break
                    }
                }
            });
        });
    }
    {
        let preview = preview.clone();
        let toast = toast.clone();
        copy_text.connect_clicked(move |_| {
            let text = preview
                .text_selection()
                .or_else(|| Some(preview.text_all()))
                .filter(|text| !text.is_empty());
            match text {
                Some(text) => {
                    clipboard::copy_text(&text);
                    toast.show("Text copied to the clipboard".to_owned());
                }
                None => toast.show("No text found".to_owned()),
            }
        });
    }
    {
        // Same rule as `connect_changed`: these buttons hold a Preview in
        // their own handlers, so the callback stored in the Preview must refer
        // to them weakly.
        let copy_text = copy_text.downgrade();
        let text_action = text_action.downgrade();
        preview.connect_text_mode(move |active| {
            if let Some(copy_text) = copy_text.upgrade() {
                copy_text.set_visible(active);
            }
            if let Some(text_action) = text_action.upgrade() {
                if active {
                    text_action.add_css_class("suggested-action");
                } else {
                    text_action.remove_css_class("suggested-action");
                }
            }
        });
    }
    {
        let preview = preview.clone();
        let toast = toast.clone();
        copy.connect_clicked(move |_| match preview.copy_to_clipboard() {
            Ok(()) => toast.show("Copied to the clipboard".to_owned()),
            Err(error) => toast.show(format!("Copy failed: {error:#}")),
        });
    }
    {
        let preview = preview.clone();
        let config = config.clone();
        let toast = toast.clone();
        save.connect_clicked(move |_| match preview.save(&config) {
            Ok(path) => toast.show(format!("Saved {}", path.display())),
            Err(error) => toast.show(format!("Save failed: {error:#}")),
        });
    }
    {
        // The callback is stored inside the Preview. Capturing a Preview here
        // would make Preview → callback → Preview a cycle, keeping the state
        // and the image alive after the window is closed. The buttons must be
        // weak too: their own handlers hold a Preview, so a strong reference
        // here closes the loop through them.
        let changed = preview.handle();
        let title = title.downgrade();
        let undo = undo.downgrade();
        let redo = redo.downgrade();
        preview.connect_changed(move || {
            let (width, height) = changed.output_size();
            if let Some(title) = title.upgrade() {
                title.set_subtitle(&format!("{width} × {height} px"));
            }
            if let Some(undo) = undo.upgrade() {
                undo.set_sensitive(changed.can_undo());
            }
            if let Some(redo) = redo.upgrade() {
                redo.set_sensitive(changed.can_redo());
            }
        });
    }

    // The history starts empty: a fresh capture has nothing to undo.
    undo.set_sensitive(preview.can_undo());
    redo.set_sensitive(preview.can_redo());

    *editor.active.borrow_mut() = Some(ActiveEditor {
        preview: preview.clone(),
        toast,
    });
    window.present();
}

fn menu_item(label: &str) -> gtk4::Button {
    let button = gtk4::Button::with_label(label);
    button.add_css_class("flat");
    button.set_halign(gtk4::Align::Fill);
    button
}

fn zoom_label(zoom: ViewZoom) -> String {
    match zoom {
        ViewZoom::Fit => "Fit".to_owned(),
        ViewZoom::Percent(percent) => format!("{percent}%"),
    }
}
