//! Shared UI helpers.
//!
//! Two things every window needs: the application stylesheet (the overlay's
//! floating bar and size label are custom widgets, and Adwaita has no class for
//! them) and the icon set. The icons are drawn with cairo in [`icons`] rather
//! than loaded from the icon theme, because stock symbolic names are missing on
//! some desktops and render as broken glyphs when the SVG loader is absent.

use gtk4::prelude::*;

pub mod icons;

use gtk4::cairo::{Context, Format, ImageSurface};

/// Draw the application mark: the accent square with the crop glyph.
///
/// The same image feeds the tray pixmap and the window icon. Both need a
/// concrete image because a development run has no icon theme entry, and a
/// window without `_NET_WM_ICON` shows a generic symbol in the taskbar.
pub fn app_icon(size: i32) -> Option<image::RgbaImage> {
    let mut surface = ImageSurface::create(Format::ARgb32, size, size).ok()?;
    {
        let cr = Context::new(&surface).ok()?;
        cr.set_source_rgba(0.0, 0.471, 0.831, 1.0);
        rounded_rectangle(
            &cr,
            1.0,
            1.0,
            f64::from(size) - 2.0,
            f64::from(size) - 2.0,
            f64::from(size) * 0.19,
        );
        let _ = cr.fill();

        let pad = f64::from(size) * 0.19;
        icons::paint(
            icons::Icon::Crop,
            &cr,
            pad,
            pad,
            f64::from(size) - pad * 2.0,
            (1.0, 1.0, 1.0, 0.95),
        );
    }

    surface.flush();
    let stride = surface.stride() as usize;
    let data = surface.data().ok()?;

    let mut image = image::RgbaImage::new(size as u32, size as u32);
    for y in 0..size as usize {
        for x in 0..size as usize {
            let offset = y * stride + x * 4;
            let pixel = u32::from_ne_bytes([
                data[offset],
                data[offset + 1],
                data[offset + 2],
                data[offset + 3],
            ]);
            let alpha = (pixel >> 24) as u8;
            // Cairo stores premultiplied ARGB; `RgbaImage` is straight alpha.
            let channel = |value: u32| -> u8 {
                if alpha == 0 {
                    0
                } else {
                    ((value * 255 + u32::from(alpha) / 2) / u32::from(alpha)).min(255) as u8
                }
            };
            image.put_pixel(
                x as u32,
                y as u32,
                image::Rgba([
                    channel((pixel >> 16) & 0xff),
                    channel((pixel >> 8) & 0xff),
                    channel(pixel & 0xff),
                    alpha,
                ]),
            );
        }
    }
    Some(image)
}

/// The application icon as a GDK texture, ready for `Toplevel::set_icon_list`.
pub fn app_icon_texture(size: i32) -> Option<gdk4::Texture> {
    let image = app_icon(size)?;
    let (width, height) = image.dimensions();
    Some(
        gdk4::MemoryTexture::new(
            width as i32,
            height as i32,
            gdk4::MemoryFormat::R8g8b8a8,
            &glib::Bytes::from(image.as_raw().as_slice()),
            width as usize * 4,
        )
        .upcast(),
    )
}

/// Give a window the application icon.
///
/// GTK4 has no per-window icon on Wayland, but on X11 this sets
/// `_NET_WM_ICON`, which is what panels and taskbars read. Without it the
/// window shows up with a generic fallback symbol.
pub fn apply_window_icon<W: IsA<gtk4::Window>>(window: &W) {
    let Some(texture) = app_icon_texture(32).map(std::cell::RefCell::new) else {
        return;
    };
    window
        .upcast_ref::<gtk4::Window>()
        .connect_realize(move |window| {
            let Some(surface) = window.surface() else {
                return;
            };
            if let Some(toplevel) = surface.downcast_ref::<gdk4::Toplevel>() {
                toplevel.set_icon_list(&[texture.borrow().clone()]);
            }
        });
}

pub(crate) fn rounded_rectangle(
    cr: &Context,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
) {
    use std::f64::consts::{FRAC_PI_2, PI};

    cr.new_sub_path();
    cr.arc(x + width - radius, y + radius, radius, -FRAC_PI_2, 0.0);
    cr.arc(
        x + width - radius,
        y + height - radius,
        radius,
        0.0,
        FRAC_PI_2,
    );
    cr.arc(x + radius, y + height - radius, radius, FRAC_PI_2, PI);
    cr.arc(x + radius, y + radius, radius, PI, 1.5 * PI);
    cr.close_path();
}

/// Size label and hint pill drawn over the frozen screenshot.
pub const OVERLAY_LABEL_CLASS: &str = "snip-overlay-label";

/// Floating mode bar drawn over the frozen screenshot.
pub const MODE_BAR_CLASS: &str = "snip-modebar";

/// Transparent overlay window used above a GNOME Shell frozen stage.
pub const OVERLAY_TRANSPARENT_CLASS: &str = "snip-overlay-transparent";

const STYLES: &str = r#"
window.snip-overlay-transparent {
    background-color: transparent;
}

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

.snip-style-popover {
    padding: 10px;
}

.snip-style-title {
    font-weight: 700;
}

.snip-style-close {
    padding: 0 4px;
    min-height: 22px;
}

.snip-colour-row {
    min-height: 28px;
    padding: 0 6px;
    border-radius: 6px;
}

.snip-tools button.snip-tool-styled {
    padding-right: 24px;
}

.snip-tools .snip-style-chevron {
    padding: 0 2px;
    min-height: 34px;
    border-radius: 6px;
}

.snip-tools .snip-style-chevron:hover {
    background-color: alpha(@window_fg_color, 0.10);
}

.snip-swatch {
    padding: 1px;
    min-height: 0;
}

.snip-swatch-selected {
    box-shadow: 0 0 0 2px @accent_bg_color;
}

.snip-style-popover scale trough {
    min-height: 6px;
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
