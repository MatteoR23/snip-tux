//! GTK application shell.
//!
//! The shell owns the capture flow: capture first, overlay immediately, compose,
//! then open the editor or copy and quit. There is no launcher window in the
//! way: a single invocation is a single capture, and the floating bar over the
//! frozen desktop switches the mode.
//!
//! Single instance comes from `adw::Application` and the application id, but
//! the UI session adds the Windows 11 Snipping Tool rule: one window and one
//! capture session. A second activation discards the current capture (editor
//! or overlay in progress) and starts a new capture in the same window; it
//! never opens a second window and never copies the old image again.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use gio::prelude::ApplicationExtManual as _;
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
use crate::overlay::{self, CancelToken, SelectionMode};
use crate::ui;
use crate::windows;

pub const APP_ID: &str = "io.github.MatteoR23.snip_tux";
pub const APP_NAME: &str = "Snip Tux";

/// How long to wait for the desktop to settle before grabbing pixels. A
/// compositor or window manager can take a frame or two, and a screenshot that
/// contains our own window is worthless.
const SETTLE_DELAY: Duration = Duration::from_millis(200);

/// Internal arguments used to forward the parsed activation options through
/// GApplication's `command-line` signal to the primary instance.
const ARG_MODE: &str = "--snip-tux-activation-mode";
const ARG_DELAY: &str = "--snip-tux-activation-delay";
const ARG_NO_EDITOR: &str = "--snip-tux-activation-no-editor";
const ARG_CONFIG: &str = "--snip-tux-activation-config";

/// What the command line asked for.
#[derive(Debug, Clone)]
pub struct Startup {
    pub mode: Option<CaptureMode>,
    pub delay: Duration,
    pub open_editor: bool,
    pub config_path: PathBuf,
}

/// The single UI session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UiState {
    Idle,
    Capturing,
    Editing,
}

/// What one activation should do to the single UI session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivationPlan {
    Start,
    DiscardAndStart,
    RestartCapture,
}

/// Pure state machine for the one-window session.
#[derive(Debug)]
struct Session {
    state: UiState,
    generation: u64,
    restart: bool,
}

impl Session {
    fn new() -> Self {
        Self {
            state: UiState::Idle,
            generation: 0,
            restart: false,
        }
    }

    #[cfg(test)]
    fn state(&self) -> UiState {
        self.state
    }

    fn generation(&self) -> u64 {
        self.generation
    }

    fn start_generation(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1).max(1);
        self.state = UiState::Capturing;
        self.restart = false;
        self.generation
    }

    fn activate(&mut self) -> ActivationPlan {
        match self.state {
            UiState::Idle => {
                self.start_generation();
                ActivationPlan::Start
            }
            UiState::Editing => {
                self.start_generation();
                ActivationPlan::DiscardAndStart
            }
            UiState::Capturing => {
                self.restart = true;
                ActivationPlan::RestartCapture
            }
        }
    }

    fn restart_pending(&self) -> bool {
        self.restart
    }

    fn clear_restart(&mut self) {
        self.restart = false;
    }

    /// Turn a pending restart into a fresh capture generation.
    fn begin_pending_restart(&mut self) -> bool {
        if !self.restart_pending() {
            return false;
        }
        self.start_generation();
        true
    }

    fn finish_capture(&mut self, generation: u64) -> bool {
        if self.state != UiState::Capturing || self.generation != generation {
            return false;
        }
        self.state = UiState::Editing;
        true
    }

    fn cancel_capture(&mut self, generation: u64) -> bool {
        if self.state != UiState::Capturing || self.generation != generation {
            return false;
        }
        self.state = UiState::Idle;
        true
    }

    fn fail_capture(&mut self, generation: u64) -> bool {
        if self.state != UiState::Capturing || self.generation != generation {
            return false;
        }
        self.state = UiState::Editing;
        true
    }

    fn set_editing(&mut self) {
        self.state = UiState::Editing;
        self.restart = false;
    }

    fn set_idle(&mut self) {
        self.state = UiState::Idle;
        self.restart = false;
    }

    fn editor_closed(&mut self) {
        if self.state == UiState::Editing {
            self.state = UiState::Idle;
        }
    }
}

/// Runtime state shared by every activation.
struct Runtime {
    startup: RefCell<Startup>,
    session: RefCell<Session>,
    /// Cancellation handle for the capture/overlay currently in flight.
    active_cancel: RefCell<Option<CancelToken>>,
    /// The single application window, reused for every capture.
    window: RefCell<Option<editor_window::EditorWindow>>,
    /// The editor style shared by every window, so a choice survives the next
    /// capture. Created on first use, after the configuration is loaded.
    editor_style: RefCell<Option<Rc<RefCell<EditorConfig>>>>,
    style_saver: RefCell<Option<Rc<StyleSaver>>>,
}

impl Runtime {
    fn new(startup: Startup) -> Self {
        Self {
            startup: RefCell::new(startup),
            session: RefCell::new(Session::new()),
            active_cancel: RefCell::new(None),
            window: RefCell::new(None),
            editor_style: RefCell::new(None),
            style_saver: RefCell::new(None),
        }
    }

    fn startup(&self) -> Startup {
        self.startup.borrow().clone()
    }

    fn set_startup(&self, startup: Startup) {
        *self.startup.borrow_mut() = startup;
    }

    fn cancel_active_capture(&self) {
        let cancel = self.active_cancel.borrow().clone();
        if let Some(cancel) = cancel {
            cancel.cancel();
        }
    }

    /// The shared editor style and its writer, created on first use.
    fn style(&self, editor: EditorConfig) -> (Rc<RefCell<EditorConfig>>, Rc<StyleSaver>) {
        let mut style = self.editor_style.borrow_mut();
        if style.is_none() {
            *style = Some(Rc::new(RefCell::new(editor)));
            *self.style_saver.borrow_mut() =
                Some(StyleSaver::new(self.startup.borrow().config_path.clone()));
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

/// Encode the activation options for GApplication's command-line forwarding.
///
/// The first element is `argv[0]`: `g_application_run` treats it as the
/// program name, not as an option to parse.
fn startup_args(startup: &Startup) -> Vec<String> {
    let mut args = vec!["snip-tux".to_owned()];
    if let Some(mode) = startup.mode {
        args.push(ARG_MODE.to_owned());
        args.push(mode_arg(mode).to_owned());
    }
    args.push(ARG_DELAY.to_owned());
    args.push(startup.delay.as_secs().to_string());
    if !startup.open_editor {
        args.push(ARG_NO_EDITOR.to_owned());
    }
    args.push(ARG_CONFIG.to_owned());
    args.push(startup.config_path.to_string_lossy().into_owned());
    args
}

fn mode_arg(mode: CaptureMode) -> &'static str {
    match mode {
        CaptureMode::Rectangle => "rectangle",
        CaptureMode::Window => "window",
        CaptureMode::Fullscreen => "fullscreen",
        CaptureMode::Freeform => "freeform",
    }
}

fn parse_mode(value: &str) -> Option<CaptureMode> {
    match value {
        "rectangle" => Some(CaptureMode::Rectangle),
        "window" => Some(CaptureMode::Window),
        "fullscreen" => Some(CaptureMode::Fullscreen),
        "freeform" => Some(CaptureMode::Freeform),
        _ => None,
    }
}

/// Decode the forwarded activation options. Unknown tokens (including argv[0])
/// are ignored; if no activation token is present the fallback is kept.
fn startup_from_args(args: &[String], fallback: &Startup) -> Startup {
    let mut saw_any = false;
    let mut mode = None;
    let mut delay = Duration::ZERO;
    let mut open_editor = true;
    let mut config_path = fallback.config_path.clone();

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            ARG_MODE => {
                saw_any = true;
                mode = iter.next().and_then(|value| parse_mode(value));
            }
            ARG_DELAY => {
                saw_any = true;
                delay = iter
                    .next()
                    .and_then(|value| value.parse::<u64>().ok())
                    .map(Duration::from_secs)
                    .unwrap_or(Duration::ZERO);
            }
            ARG_NO_EDITOR => {
                saw_any = true;
                open_editor = false;
            }
            ARG_CONFIG => {
                saw_any = true;
                if let Some(value) = iter.next() {
                    config_path = PathBuf::from(value);
                }
            }
            _ => {}
        }
    }

    if !saw_any {
        return fallback.clone();
    }

    Startup {
        mode,
        delay,
        open_editor,
        config_path,
    }
}

/// Run the GTK application. Blocks until it exits.
pub fn run(startup: Startup) -> glib::ExitCode {
    let application = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    application.connect_startup(|_| ui::install_styles());

    let runtime = Rc::new(Runtime::new(startup));
    let args = startup_args(&runtime.startup());

    {
        let runtime = Rc::clone(&runtime);
        application.connect_command_line(move |application, command_line| {
            let arguments: Vec<String> = command_line
                .arguments()
                .iter()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect();
            let fallback = runtime.startup();
            runtime.set_startup(startup_from_args(&arguments, &fallback));
            application.activate();
            glib::ExitCode::SUCCESS
        });
    }

    application.connect_activate(move |application| {
        activate(application, Rc::clone(&runtime));
    });

    // clap already parsed the process arguments; GTK must not parse them again
    // or it rejects our own flags with "Unknown option". The internal activation
    // tokens are only for the command-line signal forwarding.
    application.run_with_args(&args)
}

fn activate(application: &adw::Application, runtime: Rc<Runtime>) {
    let plan = runtime.session.borrow_mut().activate();
    match plan {
        ActivationPlan::Start => {}
        ActivationPlan::DiscardAndStart => {
            discard_current_capture(&runtime);
        }
        ActivationPlan::RestartCapture => {
            runtime.cancel_active_capture();
            return;
        }
    }

    start_activation(application, runtime);
}

/// Discard the current editor document and hide the shared window. Nothing is
/// saved to disk, flushed or copied: the next capture replaces it.
fn discard_current_capture(runtime: &Runtime) {
    if let Some(window) = runtime.window.borrow().as_ref() {
        editor_window::discard(window);
    }
}

fn start_activation(application: &adw::Application, runtime: Rc<Runtime>) {
    let startup = runtime.startup();
    let mut config = match Config::load_or_create(&startup.config_path) {
        Ok(config) => config,
        Err(error) => {
            show_error(
                application,
                &runtime,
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

    let wayland = capture::is_wayland_session();
    if wayland && !capture::tray_supported() {
        // No visible tray (GNOME): a background keeper would be invisible.
        config.tray.enabled = false;
    }

    // The one-time question needs an interactive launch: `--no-editor` is the
    // scripting path and must not block on a dialog. When it is skipped,
    // `asked` stays false and the next interactive launch asks.
    if !config.tray.asked && startup.open_editor && capture::tray_supported() {
        ask_about_tray(application, mode, Rc::clone(&runtime), config);
        return;
    }

    // Warm the clipboard keeper before the user selects a region, so the copy
    // at the end of the capture does not have to wait for a cold process.
    let policy = clipboard::policy(clipboard::manager_available(), config.tray.enabled, wayland);
    if policy == clipboard::Policy::OwnSelection && config.after_capture.copy {
        clipboard_owner::ensure_running(&startup.config_path);
    }

    begin_capture(application, mode, runtime, config);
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
            let config_path = runtime.startup.borrow().config_path.clone();
            if let Err(error) = config.save(&config_path) {
                tracing::warn!("could not save the tray choice: {error:#}");
            }

            if enabled {
                if let Err(error) = autostart::enable() {
                    tracing::warn!("could not install the autostart entry: {error:#}");
                }
                clipboard_owner::ensure_running(&config_path);
            } else if let Err(error) = autostart::disable() {
                tracing::warn!("could not remove the autostart entry: {error:#}");
            }

            begin_capture(&application, mode, Rc::clone(&runtime), config);
            drop(hold);
        },
    );
}

fn begin_capture(
    application: &adw::Application,
    mode: CaptureMode,
    runtime: Rc<Runtime>,
    config: Config,
) {
    let (style, saver) = runtime.style(config.editor.clone());
    let startup = runtime.startup();
    let generation = {
        let mut session = runtime.session.borrow_mut();
        session.clear_restart();
        session.generation()
    };

    // The capture runs with no window on screen. GtkApplication releases its own
    // hold when the last window closes, and with none ever created the main loop
    // would end before the timeout fires, so hold the application for the
    // duration of the capture (and across a restart).
    let hold = application.hold();
    let cancel = CancelToken::new();
    *runtime.active_cancel.borrow_mut() = Some(cancel.clone());

    let application = application.clone();
    let runtime = Rc::clone(&runtime);
    glib::timeout_add_local_once(startup.delay + SETTLE_DELAY, move || {
        // A second activation arrived during the settle delay: skip the old
        // capture and start the new one before releasing the old hold.
        if runtime.session.borrow_mut().begin_pending_restart() {
            runtime.active_cancel.borrow_mut().take();
            start_activation(&application, Rc::clone(&runtime));
            drop(hold);
            return;
        }

        let result = capture(mode, &config, &cancel);
        runtime.active_cancel.borrow_mut().take();

        // A second activation during the overlay discards this result (even a
        // just-confirmed selection) and starts a fresh capture without copying.
        if runtime.session.borrow_mut().begin_pending_restart() {
            drop(result);
            start_activation(&application, Rc::clone(&runtime));
            drop(hold);
            return;
        }

        match result {
            Ok(Some(document)) => {
                if runtime.session.borrow_mut().finish_capture(generation) {
                    finish(
                        application.clone(),
                        document,
                        &startup,
                        &config,
                        Rc::clone(&runtime),
                        style,
                        saver,
                    );
                }
            }
            Ok(None) => {
                if runtime.session.borrow_mut().cancel_capture(generation) {
                    // Cancelled: nothing to show, and nothing to keep alive.
                    close_window(&application, &runtime);
                }
            }
            Err(error) => {
                if runtime.session.borrow_mut().fail_capture(generation) {
                    eprintln!("error: {error:#}");
                    show_error(
                        &application,
                        &runtime,
                        &format!("Capture failed:\n{error:#}"),
                    );
                }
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
fn capture(mode: CaptureMode, config: &Config, cancel: &CancelToken) -> Result<Option<Document>> {
    #[cfg(feature = "portal")]
    if std::env::var_os("SNIP_TUX_TEST_FRAME").is_none() {
        if capture::gnome_extension::should_try_extension() {
            match capture::gnome_extension::status() {
                capture::gnome_extension::ExtensionStatus::Ready(_) => {
                    if cancel.is_cancelled() {
                        return Ok(None);
                    }
                    match capture::gnome_extension::ExtensionCapture::start() {
                        Ok(extension) => {
                            return capture_with_extension(extension, mode, config, cancel);
                        }
                        Err(error) => {
                            tracing::debug!(
                                error = %error,
                                "GNOME extension capture failed before freeze, using portal fallback"
                            );
                        }
                    }
                }
                status => {
                    tracing::debug!(?status, "GNOME extension not ready, using portal fallback");
                }
            }
        }

        if capture::portal::should_use_native_ui() {
            if cancel.is_cancelled() {
                return Ok(None);
            }
            return match capture::portal::capture_interactive()? {
                Some(image) => Ok(Some(Document::new(image))),
                None => Ok(None),
            };
        }
    }

    let source = capture::connect()?;
    capture_from_source(source, mode, config, cancel)
}

#[cfg(feature = "portal")]
fn capture_with_extension(
    mut extension: capture::gnome_extension::ExtensionCapture,
    mode: CaptureMode,
    config: &Config,
    cancel: &CancelToken,
) -> Result<Option<Document>> {
    let frames = std::mem::take(&mut extension.frames);
    let candidates = std::mem::take(&mut extension.windows);
    let outputs: Vec<Output> = frames.iter().map(|frame| frame.output.clone()).collect();
    let bounds = virtual_bounds(&outputs).context("the GNOME extension reported no outputs")?;
    tracing::debug!(
        outputs = outputs.len(),
        ?bounds,
        windows = candidates.len(),
        "capturing with the GNOME extension"
    );

    let document = match mode {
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
            Document::from_composition(composition)
        }
        CaptureMode::Window | CaptureMode::Rectangle | CaptureMode::Freeform => {
            let confirmed = match overlay::select_extension(
                selection_mode(mode),
                &frames,
                &candidates,
                cancel,
            )? {
                overlay::Outcome::Cancelled => return Ok(None),
                overlay::Outcome::Selected(confirmed) => confirmed,
            };

            let mut composition = compose_selection(&frames, &outputs, confirmed.rect)
                .context("the selection does not overlap any output")?;

            if let Some(path) = &confirmed.path {
                composition.apply_freeform_path(path, confirmed.rect);
            }
            Document::from_composition(composition)
        }
    };

    extension.end();
    Ok(Some(document))
}

fn capture_from_source(
    mut source: Box<dyn capture::PixelSource>,
    mode: CaptureMode,
    config: &Config,
    cancel: &CancelToken,
) -> Result<Option<Document>> {
    let frames = match source.capture_all() {
        Ok(frames) => frames,
        Err(error) => {
            #[cfg(feature = "portal")]
            if error
                .downcast_ref::<capture::portal::ScreenshotDenied>()
                .is_some()
            {
                return Ok(None);
            }
            return Err(error);
        }
    };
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

            let confirmed =
                match overlay::select(selection_mode(mode), &frames, &candidates, cancel)? {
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
    runtime: Rc<Runtime>,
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
        let window = ensure_window(&application, &runtime);
        runtime.session.borrow_mut().set_editing();
        editor_window::show(&window, document, config.clone(), style, saver);
        return;
    }

    // No editor: the capture is done. The supervisor starts a fresh process
    // for the next shortcut, so this one exits.
    runtime.session.borrow_mut().set_idle();
    close_window(&application, &runtime);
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

/// Return the shared application window, creating it on first use.
fn ensure_window(
    application: &adw::Application,
    runtime: &Rc<Runtime>,
) -> editor_window::EditorWindow {
    if let Some(window) = runtime.window.borrow().as_ref() {
        return window.clone();
    }

    let window = editor_window::create(application);
    let weak = Rc::downgrade(runtime);
    let gtk_window = window.gtk_window().clone();
    gtk_window.connect_close_request(move |_| {
        if let Some(runtime) = weak.upgrade() {
            if let Some(saver) = runtime.style_saver.borrow().as_ref() {
                saver.flush();
            }
            runtime.window.borrow_mut().take();
            runtime.session.borrow_mut().editor_closed();
        }
        glib::Propagation::Proceed
    });
    *runtime.window.borrow_mut() = Some(window.clone());
    window
}

/// Close the shared window (if any) and quit the process.
fn close_window(application: &adw::Application, runtime: &Runtime) {
    let window = runtime.window.borrow_mut().take();
    if let Some(window) = window {
        window.close();
    }
    application.quit();
}

/// A minimal error window: no dialogs, so it works before any window exists.
fn show_error(application: &adw::Application, runtime: &Rc<Runtime>, message: &str) {
    let window = ensure_window(application, runtime);
    let gtk_window = window.gtk_window().clone();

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
    let window_clone = gtk_window.downgrade();
    close.connect_clicked(move |_| {
        if let Some(window) = window_clone.upgrade() {
            window.close();
        }
    });
    box_.append(&close);

    toolbar_view.set_content(Some(&box_));
    gtk_window.set_content(Some(&toolbar_view));
    gtk_window.present();
    runtime.session.borrow_mut().set_editing();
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

    #[test]
    fn activation_from_idle_starts_a_capture() {
        let mut session = Session::new();
        assert_eq!(session.state(), UiState::Idle);
        assert_eq!(session.activate(), ActivationPlan::Start);
        assert_eq!(session.state(), UiState::Capturing);
    }

    #[test]
    fn activation_while_editing_discards_and_starts_a_new_generation() {
        let mut session = Session::new();
        session.activate();
        let first = session.generation();
        assert!(session.finish_capture(first));
        assert_eq!(session.state(), UiState::Editing);

        assert_eq!(session.activate(), ActivationPlan::DiscardAndStart);
        assert_eq!(session.state(), UiState::Capturing);
        assert_ne!(session.generation(), first);
        assert!(!session.finish_capture(first), "old capture must be stale");
    }

    #[test]
    fn activation_while_capturing_requests_one_restart() {
        let mut session = Session::new();
        session.activate();
        let first = session.generation();

        assert_eq!(session.activate(), ActivationPlan::RestartCapture);
        assert!(session.restart_pending());
        assert_eq!(session.generation(), first, "old capture still unwinding");

        assert!(session.begin_pending_restart());
        assert_eq!(session.state(), UiState::Capturing);
        assert!(!session.restart_pending());
        assert!(session.generation() != first);
        assert!(!session.begin_pending_restart(), "restart consumed once");
    }

    #[test]
    fn a_capture_finishes_only_once() {
        let mut session = Session::new();
        session.activate();
        let generation = session.generation();

        assert!(session.finish_capture(generation));
        assert_eq!(session.state(), UiState::Editing);
        assert!(
            !session.finish_capture(generation),
            "a second finish must not copy again"
        );
    }

    #[test]
    fn activation_options_round_trip_through_command_line_arguments() {
        let startup = Startup {
            mode: Some(CaptureMode::Window),
            delay: Duration::from_secs(3),
            open_editor: false,
            config_path: PathBuf::from("/tmp/snip-tux-test.toml"),
        };
        let fallback = Startup {
            mode: Some(CaptureMode::Fullscreen),
            delay: Duration::from_secs(9),
            open_editor: true,
            config_path: PathBuf::from("/tmp/other.toml"),
        };

        let encoded = startup_args(&startup);
        assert_eq!(encoded.first().map(String::as_str), Some("snip-tux"));
        let parsed = startup_from_args(&encoded, &fallback);
        assert_eq!(parsed.mode, Some(CaptureMode::Window));
        assert_eq!(parsed.delay, Duration::from_secs(3));
        assert!(!parsed.open_editor);
        assert_eq!(parsed.config_path, PathBuf::from("/tmp/snip-tux-test.toml"));
    }

    #[test]
    fn unknown_arguments_keep_the_fallback_startup() {
        let fallback = Startup {
            mode: Some(CaptureMode::Freeform),
            delay: Duration::from_secs(1),
            open_editor: true,
            config_path: PathBuf::from("/tmp/fallback.toml"),
        };
        let parsed = startup_from_args(&["/usr/bin/snip-tux".to_owned()], &fallback);
        assert_eq!(parsed.mode, fallback.mode);
        assert_eq!(parsed.delay, fallback.delay);
        assert_eq!(parsed.open_editor, fallback.open_editor);
        assert_eq!(parsed.config_path, fallback.config_path);
    }
}
