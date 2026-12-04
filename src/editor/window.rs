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
use super::style::{StyleBar, StyleSaver};
use super::view::{Preview, ViewZoom};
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

/// Build and show the editor for `document`.
pub fn open(
    application: &adw::Application,
    document: Document,
    config: Config,
    style: Rc<RefCell<EditorConfig>>,
    saver: Rc<StyleSaver>,
) -> adw::ApplicationWindow {
    let preview = Preview::new(document, &style.borrow());
    let (initial_width, initial_height) = preview.output_size();

    let window = adw::ApplicationWindow::builder()
        .application(application)
        .title("Snip Tux")
        .default_width(1100)
        .default_height(720)
        .build();

    ui::apply_window_icon(&window);

    // The style bar needs the window as the parent of the colour dialog, so it
    // is built before the header that uses nothing from it.
    let style_bar = {
        let preview = preview.clone();
        let saver = Rc::clone(&saver);
        let on_commit: Rc<dyn Fn(EditorConfig)> = Rc::new(move |editor| {
            preview.set_pen(editor.pen_color, editor.pen_width, editor.pen_pattern);
            preview.set_highlighter(editor.highlighter_color, editor.highlighter_width);
            preview.set_shape(editor.shape_color, editor.shape_width, editor.shape_pattern);
            saver.schedule(editor);
        });

        Rc::new(StyleBar::new(&window, Rc::clone(&style), on_commit))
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
    tools.set_size_request(104, -1);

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
            let style_bar = Rc::clone(&style_bar);
            let tool = *tool;
            move |button| {
                if button.is_active() {
                    preview.set_tool(tool);
                    style_bar.show_for(tool);
                }
            }
        });

        tools.append(&button);
    }

    tools.append(style_bar.widget());
    style_bar.show_for(style.borrow().default_tool);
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

    // Text actions are a first-class action, not a menu entry: the Windows 11
    // tool keeps them one click away, and so does this strip.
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
        let toasts = toasts.clone();
        move |text: String| {
            let toast = adw::Toast::new(&text);
            toast.set_timeout(2);
            toasts.add_toast(toast);
        }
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
        let popover = popover.clone();
        reset_crop.connect_clicked(move |_| {
            popover.popdown();
            if preview.clear_crop() {
                toast("Crop reset".to_owned());
            } else {
                toast("No crop to reset".to_owned());
            }
        });
    }
    {
        let preview = preview.clone();
        let toast = toast.clone();
        let popover = popover.clone();
        clear_annotations.connect_clicked(move |_| {
            popover.popdown();
            if preview.clear_annotations() {
                toast("Annotations cleared".to_owned());
            } else {
                toast("Nothing to clear".to_owned());
            }
        });
    }
    {
        let preview = preview.clone();
        let toast = toast.clone();
        let language = config.ocr.language.clone();
        let running = Rc::new(Cell::new(false));
        let button = text_action.clone();
        text_action.connect_clicked(move |_| {
            if preview.has_text() {
                preview.clear_text();
                return;
            }
            if running.replace(true) {
                return;
            }

            // Annotations are part of what the user sees, so they are part of
            // what OCR reads: a highlight must not change the pixels.
            button.set_sensitive(false);
            toast("Reading text…".to_owned());
            let receiver = ocr::spawn(preview.rendered(), language.clone());
            glib::timeout_add_local(Duration::from_millis(40), {
                let preview = preview.clone();
                let toast = toast.clone();
                let button = button.clone();
                let running = Rc::clone(&running);
                move || match receiver.try_recv() {
                    Ok(Ok(recognized)) if recognized.words.is_empty() => {
                        running.set(false);
                        button.set_sensitive(true);
                        toast("No text found".to_owned());
                        glib::ControlFlow::Break
                    }
                    Ok(Ok(recognized)) => {
                        running.set(false);
                        button.set_sensitive(true);
                        let words = recognized.words.len();
                        preview.set_text(recognized);
                        toast(format!("{words} words · drag to select"));
                        glib::ControlFlow::Break
                    }
                    Ok(Err(error)) => {
                        running.set(false);
                        button.set_sensitive(true);
                        toast(format!("OCR failed: {error:#}"));
                        glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        running.set(false);
                        button.set_sensitive(true);
                        toast("OCR stopped unexpectedly".to_owned());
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
                    toast("Text copied to the clipboard".to_owned());
                }
                None => toast("No text found".to_owned()),
            }
        });
    }
    {
        let copy_text = copy_text.clone();
        let text_action = text_action.clone();
        preview.connect_text_mode(move |active| {
            copy_text.set_visible(active);
            if active {
                text_action.add_css_class("suggested-action");
            } else {
                text_action.remove_css_class("suggested-action");
            }
        });
    }
    {
        // Text mode owns Escape, Ctrl+A and Ctrl+C, like any text view. The
        // preview is inside the window, so the controller lives here and
        // reaches it through the public API.
        let preview = preview.clone();
        let toast = toast.clone();
        let keys = gtk4::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, modifier| {
            if !preview.has_text() {
                return glib::Propagation::Proceed;
            }
            let ctrl = modifier.contains(gdk4::ModifierType::CONTROL_MASK);

            if key == gdk4::Key::Escape {
                preview.clear_text();
                return glib::Propagation::Stop;
            }
            if ctrl && (key == gdk4::Key::a || key == gdk4::Key::A) {
                preview.select_all_text();
                return glib::Propagation::Stop;
            }
            if ctrl && (key == gdk4::Key::c || key == gdk4::Key::C) {
                let text = preview
                    .text_selection()
                    .or_else(|| Some(preview.text_all()))
                    .filter(|text| !text.is_empty());
                if let Some(text) = text {
                    clipboard::copy_text(&text);
                    toast("Text copied to the clipboard".to_owned());
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        window.add_controller(keys);
    }
    {
        let preview = preview.clone();
        let toast = toast.clone();
        copy.connect_clicked(move |_| match preview.copy_to_clipboard() {
            Ok(()) => toast("Copied to the clipboard".to_owned()),
            Err(error) => toast(format!("Copy failed: {error:#}")),
        });
    }
    {
        let preview = preview.clone();
        let config = config.clone();
        let toast = toast.clone();
        save.connect_clicked(move |_| match preview.save(&config) {
            Ok(path) => toast(format!("Saved {}", path.display())),
            Err(error) => toast(format!("Save failed: {error:#}")),
        });
    }
    {
        let changed = preview.clone();
        let title = title.clone();
        let undo = undo.clone();
        let redo = redo.clone();
        preview.connect_changed(move || {
            let (width, height) = changed.output_size();
            title.set_subtitle(&format!("{width} × {height} px"));
            undo.set_sensitive(changed.can_undo());
            redo.set_sensitive(changed.can_redo());
        });
    }

    // The history starts empty: a fresh capture has nothing to undo.
    undo.set_sensitive(preview.can_undo());
    redo.set_sensitive(preview.can_redo());

    {
        let saver = Rc::clone(&saver);
        window.connect_close_request(move |_| {
            saver.flush();
            glib::Propagation::Proceed
        });
    }

    window.present();
    window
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
