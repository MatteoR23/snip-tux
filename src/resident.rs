//! Resident supervisor: tray and global shortcut without GTK.
//!
//! `--resident` runs a GLib main loop that owns the StatusNotifierItem and the
//! X11 key grab. A capture is a separate child process started with the normal
//! GTK UI; it exits when the editor closes, so GTK, Mesa and the image buffers
//! are not kept for the life of the session.
//!
//! This module must never call `gtk4::init()`: linking the library is fine,
//! initializing it is what brings the whole GTK/GL stack into memory. The tray
//! icon is drawn with cairo only.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use glib::ExitCode;
use glib::variant::ToVariant;

use crate::config::{CaptureMode, Config};
use crate::hotkey;
use crate::tray;

/// Well-known name that keeps a single supervisor. The capture UI uses the
/// application id instead, so the two do not collide.
const SUPERVISOR_NAME: &str = "io.github.MatteoR23.SnipTux.Resident";

/// The capture options forwarded to every child process.
#[derive(Clone)]
pub struct Options {
    pub mode: Option<CaptureMode>,
    pub delay: Duration,
    pub no_editor: bool,
    pub config_path: PathBuf,
}

/// Run the supervisor until the tray asks to quit. Blocks.
pub fn run(options: Options) -> ExitCode {
    match supervise(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn supervise(options: Options) -> Result<()> {
    let config = Config::load_or_create(&options.config_path)?;

    if !config.tray.enabled && !config.hotkey.enabled {
        eprintln!(
            "warning: --resident started no tray and no shortcut: enable \
             [tray].enabled or [hotkey].enabled, or run without --resident"
        );
        return Ok(());
    }

    let _bus = match claim_single_instance()? {
        Claim::Owner(bus) => bus,
        // Another supervisor owns the name and already has the tray and the
        // grab. Exiting quietly is the correct second-launch behaviour.
        Claim::Taken => return Ok(()),
    };

    let main_loop = glib::MainLoop::new(None, false);
    let busy = Rc::new(Cell::new(false));
    let spawn: Rc<dyn Fn()> = {
        let options = options.clone();
        let busy = Rc::clone(&busy);
        Rc::new(move || {
            if busy.replace(true) {
                return;
            }
            if let Err(error) = spawn_capture(&options, &busy) {
                busy.set(false);
                eprintln!("error: could not start the capture: {error:#}");
            }
        })
    };

    let hotkey = if config.hotkey.enabled {
        let spawn = Rc::clone(&spawn);
        match hotkey::Hotkey::install(&config.hotkey.accelerator, move || spawn()) {
            Ok(hotkey) => Some(hotkey),
            Err(error) => {
                // Losing the shortcut must not cost the tray.
                eprintln!("warning: the global shortcut is unavailable: {error:#}");
                None
            }
        }
    } else {
        None
    };

    let tray = if config.tray.enabled {
        let spawn = Rc::clone(&spawn);
        let quit_loop = main_loop.clone();
        match tray::install(move || spawn(), move || quit_loop.quit()) {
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
        // Nothing is listening: behave like the one-shot tool instead of
        // lingering invisibly.
        return Ok(());
    }

    tracing::debug!(
        hotkey = hotkey.is_some(),
        tray = tray.is_some(),
        "supervising"
    );
    main_loop.run();
    Ok(())
}

/// Start one capture process and track it until it exits.
///
/// The child is the normal GTK UI. It inherits the environment (display,
/// session bus, allocator tuning) and exits when its editor closes.
fn spawn_capture(options: &Options, busy: &Rc<Cell<bool>>) -> Result<()> {
    let executable = std::env::current_exe().context("locating the executable")?;
    let child = std::process::Command::new(executable)
        .args(child_args(options))
        .spawn()
        .context("spawning the capture process")?;
    let pid = glib::Pid(child.id() as i32);
    // The child watch reaps the process; dropping the handle does not wait.
    drop(child);

    let busy = Rc::clone(busy);
    glib::child_watch_add_local(pid, move |_, status| {
        busy.set(false);
        if status != 0 {
            eprintln!("warning: the capture process exited with status {status}");
        }
    });
    Ok(())
}

/// The command line of one capture child.
fn child_args(options: &Options) -> Vec<String> {
    let mut args = vec!["--no-resident".to_owned()];
    if let Some(mode) = options.mode {
        args.push("--mode".to_owned());
        args.push(mode_arg(mode).to_owned());
    }
    let delay = options.delay.as_secs();
    if delay > 0 {
        args.push("--delay".to_owned());
        args.push(delay.to_string());
    }
    if options.no_editor {
        args.push("--no-editor".to_owned());
    }
    args.push("--config".to_owned());
    args.push(options.config_path.display().to_string());
    args
}

/// The value clap accepts for `--mode`.
fn mode_arg(mode: CaptureMode) -> &'static str {
    match mode {
        CaptureMode::Rectangle => "rectangle",
        CaptureMode::Window => "window",
        CaptureMode::Fullscreen => "fullscreen",
        CaptureMode::Freeform => "freeform",
    }
}

enum Claim {
    /// This process owns the name. `None` means there is no session bus; the
    /// supervisor keeps running, it only loses the single-instance check.
    Owner(Option<gio::DBusConnection>),
    /// Another supervisor owns the name.
    Taken,
}

/// Take the supervisor name, so a second `--resident` does nothing.
///
/// Without a session bus the tray cannot work anyway, but the shortcut can:
/// a missing bus only costs the single-instance check, not the supervisor.
fn claim_single_instance() -> Result<Claim> {
    let connection = match gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        Ok(connection) => connection,
        Err(error) => {
            eprintln!("warning: no session bus for the single instance name: {error}");
            return Ok(Claim::Owner(None));
        }
    };

    // DBUS_NAME_FLAG_DO_NOT_QUEUE: a second supervisor fails immediately
    // instead of waiting for the first one to exit.
    let parameters =
        glib::Variant::tuple_from_iter([SUPERVISOR_NAME.to_variant(), 4u32.to_variant()]);
    let reply = connection
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            Some(&parameters),
            None,
            gio::DBusCallFlags::NONE,
            2000,
            gio::Cancellable::NONE,
        )
        .context("requesting the supervisor bus name")?;
    // `RequestName` returns a single `u`. Some GIO versions hand it back as a
    // one-element tuple; accept both instead of guessing.
    let result = reply
        .get::<u32>()
        .or_else(|| reply.get::<(u32,)>().map(|(value,)| value))
        .with_context(|| {
            format!(
                "unexpected RequestName reply of type {}",
                reply.type_().as_str()
            )
        })?;

    // 1 = primary owner, 4 = already owner; 2 and 3 mean another process has it.
    if result == 1 || result == 4 {
        Ok(Claim::Owner(Some(connection)))
    } else {
        Ok(Claim::Taken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Options {
        Options {
            mode: None,
            delay: Duration::ZERO,
            no_editor: false,
            config_path: PathBuf::from("/tmp/snip-tux.toml"),
        }
    }

    fn args(options: &Options) -> Vec<String> {
        child_args(options)
    }

    #[test]
    fn a_default_capture_is_one_shot_with_the_config() {
        assert_eq!(
            args(&options()),
            ["--no-resident", "--config", "/tmp/snip-tux.toml"]
                .map(str::to_owned)
                .to_vec()
        );
    }

    #[test]
    fn capture_options_are_forwarded() {
        let options = Options {
            mode: Some(CaptureMode::Window),
            delay: Duration::from_secs(3),
            no_editor: true,
            ..options()
        };
        assert_eq!(
            args(&options),
            [
                "--no-resident",
                "--mode",
                "window",
                "--delay",
                "3",
                "--no-editor",
                "--config",
                "/tmp/snip-tux.toml",
            ]
            .map(str::to_owned)
            .to_vec()
        );
    }
}
