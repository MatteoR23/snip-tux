//! X11 placement for the selection canvas.
//!
//! The canvas is one undecorated window covering the virtual desktop. It is
//! made override-redirect and configured directly through X11 because GTK4
//! cannot position a toplevel, and because `present()` clamps a window to the
//! workarea of one monitor (measured on XFCE in Phase 0, see
//! `docs/architecture.md`).
//!
//! When the X connection is unavailable the canvas still opens: without forced
//! geometry the window manager decides the size, which is worse but not fatal.

use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use gtk4::prelude::*;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt as _, InputFocus, StackMode,
};
use x11rb::rust_connection::RustConnection;

use super::Placement;
use crate::display::Rect;

/// X11 host for the canvas.
pub struct X11Placement {
    connection: Option<Rc<RustConnection>>,
    root: u32,
}

impl X11Placement {
    /// Connect to the display. A failure is logged and the canvas still opens.
    pub fn connect() -> Self {
        match x11rb::connect(None) {
            Ok((connection, screen)) => {
                let root = connection.setup().roots[screen].root;
                Self {
                    connection: Some(Rc::new(connection)),
                    root,
                }
            }
            Err(error) => {
                tracing::warn!("no X connection for placement: {error}");
                Self {
                    connection: None,
                    root: 0,
                }
            }
        }
    }
}

impl Placement for X11Placement {
    fn pointer(&self) -> Option<(i32, i32)> {
        let connection = self.connection.as_ref()?;
        connection
            .query_pointer(self.root)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|reply| (i32::from(reply.root_x), i32::from(reply.root_y)))
    }

    fn attach(&self, window: &gtk4::Window, bounds: Rect) {
        let Some(connection) = self.connection.clone() else {
            return;
        };

        let width = bounds.width as i32;
        let height = bounds.height as i32;

        window.connect_realize({
            let connection = Rc::clone(&connection);
            move |window| {
                let Some(xid) = xid_of(window) else {
                    tracing::warn!("the canvas window has no X11 surface after realize");
                    return;
                };

                if let Err(error) = make_override_redirect(&connection, xid) {
                    tracing::warn!("could not make the canvas override-redirect: {error}");
                }

                force_geometry(&connection, xid, width, height);
            }
        });

        window.connect_map({
            let connection = connection.clone();
            move |window| {
                // Once immediately, for the first frame, and once after GTK and
                // the window manager have had their say.
                let early = window.clone();
                let early_connection = Rc::clone(&connection);
                glib::timeout_add_local_once(Duration::from_millis(50), move || {
                    if let Some(xid) = xid_of(&early) {
                        force_geometry(&early_connection, xid, width, height);
                    }
                });

                let late = window.clone();
                let late_connection = Rc::clone(&connection);
                glib::timeout_add_local_once(Duration::from_millis(300), move || {
                    if let Some(xid) = xid_of(&late) {
                        force_geometry(&late_connection, xid, width, height);
                    }
                });
            }
        });
    }

    fn name(&self) -> &'static str {
        "x11"
    }
}

fn make_override_redirect(connection: &RustConnection, xid: u32) -> Result<()> {
    connection
        .change_window_attributes(xid, &ChangeWindowAttributesAux::new().override_redirect(1))
        .context("setting override-redirect")?;
    connection
        .set_input_focus(InputFocus::PARENT, xid, 0u32)
        .context("focusing the canvas without the window manager")?;
    connection.flush()?;
    Ok(())
}

/// The X11 window id behind a GTK window.
fn xid_of(window: &gtk4::Window) -> Option<u32> {
    let surface = window.surface()?;
    let x11_surface = surface.downcast_ref::<gdk4_x11::X11Surface>()?;
    // gdk4-x11 exposes the id as u64; the X11 protocol uses u32.
    Some(x11_surface.xid() as u32)
}

/// Place the canvas over the whole virtual desktop and keep it on top.
fn force_geometry(connection: &RustConnection, xid: u32, width: i32, height: i32) {
    let result: Result<(), x11rb::errors::ConnectionError> = (|| {
        connection.configure_window(
            xid,
            &ConfigureWindowAux::new()
                .x(0)
                .y(0)
                .width(width as u32)
                .height(height as u32)
                .stack_mode(StackMode::ABOVE),
        )?;
        connection.flush()?;
        Ok(())
    })();

    if let Err(error) = result {
        tracing::warn!("could not size the canvas: {error}");
    }
}
