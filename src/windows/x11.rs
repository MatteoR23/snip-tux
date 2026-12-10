//! X11 window geometry provider.
//!
//! Window mode needs the list of managed windows, their outer rectangle
//! (decoration included), and enough metadata to drop things that are not
//! capturable: docks, menus, tooltips, unmapped windows, our own overlay.
//!
//! EWMH is the portable path: `_NET_CLIENT_LIST` for the list,
//! `_NET_FRAME_EXTENTS` for the decoration, `_NET_WM_WINDOW_TYPE` for filtering.
//! None of this is required by the ICCCM, so every read is best effort: a
//! window that does not answer is skipped rather than failing the capture.

use anyhow::{Context, Result};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, MapState, Window};
use x11rb::rust_connection::RustConnection;

use super::{WindowInfo, WindowProvider};
use crate::display::Rect;

/// Decoration added by the window manager, in pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameExtents {
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
}

/// Grow a client rectangle by its frame extents, so the capture includes the
/// title bar and the borders.
pub fn outer_rect(inner: Rect, extents: FrameExtents) -> Rect {
    Rect::new(
        inner.x - extents.left as i32,
        inner.y - extents.top as i32,
        inner.width + extents.left + extents.right,
        inner.height + extents.top + extents.bottom,
    )
}

/// Crop to the root window, dropping the parts outside the desktop.
fn clip_to_screen(rect: Rect, screen: Rect) -> Option<Rect> {
    rect.intersection(&screen)
        .filter(|clipped| clipped.width > 0 && clipped.height > 0)
}

/// Remove the strips covered by dock windows (panels) from a window rectangle.
///
/// A panel is a window above the client, so the frozen frame shows the panel
/// inside the client rectangle. A dock is subtracted only when it covers most of
/// one edge: a panel spanning the window crops it, while a small floating dock
/// does not cut a whole edge.
pub fn exclude_docks(mut rect: Rect, docks: &[Rect]) -> Rect {
    for dock in docks {
        let Some(overlap) = rect.intersection(dock) else {
            continue;
        };
        if overlap.width == 0 || overlap.height == 0 {
            continue;
        }

        let covers_width = u64::from(overlap.width) * 2 >= u64::from(rect.width);
        let covers_height = u64::from(overlap.height) * 2 >= u64::from(rect.height);
        let right = rect.x + rect.width as i32;
        let bottom = rect.y + rect.height as i32;
        let dock_right = dock.x + dock.width as i32;
        let dock_bottom = dock.y + dock.height as i32;

        if covers_width && dock.y <= rect.y && dock_bottom > rect.y {
            let new_top = dock_bottom;
            rect.height = (bottom - new_top).max(0) as u32;
            rect.y = new_top;
        } else if covers_width && dock_bottom >= bottom && dock.y < bottom {
            rect.height = (dock.y.max(rect.y) - rect.y).max(0) as u32;
        } else if covers_height && dock.x <= rect.x && dock_right > rect.x {
            let new_left = dock_right;
            rect.width = (right - new_left).max(0) as u32;
            rect.x = new_left;
        } else if covers_height && dock_right >= right && dock.x < right {
            rect.width = (dock.x.max(rect.x) - rect.x).max(0) as u32;
        }
    }
    rect
}

/// Whether a window can be captured.
///
/// Unmapped windows and override-redirect windows (menus, tooltips, our own
/// overlay) are out; so are docks, desktops, and zero-sized windows.
pub fn is_capturable(
    type_excluded: bool,
    map_state: MapState,
    override_redirect: bool,
    size: (u32, u32),
) -> bool {
    !type_excluded
        && map_state == MapState::VIEWABLE
        && !override_redirect
        && size.0 > 0
        && size.1 > 0
}

/// A connection used to read window geometry.
pub struct X11Windows {
    connection: RustConnection,
    root: Window,
    /// Window types this application refuses to capture.
    excluded_types: Vec<u32>,
    /// The dock type, used to crop panels out of a captured window.
    dock_type: Option<u32>,
    /// The root window, in root coordinates (0,0 origin).
    screen: Rect,
}

impl X11Windows {
    pub fn connect() -> Result<Self> {
        let (connection, screen) =
            x11rb::connect(None).context("connecting to the X server from $DISPLAY")?;
        let root_info = &connection.setup().roots[screen];
        let root = root_info.root;
        let screen_rect = Rect::new(
            0,
            0,
            u32::from(root_info.width_in_pixels),
            u32::from(root_info.height_in_pixels),
        );

        let mut excluded_types = Vec::new();
        for name in [
            "_NET_WM_WINDOW_TYPE_DOCK",
            "_NET_WM_WINDOW_TYPE_DESKTOP",
            "_NET_WM_WINDOW_TYPE_MENU",
            "_NET_WM_WINDOW_TYPE_DROPDOWN_MENU",
            "_NET_WM_WINDOW_TYPE_POPUP_MENU",
            "_NET_WM_WINDOW_TYPE_TOOLTIP",
            "_NET_WM_WINDOW_TYPE_NOTIFICATION",
            "_NET_WM_WINDOW_TYPE_SPLASH",
        ] {
            if let Ok(atom) = atom(&connection, name) {
                excluded_types.push(atom);
            }
        }
        let dock_type = atom(&connection, "_NET_WM_WINDOW_TYPE_DOCK").ok();

        Ok(Self {
            connection,
            root,
            excluded_types,
            dock_type,
            screen: screen_rect,
        })
    }

    fn root(&self) -> Window {
        self.root
    }

    /// Windows from `_NET_CLIENT_LIST`, most recently focused last.
    ///
    /// Without EWMH (bare Xvfb, twm) the list is empty: window mode then has
    /// nothing to pick from, and the caller reports it.
    fn client_list(&self) -> Result<Vec<Window>> {
        let Some(list) = self.ewmh_property("_NET_CLIENT_LIST")? else {
            return Ok(Vec::new());
        };

        Ok(list)
    }

    fn ewmh_property(&self, name: &str) -> Result<Option<Vec<u32>>> {
        let property = atom(&self.connection, name)?;
        let reply = self
            .connection
            .get_property(
                false,
                self.root,
                property,
                AtomEnum::WINDOW,
                0,
                u32::MAX / 4,
            )?
            .reply()?;

        Ok(reply.value32().map(|values| values.collect()))
    }

    fn frame_extents(&self, window: Window) -> FrameExtents {
        let Ok(property) = atom(&self.connection, "_NET_FRAME_EXTENTS") else {
            return FrameExtents::default();
        };

        let Ok(cookie) =
            self.connection
                .get_property(false, window, property, AtomEnum::CARDINAL, 0, 4)
        else {
            return FrameExtents::default();
        };

        let Ok(reply) = cookie.reply() else {
            return FrameExtents::default();
        };

        let values: Vec<u32> = reply
            .value32()
            .map(|values| values.collect())
            .unwrap_or_default();
        if values.len() != 4 {
            return FrameExtents::default();
        }

        FrameExtents {
            left: values[0],
            right: values[1],
            top: values[2],
            bottom: values[3],
        }
    }

    fn window_types(&self, window: Window) -> Vec<u32> {
        let Ok(property) = atom(&self.connection, "_NET_WM_WINDOW_TYPE") else {
            return Vec::new();
        };
        let Ok(cookie) =
            self.connection
                .get_property(false, window, property, AtomEnum::ATOM, 0, 32)
        else {
            return Vec::new();
        };
        let Ok(reply) = cookie.reply() else {
            return Vec::new();
        };

        reply
            .value32()
            .map(|values| values.collect())
            .unwrap_or_default()
    }

    fn type_is_excluded(&self, types: &[u32]) -> bool {
        types
            .iter()
            .any(|value| self.excluded_types.contains(value))
    }

    fn title(&self, window: Window) -> String {
        if let Ok(Some(text)) = self.text_property(window, "_NET_WM_NAME") {
            if !text.is_empty() {
                return text;
            }
        }
        self.text_property(window, "WM_NAME")
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    fn text_property(&self, window: Window, name: &str) -> Result<Option<String>> {
        let property = atom(&self.connection, name)?;
        let utf8 = atom(&self.connection, "UTF8_STRING")?;

        // Ask for any type: some toolkits set WM_NAME as STRING and
        // _NET_WM_NAME as UTF8_STRING, and the request type is only a hint.
        let reply = self
            .connection
            .get_property(false, window, property, AtomEnum::ANY, 0, 1024)?
            .reply()?;

        if reply.type_ != utf8 && reply.type_ != u32::from(AtomEnum::STRING) {
            return Ok(None);
        }

        let bytes: Vec<u8> = reply.value;
        Ok(Some(
            String::from_utf8_lossy(&bytes)
                .trim_end_matches('\0')
                .to_owned(),
        ))
    }

    fn class(&self, window: Window) -> String {
        let Ok(cookie) = self.connection.get_property(
            false,
            window,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            0,
            256,
        ) else {
            return String::new();
        };
        let Ok(reply) = cookie.reply() else {
            return String::new();
        };

        // WM_CLASS is "instance\0class\0".
        let parts: Vec<&[u8]> = reply.value.split(|byte| *byte == 0).collect();
        parts
            .get(1)
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .unwrap_or_default()
    }

    fn rect(&self, window: Window, size: (u32, u32)) -> Option<Rect> {
        let reply = self
            .connection
            .translate_coordinates(window, self.root(), 0, 0)
            .ok()?
            .reply()
            .ok()?;

        let inner = Rect::new(
            i32::from(reply.dst_x),
            i32::from(reply.dst_y),
            size.0,
            size.1,
        );
        Some(outer_rect(inner, self.frame_extents(window)))
    }
}

impl WindowProvider for X11Windows {
    fn windows(&self) -> Result<Vec<WindowInfo>> {
        let mut capturables: Vec<(Window, Rect)> = Vec::new();
        let mut docks: Vec<Rect> = Vec::new();

        for window in self.client_list()? {
            let attributes = match self.connection.get_window_attributes(window) {
                Ok(cookie) => match cookie.reply() {
                    Ok(attributes) => attributes,
                    Err(_) => continue,
                },
                Err(_) => continue,
            };

            let geometry = match self.connection.get_geometry(window) {
                Ok(cookie) => match cookie.reply() {
                    Ok(geometry) => geometry,
                    Err(_) => continue,
                },
                Err(_) => continue,
            };

            let size = (u32::from(geometry.width), u32::from(geometry.height));
            let visible = attributes.map_state == MapState::VIEWABLE
                && !attributes.override_redirect
                && size.0 > 0
                && size.1 > 0;
            if !visible {
                continue;
            }

            let types = self.window_types(window);
            let Some(rect) = self
                .rect(window, size)
                .and_then(|rect| clip_to_screen(rect, self.screen))
            else {
                continue;
            };

            if self.dock_type.is_some_and(|dock| types.contains(&dock)) {
                docks.push(rect);
                continue;
            }

            if !is_capturable(
                self.type_is_excluded(&types),
                attributes.map_state,
                attributes.override_redirect,
                size,
            ) {
                continue;
            }

            capturables.push((window, rect));
        }

        let mut result = Vec::new();
        for (window, rect) in capturables {
            let rect = exclude_docks(rect, &docks);
            if rect.width == 0 || rect.height == 0 {
                continue;
            }

            result.push(WindowInfo {
                title: self.title(window),
                class: self.class(window),
                rect,
            });
        }

        Ok(result)
    }
}

fn atom(connection: &RustConnection, name: &str) -> Result<u32> {
    Ok(connection
        .intern_atom(false, name.as_bytes())?
        .reply()?
        .atom)
}

/// Whether a window class looks like our own process, so the overlay never
/// selects itself.
pub fn is_own_class(class: &str) -> bool {
    let class = class.to_ascii_lowercase();
    class.contains("snip-tux") || class.contains("sniptux") || class.contains("snip_tux")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_extents_grow_the_client_rectangle() {
        let inner = Rect::new(100, 200, 800, 600);
        let extents = FrameExtents {
            left: 1,
            right: 1,
            top: 28,
            bottom: 2,
        };

        assert_eq!(outer_rect(inner, extents), Rect::new(99, 172, 802, 630));
    }

    #[test]
    fn no_frame_extents_is_the_client_rectangle() {
        let inner = Rect::new(10, 20, 30, 40);
        assert_eq!(outer_rect(inner, FrameExtents::default()), inner);
    }

    #[test]
    fn only_viewable_managed_windows_are_capturable() {
        assert!(is_capturable(false, MapState::VIEWABLE, false, (800, 600)));
        assert!(!is_capturable(false, MapState::UNMAPPED, false, (800, 600)));
        assert!(!is_capturable(false, MapState::VIEWABLE, true, (800, 600)));
        assert!(!is_capturable(false, MapState::VIEWABLE, false, (0, 600)));
        assert!(!is_capturable(true, MapState::VIEWABLE, false, (800, 600)));
    }

    #[test]
    fn our_own_class_is_recognised() {
        assert!(is_own_class("snip-tux"));
        assert!(is_own_class("SnipTux"));
        assert!(is_own_class("snip_tux"));
        assert!(!is_own_class("firefox"));
    }

    #[test]
    fn a_top_panel_is_cropped_from_a_window_under_it() {
        // Measured on XFCE: panel at the top of the right monitor, Firefox
        // partially under it and larger than the screen.
        let window = Rect::new(1894, 7, 1972, 1102);
        let panel = Rect::new(1920, 0, 1920, 30);

        let clipped = clip_to_screen(window, Rect::new(0, 0, 3840, 1080)).expect("visible");
        assert_eq!(clipped, Rect::new(1894, 7, 1946, 1073));
        assert_eq!(
            exclude_docks(clipped, &[panel]),
            Rect::new(1894, 30, 1946, 1050)
        );
    }

    #[test]
    fn a_bottom_panel_is_cropped_from_a_window_above_it() {
        let window = Rect::new(100, 100, 800, 600);
        let panel = Rect::new(100, 670, 800, 50);
        assert_eq!(
            exclude_docks(window, &[panel]),
            Rect::new(100, 100, 800, 570)
        );
    }

    #[test]
    fn a_small_floating_dock_does_not_cut_a_whole_edge() {
        let window = Rect::new(100, 100, 800, 600);
        let dock = Rect::new(100, 80, 40, 40);
        assert_eq!(exclude_docks(window, &[dock]), window);
    }
}
