//! GTK application shell.
//!
//! The shell owns the capture flow: hide the window, wait for the server to
//! settle, capture, run the overlay, compose, then open the editor or copy and
//! quit. The pieces it calls are independent and testable; this module is the
//! glue and the only place that knows the order.
//!
//! Single instance comes from `gtk::Application` and the application id, so a
//! second launch re-activates the running process instead of starting a second
//! capture.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use gtk4::prelude::*;

use crate::capture::{self, PixelSource, compose_selection};
use crate::clipboard;
use crate::config::{CaptureMode, Config, FullscreenScope};
use crate::display::{Rect, virtual_bounds};
use crate::editor::{Document, export, window as editor_window};
use crate::overlay::{SelectionMode, x11 as overlay_x11};
use crate::windows;

pub const APP_ID: &str = "io.github.MatteoR23.SnipTux";
pub const APP_NAME: &str = "Snip Tux";

/// How long to wait for a hidden window to actually disappear. A compositor or
/// window manager can take a frame or two, and a screenshot that contains our
/// own window is worthless.
const SETTLE_DELAY: Duration = Duration::from_millis(200);

/// What the command line asked for.
#[derive(Debug, Clone)]
pub struct Startup {
    pub mode: Option<CaptureMode>,
    pub delay: Duration,
    pub open_editor: bool,
    pub exit_after: bool,
    pub config_path: PathBuf,
}

/// Run the GTK application. Blocks until it exits.
pub fn run(startup: Startup) -> glib::ExitCode {
    let application = gtk4::Application::builder().application_id(APP_ID).build();

    let startup = Rc::new(startup);
    application.connect_activate(move |application| {
        activate(application, Rc::clone(&startup));
    });

    // clap already parsed the process arguments; GTK must not parse them again
    // or it rejects our own flags with "Unknown option".
    application.run_with_args::<&str>(&[])
}

fn activate(application: &gtk4::Application, startup: Rc<Startup>) {
    tracing::debug!(mode = ?startup.mode, "activate");
    let config = match Config::load_or_create(&startup.config_path) {
        Ok(config) => config,
        Err(error) => {
            show_error(
                application,
                &format!(
                    "The configuration file {} cannot be used:\n{error:#}",
                    startup.config_path.display()
                ),
            );
            return;
        }
    };

    match startup.mode {
        Some(mode) => begin_capture(application, mode, Rc::clone(&startup), config),
        None => show_launcher(application, startup, config),
    }
}

/// The window shown when no capture mode was requested. It is the entry point
/// until the tray exists (M8).
fn show_launcher(application: &gtk4::Application, startup: Rc<Startup>, config: Config) {
    let window = gtk4::ApplicationWindow::builder()
        .application(application)
        .title(APP_NAME)
        .default_width(360)
        .default_height(240)
        .build();

    let box_ = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    box_.set_margin_top(16);
    box_.set_margin_bottom(16);
    box_.set_margin_start(16);
    box_.set_margin_end(16);

    let label = gtk4::Label::new(Some("Capture"));
    label.add_css_class("title-3");
    box_.append(&label);

    let modes = [
        ("Rectangle", CaptureMode::Rectangle),
        ("Window", CaptureMode::Window),
        ("Fullscreen", CaptureMode::Fullscreen),
        ("Freeform", CaptureMode::Freeform),
    ];

    for (text, mode) in modes {
        let button = gtk4::Button::with_label(text);
        button.set_hexpand(true);
        let application = application.clone();
        let startup = Rc::clone(&startup);
        let config = config.clone();
        let window = window.clone();
        button.connect_clicked(move |_| {
            window.close();
            begin_capture(&application, mode, Rc::clone(&startup), config.clone());
        });
        box_.append(&button);
    }

    let shortcut = gtk4::Label::new(Some(&format!("Shortcut: {}", config.hotkey.accelerator)));
    shortcut.add_css_class("dim-label");
    box_.append(&shortcut);

    window.set_child(Some(&box_));
    window.present();
}

fn begin_capture(
    application: &gtk4::Application,
    mode: CaptureMode,
    startup: Rc<Startup>,
    config: Config,
) {
    for window in application.windows() {
        window.set_visible(false);
    }

    // A capture may run with no window on screen. GtkApplication releases its
    // own hold when the last window closes, and with none ever created the main
    // loop would end before the timeout fires, so hold the application for the
    // duration of the capture.
    tracing::debug!(?mode, "scheduling capture");
    let hold = application.hold();

    let application = application.clone();
    glib::timeout_add_local_once(startup.delay + SETTLE_DELAY, move || {
        match capture(mode, &config) {
            Ok(Some(document)) => finish(application.clone(), document, &startup, &config),
            Ok(None) => {
                // Cancelled: nothing to show, and nothing to keep alive.
                application.quit();
            }
            Err(error) => {
                eprintln!("error: {error:#}");
                show_error(&application, &format!("Capture failed:\n{error:#}"));
            }
        }
        // Releasing the last hold lets the application exit when no window is
        // left, which is the case for a one-shot capture without an editor.
        drop(hold);
    });
}

/// Capture and compose, without touching GTK application state.
fn capture(mode: CaptureMode, config: &Config) -> Result<Option<Document>> {
    let mut source = capture::x11::X11Source::connect()?;
    let outputs = source.outputs()?;
    let bounds = virtual_bounds(&outputs).context("the display reports no outputs")?;
    tracing::debug!(outputs = outputs.len(), ?bounds, "capturing");

    match mode {
        CaptureMode::Fullscreen => {
            let selection = match config.capture.fullscreen_scope {
                FullscreenScope::All => bounds,
                FullscreenScope::Active => outputs
                    .iter()
                    .find(|output| output.primary)
                    .map(|output| output.logical)
                    .unwrap_or(bounds),
            };

            let frames = source.capture_all()?;
            tracing::debug!(frames = frames.len(), "captured for fullscreen");
            let composition = compose_selection(&frames, &outputs, selection)
                .context("the fullscreen selection does not overlap any output")?;
            Ok(Some(Document::from_composition(composition)))
        }
        CaptureMode::Window | CaptureMode::Rectangle | CaptureMode::Freeform => {
            let frames = source.capture_all()?;

            // The window list is read after the capture and before the overlay:
            // the overlay is override-redirect and never appears in either.
            let candidates = if mode == CaptureMode::Window {
                use windows::WindowProvider as _;
                let provider = windows::x11::X11Windows::connect()?;
                let mut list = provider.windows()?;
                // Never offer our own editor as a capture target.
                list.retain(|window| !windows::x11::is_own_class(&window.class));
                if list.is_empty() {
                    anyhow::bail!(
                        "window mode found no capturable windows: the window manager \
                         must support EWMH (_NET_CLIENT_LIST)"
                    );
                }
                list
            } else {
                Vec::new()
            };

            let confirmed = match overlay_x11::select(selection_mode(mode), &frames, &candidates)? {
                overlay_x11::Outcome::Cancelled => return Ok(None),
                overlay_x11::Outcome::Selected(confirmed) => confirmed,
            };

            let mut composition = compose_selection(&frames, &outputs, confirmed.rect)
                .context("the selection does not overlap any output")?;

            if let Some(path) = &confirmed.path {
                composition.apply_freeform_path(path, confirmed.rect);
            }

            Ok(Some(Document::from_composition(composition)))
        }
    }
}

fn finish(application: gtk4::Application, document: Document, startup: &Startup, config: &Config) {
    if config.after_capture.copy {
        if let Err(error) = clipboard::copy_image(&document.render()) {
            tracing::warn!("could not copy to the clipboard: {error:#}");
        }
    }

    if config.after_capture.auto_save {
        match save_document(&document, config) {
            Ok(path) => eprintln!("saved: {}", path.display()),
            Err(error) => eprintln!("error: saving failed: {error:#}"),
        }
    }

    if startup.open_editor {
        editor_window::open(&application, document, config.clone());
        return;
    }

    // No editor: the capture is done, so a one-shot process can exit. Without
    // the tray (M8) there is nothing to stay resident for.
    application.quit();
}

fn save_document(document: &Document, config: &Config) -> Result<PathBuf> {
    let now = glib::DateTime::now_local()?;
    let path = export::unique_path(&export::target_path(
        &config.save.directory_path(),
        &config.save.template,
        config.save.format,
        &now,
    ));

    export::save(
        &document.render(),
        &path,
        config.save.format,
        config.save.jpeg_quality,
    )?;
    Ok(path)
}

/// A minimal error window: no dialogs, so it works before any window exists.
fn show_error(application: &gtk4::Application, message: &str) {
    let window = gtk4::ApplicationWindow::builder()
        .application(application)
        .title(APP_NAME)
        .default_width(560)
        .default_height(240)
        .build();

    let box_ = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    box_.set_margin_top(16);
    box_.set_margin_bottom(16);
    box_.set_margin_start(16);
    box_.set_margin_end(16);

    let label = gtk4::Label::new(Some(message));
    label.set_wrap(true);
    label.set_selectable(true);
    label.set_xalign(0.0);
    box_.append(&label);

    let close = gtk4::Button::with_label("Close");
    let window_clone = window.clone();
    close.connect_clicked(move |_| window_clone.close());
    box_.append(&close);

    window.set_child(Some(&box_));
    window.present();
}

/// Map the config capture mode to the overlay's selection mode.
pub fn selection_mode(mode: CaptureMode) -> SelectionMode {
    match mode {
        CaptureMode::Rectangle => SelectionMode::Rectangle,
        CaptureMode::Window => SelectionMode::Window,
        CaptureMode::Fullscreen => SelectionMode::Fullscreen,
        CaptureMode::Freeform => SelectionMode::Freeform,
    }
}

/// The virtual desktop bounds, for callers that need to pre-size a canvas.
pub fn desktop_bounds(outputs: &[crate::display::Output]) -> Option<Rect> {
    virtual_bounds(outputs)
}

/// Read the configuration for `--doctor`, reporting the parse error instead of
/// failing.
pub fn doctor_config(path: &Path) -> Result<Config> {
    Config::load(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_capture_mode_maps_to_a_selection_mode() {
        assert_eq!(
            selection_mode(CaptureMode::Rectangle),
            SelectionMode::Rectangle
        );
        assert_eq!(selection_mode(CaptureMode::Window), SelectionMode::Window);
        assert_eq!(
            selection_mode(CaptureMode::Fullscreen),
            SelectionMode::Fullscreen
        );
        assert_eq!(
            selection_mode(CaptureMode::Freeform),
            SelectionMode::Freeform
        );
    }
}
