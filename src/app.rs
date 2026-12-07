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

use crate::autostart;
use crate::capture::{self, compose_selection};
use crate::clipboard;
use crate::clipboard_owner;
use crate::config::{CaptureMode, Config, EditorConfig, FullscreenScope, SaveFormat};
use crate::display::{Output, virtual_bounds};
use crate::editor::style::StyleSaver;
use crate::editor::{Document, export, window as editor_window};
use crate::overlay::{self, SelectionMode};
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
    pub config_path: PathBuf,
}

/// Runtime state shared by every activation.
///
/// The supervisor starts a capture by launching this process; `capturing`
/// stops a second activation from stacking another overlay on top of the
/// first.
struct Runtime {
    startup: Startup,
    capturing: Cell<bool>,
    /// The editor style shared by every window, so a choice survives the next
    /// capture. Created on first use, after the configuration is loaded.
    editor_style: RefCell<Option<Rc<RefCell<EditorConfig>>>>,
    style_saver: RefCell<Option<Rc<StyleSaver>>>,
}

/// Run the GTK application. Blocks until it exits.
pub fn run(startup: Startup) -> glib::ExitCode {
    let application = adw::Application::builder().application_id(APP_ID).build();

    application.connect_startup(|_| ui::install_styles());

    let runtime = Rc::new(Runtime {
        startup,
        capturing: Cell::new(false),
        editor_style: RefCell::new(None),
        style_saver: RefCell::new(None),
    });
    application.connect_activate(move |application| {
        activate(application, Rc::clone(&runtime));
    });

    // clap already parsed the process arguments; GTK must not parse them again
    // or it rejects our own flags with "Unknown option".
    application.run_with_args::<&str>(&[])
}

fn activate(application: &adw::Application, runtime: Rc<Runtime>) {
    let mut config = match Config::load_or_create(&runtime.startup.config_path) {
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

    if runtime.capturing.replace(true) {
        // A capture already owns the screen; a second activation must not
        // stack a second canvas on top of it.
        return;
    }

    let mode = runtime.startup.mode.unwrap_or(config.capture.mode);
    tracing::debug!(?mode, "activate: starting capture");

    let wayland = capture::is_wayland_session();
    if wayland && !capture::tray_supported() {
        // No visible tray (GNOME): a background keeper would be invisible.
        config.tray.enabled = false;
    }

    // The one-time question needs an interactive launch: `--no-editor` is the
    // scripting path and must not block on a dialog. When it is skipped,
    // `asked` stays false and the next interactive launch asks.
    if !config.tray.asked && runtime.startup.open_editor && capture::tray_supported() {
        ask_about_tray(application, mode, Rc::clone(&runtime), config);
        return;
    }

    // Warm the clipboard keeper before the user selects a region, so the copy
    // at the end of the capture does not have to wait for a cold process.
    let policy = clipboard::policy(clipboard::manager_available(), config.tray.enabled, wayland);
    if policy == clipboard::Policy::OwnSelection && config.after_capture.copy {
        clipboard_owner::ensure_running(&runtime.startup.config_path);
    }

    begin_capture(application, mode, Rc::clone(&runtime), config);
}

/// Ask once whether the background clipboard keeper is wanted.
///
/// The question is shown even when a manager is running, as requested: the
/// answer is the user's, and the default reflects whether the tray has a job.
fn ask_about_tray(
    application: &adw::Application,
    mode: CaptureMode,
    runtime: Rc<Runtime>,
    config: Config,
) {
    let manager = clipboard::manager_available();
    let body = if manager {
        "A clipboard manager is running, so a copied image survives after Snip Tux \
         closes. A tray icon is not needed for the clipboard. Do you still want one to \
         start captures?"
    } else {
        "No clipboard manager is running. Without one, a copied image is lost when \
         Snip Tux closes. Keeping Snip Tux in the background with a tray icon preserves \
         the last image. Enable it?"
    };

    let dialog = adw::AlertDialog::builder()
        .heading("Clipboard and tray")
        .body(body)
        .default_response(if manager { "no" } else { "yes" })
        .close_response("no")
        .build();
    dialog.add_responses(&[("yes", "Keep in background"), ("no", "No background")]);

    let application = application.clone();
    let hold = application.hold();
    dialog.choose(
        None::<&gtk4::Widget>,
        gio::Cancellable::NONE,
        move |response| {
            let enabled = response == "yes";

            let mut config = config;
            config.tray.enabled = enabled;
            config.tray.asked = true;
            if let Err(error) = config.save(&runtime.startup.config_path) {
                tracing::warn!("could not save the tray choice: {error:#}");
            }

            if enabled {
                if let Err(error) = autostart::enable() {
                    tracing::warn!("could not install the autostart entry: {error:#}");
                }
                clipboard_owner::ensure_running(&runtime.startup.config_path);
            } else if let Err(error) = autostart::disable() {
                tracing::warn!("could not remove the autostart entry: {error:#}");
            }

            begin_capture(&application, mode, Rc::clone(&runtime), config);
            drop(hold);
        },
    );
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
        match capture(mode, &config) {
            Ok(Some(document)) => {
                runtime.capturing.set(false);
                finish(
                    application.clone(),
                    document,
                    &runtime.startup,
                    &config,
                    Rc::clone(&style),
                    Rc::clone(&saver),
                );
            }
            Ok(None) => {
                runtime.capturing.set(false);
                // Cancelled: nothing to show.
                application.quit();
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
    let mut source = capture::connect()?;
    let frames = source.capture_all()?;
    let outputs: Vec<Output> = frames.iter().map(|frame| frame.output.clone()).collect();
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

            let composition = compose_selection(&frames, &outputs, selection)
                .context("the fullscreen selection does not overlap any output")?;
            Ok(Some(Document::from_composition(composition)))
        }
        CaptureMode::Window | CaptureMode::Rectangle | CaptureMode::Freeform => {
            let wayland = capture::is_wayland_session();
            // Wayland has no portable window enumeration: the candidates are an
            // X11-only provider. The overlay still lets the user frame the
            // window by hand.
            let candidates = if wayland {
                Vec::new()
            } else {
                capturable_windows()
            };
            if mode == CaptureMode::Window && candidates.is_empty() {
                if wayland {
                    anyhow::bail!(
                        "window mode is not available on Wayland: select the window with the rectangle"
                    );
                }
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
    style: Rc<RefCell<EditorConfig>>,
    saver: Rc<StyleSaver>,
) {
    // A manager can appear (or disappear) between the start of the capture and
    // this point, so the policy is recomputed here.
    let policy = clipboard::policy(
        clipboard::manager_available(),
        config.tray.enabled,
        capture::is_wayland_session(),
    );
    let copy = config.after_capture.copy && policy != clipboard::Policy::SaveOnly;

    // Render once: the save borrows the image, the clipboard takes ownership
    // of the same buffer, and the editor keeps the document.
    let mut rendered = if copy || config.after_capture.auto_save {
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

    if copy {
        if let Some(image) = rendered.take() {
            copy_with_policy(image, policy, config, startup);
        }
    }

    if startup.open_editor && config.after_capture.open_editor {
        editor_window::open(&application, document, config.clone(), style, saver);
        return;
    }

    // No editor: the capture is done. The supervisor starts a fresh process
    // for the next shortcut, so this one exits.
    application.quit();
}

/// Copy according to the effective policy, with GDK as the safety net.
fn copy_with_policy(
    image: RgbaImage,
    policy: clipboard::Policy,
    config: &Config,
    startup: &Startup,
) {
    match policy {
        clipboard::Policy::ViaManager => {
            if let Err(error) = clipboard::copy_image(image) {
                tracing::warn!("could not copy to the clipboard: {error:#}");
            }
        }
        clipboard::Policy::OwnSelection => {
            let png = match export::encode(&image, SaveFormat::Png, config.save.jpeg_quality) {
                Ok(png) => png,
                Err(error) => {
                    tracing::warn!("could not encode the clipboard image: {error:#}");
                    if let Err(error) = clipboard::copy_image(image) {
                        tracing::warn!("could not copy to the clipboard: {error:#}");
                    }
                    return;
                }
            };
            match clipboard_owner::offer(png, &startup.config_path) {
                Ok(()) => {}
                Err(error) => {
                    tracing::warn!("could not reach the clipboard supervisor: {error:#}");
                    if let Err(error) = clipboard::copy_image(image) {
                        tracing::warn!("could not copy to the clipboard: {error:#}");
                    }
                }
            }
        }
        clipboard::Policy::SaveOnly => {}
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
