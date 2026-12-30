//! Screen pixels from the desktop screenshot portal.
//!
//! On GNOME Wayland a third-party client cannot read the framebuffer: the
//! compositor exposes no capture protocol to untrusted clients, and there is
//! no X server to talk to. The supported way in is the desktop portal:
//! `org.freedesktop.portal.Screenshot` renders the whole desktop to a
//! temporary PNG and answers with its URI.
//!
//! The portal always returns one image for the entire desktop, so this source
//! builds a single pseudo-output that covers every monitor. The logical layout
//! comes from GDK, the scale does not: the portal delivers upright physical
//! pixels, so the scale is derived from the image itself and only the
//! plausible range is accepted. Mixed-DPI layouts therefore keep working as
//! long as the compositor renders them at a single factor, which is what
//! Mutter does.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use gio::prelude::FileExtManual;
use glib::variant::ToVariant;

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
/// GDK has no primary flag since GTK 4, so [`pseudo_output`] derives it from
/// the geometry instead of carrying it here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorInfo {
    /// Position and size in logical coordinates, after rotation.
    pub logical: Rect,
    /// Device pixels per logical pixel.
    pub scale: f64,
}

/// The single output that covers the desktop the portal captured.
///
/// Returns `None` when no monitor has an area, so callers cannot build an
/// empty frame. The scale is only a starting point: [`fit_output`] replaces it
/// with the one implied by the image.
pub fn pseudo_output(monitors: &[MonitorInfo]) -> Option<Output> {
    let mut visible = monitors
        .iter()
        .filter(|monitor| !monitor.logical.is_empty());
    let first = visible.next()?;
    let bounds = visible.fold(first.logical, |bounds, monitor| {
        bounds.union(&monitor.logical)
    });

    // The monitor that owns the origin is the one the shell treats as primary,
    // and it is the best stand-in for the scale of a single image.
    let primary = monitors
        .iter()
        .find(|monitor| monitor.logical.contains((0, 0)))
        .unwrap_or(first);

    Some(Output {
        name: "portal".to_owned(),
        logical: bounds,
        scale: primary.scale,
        transform: Transform::Normal,
        primary: true,
    })
}

/// Set the output scale from the size of the image the portal returned.
///
/// The horizontal ratio wins because the image width is the number the portal
/// is least likely to round; the height is then checked against it, so a
/// rotated or half-captured desktop is rejected instead of silently squashed.
pub fn fit_output(mut output: Output, image: (u32, u32)) -> Result<Output> {
    let (width, height) = image;
    if width == 0 || height == 0 {
        bail!("the screenshot portal returned an empty image");
    }

    let logical_width = f64::from(output.logical.width.max(1));
    let scale = f64::from(width) / logical_width;

    if !(MIN_SCALE..=MAX_SCALE).contains(&scale) {
        bail!(
            "the screenshot portal returned an image {width}px wide for a {logical_width}px \
             logical desktop: a scale of {scale:.3}, outside {MIN_SCALE}..={MAX_SCALE}"
        );
    }

    let expected_height = (f64::from(output.logical.height) * scale).round() as u32;
    if height.abs_diff(expected_height) > 1 {
        bail!(
            "the screenshot portal returned {width}x{height} for a {}x{} logical desktop: \
             {width}px implies a height of {expected_height}px at {scale:.3}x",
            output.logical.width,
            output.logical.height
        );
    }

    output.scale = scale;
    Ok(output)
}

/// Decode the portal PNG into a frame for `output`.
///
/// The frame keeps the image dimensions, which can differ from
/// [`Output::raw_size`] by a rounding pixel; composition crops and resamples
/// per output, so that difference is harmless.
pub fn frame_from_png(png: &[u8], output: Output) -> Result<Frame> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .context("decoding the screenshot PNG")?
        .to_rgba8();
    let (width, height) = image.dimensions();
    let output = fit_output(output, (width, height))?;

    Ok(Frame {
        output,
        width,
        height,
        rgba: image.into_raw(),
    })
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

        let parameters = screenshot_parameters(&token, parent_handle);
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

impl PixelSource for PortalSource {
    fn capture_all(&mut self) -> Result<Vec<Frame>> {
        let uri = self.request()?;
        let png = read_uri(&uri)?;
        let monitors = display_monitors().context("no GDK display to describe the monitors")?;
        let output = pseudo_output(&monitors).context("no monitors to capture")?;

        Ok(vec![frame_from_png(&png, output)?])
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
fn screenshot_parameters(token: &str, parent_window: &str) -> glib::Variant {
    let options = glib::VariantDict::new(None);
    options.insert_value("handle_token", &token.to_variant());
    options.insert_value("interactive", &false.to_variant());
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
        monitors.push(MonitorInfo {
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
        MonitorInfo {
            logical: Rect::new(x, y, width, height),
            scale,
        }
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([255, 0, 0, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .expect("encode png");
        bytes.into_inner()
    }

    fn response(code: u32, uri: Option<&str>) -> glib::Variant {
        let results = glib::VariantDict::new(None);
        if let Some(uri) = uri {
            results.insert_value("uri", &uri.to_variant());
        }

        glib::Variant::tuple_from_iter([code.to_variant(), results.end()])
    }

    #[test]
    fn one_monitor_becomes_one_output() {
        let output = pseudo_output(&[monitor(0, 0, 1600, 1000, 1.0)]).expect("output");

        assert_eq!(output.logical, Rect::new(0, 0, 1600, 1000));
        assert_eq!(output.scale, 1.0);
        assert_eq!(output.transform, Transform::Normal);
        assert!(output.primary);
    }

    #[test]
    fn a_2x_monitor_keeps_its_device_size() {
        let output = pseudo_output(&[monitor(0, 0, 1920, 1080, 2.0)]).expect("output");

        assert_eq!(output.upright_size(), (3840, 2160));
    }

    #[test]
    fn negative_offsets_and_mixed_scales_cover_the_whole_desktop() {
        let output = pseudo_output(&[
            monitor(0, 0, 1920, 1080, 1.0),
            monitor(-1280, 0, 1280, 1024, 1.5),
        ])
        .expect("output");

        assert_eq!(output.logical, Rect::new(-1280, 0, 3200, 1080));
        assert_eq!(
            output.scale, 1.0,
            "the monitor at the origin drives the scale"
        );
    }

    #[test]
    fn no_usable_monitor_means_no_output() {
        assert!(pseudo_output(&[]).is_none());
        assert!(pseudo_output(&[monitor(0, 0, 0, 0, 1.0)]).is_none());
    }

    #[test]
    fn a_matching_image_confirms_a_1x_scale() {
        let output = pseudo_output(&[monitor(0, 0, 1600, 1000, 1.0)]).expect("output");
        let fitted = fit_output(output, (1600, 1000)).expect("fit");

        assert_eq!(fitted.scale, 1.0);
    }

    #[test]
    fn a_2x_image_sets_a_2x_scale_even_if_gdk_reported_1x() {
        let output = pseudo_output(&[monitor(0, 0, 1600, 1000, 1.0)]).expect("output");
        let fitted = fit_output(output, (3200, 2000)).expect("fit");

        assert_eq!(fitted.scale, 2.0);
        assert_eq!(fitted.upright_size(), (3200, 2000));
    }

    #[test]
    fn an_implausible_scale_is_rejected() {
        let output = pseudo_output(&[monitor(0, 0, 1600, 1000, 1.0)]).expect("output");
        let error = fit_output(output, (100, 100)).expect_err("must fail");

        assert!(format!("{error}").contains("outside"), "{error}");
    }

    #[test]
    fn an_image_with_the_wrong_aspect_ratio_is_rejected() {
        let output = pseudo_output(&[monitor(0, 0, 1600, 1000, 1.0)]).expect("output");
        let error = fit_output(output, (1600, 500)).expect_err("must fail");

        assert!(format!("{error}").contains("implies a height"), "{error}");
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
    fn a_png_becomes_a_frame_with_its_pixels() {
        let output = pseudo_output(&[monitor(0, 0, 4, 2, 1.0)]).expect("output");
        let frame = frame_from_png(&png(4, 2), output).expect("frame");

        assert_eq!((frame.width, frame.height), (4, 2));
        assert_eq!(frame.rgba.len(), 4 * 2 * 4);
        assert_eq!(&frame.rgba[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn a_png_that_does_not_match_the_output_is_rejected() {
        let output = pseudo_output(&[monitor(0, 0, 4, 2, 1.0)]).expect("output");
        let error = frame_from_png(&png(4, 4), output).expect_err("must fail");

        assert!(format!("{error}").contains("implies a height"), "{error}");
    }

    #[test]
    fn screenshot_parameters_match_the_portal_signature() {
        let parameters = screenshot_parameters("snip_tux_1", "wayland:exported-handle");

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
