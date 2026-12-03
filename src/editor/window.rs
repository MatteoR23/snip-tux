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

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use super::Document;
use super::ocr;
use super::view::Preview;
use crate::clipboard;
use crate::config::{Config, Tool, Zoom};
use crate::ui;

/// Tools in the strip, in interaction order.
const TOOLS: &[(Tool, ui::icons::Icon, &str)] = &[
    (Tool::Pen, ui::icons::Icon::Pen, "Pen"),
    (Tool::Highlighter, ui::icons::Icon::Highlighter, "Highlight"),
    (Tool::Eraser, ui::icons::Icon::Eraser, "Erase"),
    (Tool::Ruler, ui::icons::Icon::Ruler, "Line"),
    (Tool::Crop, ui::icons::Icon::Crop, "Crop"),
];

/// Build and show the editor for `document`.
pub fn open(
    application: &adw::Application,
    document: Document,
    config: Config,
) -> adw::ApplicationWindow {
    let preview = Preview::new(document, &config.editor);
    let (initial_width, initial_height) = preview.output_size();

    let window = adw::ApplicationWindow::builder()
        .application(application)
        .title("Snip Tux")
        .default_width(1100)
        .default_height(720)
        .build();

    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(
        "Snip Tux",
        &format!("{initial_width} × {initial_height} px"),
    );
    header.set_title_widget(Some(&title));

    let undo = ui::icon_button(ui::icons::Icon::Undo, "Undo the last stroke (Ctrl+Z)");
    let redo = ui::icon_button(ui::icons::Icon::Redo, "Redo (Ctrl+Shift+Z)");
    let zoom = ui::icon_button(ui::icons::Icon::Zoom, "Toggle fit / 100%");
    let zoom_label_widget = gtk4::Label::new(Some(zoom_label(preview.zoom())));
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
            let tool = *tool;
            move |button| {
                if button.is_active() {
                    preview.set_tool(tool);
                }
            }
        });

        tools.append(&button);
    }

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
    let extract_text = menu_item("Extract text");
    tools.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
    menu_box.append(&extract_text);
    menu_box.append(&reset_crop);
    menu_box.append(&clear_annotations);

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
        zoom.connect_clicked(move |_| {
            preview.toggle_zoom();
            zoom_label_widget.set_text(zoom_label(preview.zoom()));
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
        let popover = popover.clone();
        let language = config.ocr.language.clone();
        let running = Rc::new(Cell::new(false));
        extract_text.connect_clicked(move |_| {
            popover.popdown();
            if running.replace(true) {
                return;
            }

            let toast = toast.clone();
            let running = Rc::clone(&running);
            toast("Reading text…".to_owned());
            // Annotations are part of what the user sees, so they are part of
            // what OCR reads: a highlighted area must not change the pixels.
            let receiver = ocr::spawn(preview.rendered(), language.clone());
            glib::timeout_add_local(Duration::from_millis(40), move || {
                match receiver.try_recv() {
                    Ok(Ok(text)) if text.is_empty() => {
                        running.set(false);
                        toast("No text found".to_owned());
                        glib::ControlFlow::Break
                    }
                    Ok(Ok(text)) => {
                        running.set(false);
                        clipboard::copy_text(&text);
                        toast("Text copied to the clipboard".to_owned());
                        glib::ControlFlow::Break
                    }
                    Ok(Err(error)) => {
                        running.set(false);
                        toast(format!("OCR failed: {error:#}"));
                        glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        running.set(false);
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
        let preview = preview.clone();
        let changed = preview.clone();
        let title = title.clone();
        preview.connect_changed(move || {
            let (width, height) = changed.output_size();
            title.set_subtitle(&format!("{width} × {height} px"));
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

fn zoom_label(zoom: Zoom) -> &'static str {
    match zoom {
        Zoom::Fit => "Fit",
        Zoom::Percent100 => "100%",
    }
}
