//! Shared UI helpers.
//!
//! Two things every window needs: the application stylesheet (the overlay's
//! floating bar and size label are custom widgets, and Adwaita has no class for
//! them) and the icon set. The icons are drawn with cairo in [`icons`] rather
//! than loaded from the icon theme, because stock symbolic names are missing on
//! some desktops and render as broken glyphs when the SVG loader is absent.

use gtk4::prelude::*;

pub mod icons;

/// Size label and hint pill drawn over the frozen screenshot.
pub const OVERLAY_LABEL_CLASS: &str = "snip-overlay-label";

/// Floating mode bar drawn over the frozen screenshot.
pub const MODE_BAR_CLASS: &str = "snip-modebar";

const STYLES: &str = r#"
.snip-overlay-label {
    background-color: rgba(20, 20, 20, 0.78);
    color: #ffffff;
    border-radius: 8px;
    padding: 4px 10px;
    font-weight: 700;
    font-size: 13px;
}

.snip-modebar {
    background-color: rgba(26, 26, 26, 0.90);
    border-radius: 12px;
    padding: 5px;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.45);
}

.snip-modebar button {
    min-height: 26px;
    padding: 2px 12px;
    background-color: transparent;
    border-radius: 8px;
    color: #f6f6f6;
    font-size: 12px;
    font-weight: 600;
}

.snip-modebar button:hover {
    background-color: rgba(255, 255, 255, 0.14);
}

.snip-modebar button:checked {
    background-color: #0078d4;
    color: #ffffff;
}

.snip-modebar separator {
    background-color: rgba(255, 255, 255, 0.18);
}

.snip-tools {
    padding: 6px;
}

.snip-tools button {
    min-height: 34px;
    padding: 2px 10px;
    font-size: 12px;
}

.snip-tools button:checked {
    background-color: alpha(@accent_bg_color, 0.22);
    color: @accent_fg_color;
}

.snip-menu button {
    padding: 6px 12px;
    border-radius: 6px;
}
"#;

/// Install the application stylesheet for the default display.
pub fn install_styles() {
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(STYLES);

    if let Some(display) = gdk4::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// A button child with an icon and an optional label.
pub fn content(icon: icons::Icon, label: Option<&str>) -> gtk4::Box {
    let content = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    content.set_valign(gtk4::Align::Center);

    content.append(&icons::widget(icon));

    if let Some(label) = label {
        let text = gtk4::Label::new(Some(label));
        text.set_valign(gtk4::Align::Center);
        content.append(&text);
    }

    content
}

/// Icon plus label, with the label as tooltip.
pub fn button(icon: icons::Icon, label: &str) -> gtk4::Button {
    let button = gtk4::Button::new();
    button.set_child(Some(&content(icon, Some(label))));
    button.set_tooltip_text(Some(label));
    button
}

/// Icon only; the tooltip carries the name.
pub fn icon_button(icon: icons::Icon, tooltip: &str) -> gtk4::Button {
    let button = gtk4::Button::new();
    button.set_child(Some(&content(icon, None)));
    button.set_tooltip_text(Some(tooltip));
    button
}

/// Icon plus label toggle, used by the tool strip and the mode bar.
pub fn icon_toggle(icon: icons::Icon, label: &str) -> gtk4::ToggleButton {
    let button = gtk4::ToggleButton::new();
    button.set_child(Some(&content(icon, Some(label))));
    button.set_tooltip_text(Some(label));
    button
}

/// Icon for each capture mode.
pub fn mode_icon(mode: crate::overlay::SelectionMode) -> icons::Icon {
    use crate::overlay::SelectionMode;
    match mode {
        SelectionMode::Rectangle => icons::Icon::Rectangle,
        SelectionMode::Window => icons::Icon::Window,
        SelectionMode::Fullscreen => icons::Icon::Fullscreen,
        SelectionMode::Freeform => icons::Icon::Freeform,
    }
}

/// Label for each capture mode.
pub fn mode_label(mode: crate::overlay::SelectionMode) -> &'static str {
    use crate::overlay::SelectionMode;
    match mode {
        SelectionMode::Rectangle => "Rectangle",
        SelectionMode::Window => "Window",
        SelectionMode::Fullscreen => "Fullscreen",
        SelectionMode::Freeform => "Freeform",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_has_a_label() {
        use crate::overlay::SelectionMode;
        for mode in [
            SelectionMode::Rectangle,
            SelectionMode::Window,
            SelectionMode::Fullscreen,
            SelectionMode::Freeform,
        ] {
            assert!(!mode_label(mode).is_empty());
        }
    }

    #[test]
    fn the_stylesheet_is_not_empty() {
        assert!(STYLES.contains(".snip-modebar"));
        assert!(STYLES.contains(".snip-overlay-label"));
    }
}
