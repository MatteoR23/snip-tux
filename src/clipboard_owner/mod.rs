//! Clipboard owner for the GTK-free supervisor.
//!
//! When no clipboard manager is running, the supervisor keeps the last capture
//! alive by owning the X11 `CLIPBOARD` selection and answering `TARGETS`,
//! `TIMESTAMP` and `image/png`. Large images use the `INCR` protocol, so a
//! screenshot of any size can be transferred.
//!
//! This module must not touch GTK or GDK: `gdk_display_open()` refuses to run
//! before `gtk_init()` (checked on GTK 4.18), and initializing GTK is exactly
//! what the supervisor exists to avoid.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use glib::variant::ToVariant;

use crate::resident::BUS_NAME;

const PATH: &str = "/Clipboard";
const INTERFACE: &str = "io.github.MatteoR23.snip_tux.Clipboard";
const ERROR: &str = "io.github.MatteoR23.snip_tux.Clipboard.Error";

/// The exported interface. `OfferImage` takes the path of a private, 0600 PNG
/// file: D-Bus would otherwise buffer and copy the whole image, doubling the
/// peak memory of a 4K screenshot. The caller deletes the file after the call.
const XML: &str = r#"<node>
  <interface name="io.github.MatteoR23.snip_tux.Clipboard">
    <method name="OfferImage">
      <arg name="path" type="s" direction="in"/>
      <arg name="stored" type="b" direction="out"/>
    </method>
  </interface>
</node>"#;

#[cfg(feature = "x11")]
mod x11 {
    use std::os::fd::{AsFd, OwnedFd};
    use std::rc::Rc;

    use anyhow::{Context, Result, bail};
    use x11rb::connection::Connection as _;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{
        Atom, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask, PropMode,
        Property, PropertyNotifyEvent, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
        SelectionRequestEvent, Window, WindowClass, send_event,
    };
    use x11rb::rust_connection::RustConnection;

    /// Conservative upper bound on one `ChangeProperty` payload. The X server's
    /// minimum is 4096 four-byte units; 128 KiB is under every real server's
    /// limit and keeps the chunk count small.
    const MAX_CHUNK: usize = 128 * 1024;

    struct Atoms {
        clipboard: Atom,
        targets: Atom,
        timestamp: Atom,
        incr: Atom,
        atom: Atom,
        integer: Atom,
        image_png: Atom,
        clipboard_manager: Atom,
    }

    impl Atoms {
        fn new(connection: &RustConnection) -> Result<Self> {
            let intern = |name: &[u8]| -> Result<Atom> {
                Ok(connection
                    .intern_atom(false, name)
                    .context("interning an atom")?
                    .reply()
                    .context("waiting for InternAtom")?
                    .atom)
            };
            Ok(Self {
                clipboard: intern(b"CLIPBOARD")?,
                targets: intern(b"TARGETS")?,
                timestamp: intern(b"TIMESTAMP")?,
                incr: intern(b"INCR")?,
                atom: intern(b"ATOM")?,
                integer: intern(b"INTEGER")?,
                image_png: intern(b"image/png")?,
                clipboard_manager: intern(b"CLIPBOARD_MANAGER")?,
            })
        }
    }

    /// One transfer in progress. `offset` is how much of `data` was already
    /// sent; the requestor drives it by deleting the property after each chunk.
    struct Incr {
        requestor: Window,
        property: Atom,
        offset: usize,
        data: Rc<Vec<u8>>,
    }

    pub struct Owner {
        connection: RustConnection,
        window: Window,
        atoms: Atoms,
        png: Option<Rc<Vec<u8>>>,
        incr: Option<Incr>,
    }

    impl Owner {
        pub fn connect() -> Result<Self> {
            let (connection, screen) =
                x11rb::connect(None).context("connecting to the X server for the clipboard")?;
            let root = connection.setup().roots[screen].root;
            let atoms = Atoms::new(&connection)?;

            let window = connection
                .generate_id()
                .context("reserving the clipboard owner window")?;
            x11rb::protocol::xproto::create_window(
                &connection,
                0,
                window,
                root,
                -1,
                -1,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                x11rb::COPY_FROM_PARENT,
                &CreateWindowAux::new(),
            )
            .context("creating the clipboard owner window")?;
            connection
                .flush()
                .context("flushing the clipboard owner setup")?;

            Ok(Self {
                connection,
                window,
                atoms,
                png: None,
                incr: None,
            })
        }

        pub fn fd(&self) -> Result<OwnedFd> {
            self.connection
                .stream()
                .as_fd()
                .try_clone_to_owned()
                .context("cloning the X connection descriptor")
        }

        /// Take the selection with `image/png`.
        pub(super) fn offer(&mut self, png: Vec<u8>) -> Result<()> {
            if png.is_empty() {
                bail!("nothing to offer: the image is empty");
            }
            let manager = self
                .connection
                .get_selection_owner(self.atoms.clipboard_manager)
                .context("checking for a clipboard manager")?
                .reply()
                .context("reading CLIPBOARD_MANAGER")?
                .owner;
            if manager != x11rb::NONE {
                bail!("a clipboard manager is running: it takes the handoff");
            }

            self.connection
                .set_selection_owner(self.window, self.atoms.clipboard, x11rb::CURRENT_TIME)
                .context("claiming the clipboard selection")?;
            self.connection
                .flush()
                .context("flushing the selection claim")?;

            let owner = self
                .connection
                .get_selection_owner(self.atoms.clipboard)
                .context("verifying the selection claim")?
                .reply()
                .context("reading the CLIPBOARD owner")?
                .owner;
            if owner != self.window {
                bail!("the X server did not accept the selection");
            }

            self.png = Some(Rc::new(png));
            self.incr = None;
            Ok(())
        }

        /// Drain the X queue. Returns false when the connection is gone, so the
        /// GLib source can stop itself instead of spinning on a dead socket.
        pub fn dispatch(&mut self) -> bool {
            loop {
                match self.connection.poll_for_event() {
                    Ok(Some(event)) => self.handle(event),
                    Ok(None) => break,
                    Err(error) => {
                        tracing::warn!("the X connection reported an error: {error}");
                        return false;
                    }
                }
            }
            let _ = self.connection.flush();
            true
        }

        fn handle(&mut self, event: Event) {
            match event {
                Event::SelectionRequest(request) => {
                    if let Err(error) = self.serve(&request) {
                        tracing::warn!("cannot serve a clipboard request: {error:#}");
                        let _ = self.notify(&request, x11rb::NONE);
                    }
                }
                Event::SelectionClear(clear) => {
                    if clear.selection == self.atoms.clipboard {
                        self.png = None;
                        self.incr = None;
                    }
                }
                Event::PropertyNotify(property) => {
                    if let Err(error) = self.chunk(&property) {
                        tracing::warn!("cannot continue the clipboard transfer: {error:#}");
                        self.incr = None;
                    }
                }
                _ => {}
            }
        }

        fn serve(&mut self, request: &SelectionRequestEvent) -> Result<()> {
            let property = if request.property == x11rb::NONE {
                request.target
            } else {
                request.property
            };

            if request.target == self.atoms.targets {
                let values = [
                    self.atoms.targets,
                    self.atoms.timestamp,
                    self.atoms.image_png,
                ];
                let mut data = Vec::with_capacity(values.len() * 4);
                for value in values {
                    data.extend_from_slice(&value.to_ne_bytes());
                }
                self.connection.change_property(
                    PropMode::REPLACE,
                    request.requestor,
                    property,
                    self.atoms.atom,
                    32,
                    values.len() as u32,
                    &data,
                )?;
            } else if request.target == self.atoms.timestamp {
                self.connection.change_property(
                    PropMode::REPLACE,
                    request.requestor,
                    property,
                    self.atoms.integer,
                    32,
                    1,
                    &x11rb::CURRENT_TIME.to_ne_bytes(),
                )?;
            } else if request.target == self.atoms.image_png {
                let Some(png) = self.png.clone() else {
                    bail!("no image is held");
                };
                if png.len() <= MAX_CHUNK {
                    self.connection.change_property(
                        PropMode::REPLACE,
                        request.requestor,
                        property,
                        self.atoms.image_png,
                        8,
                        png.len() as u32,
                        png.as_slice(),
                    )?;
                } else {
                    self.connection.change_property(
                        PropMode::REPLACE,
                        request.requestor,
                        property,
                        self.atoms.incr,
                        32,
                        1,
                        &(png.len() as u32).to_ne_bytes(),
                    )?;
                    self.connection.change_window_attributes(
                        request.requestor,
                        &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
                    )?;
                    self.incr = Some(Incr {
                        requestor: request.requestor,
                        property,
                        offset: 0,
                        data: png,
                    });
                }
            } else {
                return self.notify(request, x11rb::NONE);
            }

            self.notify(request, property)
        }

        fn notify(&self, request: &SelectionRequestEvent, property: Atom) -> Result<()> {
            let event = SelectionNotifyEvent {
                response_type: SELECTION_NOTIFY_EVENT,
                sequence: 0,
                time: request.time,
                requestor: request.requestor,
                selection: request.selection,
                target: request.target,
                property,
            };
            send_event(
                &self.connection,
                false,
                request.requestor,
                EventMask::NO_EVENT,
                event,
            )
            .context("sending SelectionNotify")?;
            Ok(())
        }

        /// Push the next INCR chunk after the requestor deleted the property.
        fn chunk(&mut self, event: &PropertyNotifyEvent) -> Result<()> {
            let mut transfer = match self.incr.take() {
                Some(transfer) => transfer,
                None => return Ok(()),
            };
            if event.window != transfer.requestor
                || event.atom != transfer.property
                || event.state != Property::DELETE
            {
                self.incr = Some(transfer);
                return Ok(());
            }

            if transfer.offset >= transfer.data.len() {
                // The last chunk was consumed: the empty property ends the
                // transfer and there is nothing left to send.
                self.connection.change_property(
                    PropMode::REPLACE,
                    transfer.requestor,
                    transfer.property,
                    self.atoms.image_png,
                    8,
                    0,
                    &[],
                )?;
                return Ok(());
            }

            let end = (transfer.offset + MAX_CHUNK).min(transfer.data.len());
            let slice = &transfer.data[transfer.offset..end];
            self.connection.change_property(
                PropMode::REPLACE,
                transfer.requestor,
                transfer.property,
                self.atoms.image_png,
                8,
                slice.len() as u32,
                slice,
            )?;
            transfer.offset = end;
            self.incr = Some(transfer);
            Ok(())
        }
    }

    impl Drop for Owner {
        fn drop(&mut self) {
            let _ = self.connection.destroy_window(self.window);
            let _ = self.connection.flush();
        }
    }
}

#[cfg(not(feature = "x11"))]
mod x11 {
    use std::os::fd::OwnedFd;

    use anyhow::{Result, bail};

    pub struct Owner;

    impl Owner {
        pub fn connect() -> Result<Self> {
            bail!("the clipboard owner needs the X11 backend")
        }

        pub fn fd(&self) -> Result<OwnedFd> {
            bail!("the clipboard owner needs the X11 backend")
        }

        pub fn offer(&mut self, _png: Vec<u8>) -> Result<()> {
            bail!("the clipboard owner needs the X11 backend")
        }

        pub fn dispatch(&mut self) -> bool {
            false
        }
    }
}

#[cfg(feature = "wayland")]
mod wayland;

use std::os::fd::OwnedFd;

/// The selection owner for the current session.
enum BackendOwner {
    X11(Box<x11::Owner>),
    #[cfg(feature = "wayland")]
    Wayland(Box<wayland::Owner>),
}

impl BackendOwner {
    fn connect() -> Result<Self> {
        if crate::capture::is_wayland_session() {
            #[cfg(feature = "wayland")]
            {
                return Ok(Self::Wayland(Box::new(wayland::Owner::connect()?)));
            }
            #[cfg(not(feature = "wayland"))]
            bail!("this build has no Wayland clipboard owner");
        }
        Ok(Self::X11(Box::new(x11::Owner::connect()?)))
    }

    fn fd(&self) -> Result<OwnedFd> {
        match self {
            Self::X11(owner) => owner.fd(),
            #[cfg(feature = "wayland")]
            Self::Wayland(owner) => owner.fd(),
        }
    }

    fn offer_path(&mut self, path: &str) -> Result<()> {
        let png = read_handoff(path)?;
        match self {
            Self::X11(owner) => owner.offer(png),
            #[cfg(feature = "wayland")]
            Self::Wayland(owner) => owner.offer(png),
        }
    }

    fn dispatch(&mut self) -> bool {
        match self {
            Self::X11(owner) => owner.dispatch(),
            #[cfg(feature = "wayland")]
            Self::Wayland(owner) => owner.dispatch(),
        }
    }
}

/// Read the 0600 handoff file, refusing anything a screenshot cannot be.
fn read_handoff(path: &str) -> Result<Vec<u8>> {
    let path = std::path::Path::new(path);
    let metadata =
        std::fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
    if !metadata.is_file() {
        bail!("the handoff is not a regular file");
    }
    if metadata.len() == 0 {
        bail!("nothing to offer: the handoff is empty");
    }
    const MAX_HANDOFF: u64 = 512 * 1024 * 1024;
    if metadata.len() > MAX_HANDOFF {
        bail!("the handoff is too large");
    }
    std::fs::read(path).with_context(|| format!("reading {}", path.display()))
}

/// A live D-Bus object. Dropping it unregisters the method and stops the X
/// source.
pub struct Service {
    connection: gio::DBusConnection,
    registration: Option<gio::RegistrationId>,
    /// The interface description must outlive its registration.
    _interface: gio::DBusInterfaceInfo,
    source: Option<glib::SourceId>,
    /// The descriptor the source watches must outlive the source itself.
    _fd: Option<std::os::fd::OwnedFd>,
}

/// Export `/Clipboard` and start serving selection requests.
pub fn install(connection: &gio::DBusConnection) -> Result<Service> {
    let owner = Rc::new(RefCell::new(BackendOwner::connect()?));
    let fd = owner.borrow().fd()?;
    let source = {
        let raw = {
            use std::os::fd::AsRawFd;
            fd.as_raw_fd()
        };
        let owner = Rc::clone(&owner);
        glib::unix_fd_add_local(raw, glib::IOCondition::IN, move |_, _| {
            if owner.borrow_mut().dispatch() {
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        })
    };

    let node = gio::DBusNodeInfo::for_xml(XML).context("parsing the clipboard interface")?;
    let interface = node
        .lookup_interface(INTERFACE)
        .context("the clipboard node lost its interface")?;

    let registration = connection
        .register_object(PATH, &interface)
        .method_call(
            move |_conn, _sender, _path, _iface, method, params, invocation| {
                if method != "OfferImage" {
                    invocation.return_value(None);
                    return;
                }
                let Some((path,)) = params.get::<(String,)>() else {
                    invocation.return_dbus_error(
                        "org.freedesktop.DBus.Error.InvalidArgs",
                        "expected (s)",
                    );
                    return;
                };
                match owner.borrow_mut().offer_path(&path) {
                    Ok(()) => {
                        // D-Bus out arguments are always a tuple.
                        let reply = glib::Variant::tuple_from_iter([true.to_variant()]);
                        invocation.return_value(Some(&reply));
                    }
                    Err(error) => invocation.return_dbus_error(ERROR, &format!("{error:#}")),
                }
            },
        )
        .build()
        .context("exporting the clipboard object")?;

    Ok(Service {
        connection: connection.clone(),
        registration: Some(registration),
        _interface: interface,
        source: Some(source),
        _fd: Some(fd),
    })
}

impl Drop for Service {
    fn drop(&mut self) {
        if let Some(source) = self.source.take() {
            source.remove();
        }
        if let Some(registration) = self.registration.take() {
            let _ = self.connection.unregister_object(registration);
        }
    }
}

/// Start the supervisor when the user consented and no instance is up.
///
/// Called before the capture so the supervisor is warm by the time the image
/// is copied; a missing or slow supervisor only costs the fallback.
pub fn ensure_running(config_path: &Path) {
    let Ok(connection) = session_bus() else {
        return;
    };
    if name_has_owner(&connection) {
        return;
    }
    if let Err(error) = spawn_supervisor(config_path) {
        tracing::warn!("cannot start the clipboard supervisor: {error:#}");
    }
}

/// Hand the encoded PNG to the supervisor and take the selection.
pub fn offer(png: Vec<u8>, config_path: &Path) -> Result<()> {
    let connection = session_bus()?;
    if !name_has_owner(&connection) {
        spawn_supervisor(config_path)?;
        wait_for_owner(&connection, Duration::from_secs(2))?;
    }

    let mut file = handoff_file()?;
    {
        use std::io::Write as _;
        file.write_all(&png)
            .context("writing the clipboard handoff file")?;
    }
    let path = file
        .path()
        .to_str()
        .context("the clipboard handoff path is not UTF-8")?;
    let parameters = glib::Variant::tuple_from_iter([path.to_variant()]);
    let reply = connection
        .call_sync(
            Some(BUS_NAME),
            PATH,
            INTERFACE,
            "OfferImage",
            Some(&parameters),
            None,
            gio::DBusCallFlags::NONE,
            2000,
            gio::Cancellable::NONE,
        )
        .context("offering the image to the clipboard supervisor")?;
    let stored = reply
        .get::<(bool,)>()
        .map(|(stored,)| stored)
        .or_else(|| reply.get::<bool>())
        .unwrap_or(false);
    if !stored {
        bail!("the clipboard supervisor did not store the image");
    }
    Ok(())
}

/// A private 0600 file, preferably on the runtime directory (tmpfs) so the
/// image does not reach the disk. `NamedTempFile` deletes it on drop.
fn handoff_file() -> Result<tempfile::NamedTempFile> {
    use tempfile::Builder;

    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from);
    match runtime {
        Some(directory) if directory.is_dir() => Builder::new()
            .prefix("snip-tux-clipboard-")
            .tempfile_in(directory),
        _ => Builder::new().prefix("snip-tux-clipboard-").tempfile(),
    }
    .context("creating the clipboard handoff file")
}

fn session_bus() -> Result<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .context("connecting to the session bus for the clipboard")
}

fn name_has_owner(connection: &gio::DBusConnection) -> bool {
    let parameters = glib::Variant::tuple_from_iter([BUS_NAME.to_variant()]);
    connection
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            Some(&parameters),
            None,
            gio::DBusCallFlags::NONE,
            500,
            gio::Cancellable::NONE,
        )
        .ok()
        .and_then(|reply| {
            reply
                .get::<(bool,)>()
                .map(|(owned,)| owned)
                .or_else(|| reply.get::<bool>())
        })
        .unwrap_or(false)
}

fn wait_for_owner(connection: &gio::DBusConnection, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if name_has_owner(connection) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    bail!("the clipboard supervisor did not start in time")
}

/// Spawn `--resident` detached, so the supervisor outlives this process and a
/// terminal Ctrl+C does not take it down.
fn spawn_supervisor(config_path: &Path) -> Result<()> {
    use std::process::{Command, Stdio};

    let executable = std::env::current_exe().context("locating the executable")?;
    let mut command = Command::new(executable);
    command
        .arg("--resident")
        .arg("--config")
        .arg(config_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
        .spawn()
        .context("starting the clipboard supervisor")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interface_declares_the_png_offer() {
        assert!(XML.contains("name=\"OfferImage\""));
        assert!(XML.contains("type=\"s\""));
        assert!(XML.contains("type=\"b\""));
        let node = gio::DBusNodeInfo::for_xml(XML).expect("well-formed");
        assert!(node.lookup_interface(INTERFACE).is_some());
    }
}
