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

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use gtk4::prelude::*;
use image::RgbaImage;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::capture::{self, PixelSource, compose_selection};
use crate::clipboard;
use crate::config::{CaptureMode, Config, EditorConfig, FullscreenScope};
use crate::display::virtual_bounds;
use crate::editor::style::StyleSaver;
use crate::editor::{Document, export, window as editor_window};
use crate::hotkey;
use crate::overlay::{self, SelectionMode};
use crate::tray;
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
    /// Stay in the background when the tray or the shortcut is active.
    ///
    /// `--no-resident` turns this off, which is what a script that waits for
    /// the command to finish needs.
    pub resident: bool,
    /// Do not capture on the first activation: that is the autostart path.
    pub resident_only: bool,
    pub config_path: PathBuf,
}

/// Runtime state shared by every activation.
///
/// The tray and the shortcut both start a capture by emitting `activate`, which
/// is the same path a second launch takes. `resident` keeps the process alive
/// with no window; `capturing` stops a tray click from stacking a second
/// overlay on top of the first.
struct Runtime {
    startup: Startup,
    resident: RefCell<Option<Resident>>,
    capturing: Cell<bool>,
    /// The editor style shared by every window, so a choice survives the next
    /// capture. Created on first use, after the configuration is loaded.
    editor_style: RefCell<Option<Rc<RefCell<EditorConfig>>>>,
    style_saver: RefCell<Option<Rc<StyleSaver>>>,
    /// False after the first activation, so `--resident` captures only from
    /// the second one (a hotkey or tray click) onwards.
    first_activation: Cell<bool>,
}

/// What keeps the process alive in the background.
///
/// Dropping it releases the application hold and removes the tray and the
/// grab, so quitting is a single `application.quit()` away.
struct Resident {
    _hotkey: Option<hotkey::Hotkey>,
    _tray: Option<tray::Tray>,
    _hold: gio::ApplicationHoldGuard,
}

/// Run the GTK application. Blocks until it exits.
pub fn run(startup: Startup) -> glib::ExitCode {
    let application = adw::Application::builder().application_id(APP_ID).build();

    application.connect_startup(|_| ui::install_styles());

    let runtime = Rc::new(Runtime {
        startup,
        resident: RefCell::new(None),
        capturing: Cell::new(false),
        editor_style: RefCell::new(None),
        style_saver: RefCell::new(None),
        first_activation: Cell::new(true),
    });
    application.connect_activate(move |application| {
        activate(application, Rc::clone(&runtime));
    });

    // clap already parsed the process arguments; GTK must not parse them again
    // or it rejects our own flags with "Unknown option".
    application.run_with_args::<&str>(&[])
}

fn activate(application: &adw::Application, runtime: Rc<Runtime>) {
    let config = match Config::load_or_create(&runtime.startup.config_path) {
        Ok(config) => config,
        Err(error) => {
            show_error(
                application,
                &format!(
                    "The configuration file {} cannot be used:\n{error:#}",
                    runtime.startup.config_path.display()
                ),
            );
            return;
        }
    };

    ensure_resident(application, &runtime, &config);

    if runtime.startup.resident_only && runtime.first_activation.replace(false) {
        if runtime.resident.borrow().is_none() {
            eprintln!(
                "warning: --resident started no tray and no shortcut: enable \
                 [tray].enabled or [hotkey].enabled, or run without --resident"
            );
        }
        return;
    }
    runtime.first_activation.set(false);

    if runtime.capturing.replace(true) {
        // A capture already owns the screen; a tray click must not stack a
        // second canvas on top of it.
        return;
    }

    let mode = runtime.startup.mode.unwrap_or(config.capture.mode);
    tracing::debug!(?mode, "activate: starting capture");
    begin_capture(application, mode, Rc::clone(&runtime), config);
}

/// Install the tray and the shortcut once, and keep the process alive if
/// either of them is active.
fn ensure_resident(application: &adw::Application, runtime: &Runtime, config: &Config) {
    if !runtime.startup.resident {
        return;
    }
    if runtime.resident.borrow().is_some() {
        return;
    }
    if !config.tray.enabled && !config.hotkey.enabled {
        return;
    }

    let hold = application.hold();

    let hotkey = if config.hotkey.enabled {
        let application = application.clone();
        match hotkey::Hotkey::install(&config.hotkey.accelerator, move || {
            application.activate();
        }) {
            Ok(hotkey) => Some(hotkey),
            Err(error) => {
                // Losing the shortcut must not cost the tray or the capture.
                eprintln!("warning: the global shortcut is unavailable: {error:#}");
                None
            }
        }
    } else {
        None
    };

    let tray = if config.tray.enabled {
        let capture_application = application.clone();
        let quit_application = application.clone();
        match tray::install(
            move || capture_application.activate(),
            move || quit_application.quit(),
        ) {
            Ok(tray) => Some(tray),
            Err(error) => {
                eprintln!("warning: the tray icon is unavailable: {error:#}");
                None
            }
        }
    } else {
        None
    };

    if hotkey.is_none() && tray.is_none() {
        // Nothing is listening: behave like the one-shot tool and let the
        // process exit instead of lingering invisibly.
        drop(hold);
        return;
    }

    tracing::debug!(
        hotkey = hotkey.is_some(),
        tray = tray.is_some(),
        "running resident"
    );
    *runtime.resident.borrow_mut() = Some(Resident {
        _hotkey: hotkey,
        _tray: tray,
        _hold: hold,
    });
}

impl Runtime {
    /// The shared editor style and its writer, created on first use.
    fn style(&self, editor: EditorConfig) -> (Rc<RefCell<EditorConfig>>, Rc<StyleSaver>) {
        let mut style = self.editor_style.borrow_mut();
        if style.is_none() {
            *style = Some(Rc::new(RefCell::new(editor)));
            *self.style_saver.borrow_mut() =
                Some(StyleSaver::new(self.startup.config_path.clone()));
        }

        (
            Rc::clone(style.as_ref().expect("initialised above")),
            Rc::clone(
                self.style_saver
                    .borrow()
                    .as_ref()
                    .expect("initialised above"),
            ),
        )
    }
}

fn begin_capture(
    application: &adw::Application,
    mode: CaptureMode,
    runtime: Rc<Runtime>,
    config: Config,
) {
    let (style, saver) = runtime.style(config.editor.clone());
    // The capture runs with no window on screen. GtkApplication releases its own
    // hold when the last window closes, and with none ever created the main loop
    // would end before the timeout fires, so hold the application for the
    // duration of the capture.
    let hold = application.hold();

    let application = application.clone();
    glib::timeout_add_local_once(runtime.startup.delay + SETTLE_DELAY, move || {
        let resident = runtime.resident.borrow().is_some();
        match capture(mode, &config) {
            Ok(Some(document)) => {
                runtime.capturing.set(false);
                finish(
                    application.clone(),
                    document,
                    &runtime.startup,
                    &config,
                    resident,
                    Rc::clone(&style),
                    Rc::clone(&saver),
                );
            }
            Ok(None) => {
                runtime.capturing.set(false);
                // Cancelled: nothing to show. A resident process stays for the
                // next shortcut, a one-shot one exits.
                if !resident {
                    application.quit();
                }
            }
            Err(error) => {
                runtime.capturing.set(false);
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

            let confirmed = match overlay::select(selection_mode(mode), &frames, &candidates)? {
                overlay::Outcome::Cancelled => return Ok(None),
                overlay::Outcome::Selected(confirmed) => confirmed,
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

fn finish(
    application: adw::Application,
    document: Document,
    startup: &Startup,
    config: &Config,
    resident: bool,
    style: Rc<RefCell<EditorConfig>>,
    saver: Rc<StyleSaver>,
) {
    // Render once: the save borrows the image, the clipboard takes ownership
    // of the same buffer, and the editor keeps the document.
    let mut rendered = if config.after_capture.copy || config.after_capture.auto_save {
        Some(document.render())
    } else {
        None
    };

    if config.after_capture.auto_save {
        if let Some(image) = rendered.as_ref() {
            match save_image(image, config) {
                Ok(path) => eprintln!("saved: {}", path.display()),
                Err(error) => eprintln!("error: saving failed: {error:#}"),
            }
        }
    }

    if config.after_capture.copy {
        if let Some(image) = rendered.take() {
            if let Err(error) = clipboard::copy_image(image) {
                tracing::warn!("could not copy to the clipboard: {error:#}");
            }
        }
    }

    if startup.open_editor && config.after_capture.open_editor {
        editor_window::open(&application, document, config.clone(), style, saver);
        return;
    }

    // No editor: the capture is done. A resident process keeps owning the
    // clipboard selection and waits for the next shortcut; a one-shot one exits.
    if !resident {
        application.quit();
    }
}

fn save_image(image: &RgbaImage, config: &Config) -> Result<PathBuf> {
    let now = glib::DateTime::now_local()?;
    let path = export::unique_path(&export::target_path(
        &config.save.directory_path(),
        &config.save.template,
        config.save.format,
        &now,
    ));

    export::save(image, &path, config.save.format, config.save.jpeg_quality)?;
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
    ui::apply_window_icon(&window);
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
