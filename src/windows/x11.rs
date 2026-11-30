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
}

impl X11Windows {
    pub fn connect() -> Result<Self> {
        let (connection, screen) =
            x11rb::connect(None).context("connecting to the X server from $DISPLAY")?;
        let root = connection.setup().roots[screen].root;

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

        Ok(Self {
            connection,
            root,
            excluded_types,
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

    fn type_is_excluded(&self, window: Window) -> bool {
        let Ok(property) = atom(&self.connection, "_NET_WM_WINDOW_TYPE") else {
            return false;
        };
        let Ok(cookie) =
            self.connection
                .get_property(false, window, property, AtomEnum::ATOM, 0, 32)
        else {
            return false;
        };
        let Ok(reply) = cookie.reply() else {
            return false;
        };

        reply
            .value32()
            .map(|values| {
                values
                    .into_iter()
                    .any(|value| self.excluded_types.contains(&value))
            })
            .unwrap_or(false)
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

    fn windows_at(&self, point: (i32, i32)) -> Result<Vec<WindowInfo>> {
        let windows = self.windows()?;
        Ok(windows
            .into_iter()
            .filter(|window| window.rect.contains(point))
            .collect())
    }
}

impl WindowProvider for X11Windows {
    fn windows(&self) -> Result<Vec<WindowInfo>> {
        let mut result = Vec::new();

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
            if !is_capturable(
                self.type_is_excluded(window),
                attributes.map_state,
                attributes.override_redirect,
                size,
            ) {
                continue;
            }

            let Some(rect) = self.rect(window, size) else {
                continue;
            };

            result.push(WindowInfo {
                title: self.title(window),
                class: self.class(window),
                rect,
            });
        }

        Ok(result)
    }
}

/// The topmost window under `point`, if any.
pub fn window_at(provider: &X11Windows, point: (i32, i32)) -> Result<Option<WindowInfo>> {
    // `_NET_CLIENT_LIST` is bottom-to-top in practice on the tested window
    // managers; the last match is the visible one.
    Ok(provider.windows_at(point)?.pop())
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
    class.contains("snip-tux") || class.contains("sniptux")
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
        assert!(!is_own_class("firefox"));
    }
}
