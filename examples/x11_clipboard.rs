//! Headless check for the clipboard owner.
//!
//! Sends a noisy PNG to the running supervisor through `OfferImage`, then reads
//! the clipboard back with GDK in this process. The image is larger than the
//! maximum X11 request, so a correct result also exercises INCR.
//!
//! Run it under `dbus-run-session`, with `DISPLAY` on an X server and the
//! supervisor already started:
//!
//! ```text
//! snip-tux --resident --config /tmp/probe.toml &
//! x11_clipboard /tmp/probe.toml
//! ```
//!
//! Prints `PASS` when the clipboard returns the same image.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use gdk4::prelude::*;
use glib::variant::ToVariant;
use image::RgbaImage;

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;

fn main() -> Result<()> {
    let config = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/tmp/snip-tux-clipboard.toml".to_owned());
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        bail!("run this under dbus-run-session");
    }
    if std::env::var_os("DISPLAY").is_none() {
        bail!("DISPLAY is not set");
    }

    // A noisy image compresses badly, so the PNG stays far above the X11
    // request limit and the owner has to use INCR.
    let image = noisy_image();
    let png = snip_tux::editor::export::encode(&image, snip_tux::config::SaveFormat::Png, 92)?;
    println!("png: {} bytes", png.len());
    if png.len() < 512 * 1024 {
        bail!("the probe image is too small to exercise INCR");
    }
    if snip_tux::clipboard::manager_available() {
        bail!("a clipboard manager is running: the probe needs the supervisor path");
    }

    wait_for_supervisor(Duration::from_secs(3))?;
    snip_tux::clipboard_owner::offer(png, Path::new(&config))?;

    gtk4::init().context("initializing GTK for the clipboard read")?;
    let display = gdk4::Display::default().context("no display for the clipboard read")?;
    let clipboard = display.clipboard();

    let context = glib::MainContext::default();
    let _guard = context.acquire().ok();
    let main_loop = glib::MainLoop::new(None, false);
    let result = Rc::new(RefCell::new(None));
    clipboard.read_texture_async(gio::Cancellable::NONE, {
        let main_loop = main_loop.clone();
        let result = Rc::clone(&result);
        move |read| {
            *result.borrow_mut() = Some(read);
            main_loop.quit();
        }
    });
    glib::timeout_add_local_once(Duration::from_secs(5), {
        let main_loop = main_loop.clone();
        move || main_loop.quit()
    });
    main_loop.run();

    let read = result
        .borrow_mut()
        .take()
        .context("the clipboard read timed out")?;
    let texture = read?.context("the clipboard offers no texture")?;
    if texture.width() != WIDTH as i32 || texture.height() != HEIGHT as i32 {
        bail!(
            "wrong size: {}x{} instead of {WIDTH}x{HEIGHT}",
            texture.width(),
            texture.height()
        );
    }

    let expected = image_sum(&image);
    let actual = texture_sum(&texture);
    if expected != actual {
        bail!("content mismatch: expected sum {expected}, got {actual}");
    }

    println!("PASS");
    Ok(())
}

/// Deterministic noise: it defeats PNG compression on purpose.
fn noisy_image() -> RgbaImage {
    RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let value = (x.wrapping_mul(31).wrapping_add(y.wrapping_mul(17)) % 256) as u8;
        image::Rgba([value, value.wrapping_mul(3), value ^ 0x5a, 255])
    })
}

fn image_sum(image: &RgbaImage) -> u64 {
    image.pixels().fold(0u64, |sum, pixel| {
        sum.wrapping_add(u64::from(pixel[0]) + u64::from(pixel[1]) * 3 + u64::from(pixel[2]) * 7)
    })
}

fn texture_sum(texture: &gdk4::Texture) -> u64 {
    let (bytes, stride) = gdk4::TextureDownloader::new(texture).download_bytes();
    let data = bytes.as_ref();
    let mut sum = 0u64;
    for y in 0..HEIGHT as usize {
        let row = &data[y * stride..y * stride + WIDTH as usize * 4];
        for pixel in row.chunks_exact(4) {
            sum = sum.wrapping_add(
                u64::from(pixel[0]) + u64::from(pixel[1]) * 3 + u64::from(pixel[2]) * 7,
            );
        }
    }
    sum
}

fn wait_for_supervisor(timeout: Duration) -> Result<()> {
    let connection = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .context("connecting to the session bus")?;
    let parameters = glib::Variant::tuple_from_iter([snip_tux::resident::BUS_NAME.to_variant()]);
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let owned = connection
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
            .unwrap_or(false);
        if owned {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    bail!("the supervisor is not running")
}
