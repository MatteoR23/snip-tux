//! Screen pixels from the desktop screenshot portal.
//!
//! On GNOME Wayland a third-party client cannot read the framebuffer: the
//! compositor exposes no capture protocol to untrusted clients, and there is
//! no X server to talk to. The supported way in is the desktop portal:
//! `org.freedesktop.portal.Screenshot` renders the whole desktop to a
//! temporary PNG and answers with its URI.
//!
//! The portal always returns one image for the entire desktop. The logical
//! layout comes from GDK; this source maps that layout onto the image and cuts
//! one frame per monitor, so the overlay can show each monitor at the right
//! size. The portal delivers upright physical pixels, so the scale is derived
//! from the image itself and only the plausible range is accepted. Mixed-DPI
//! layouts therefore keep working as long as the compositor renders them at a
//! single factor, which is what Mutter does; a layout that cannot be mapped is
//! rejected instead of being stretched.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use gio::prelude::{FileExt, FileExtManual};
use glib::variant::ToVariant;
use image::RgbaImage;

use crate::display::{Output, Rect, Transform};

use super::{Frame, PixelSource};

const PORTAL_NAME: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const SCREENSHOT_INTERFACE: &str = "org.freedesktop.portal.Screenshot";
const REQUEST_INTERFACE: &str = "org.freedesktop.portal.Request";
const PERMISSION_STORE_NAME: &str = "org.freedesktop.impl.portal.PermissionStore";
const PERMISSION_STORE_PATH: &str = "/org/freedesktop/impl/portal/PermissionStore";
const PERMISSION_STORE_INTERFACE: &str = "org.freedesktop.impl.portal.PermissionStore";
const SCREENSHOT_PERMISSION_TABLE: &str = "screenshot";
const SCREENSHOT_PERMISSION_ID: &str = "screenshot";

/// The user denied the screenshot permission dialog. This is a clean cancel,
/// not an error to show to the user.
#[derive(Debug, thiserror::Error)]
#[error("the screenshot permission was denied")]
pub struct ScreenshotDenied;

/// How long the portal may take before the request is abandoned.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Accepted device-pixels-per-logical-pixel range for the portal image.
///
/// Below or above this the image cannot be a desktop capture of the layout GDK
/// described, and composing it would put the wrong pixels in the editor.
const MIN_SCALE: f64 = 0.5;
const MAX_SCALE: f64 = 4.0;

/// One monitor as the display server reports it.
///
/// GDK has no primary flag since GTK 4, so primary is derived from geometry:
/// the monitor containing the origin, or the first one.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorInfo {
    pub name: String,
    /// Position and size in logical coordinates, after rotation.
    pub logical: Rect,
    /// Device pixels per logical pixel.
    pub scale: f64,
}

/// Decode the portal PNG and split it into one frame per monitor.
///
/// The portal returns the whole desktop as one image. The image factor is
/// derived from the virtual bounds; every monitor slice must land on integral
/// pixels and stay within the image. A layout that does not match the image is
/// rejected instead of being stretched over a single monitor.
pub fn frames_from_png(png: &[u8], monitors: &[MonitorInfo]) -> Result<Vec<Frame>> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .context("decoding the screenshot PNG")?
        .to_rgba8();
    frames_from_image(image, monitors)
}

/// Split an already decoded RGBA desktop image into one frame per monitor.
///
/// Shared by the portal PNG path and the optional GNOME Shell extension raw
/// frame. The geometry rules are identical: the image must map cleanly onto
/// the logical monitor layout and every slice must stay inside the image.
pub fn frames_from_image(image: RgbaImage, monitors: &[MonitorInfo]) -> Result<Vec<Frame>> {
    let visible: Vec<&MonitorInfo> = monitors
        .iter()
        .filter(|monitor| !monitor.logical.is_empty())
        .collect();
    if visible.is_empty() {
        bail!("the screenshot source reported no usable monitors");
    }

    let bounds = visible.iter().fold(visible[0].logical, |bounds, monitor| {
        bounds.union(&monitor.logical)
    });
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        bail!("the screenshot source returned an empty image");
    }

    let logical_width = f64::from(bounds.width.max(1));
    let logical_height = f64::from(bounds.height.max(1));
    let scale_x = f64::from(width) / logical_width;
    let scale_y = f64::from(height) / logical_height;

    if !(MIN_SCALE..=MAX_SCALE).contains(&scale_x) || !(MIN_SCALE..=MAX_SCALE).contains(&scale_y) {
        bail!(
            "the screenshot source returned an image {width}x{height} for a {}x{} logical \
             desktop: a scale of {scale_x:.3}x / {scale_y:.3}x, outside \
             {MIN_SCALE}..={MAX_SCALE}",
            bounds.width,
            bounds.height
        );
    }

    let expected_height = (logical_height * scale_x).round() as u32;
    if height.abs_diff(expected_height) > 1 {
        bail!(
            "the screenshot source returned {width}x{height} for a {}x{} logical desktop: \
             {width}px implies a height of {expected_height}px at {scale_x:.3}x",
            bounds.width,
            bounds.height
        );
    }

    let primary_index = visible
        .iter()
        .position(|monitor| monitor.logical.contains((0, 0)))
        .unwrap_or(0);
    let raw = image.as_raw();
    let mut frames = Vec::with_capacity(visible.len());

    for (index, monitor) in visible.iter().enumerate() {
        let left = i64::from(monitor.logical.x) - i64::from(bounds.x);
        let top = i64::from(monitor.logical.y) - i64::from(bounds.y);
        let right = (monitor.logical.right() - i64::from(bounds.x)) as f64;
        let bottom = (monitor.logical.bottom() - i64::from(bounds.y)) as f64;

        let px0 = (left as f64 * scale_x).round() as i64;
        let py0 = (top as f64 * scale_y).round() as i64;
        let px1 = (right * scale_x).round() as i64;
        let py1 = (bottom * scale_y).round() as i64;

        if px0 < 0
            || py0 < 0
            || px1 <= px0
            || py1 <= py0
            || px1 > i64::from(width)
            || py1 > i64::from(height)
        {
            bail!(
                "the screenshot image {width}x{height} does not match the monitor \
                 layout: {:?} maps to ({px0},{py0})..({px1},{py1})",
                monitor.logical
            );
        }

        let slice_width = (px1 - px0) as u32;
        let slice_height = (py1 - py0) as u32;
        let row_bytes = slice_width as usize * 4;
        let mut rgba = Vec::with_capacity(row_bytes * slice_height as usize);
        for y in py0..py1 {
            let start = ((y as usize * width as usize) + px0 as usize) * 4;
            rgba.extend_from_slice(&raw[start..start + row_bytes]);
        }

        let output_scale = f64::from(slice_width) / f64::from(monitor.logical.width.max(1));
        let name = if monitor.name.trim().is_empty() {
            format!("portal-{}", index + 1)
        } else {
            monitor.name.clone()
        };
        frames.push(Frame {
            output: Output {
                name,
                logical: monitor.logical,
                scale: output_scale,
                transform: Transform::Normal,
                primary: index == primary_index,
            },
            width: slice_width,
            height: slice_height,
            rgba,
        });
    }

    Ok(frames)
}

/// Extract the image URI from a `Response` signal payload.
///
/// The payload is `(u response, a{sv} results)`: zero means success, one means
/// the user cancelled, anything else is a portal failure.
pub fn parse_response(params: &glib::Variant) -> Result<String> {
    if params.type_().as_str() != "(ua{sv})" {
        bail!("the screenshot response is not (u, a{{sv}})");
    }

    let code = params
        .child_value(0)
        .get::<u32>()
        .context("the screenshot response has no code")?;

    match code {
        0 => {}
        1 => bail!("the screenshot request was cancelled"),
        other => bail!("the screenshot portal failed with response code {other}"),
    }

    let results = glib::VariantDict::new(Some(&params.child_value(1)));
    results
        .lookup_value("uri", Some(glib::VariantTy::STRING))
        .and_then(|uri| uri.get::<String>())
        .context("the screenshot portal returned no uri")
}

/// Extract the URI from an interactive GNOME screenshot response.
///
/// Closing or cancelling the GNOME screenshot UI comes back as response code 1
/// or 2 (or no URI); all of those mean a clean cancellation.
pub fn parse_interactive_response(params: &glib::Variant) -> Result<Option<String>> {
    if params.type_().as_str() != "(ua{sv})" {
        bail!("the screenshot response is not (u, a{{sv}})");
    }

    let code = params
        .child_value(0)
        .get::<u32>()
        .context("the screenshot response has no code")?;
    if code != 0 {
        return Ok(None);
    }

    let results = glib::VariantDict::new(Some(&params.child_value(1)));
    Ok(results
        .lookup_value("uri", Some(glib::VariantTy::STRING))
        .and_then(|uri| uri.get::<String>()))
}

/// Whether the current session is GNOME on Wayland.
pub fn should_use_native_ui() -> bool {
    super::is_wayland_session()
        && desktop_is_gnome(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
}

pub(crate) fn desktop_is_gnome(desktop: &str) -> bool {
    desktop
        .split(':')
        .any(|part| part.to_ascii_lowercase().contains("gnome"))
}

/// A [`PixelSource`] backed by the desktop screenshot portal.
pub struct PortalSource {
    connection: gio::DBusConnection,
    timeout: Duration,
    next_token: u64,
}

/// Whether the desktop portal is installed and reachable on the session bus.
///
/// The portal is D-Bus activated, so a missing owner is not conclusive: ask for
/// activation, then check the name. Every failure is `false`, not an error:
/// this is a capability probe.
pub fn available() -> bool {
    let Ok(connection) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return false;
    };

    let start = glib::Variant::tuple_from_iter([PORTAL_NAME.to_variant(), 0u32.to_variant()]);
    let _ = connection.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "StartServiceByName",
        Some(&start),
        None,
        gio::DBusCallFlags::NONE,
        3000,
        gio::Cancellable::NONE,
    );

    let name = glib::Variant::tuple_from_iter([PORTAL_NAME.to_variant()]);
    connection
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            Some(&name),
            None,
            gio::DBusCallFlags::NONE,
            1000,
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

impl PortalSource {
    /// Connect to the session bus. The portal is started on demand.
    pub fn connect() -> Result<Self> {
        let connection = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
            .context("connecting to the session bus")?;

        Ok(Self {
            connection,
            timeout: REQUEST_TIMEOUT,
            next_token: 1,
        })
    }

    /// Ask the portal for a screenshot and wait for the image URI.
    fn request(&mut self) -> Result<String> {
        let token = format!("snip_tux_{}", self.next_token);
        self.next_token += 1;

        // xdg-desktop-portal stores a denied dialog as a permanent "no". The
        // user asked to be prompted again on the next launch, so clear only
        // that denial before asking.
        if screenshot_permission_denied(&self.connection) {
            let _ = clear_screenshot_permission(&self.connection);
        }

        let sender = self
            .connection
            .unique_name()
            .context("the session bus connection has no unique name")?;
        let path = request_path(&sender, &token);

        let response = Rc::new(RefCell::new(None::<glib::Variant>));
        let main_loop = Rc::new(glib::MainLoop::new(None, false));

        // The portal can answer while the synchronous call is still running.
        // Subscribing to the predicted request path first means the response is
        // never lost; the returned handle is checked right after.
        let mut subscriptions = vec![subscribe_response(
            &self.connection,
            &path,
            response.clone(),
            main_loop.clone(),
        )];

        #[cfg(feature = "wayland")]
        let parent_window = portal_parent_window();
        #[cfg(feature = "wayland")]
        let parent_handle = parent_window
            .as_ref()
            .map(|parent| parent.handle.as_str())
            .unwrap_or("");
        #[cfg(not(feature = "wayland"))]
        let parent_handle = "";

        let parameters = screenshot_parameters(&token, parent_handle, false);
        let reply_type = glib::VariantTy::new("(o)").context("(o) is a valid D-Bus signature")?;
        let reply = self
            .connection
            .call_sync(
                Some(PORTAL_NAME),
                PORTAL_PATH,
                SCREENSHOT_INTERFACE,
                "Screenshot",
                Some(&parameters),
                Some(reply_type),
                gio::DBusCallFlags::NONE,
                timeout_ms(self.timeout),
                gio::Cancellable::NONE,
            )
            .context("calling org.freedesktop.portal.Screenshot")?;

        let handle = reply
            .child_value(0)
            .get::<String>()
            .context("the portal returned no request handle")?;

        if handle != path {
            // A backend that ignores `handle_token` still works: the response
            // is subscribed on the handle it actually returned.
            subscriptions.push(subscribe_response(
                &self.connection,
                &handle,
                response.clone(),
                main_loop.clone(),
            ));
        }

        let timed_out = Rc::new(Cell::new(false));
        let timeout_id = {
            let timed_out = timed_out.clone();
            let main_loop = main_loop.clone();
            glib::timeout_add_local_once(self.timeout, move || {
                timed_out.set(true);
                main_loop.quit();
            })
        };

        if response.borrow().is_none() {
            main_loop.run();
        }
        timeout_id.remove();
        drop(subscriptions);

        if response.borrow().is_none() {
            if timed_out.get() {
                bail!(
                    "the screenshot portal did not answer within {}s",
                    self.timeout.as_secs()
                );
            }
            bail!("the screenshot request ended without a response");
        }

        let Some(response) = response.borrow_mut().take() else {
            bail!("the screenshot request ended without a response");
        };
        match parse_response(&response) {
            Ok(uri) => Ok(uri),
            Err(error) => {
                if screenshot_permission_denied(&self.connection) {
                    // Denial is stored as "no" by the portal; remove it so the
                    // next launch asks again instead of failing silently.
                    let _ = clear_screenshot_permission(&self.connection);
                    Err(ScreenshotDenied.into())
                } else {
                    Err(error)
                }
            }
        }
    }
}

/// Whether the screenshot permission for this app is stored as denied.
fn screenshot_permission_denied(connection: &gio::DBusConnection) -> bool {
    let parameters = (
        SCREENSHOT_PERMISSION_TABLE,
        SCREENSHOT_PERMISSION_ID,
        crate::app::APP_ID,
    )
        .to_variant();
    let reply = connection.call_sync(
        Some(PERMISSION_STORE_NAME),
        PERMISSION_STORE_PATH,
        PERMISSION_STORE_INTERFACE,
        "GetPermission",
        Some(&parameters),
        None,
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
    );
    let Ok(reply) = reply else {
        return false;
    };
    let permissions = reply
        .child_value(0)
        .get::<Vec<String>>()
        .unwrap_or_default();
    is_denied_permission(&permissions)
}

fn is_denied_permission(permissions: &[String]) -> bool {
    permissions.iter().any(|permission| permission == "no")
}

/// Remove the stored screenshot permission so the portal asks again.
fn clear_screenshot_permission(connection: &gio::DBusConnection) -> Result<()> {
    let parameters = (
        SCREENSHOT_PERMISSION_TABLE,
        SCREENSHOT_PERMISSION_ID,
        crate::app::APP_ID,
    )
        .to_variant();
    connection
        .call_sync(
            Some(PERMISSION_STORE_NAME),
            PERMISSION_STORE_PATH,
            PERMISSION_STORE_INTERFACE,
            "DeletePermission",
            Some(&parameters),
            None,
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
        )
        .context("clearing the screenshot permission")?;
    Ok(())
}

impl PortalSource {
    /// Capture through GNOME's native interactive screenshot UI.
    ///
    /// Returns `Ok(None)` when the user cancels or closes the UI. The UI itself
    /// is the permission prompt, so this path does not touch the PermissionStore.
    pub fn capture_interactive(&mut self) -> Result<Option<RgbaImage>> {
        let Some(uri) = self.request_interactive()? else {
            return Ok(None);
        };
        let png = read_uri(&uri)?;
        let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .context("decoding the interactive screenshot PNG")?
            .to_rgba8();
        if image.width() == 0 || image.height() == 0 {
            bail!("the screenshot portal returned an empty image");
        }
        delete_uri_file(&uri);
        Ok(Some(image))
    }

    fn request_interactive(&mut self) -> Result<Option<String>> {
        let token = format!("snip_tux_{}", self.next_token);
        self.next_token += 1;

        let sender = self
            .connection
            .unique_name()
            .context("the session bus connection has no unique name")?;
        let path = request_path(&sender, &token);

        let response = Rc::new(RefCell::new(None::<glib::Variant>));
        let main_loop = Rc::new(glib::MainLoop::new(None, false));
        let mut subscriptions = vec![subscribe_response(
            &self.connection,
            &path,
            response.clone(),
            main_loop.clone(),
        )];

        let parameters = screenshot_parameters(&token, "", true);
        let reply_type = glib::VariantTy::new("(o)").context("(o) is a valid D-Bus signature")?;
        let reply = self
            .connection
            .call_sync(
                Some(PORTAL_NAME),
                PORTAL_PATH,
                SCREENSHOT_INTERFACE,
                "Screenshot",
                Some(&parameters),
                Some(reply_type),
                gio::DBusCallFlags::NONE,
                timeout_ms(self.timeout),
                gio::Cancellable::NONE,
            )
            .context("calling org.freedesktop.portal.Screenshot (interactive)")?;

        let handle = reply
            .child_value(0)
            .get::<String>()
            .context("the portal returned no request handle")?;
        if handle != path {
            subscriptions.push(subscribe_response(
                &self.connection,
                &handle,
                response.clone(),
                main_loop.clone(),
            ));
        }

        if response.borrow().is_none() {
            main_loop.run();
        }
        drop(subscriptions);

        let Some(response) = response.borrow_mut().take() else {
            bail!("the interactive screenshot request ended without a response");
        };
        parse_interactive_response(&response)
    }
}

/// Decode the interactive portal result in one place for callers/tests.
pub fn capture_interactive() -> Result<Option<RgbaImage>> {
    let mut source = PortalSource::connect()?;
    source.capture_interactive()
}

fn delete_uri_file(uri: &str) {
    if !uri.starts_with("file://") {
        return;
    }
    let file = gio::File::for_uri(uri);
    if let Err(error) = file.delete(gio::Cancellable::NONE) {
        tracing::debug!(%error, "could not remove GNOME screenshot file");
    }
}

impl PixelSource for PortalSource {
    fn capture_all(&mut self) -> Result<Vec<Frame>> {
        let uri = self.request()?;
        let png = read_uri(&uri)?;
        let monitors = display_monitors().context("no GDK display to describe the monitors")?;

        frames_from_png(&png, &monitors)
    }
}

/// Subscribe to the `Response` signal of one request.
fn subscribe_response(
    connection: &gio::DBusConnection,
    path: &str,
    response: Rc<RefCell<Option<glib::Variant>>>,
    main_loop: Rc<glib::MainLoop>,
) -> gio::SignalSubscription {
    connection.subscribe_to_signal(
        Some(PORTAL_NAME),
        Some(REQUEST_INTERFACE),
        Some("Response"),
        Some(path),
        None,
        gio::DBusSignalFlags::NONE,
        move |signal| {
            *response.borrow_mut() = Some(signal.parameters.clone());
            main_loop.quit();
        },
    )
}

/// The parameters of the `Screenshot` call, as `(sa{sv})`.
///
/// The first element is the parent window identifier: the empty string means
/// this is a top-level capture with no parent window. The second is the
/// options dictionary. The portal rejects any other signature, including a
/// wrapped variant `(v)`.
fn screenshot_parameters(token: &str, parent_window: &str, interactive: bool) -> glib::Variant {
    let options = glib::VariantDict::new(None);
    options.insert_value("handle_token", &token.to_variant());
    options.insert_value("interactive", &interactive.to_variant());
    // A modal request keeps the permission dialog tied to the capture instead
    // of leaving it behind after the call returns.
    options.insert_value("modal", &true.to_variant());

    glib::Variant::tuple_from_iter([parent_window.to_variant(), options.end()])
}

/// A transient, invisible Wayland parent window for the portal request.
///
/// GNOME's permission dialog rejects requests whose application is not the
/// focused window. Snip Tux captures before creating any UI surface, so it
/// would always be rejected. Exporting a tiny transparent toplevel as the
/// portal parent makes xdg-desktop-portal-gnome show its own dialog parented
/// to our surface instead of delegating to the focus-restricted GNOME Shell
/// dialog. The 1x1 fully transparent surface is composited away and does not
/// change the captured pixels. GTK returns the raw xdg-foreign handle, so the
/// `wayland:` prefix required by the portal is added here.
#[cfg(feature = "wayland")]
struct PortalParentWindow {
    window: gtk4::Window,
    handle: String,
}

#[cfg(feature = "wayland")]
impl Drop for PortalParentWindow {
    fn drop(&mut self) {
        use gtk4::prelude::*;
        self.window.close();
    }
}

#[cfg(feature = "wayland")]
fn portal_parent_window() -> Option<PortalParentWindow> {
    use gdk4::prelude::*;
    use gtk4::prelude::*;

    if !super::is_wayland_session()
        || !std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .contains("gnome")
    {
        return None;
    }

    let window = gtk4::Window::new();
    window.set_title(Some("snip-tux portal parent"));
    window.set_default_size(1, 1);
    window.set_decorated(false);
    window.set_resizable(false);
    window.set_opacity(0.0);
    window.present();

    let context = glib::MainContext::default();
    let deadline = std::time::Instant::now() + Duration::from_millis(500);
    while !window.is_mapped() && std::time::Instant::now() < deadline {
        while context.iteration(false) {}
        std::thread::sleep(Duration::from_millis(5));
    }
    if !window.is_mapped() {
        return None;
    }

    let surface = window.surface()?;
    let toplevel = surface.downcast::<gdk4_wayland::WaylandToplevel>().ok()?;
    let handle: Rc<RefCell<Option<Result<String, String>>>> = Rc::new(RefCell::new(None));
    let main_loop = glib::MainLoop::new(None, false);
    let started = {
        let handle = Rc::clone(&handle);
        let main_loop = main_loop.clone();
        toplevel.export_handle(move |_, result| {
            *handle.borrow_mut() =
                Some(result.map(str::to_owned).map_err(|error| error.to_string()));
            main_loop.quit();
        })
    };
    if !started {
        return None;
    }

    let timeout_id = {
        let main_loop = main_loop.clone();
        glib::timeout_add_local_once(Duration::from_millis(1000), move || main_loop.quit())
    };
    if handle.borrow().is_none() {
        main_loop.run();
    }
    timeout_id.remove();

    let exported = handle.borrow_mut().take()?.ok()?;
    Some(PortalParentWindow {
        window,
        handle: format!("wayland:{exported}"),
    })
}

/// The request path the portal derives from the caller and its token.
fn request_path(sender: &str, token: &str) -> String {
    let sender = sender.trim_start_matches(':').replace('.', "_");
    format!("/org/freedesktop/portal/desktop/request/{sender}/{token}")
}

/// Read the PNG the portal wrote, through GIO so `file://` is decoded properly.
fn read_uri(uri: &str) -> Result<Vec<u8>> {
    let file = gio::File::for_uri(uri);
    let (contents, _etag) = file
        .load_contents(gio::Cancellable::NONE)
        .with_context(|| format!("reading the screenshot at {uri}"))?;

    Ok(contents.to_vec())
}

/// The monitors of the GDK display opened by GTK.
fn display_monitors() -> Option<Vec<MonitorInfo>> {
    use gdk4::prelude::*;

    let display = gdk4::Display::default()?;
    let model = display.monitors();
    let mut monitors = Vec::new();

    for index in 0..model.n_items() {
        let Some(monitor) = model.item(index).and_downcast::<gdk4::Monitor>() else {
            continue;
        };
        if !monitor.is_valid() {
            continue;
        }

        let geometry = monitor.geometry();
        let name = monitor
            .connector()
            .map(|connector| connector.to_string())
            .filter(|connector| !connector.trim().is_empty())
            .unwrap_or_else(|| format!("portal-{}", monitors.len() + 1));
        monitors.push(MonitorInfo {
            name,
            logical: Rect::new(
                geometry.x(),
                geometry.y(),
                geometry.width().max(1) as u32,
                geometry.height().max(1) as u32,
            ),
            scale: f64::from(monitor.scale_factor()),
        });
    }

    Some(monitors)
}

fn timeout_ms(duration: Duration) -> i32 {
    i32::try_from(duration.as_millis()).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(x: i32, y: i32, width: u32, height: u32, scale: f64) -> MonitorInfo {
        named_monitor(&format!("monitor-{x}-{y}"), x, y, width, height, scale)
    }

    fn named_monitor(
        name: &str,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        scale: f64,
    ) -> MonitorInfo {
        MonitorInfo {
            name: name.to_owned(),
            logical: Rect::new(x, y, width, height),
            scale,
        }
    }

    fn encode_png(image: &image::RgbaImage) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image.clone())
            .write_to(&mut bytes, image::ImageFormat::Png)
            .expect("encode png");
        bytes.into_inner()
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        encode_png(&image::RgbaImage::from_pixel(
            width,
            height,
            image::Rgba([255, 0, 0, 255]),
        ))
    }

    fn response(code: u32, uri: Option<&str>) -> glib::Variant {
        let results = glib::VariantDict::new(None);
        if let Some(uri) = uri {
            results.insert_value("uri", &uri.to_variant());
        }

        glib::Variant::tuple_from_iter([code.to_variant(), results.end()])
    }

    #[test]
    fn one_monitor_becomes_one_frame_with_its_pixels() {
        let frames = frames_from_png(&png(4, 2), &[monitor(0, 0, 4, 2, 1.0)]).expect("frames");

        assert_eq!(frames.len(), 1);
        let frame = &frames[0];
        assert_eq!(frame.output.logical, Rect::new(0, 0, 4, 2));
        assert_eq!(frame.output.scale, 1.0);
        assert_eq!(frame.output.transform, Transform::Normal);
        assert!(frame.output.primary);
        assert_eq!((frame.width, frame.height), (4, 2));
        assert_eq!(frame.rgba.len(), 4 * 2 * 4);
        assert_eq!(&frame.rgba[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn a_2x_image_sets_a_2x_scale_even_if_gdk_reported_1x() {
        let frames =
            frames_from_png(&png(3200, 2000), &[monitor(0, 0, 1600, 1000, 1.0)]).expect("frames");

        assert_eq!(frames[0].output.scale, 2.0);
        assert_eq!(frames[0].output.upright_size(), (3200, 2000));
    }

    #[test]
    fn two_side_by_side_monitors_get_exact_slices() {
        let mut image = image::RgbaImage::new(4, 2);
        for y in 0..2 {
            for x in 0..4 {
                let color = if x < 2 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                };
                image.put_pixel(x, y, image::Rgba(color));
            }
        }
        let monitors = [
            named_monitor("DP-1", 0, 0, 2, 2, 1.0),
            named_monitor("DP-2", 2, 0, 2, 2, 1.0),
        ];
        let frames = frames_from_png(&encode_png(&image), &monitors).expect("frames");

        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].output.name, "DP-1");
        assert_eq!(frames[0].output.logical, Rect::new(0, 0, 2, 2));
        assert!(frames[0].output.primary);
        assert_eq!((frames[0].width, frames[0].height), (2, 2));
        assert_eq!(&frames[0].rgba[0..4], &[255, 0, 0, 255]);

        assert_eq!(frames[1].output.name, "DP-2");
        assert_eq!(frames[1].output.logical, Rect::new(2, 0, 2, 2));
        assert!(!frames[1].output.primary);
        assert_eq!((frames[1].width, frames[1].height), (2, 2));
        assert_eq!(&frames[1].rgba[0..4], &[0, 0, 255, 255]);
    }

    #[test]
    fn vertical_stack_with_negative_origin_slices_exact_pixels() {
        let mut image = image::RgbaImage::new(4, 3);
        for y in 0..3 {
            for x in 0..4 {
                image.put_pixel(x, y, image::Rgba([(x * 40) as u8, (y * 80) as u8, 7, 255]));
            }
        }
        let monitors = [
            named_monitor("left", -2, -1, 2, 1, 1.0),
            named_monitor("main", 0, 0, 2, 2, 1.0),
        ];
        let frames = frames_from_png(&encode_png(&image), &monitors).expect("frames");

        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].output.logical, Rect::new(-2, -1, 2, 1));
        assert!(!frames[0].output.primary);
        assert_eq!((frames[0].width, frames[0].height), (2, 1));
        assert_eq!(&frames[0].rgba[0..4], &[0, 0, 7, 255]);

        assert_eq!(frames[1].output.logical, Rect::new(0, 0, 2, 2));
        assert!(frames[1].output.primary);
        assert_eq!((frames[1].width, frames[1].height), (2, 2));
        // Desktop pixel (2, 1) maps to pixel (0, 0) of the main monitor slice.
        assert_eq!(&frames[1].rgba[0..4], &[80, 80, 7, 255]);
    }

    #[test]
    fn two_monitors_at_2x_split_the_scaled_image() {
        let monitors = [
            named_monitor("DP-1", 0, 0, 800, 600, 2.0),
            named_monitor("DP-2", 800, 0, 800, 600, 2.0),
        ];
        let frames = frames_from_png(&png(3200, 1200), &monitors).expect("frames");

        assert_eq!(frames.len(), 2);
        for frame in &frames {
            assert_eq!(frame.output.scale, 2.0);
            assert_eq!((frame.width, frame.height), (1600, 1200));
        }
        assert_eq!(frames[0].output.logical, Rect::new(0, 0, 800, 600));
        assert_eq!(frames[1].output.logical, Rect::new(800, 0, 800, 600));
        assert!(frames[0].output.primary);
        assert!(!frames[1].output.primary);
    }

    #[test]
    fn no_usable_monitor_is_rejected() {
        let error = frames_from_png(&png(4, 2), &[]).expect_err("must fail");
        assert!(format!("{error}").contains("no usable monitors"), "{error}");

        let error =
            frames_from_png(&png(4, 2), &[monitor(0, 0, 0, 0, 1.0)]).expect_err("must fail");
        assert!(format!("{error}").contains("no usable monitors"), "{error}");
    }

    #[test]
    fn an_implausible_scale_is_rejected() {
        let error =
            frames_from_png(&png(100, 100), &[monitor(0, 0, 1600, 1000, 1.0)]).expect_err("fail");

        assert!(format!("{error}").contains("outside"), "{error}");
    }

    #[test]
    fn an_image_with_the_wrong_aspect_ratio_is_rejected() {
        let error =
            frames_from_png(&png(1600, 500), &[monitor(0, 0, 1600, 1000, 1.0)]).expect_err("fail");

        assert!(format!("{error}").contains("implies a height"), "{error}");
    }

    #[test]
    fn a_blank_monitor_name_falls_back_to_its_index() {
        let frames =
            frames_from_png(&png(4, 2), &[named_monitor("  ", 0, 0, 4, 2, 1.0)]).expect("frames");
        assert_eq!(frames[0].output.name, "portal-1");
    }

    #[test]
    fn a_response_carries_the_uri() {
        let payload = response(0, Some("file:///tmp/shot.png"));
        assert_eq!(payload.type_().as_str(), "(ua{sv})");

        let uri = parse_response(&payload).expect("uri");

        assert_eq!(uri, "file:///tmp/shot.png");
    }

    #[test]
    fn a_cancelled_response_is_an_error() {
        let error = parse_response(&response(1, None)).expect_err("must fail");

        assert!(format!("{error}").contains("cancelled"), "{error}");
    }

    #[test]
    fn an_unknown_response_code_is_an_error() {
        let error = parse_response(&response(2, None)).expect_err("must fail");

        assert!(format!("{error}").contains("response code 2"), "{error}");
    }

    #[test]
    fn a_response_without_uri_is_an_error() {
        let error = parse_response(&response(0, None)).expect_err("must fail");

        assert!(format!("{error}").contains("no uri"), "{error}");
    }

    #[test]
    fn screenshot_parameters_match_the_portal_signature() {
        let parameters = screenshot_parameters("snip_tux_1", "wayland:exported-handle", false);

        assert_eq!(parameters.type_().as_str(), "(sa{sv})");
        let parent = parameters
            .child_value(0)
            .get::<String>()
            .expect("parent window");
        assert_eq!(parent, "wayland:exported-handle");

        let options_variant = parameters.child_value(1);
        assert_eq!(options_variant.type_().as_str(), "a{sv}");
        let options = glib::VariantDict::new(Some(&options_variant));
        assert_eq!(
            options
                .lookup_value("handle_token", Some(glib::VariantTy::STRING))
                .and_then(|value| value.get::<String>()),
            Some("snip_tux_1".to_owned())
        );
        assert_eq!(
            options
                .lookup_value("interactive", Some(glib::VariantTy::BOOLEAN))
                .and_then(|value| value.get::<bool>()),
            Some(false)
        );
        assert_eq!(
            options
                .lookup_value("modal", Some(glib::VariantTy::BOOLEAN))
                .and_then(|value| value.get::<bool>()),
            Some(true)
        );
    }

    #[test]
    fn interactive_parameters_request_the_gnome_screenshot_ui() {
        let parameters = screenshot_parameters("snip_tux_2", "", true);

        assert_eq!(parameters.type_().as_str(), "(sa{sv})");
        let parent = parameters
            .child_value(0)
            .get::<String>()
            .expect("parent window");
        assert_eq!(parent, "");
        let options_variant = parameters.child_value(1);
        let options = glib::VariantDict::new(Some(&options_variant));
        assert_eq!(
            options
                .lookup_value("interactive", Some(glib::VariantTy::BOOLEAN))
                .and_then(|value| value.get::<bool>()),
            Some(true)
        );
        assert_eq!(
            options
                .lookup_value("modal", Some(glib::VariantTy::BOOLEAN))
                .and_then(|value| value.get::<bool>()),
            Some(true)
        );
    }

    #[test]
    fn interactive_response_treats_cancel_and_code_2_as_none() {
        let uri =
            parse_interactive_response(&response(0, Some("file:///tmp/ui.png"))).expect("parse");
        assert_eq!(uri.as_deref(), Some("file:///tmp/ui.png"));

        assert_eq!(
            parse_interactive_response(&response(1, None)).expect("parse"),
            None
        );
        assert_eq!(
            parse_interactive_response(&response(2, None)).expect("parse"),
            None
        );
        assert_eq!(
            parse_interactive_response(&response(0, None)).expect("parse"),
            None
        );
    }

    #[test]
    fn native_ui_is_selected_only_for_gnome_desktops() {
        assert!(desktop_is_gnome("GNOME"));
        assert!(desktop_is_gnome("ubuntu:GNOME"));
        assert!(desktop_is_gnome("GNOME-Classic"));
        assert!(!desktop_is_gnome("KDE"));
        assert!(!desktop_is_gnome("sway"));
        assert!(!desktop_is_gnome(""));
    }

    #[test]
    fn stored_permissions_detect_denial() {
        assert!(is_denied_permission(&["no".to_owned()]));
        assert!(!is_denied_permission(&["yes".to_owned()]));
        assert!(!is_denied_permission(&["ask".to_owned()]));
        assert!(!is_denied_permission(&[]));
    }

    #[test]
    fn the_request_path_follows_the_portal_convention() {
        assert_eq!(
            request_path(":1.42", "snip_tux_1"),
            "/org/freedesktop/portal/desktop/request/1_42/snip_tux_1"
        );
    }
}
