//! Shared UI helpers.
//!
//! Two things every window needs: the application stylesheet (the overlay's
//! floating bar and size label are custom widgets, and Adwaita has no class for
//! them), and icons that degrade gracefully. A stock icon theme is not
//! guaranteed to carry every symbolic name, so callers ask for a list of
//! candidates and get a text button when none of them exists.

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
