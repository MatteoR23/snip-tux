//! GTK application shell.
//!
//! The shell owns the capture flow: capture first, overlay immediately, compose,
//! then open the editor or copy and quit. Like the Windows 11 Snipping Tool,
//! there is no launcher window in the way: a single invocation is a single
//! capture, and the floating bar over the frozen desktop switches the mode.
//!
//! Single instance comes from `adw::Application` and the application id, so a
//! second launch re-activates the running process instead of starting a second
//! capture.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::capture::{self, PixelSource, compose_selection};
use crate::clipboard;
use crate::config::{CaptureMode, Config, FullscreenScope};
use crate::display::virtual_bounds;
use crate::editor::{Document, export, window as editor_window};
use crate::overlay::{SelectionMode, x11 as overlay_x11};
use crate::ui;
use crate::windows;

pub const APP_ID: &str = "io.github.MatteoR23.SnipTux";
pub const APP_NAME: &str = "Snip Tux";

/// How long to wait for the desktop to settle before grabbing pixels. A
/// compositor or window manager can take a frame or two, and a screenshot that
/// contains our own window is worthless.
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
    let application = adw::Application::builder().application_id(APP_ID).build();

    application.connect_startup(|_| ui::install_styles());

    let startup = Rc::new(startup);
    application.connect_activate(move |application| {
        activate(application, Rc::clone(&startup));
    });

    // clap already parsed the process arguments; GTK must not parse them again
    // or it rejects our own flags with "Unknown option".
    application.run_with_args::<&str>(&[])
}

fn activate(application: &adw::Application, startup: Rc<Startup>) {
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

    let mode = startup.mode.unwrap_or(config.capture.mode);
    tracing::debug!(?mode, "activate: starting capture");
    begin_capture(application, mode, Rc::clone(&startup), config);
}

fn begin_capture(
    application: &adw::Application,
    mode: CaptureMode,
    startup: Rc<Startup>,
    config: Config,
) {
    // The capture runs with no window on screen. GtkApplication releases its own
    // hold when the last window closes, and with none ever created the main loop
    // would end before the timeout fires, so hold the application for the
    // duration of the capture.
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

/// Windows that can be captured right now.
///
/// Failures are not fatal: without EWMH the list is empty, rectangle capture
/// still works, and the overlay says that window mode has nothing to offer.
fn capturable_windows() -> Vec<windows::WindowInfo> {
    use windows::WindowProvider as _;

    let provider = match windows::x11::X11Windows::connect() {
        Ok(provider) => provider,
        Err(error) => {
            tracing::warn!("cannot read windows: {error:#}");
            return Vec::new();
        }
    };

    match provider.windows() {
        Ok(mut list) => {
            // Never offer our own editor as a capture target.
            list.retain(|window| !windows::x11::is_own_class(&window.class));
            list
        }
        Err(error) => {
            tracing::warn!("cannot read windows: {error:#}");
            Vec::new()
        }
    }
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

            // Always read the window list, not just when the capture starts in
            // window mode: the floating bar can switch to it afterwards, and an
            // empty list would make that switch silently useless.
            let candidates = capturable_windows();
            if mode == CaptureMode::Window && candidates.is_empty() {
                anyhow::bail!(
                    "window mode found no capturable windows: the window manager \
                     must support EWMH (_NET_CLIENT_LIST)"
                );
            }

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

fn finish(application: adw::Application, document: Document, startup: &Startup, config: &Config) {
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

    if startup.open_editor && config.after_capture.open_editor {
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
fn show_error(application: &adw::Application, message: &str) {
    let window = adw::ApplicationWindow::builder()
        .application(application)
        .title(APP_NAME)
        .default_width(560)
        .default_height(220)
        .build();

    let toolbar_view = adw::ToolbarView::new();
    toolbar_view.add_top_bar(&adw::HeaderBar::new());

    let box_ = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    box_.set_margin_top(24);
    box_.set_margin_bottom(24);
    box_.set_margin_start(18);
    box_.set_margin_end(18);

    let label = gtk4::Label::new(Some(message));
    label.set_wrap(true);
    label.set_selectable(true);
    label.set_xalign(0.0);
    box_.append(&label);

    let close = gtk4::Button::with_label("Close");
    close.set_halign(gtk4::Align::End);
    close.add_css_class("suggested-action");
    let window_clone = window.clone();
    close.connect_clicked(move |_| window_clone.close());
    box_.append(&close);

    toolbar_view.set_content(Some(&box_));
    window.set_content(Some(&toolbar_view));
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
