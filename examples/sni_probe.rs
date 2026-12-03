//! Headless check for the tray item.
//!
//! Owns `org.kde.StatusNotifierWatcher` on a private session bus, installs the
//! tray and verifies that the registration actually arrives. Run it through
//! `dbus-run-session`:
//!
//! ```text
//! dbus-run-session -- cargo run --example sni_probe
//! ```
//!
//! Prints `PASS` when the watcher receives the item.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use glib::variant::ToVariant;

const WATCHER_XML: &str = r#"<node>
  <interface name="org.kde.StatusNotifierWatcher">
    <method name="RegisterStatusNotifierItem">
      <arg name="service" type="s" direction="in"/>
    </method>
  </interface>
</node>"#;

fn main() -> anyhow::Result<()> {
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")
        .map_err(|_| anyhow::anyhow!("run this under dbus-run-session"))?;

    // A connection of its own: a watcher exported on the same connection as
    // the item cannot serve the registration synchronously.
    let watcher = gio::DBusConnection::for_address_sync(
        &address,
        gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
            | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
        None,
        gio::Cancellable::NONE,
    )?;

    let reply = watcher.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "RequestName",
        Some(&("org.kde.StatusNotifierWatcher", 0u32).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        -1,
        gio::Cancellable::NONE,
    )?;
    let (code,) = reply
        .get::<(u32,)>()
        .ok_or_else(|| anyhow::anyhow!("RequestName returned an unexpected reply"))?;
    if code != 1 {
        anyhow::bail!("RequestName for the fake watcher returned {code}");
    }

    let node = gio::DBusNodeInfo::for_xml(WATCHER_XML)?;
    let interface = node
        .lookup_interface("org.kde.StatusNotifierWatcher")
        .ok_or_else(|| anyhow::anyhow!("the watcher interface did not parse"))?;

    // The unique bus name of the item, taken from the registration call.
    let seen: Rc<std::cell::RefCell<Option<String>>> = Rc::new(std::cell::RefCell::new(None));
    let _registration = {
        let seen = Rc::clone(&seen);
        watcher
            .register_object("/StatusNotifierWatcher", &interface)
            .method_call(
                move |_conn, sender, _path, _iface, _method, params, invocation| {
                    if let Some((service,)) = params.get::<(String,)>() {
                        println!("registered: {service}");
                        *seen.borrow_mut() = sender.map(str::to_owned);
                    }
                    invocation.return_value(None);
                },
            )
            .build()?
    };

    let main_loop = glib::MainLoop::new(None, false);
    let menu_ok = Rc::new(Cell::new(false));
    let layout_requested = Rc::new(Cell::new(false));

    // Installing inside the loop keeps the main context owned, which the
    // asynchronous D-Bus calls require.
    {
        let main_loop = main_loop.clone();
        let seen = Rc::clone(&seen);
        let menu_ok = Rc::clone(&menu_ok);
        let layout_requested = Rc::clone(&layout_requested);
        let watcher_connection = watcher.clone();
        glib::idle_add_local_once(move || {
            let tray = snip_tux::tray::install(|| println!("capture"), || println!("quit"));
            match tray {
                Ok(tray) => {
                    let poll = {
                        let main_loop = main_loop.clone();
                        let seen = Rc::clone(&seen);
                        let menu_ok = Rc::clone(&menu_ok);
                        let layout_requested = Rc::clone(&layout_requested);
                        let watcher_connection = watcher_connection.clone();
                        move || {
                            if let Some(service) = seen.borrow().clone() {
                                // Read the menu the way a host would, once.
                                if !layout_requested.replace(true) {
                                    request_layout(
                                        &watcher_connection,
                                        &service,
                                        Rc::clone(&menu_ok),
                                    );
                                }
                                if menu_ok.get() {
                                    main_loop.quit();
                                }
                            }
                            glib::ControlFlow::Continue
                        }
                    };
                    glib::timeout_add_local(Duration::from_millis(25), poll);
                    // Leaked on purpose: the item must outlive the loop.
                    std::mem::forget(tray);
                }
                Err(error) => {
                    eprintln!("error: {error:#}");
                    main_loop.quit();
                }
            }
        });
    }

    glib::timeout_add_local_once(Duration::from_secs(5), {
        let main_loop = main_loop.clone();
        move || main_loop.quit()
    });

    main_loop.run();

    if seen.borrow().is_some() && menu_ok.get() {
        println!("PASS");
        Ok(())
    } else {
        anyhow::bail!("the tray item was not reachable: registration or menu missing")
    }
}

/// Ask the item for its menu layout, exactly as a tray host does.
fn request_layout(connection: &gio::DBusConnection, service: &str, menu_ok: Rc<Cell<bool>>) {
    let parameters = glib::Variant::tuple_from_iter([
        0i32.to_variant(),
        (-1i32).to_variant(),
        Vec::<String>::new().to_variant(),
    ]);

    connection.call(
        Some(service),
        "/MenuBar",
        "com.canonical.dbusmenu",
        "GetLayout",
        Some(&parameters),
        None,
        gio::DBusCallFlags::NONE,
        2000,
        gio::Cancellable::NONE,
        move |result| match result {
            Ok(reply) => {
                let printed = reply.print(true).to_string();
                println!("layout: {printed}");
                if printed.contains("Capture")
                    && printed.contains("Quit")
                    && printed.contains("Start at login")
                {
                    menu_ok.set(true);
                } else {
                    eprintln!("error: the menu reply names no actions");
                }
            }
            Err(error) => eprintln!("error: GetLayout failed: {error}"),
        },
    );
}
