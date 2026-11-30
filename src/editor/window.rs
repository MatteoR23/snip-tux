//! The editor window.
//!
//! A header bar with the tools and the two exits (`Copy`, `Save`), and the
//! preview below. The window owns no state of its own beyond widgets: every
//! edit goes through [`view::Preview`], so the tests can drive the model
//! without a display.

use gtk4::prelude::*;

use super::Document;
use super::view::Preview;
use crate::config::{Config, Tool, Zoom};

/// Build and show the editor for `document`.
pub fn open(
    application: &gtk4::Application,
    document: Document,
    config: Config,
) -> gtk4::ApplicationWindow {
    let preview = Preview::new(document, &config.editor);

    let window = gtk4::ApplicationWindow::builder()
        .application(application)
        .title("Snip Tux")
        .default_width(1100)
        .default_height(720)
        .build();

    let header = gtk4::HeaderBar::new();
    header.set_show_title_buttons(true);

    let tools = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    tools.add_css_class("linked");

    let tool_button = |label: &str, tool: Tool| -> gtk4::ToggleButton {
        let button = gtk4::ToggleButton::with_label(label);
        button.set_tooltip_text(Some(label));
        button.set_active(tool == config.editor.default_tool);

        let preview = preview.clone();
        button.connect_toggled(move |button| {
            if button.is_active() {
                preview.set_tool(tool);
            }
        });
        button
    };

    let pen = tool_button("Pen", Tool::Pen);
    let highlighter = tool_button("Highlight", Tool::Highlighter);
    let eraser = tool_button("Erase", Tool::Eraser);
    let ruler = tool_button("Line", Tool::Ruler);
    let crop = tool_button("Crop", Tool::Crop);

    for button in [&highlighter, &eraser, &ruler, &crop] {
        button.set_group(Some(&pen));
    }

    for button in [&pen, &highlighter, &eraser, &ruler, &crop] {
        tools.append(button);
    }
    header.pack_start(&tools);

    let undo = gtk4::Button::with_label("Undo");
    let redo = gtk4::Button::with_label("Redo");
    let reset_crop = gtk4::Button::with_label("Reset crop");
    let zoom = gtk4::Button::with_label(zoom_label(config.editor.zoom));
    let copy = gtk4::Button::with_label("Copy");
    let save = gtk4::Button::with_label("Save");

    undo.set_tooltip_text(Some("Undo the last stroke (Ctrl+Z)"));
    redo.set_tooltip_text(Some("Redo (Ctrl+Shift+Z)"));

    header.pack_end(&save);
    header.pack_end(&copy);
    header.pack_end(&zoom);
    header.pack_end(&reset_crop);
    header.pack_end(&redo);
    header.pack_end(&undo);

    window.set_titlebar(Some(&header));

    let status = gtk4::Label::new(Some(""));
    status.set_halign(gtk4::Align::Start);
    status.set_margin_start(12);
    status.set_margin_end(12);
    status.set_margin_top(6);
    status.set_margin_bottom(6);
    status.add_css_class("dim-label");

    let content = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    content.append(preview.widget());
    content.append(&status);
    window.set_child(Some(&content));

    // --- wiring ------------------------------------------------------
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
        zoom.connect_clicked(move |button| {
            preview.toggle_zoom();
            button.set_label(zoom_label(preview.zoom()));
        });
    }
    {
        let preview = preview.clone();
        reset_crop.connect_clicked(move |_| {
            preview.clear_crop();
        });
    }
    {
        let preview = preview.clone();
        let status = status.clone();
        copy.connect_clicked(move |_| match preview.copy_to_clipboard() {
            Ok(()) => status.set_text("Copied to the clipboard"),
            Err(error) => status.set_text(&format!("Copy failed: {error:#}")),
        });
    }
    {
        let preview = preview.clone();
        let status = status.clone();
        let config = config.clone();
        save.connect_clicked(move |_| match preview.save(&config) {
            Ok(path) => status.set_text(&format!("Saved {}", path.display())),
            Err(error) => status.set_text(&format!("Save failed: {error:#}")),
        });
    }
    {
        let status = status.clone();
        preview.connect_changed(move || status.set_text(""));
    }

    window.present();
    window
}

fn zoom_label(zoom: Zoom) -> &'static str {
    match zoom {
        Zoom::Fit => "Fit",
        Zoom::Percent100 => "100%",
    }
}
