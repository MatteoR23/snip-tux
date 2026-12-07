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

use std::cell::{Cell, RefCell};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use gtk4::prelude::*;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt as _, GrabMode, InputFocus,
    ModMask, StackMode,
};
use x11rb::rust_connection::RustConnection;

use super::Placement;
use crate::display::Rect;

/// The callback the canvas registers for the backend-level Escape.
type CancelSlot = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

/// X11 host for the canvas.
pub struct X11Placement {
    connection: Option<Rc<RustConnection>>,
    root: u32,
    cancel: CancelSlot,
    source: RefCell<Option<glib::SourceId>>,
    _fd: RefCell<Option<OwnedFd>>,
    escape: Cell<Option<u8>>,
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
                    cancel: Rc::new(RefCell::new(None)),
                    source: RefCell::new(None),
                    _fd: RefCell::new(None),
                    escape: Cell::new(None),
                }
            }
            Err(error) => {
                tracing::warn!("no X connection for placement: {error}");
                Self {
                    connection: None,
                    root: 0,
                    cancel: Rc::new(RefCell::new(None)),
                    source: RefCell::new(None),
                    _fd: RefCell::new(None),
                    escape: Cell::new(None),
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

        self.install_grab(&connection);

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
                // The window manager does not focus an override-redirect
                // window; force it for the pointer and the GTK path. Escape is
                // handled by the root grab, independently of the focus.
                //
                // Once immediately, for the first frame, and once after GTK and
                // the window manager have had their say.
                let early = window.clone();
                let early_connection = Rc::clone(&connection);
                glib::timeout_add_local_once(Duration::from_millis(50), move || {
                    if let Some(xid) = xid_of(&early) {
                        force_geometry(&early_connection, xid, width, height);
                        focus(&early_connection, xid);
                    }
                });

                let late = window.clone();
                let late_connection = Rc::clone(&connection);
                glib::timeout_add_local_once(Duration::from_millis(300), move || {
                    if let Some(xid) = xid_of(&late) {
                        force_geometry(&late_connection, xid, width, height);
                        focus(&late_connection, xid);
                    }
                });
            }
        });
    }

    fn set_cancel(&self, cancel: Rc<dyn Fn()>) {
        *self.cancel.borrow_mut() = Some(cancel);
    }

    fn name(&self) -> &'static str {
        "x11"
    }
}

impl X11Placement {
    /// Grab Escape on the root and report it on our own connection.
    ///
    /// A keyboard grab on this connection would take the keys away from GDK;
    /// a passive key grab only takes Escape, and the event loop below turns it
    /// into a cancel. This works even when the window manager does not focus
    /// the override-redirect canvas.
    fn install_grab(&self, connection: &Rc<RustConnection>) {
        if self.source.borrow().is_some() {
            return;
        }
        let Some(keycode) = escape_keycode(connection) else {
            tracing::warn!("cannot map Escape to a keycode");
            return;
        };
        match connection.grab_key(
            false,
            self.root,
            ModMask::ANY,
            keycode,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
        ) {
            Ok(cookie) => {
                if let Err(error) = cookie.check() {
                    tracing::debug!("cannot grab Escape for the overlay: {error}");
                    return;
                }
            }
            Err(error) => {
                tracing::debug!("cannot grab Escape for the overlay: {error}");
                return;
            }
        }
        self.escape.set(Some(keycode));

        let Ok(fd) = connection.stream().as_fd().try_clone_to_owned() else {
            let _ = connection.ungrab_key(keycode, self.root, ModMask::ANY);
            return;
        };
        let raw = fd.as_raw_fd();
        let cancel = Rc::clone(&self.cancel);
        let source = glib::unix_fd_add_local(raw, glib::IOCondition::IN, {
            let connection = Rc::clone(connection);
            move |_, _| {
                let mut pressed = false;
                while let Ok(Some(event)) = connection.poll_for_event() {
                    if matches!(event, x11rb::protocol::Event::KeyPress(_)) {
                        pressed = true;
                    }
                }
                if pressed {
                    if let Some(cancel) = cancel.borrow().clone() {
                        cancel();
                    }
                }
                glib::ControlFlow::Continue
            }
        });
        *self.source.borrow_mut() = Some(source);
        *self._fd.borrow_mut() = Some(fd);
    }
}

impl Drop for X11Placement {
    fn drop(&mut self) {
        if let Some(source) = self.source.borrow_mut().take() {
            source.remove();
        }
        if let Some(keycode) = self.escape.get() {
            if let Some(connection) = &self.connection {
                let _ = connection.ungrab_key(keycode, self.root, ModMask::ANY);
                let _ = connection.flush();
            }
        }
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

/// Give the overlay the input focus even though it is not managed.
fn focus(connection: &RustConnection, xid: u32) {
    let _ = connection.set_input_focus(InputFocus::PARENT, xid, x11rb::CURRENT_TIME);
    let _ = connection.flush();
}

/// The keycode that produces Escape on the current layout.
fn escape_keycode(connection: &RustConnection) -> Option<u8> {
    let setup = connection.setup();
    let count = setup
        .max_keycode
        .saturating_sub(setup.min_keycode)
        .saturating_add(1);
    let mapping = connection
        .get_keyboard_mapping(setup.min_keycode, count)
        .ok()?
        .reply()
        .ok()?;
    let per_keycode = usize::from(mapping.keysyms_per_keycode.max(1));
    let index = mapping
        .keysyms
        .chunks(per_keycode)
        .position(|chunk| chunk.contains(&0xff1b))?;
    u8::try_from(index)
        .ok()
        .map(|offset| setup.min_keycode + offset)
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
