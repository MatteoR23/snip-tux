//! StatusNotifierItem tray icon.
//!
//! The tray is what makes the resident mode discoverable: without it a process
//! with no window exists only for the shortcut, and the user has no way to
//! quit it. The item is exported on the session bus at `/StatusNotifierItem`
//! with a `com.canonical.dbusmenu` menu at `/MenuBar`, and registered with
//! `org.kde.StatusNotifierWatcher`.
//!
//! No dependency is added for this: `gio` can export objects, emit signals and
//! call methods on the bus, and the two interfaces are plain D-Bus XML.
//!
//! When no host is running the item simply stays unregistered. The application
//! keeps working and a host that starts later is picked up through
//! `NameOwnerChanged`.

use std::cell::Cell;
use std::rc::Rc;

use anyhow::{Context, Result};
use glib::VariantDict;
use glib::variant::ToVariant;

use crate::autostart;
use crate::ui;

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";

/// Menu item ids, shared by the menu layout and the event handler.
const MENU_CAPTURE: i32 = 1;
const MENU_QUIT: i32 = 2;
const MENU_AUTOSTART: i32 = 3;

/// The interfaces the app exports. Kept together so the node is parsed once.
const TRAY_XML: &str = r#"<node>
  <interface name="org.kde.StatusNotifierItem">
    <method name="Activate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="SecondaryActivate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="Scroll">
      <arg name="delta" type="i" direction="in"/>
      <arg name="orientation" type="s" direction="in"/>
    </method>
    <signal name="NewIcon"/>
    <signal name="NewToolTip"/>
    <signal name="NewStatus">
      <arg name="status" type="s"/>
    </signal>
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="IconPixmap" type="a(iiay)" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="Menu" type="o" access="read"/>
    <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
  </interface>
  <interface name="com.canonical.dbusmenu">
    <method name="GetLayout">
      <arg name="parentId" type="i" direction="in"/>
      <arg name="recursionDepth" type="i" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="revision" type="u" direction="out"/>
      <arg name="layout" type="(ia{sv}av)" direction="out"/>
    </method>
    <method name="GetGroupProperties">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="properties" type="a(ia{sv})" direction="out"/>
    </method>
    <method name="GetProperty">
      <arg name="id" type="i" direction="in"/>
      <arg name="name" type="s" direction="in"/>
      <arg name="value" type="v" direction="out"/>
    </method>
    <method name="Event">
      <arg name="id" type="i" direction="in"/>
      <arg name="eventId" type="s" direction="in"/>
      <arg name="data" type="v" direction="in"/>
      <arg name="timestamp" type="u" direction="in"/>
    </method>
    <signal name="LayoutUpdated">
      <arg name="revision" type="u"/>
      <arg name="parent" type="i"/>
    </signal>
    <property name="Version" type="u" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="TextDirection" type="s" access="read"/>
    <property name="IconThemePath" type="as" access="read"/>
  </interface>
</node>"#;

/// A live tray item. Dropping it unregisters the D-Bus objects, so a process
/// that stops being resident does not leave a ghost icon behind.
pub struct Tray {
    connection: gio::DBusConnection,
    registrations: Vec<gio::RegistrationId>,
    watcher_subscription: Option<gio::SignalSubscription>,
    revision: Rc<Cell<u32>>,
    /// The interface descriptions must outlive their registrations.
    _interfaces: Vec<gio::DBusInterfaceInfo>,
}

/// Install the item. `capture` starts a capture, `quit` ends the process.
///
/// Fails only when the session bus itself is unreachable: a missing tray host
/// is not an error, the item waits for one.
pub fn install<C, Q>(capture: C, quit: Q) -> Result<Tray>
where
    C: Fn() + 'static,
    Q: Fn() + 'static,
{
    let connection = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .context("connecting to the session bus for the tray icon")?;

    let node = gio::DBusNodeInfo::for_xml(TRAY_XML).context("parsing the tray interfaces")?;
    let item_interface = node
        .lookup_interface("org.kde.StatusNotifierItem")
        .context("the tray node lost its StatusNotifierItem interface")?;
    let menu_interface = node
        .lookup_interface("com.canonical.dbusmenu")
        .context("the tray node lost its dbusmenu interface")?;

    let capture: Rc<dyn Fn()> = Rc::new(capture);
    let quit: Rc<dyn Fn()> = Rc::new(quit);
    let revision = Rc::new(Cell::new(1u32));
    let autostart_enabled = Rc::new(Cell::new(autostart::is_enabled()));

    let item_registration = {
        let capture = Rc::clone(&capture);
        connection
            .register_object(ITEM_PATH, &item_interface)
            .method_call(
                move |_conn, _sender, _path, _iface, method, _params, invocation| {
                    if matches!(method, "Activate" | "SecondaryActivate") {
                        capture();
                    }
                    invocation.return_value(None);
                },
            )
            .property(|_conn, _sender, _path, _iface, name| match name {
                "Category" => "ApplicationStatus".to_variant(),
                "Id" => "snip-tux".to_variant(),
                "Title" => "Snip Tux".to_variant(),
                "Status" => "Active".to_variant(),
                "IconName" => "io.github.MatteoR23.SnipTux".to_variant(),
                "IconPixmap" => icon_pixmap().to_variant(),
                "ItemIsMenu" => false.to_variant(),
                "Menu" => glib::variant::ObjectPath::try_from(MENU_PATH)
                    .expect("the menu path is a valid object path")
                    .to_variant(),
                "ToolTip" => ("", icon_pixmap(), "Snip Tux", "Capture the screen").to_variant(),
                _ => ().to_variant(),
            })
            .build()
            .context("exporting the tray item")?
    };

    let menu_registration = {
        let revision = Rc::clone(&revision);
        let capture = Rc::clone(&capture);
        let quit = Rc::clone(&quit);
        let autostart_enabled = Rc::clone(&autostart_enabled);
        connection
            .register_object(MENU_PATH, &menu_interface)
            .method_call(
                move |conn, _sender, _path, _iface, method, params, invocation| {
                    match method {
                        "GetLayout" => {
                            // The layout keeps its own type: turning it into a
                            // variant would box it and break the signature.
                            let reply = glib::Variant::tuple_from_iter([
                                revision.get().to_variant(),
                                layout(autostart_enabled.get()),
                            ]);
                            invocation.return_value(Some(&reply));
                        }
                        "GetGroupProperties" => {
                            let ids = params
                                .get::<(Vec<i32>, Vec<String>)>()
                                .map(|(ids, _names)| ids)
                                .unwrap_or_default();
                            let groups: Vec<glib::Variant> = ids
                                .into_iter()
                                .filter_map(|id| {
                                    item_properties(id, autostart_enabled.get()).map(|properties| {
                                        glib::Variant::tuple_from_iter([
                                            id.to_variant(),
                                            properties.end(),
                                        ])
                                    })
                                })
                                .collect();
                            let array = glib::Variant::array_from_iter_with_type(
                                glib::VariantTy::new("(ia{sv})").unwrap(),
                                groups,
                            );
                            let reply = glib::Variant::tuple_from_iter([array]);
                            invocation.return_value(Some(&reply));
                        }
                        "GetProperty" => {
                            let (id, name) =
                                params.get::<(i32, String)>().unwrap_or((0, String::new()));
                            let value = property(id, &name, autostart_enabled.get())
                                .unwrap_or_else(|| ().to_variant());
                            // The out argument is `v`, so the value is boxed.
                            let reply = glib::Variant::tuple_from_iter([value.to_variant()]);
                            invocation.return_value(Some(&reply));
                        }
                        "Event" => {
                            if let Some((id, event, _data, _timestamp)) =
                                params.get::<(i32, String, glib::Variant, u32)>()
                            {
                                if event == "clicked" {
                                    match id {
                                        MENU_CAPTURE => capture(),
                                        MENU_QUIT => quit(),
                                        MENU_AUTOSTART => {
                                            toggle_autostart(&autostart_enabled, &revision, &conn);
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            invocation.return_value(None);
                        }
                        _ => invocation.return_value(None),
                    }
                },
            )
            .property(|_conn, _sender, _path, _iface, name| match name {
                "Version" => 3u32.to_variant(),
                "Status" => "normal".to_variant(),
                "TextDirection" => "ltr".to_variant(),
                "IconThemePath" => Vec::<String>::new().to_variant(),
                _ => ().to_variant(),
            })
            .build()
            .context("exporting the tray menu")?
    };

    let mut tray = Tray {
        connection: connection.clone(),
        registrations: vec![item_registration, menu_registration],
        watcher_subscription: None,
        revision,
        _interfaces: vec![item_interface, menu_interface],
    };

    tray.register_with_watcher();

    // A tray host can start after the application (session restore order is not
    // guaranteed), so watch for it instead of giving up once.
    let subscription = connection.subscribe_to_signal(
        Some("org.freedesktop.DBus"),
        Some("org.freedesktop.DBus"),
        Some("NameOwnerChanged"),
        None,
        None,
        gio::DBusSignalFlags::NONE,
        move |signal| {
            let Some((name, _old, new_owner)) = signal.parameters.get::<(String, String, String)>()
            else {
                return;
            };
            if name == WATCHER_NAME && !new_owner.is_empty() {
                register(signal.connection, Some(ITEM_PATH));
            }
        },
    );
    tray.watcher_subscription = Some(subscription);

    Ok(tray)
}

impl Tray {
    /// The current menu revision, bumped when the menu changes.
    pub fn revision(&self) -> u32 {
        self.revision.get()
    }

    fn register_with_watcher(&mut self) {
        register(&self.connection, Some(ITEM_PATH));
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // The subscription is an RAII guard: dropping it is the unsubscribe.
        self.watcher_subscription.take();
        for registration in self.registrations.drain(..) {
            let _ = self.connection.unregister_object(registration);
        }
    }
}

/// Tell the watcher that the item exists. Passing the object path makes the
/// watcher use the sender's bus name, so the item needs no well-known name.
///
/// The call is asynchronous on purpose: a synchronous call would block the
/// first activation, and an item exported on the same connection could wait
/// forever for an object that only a running main loop can serve.
fn register(connection: &gio::DBusConnection, path: Option<&str>) {
    let Some(path) = path else {
        return;
    };
    let service = path.to_variant();
    let parameters = glib::Variant::tuple_from_iter([service]);

    connection.call(
        Some(WATCHER_NAME),
        WATCHER_PATH,
        WATCHER_NAME,
        "RegisterStatusNotifierItem",
        Some(&parameters),
        None,
        gio::DBusCallFlags::NONE,
        2000,
        gio::Cancellable::NONE,
        |result| {
            if let Err(error) = result {
                tracing::info!("no StatusNotifier host available: {error}");
            }
        },
    );
}

/// The layout reply is `(ia{sv}av)`: one nested struct per item. `av` children
/// cannot be built with `Variant::array_from_iter` without an intermediate
/// variant per element, so the text form keeps it readable.
fn layout(autostart_enabled: bool) -> glib::Variant {
    let toggle = u8::from(autostart_enabled);
    let text = format!(
        "(0, {{'children-display': <'submenu'>}}, @av [\
        <(1, @a{{sv}} {{'label': <'Capture'>, 'enabled': <true>, 'visible': <true>, 'type': <'standard'>}}, @av [])>, \
        <(2, @a{{sv}} {{'label': <'Quit'>, 'enabled': <true>, 'visible': <true>, 'type': <'standard'>}}, @av [])>, \
        <(3, @a{{sv}} {{'label': <'Start at login'>, 'enabled': <true>, 'visible': <true>, 'type': <'checkmark'>, 'toggle-type': <'checkmark'>, 'toggle-state': <{toggle}>}}, @av [])>\
    ])"
    );

    glib::Variant::parse(Some(glib::VariantTy::new("(ia{sv}av)").unwrap()), &text)
        .expect("the tray layout literal is well formed")
}

fn item_properties(id: i32, autostart_enabled: bool) -> Option<VariantDict> {
    let dict = VariantDict::new(None);
    match id {
        0 => {
            dict.insert_value("children-display", &"submenu".to_variant());
        }
        MENU_CAPTURE => {
            dict.insert_value("label", &"Capture".to_variant());
            dict.insert_value("enabled", &true.to_variant());
            dict.insert_value("visible", &true.to_variant());
            dict.insert_value("type", &"standard".to_variant());
        }
        MENU_QUIT => {
            dict.insert_value("label", &"Quit".to_variant());
            dict.insert_value("enabled", &true.to_variant());
            dict.insert_value("visible", &true.to_variant());
            dict.insert_value("type", &"standard".to_variant());
        }
        MENU_AUTOSTART => {
            dict.insert_value("label", &"Start at login".to_variant());
            dict.insert_value("enabled", &true.to_variant());
            dict.insert_value("visible", &true.to_variant());
            dict.insert_value("type", &"checkmark".to_variant());
            dict.insert_value("toggle-type", &"checkmark".to_variant());
            dict.insert_value(
                "toggle-state",
                &(if autostart_enabled { 1i32 } else { 0i32 }).to_variant(),
            );
        }
        _ => return None,
    }
    Some(dict)
}

/// One property of one menu item, for `GetProperty`.
fn property(id: i32, name: &str, autostart_enabled: bool) -> Option<glib::Variant> {
    let dict = item_properties(id, autostart_enabled)?;
    dict.lookup_value(name, None)
}

/// Install or remove the autostart entry, then tell the host to redraw the
/// menu so the checkmark matches the new state.
fn toggle_autostart(
    enabled: &Rc<Cell<bool>>,
    revision: &Rc<Cell<u32>>,
    connection: &gio::DBusConnection,
) {
    let result = if enabled.get() {
        autostart::disable()
    } else {
        autostart::enable().map(|_| true)
    };

    match result {
        Ok(now) => {
            enabled.set(now);
            revision.set(revision.get().saturating_add(1));
            let parameters = (revision.get(), 0i32).to_variant();
            let _ = connection.emit_signal(
                None,
                MENU_PATH,
                "com.canonical.dbusmenu",
                "LayoutUpdated",
                Some(&parameters),
            );
        }
        Err(error) => tracing::warn!("cannot change the autostart entry: {error:#}"),
    }
}

/// A 32x32 icon for hosts that ignore `IconName`.
///
/// The pixmap is rendered here rather than shipped: the tray needs a concrete
/// image, and drawing it keeps the pixel source in one place with the rest of
/// the icon set.
fn icon_pixmap() -> Vec<(i32, i32, Vec<u8>)> {
    const SIZE: i32 = 32;

    let Ok(mut surface) =
        gtk4::cairo::ImageSurface::create(gtk4::cairo::Format::ARgb32, SIZE, SIZE)
    else {
        return Vec::new();
    };
    // The context must be gone before the pixels are read: cairo only
    // guarantees the image data after the drawing is finished.
    {
        let Ok(cr) = gtk4::cairo::Context::new(&surface) else {
            return Vec::new();
        };

        // The accent blue of the app icon, with the same white selection glyph
        // the overlay uses, so the tray reads at 16px too.
        cr.set_source_rgba(0.0, 0.471, 0.831, 1.0);
        rounded_rectangle(
            &cr,
            1.0,
            1.0,
            f64::from(SIZE) - 2.0,
            f64::from(SIZE) - 2.0,
            6.0,
        );
        let _ = cr.fill();

        ui::icons::paint(
            ui::icons::Icon::Crop,
            &cr,
            6.0,
            6.0,
            20.0,
            (1.0, 1.0, 1.0, 0.95),
        );
    }

    surface.flush();
    let stride = surface.stride() as usize;
    let Ok(data) = surface.data() else {
        return Vec::new();
    };

    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE as usize {
        for x in 0..SIZE as usize {
            let offset = y * stride + x * 4;
            // Cairo stores ARGB32 in native byte order. The D-Bus pixmap is
            // big-endian ARGB, one byte per channel.
            let pixel = u32::from_ne_bytes([
                data[offset],
                data[offset + 1],
                data[offset + 2],
                data[offset + 3],
            ]);
            pixels.push((pixel >> 24) as u8);
            pixels.push((pixel >> 16) as u8);
            pixels.push((pixel >> 8) as u8);
            pixels.push(pixel as u8);
        }
    }

    vec![(SIZE, SIZE, pixels)]
}

fn rounded_rectangle(
    cr: &gtk4::cairo::Context,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
) {
    use std::f64::consts::FRAC_PI_2;

    cr.new_sub_path();
    cr.arc(x + width - radius, y + radius, radius, -FRAC_PI_2, 0.0);
    cr.arc(
        x + width - radius,
        y + height - radius,
        radius,
        0.0,
        FRAC_PI_2,
    );
    cr.arc(
        x + radius,
        y + height - radius,
        radius,
        FRAC_PI_2,
        std::f64::consts::PI,
    );
    cr.arc(
        x + radius,
        y + radius,
        radius,
        std::f64::consts::PI,
        1.5 * std::f64::consts::PI,
    );
    cr.close_path();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_is_well_formed_and_lists_both_actions() {
        let layout = layout(false);
        let text = layout.print(true).to_string();

        assert!(text.contains("Capture"), "{text}");
        assert!(text.contains("Quit"), "{text}");
        assert!(text.contains("children-display"), "{text}");
    }

    #[test]
    fn menu_properties_exist_only_for_known_items() {
        assert_eq!(
            property(MENU_CAPTURE, "label", false).and_then(|value| value.get::<String>()),
            Some("Capture".to_owned())
        );
        assert!(property(99, "label", false).is_none());
    }

    #[test]
    fn the_autostart_item_reflects_the_state() {
        let checked = layout(true).print(true).to_string();
        assert!(checked.contains("Start at login"), "{checked}");
        assert!(checked.contains("'toggle-state': <1>"), "{checked}");

        let unchecked = layout(false).print(true).to_string();
        assert!(unchecked.contains("'toggle-state': <0>"), "{unchecked}");

        assert_eq!(
            property(MENU_AUTOSTART, "toggle-state", true).and_then(|value| value.get::<i32>()),
            Some(1)
        );
    }

    #[test]
    fn the_icon_pixmap_has_the_expected_shape() {
        let pixmap = icon_pixmap();
        // A host that gets no pixmap shows a blank slot, so an empty list is a
        // failure, not a fallback.
        assert_eq!(pixmap.len(), 1, "the tray icon must carry a pixmap");
        let (width, height, bytes) = &pixmap[0];
        assert_eq!((*width, *height), (32, 32));
        assert_eq!(bytes.len(), 32 * 32 * 4);

        // The glyph must be visible: at least one pixel with alpha.
        let opaque = bytes.chunks_exact(4).filter(|pixel| pixel[0] > 0).count();
        assert!(opaque > 0, "the pixmap is fully transparent");
    }
}
