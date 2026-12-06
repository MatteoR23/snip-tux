#![deny(unsafe_code)]
//! Command-line entry point.
//!
//! Parsing happens before GTK is initialized so `--version`, `--doctor`, and
//! unsupported-environment errors work without a display.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, ValueEnum};
use snip_tux::app;
use snip_tux::config::{CaptureMode as ConfigCaptureMode, Config};
use snip_tux::editor::ocr;
use snip_tux::resident;

const UNSUPPORTED_EXIT_CODE: u8 = 3;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CaptureMode {
    Rectangle,
    Window,
    Fullscreen,
    Freeform,
}

#[derive(Debug, Parser)]
#[command(
    name = "snip-tux",
    version,
    about = "Lightweight Windows 11-style screenshot tool for Linux",
    disable_help_subcommand = true
)]
struct Cli {
    /// Capture a rectangular region.
    #[arg(long, conflicts_with_all = ["window", "fullscreen", "mode"])]
    rect: bool,

    /// Capture a single window.
    #[arg(long, conflicts_with_all = ["rect", "fullscreen", "mode"])]
    window: bool,

    /// Capture the entire desktop.
    #[arg(long, conflicts_with_all = ["rect", "window", "mode"])]
    fullscreen: bool,

    /// Capture mode; alternative to the mode flags.
    #[arg(long, value_enum)]
    mode: Option<CaptureMode>,

    /// Wait this many seconds before capturing.
    #[arg(long, value_name = "SECONDS", default_value_t = 0)]
    delay: u64,

    /// Do not open the editor after capturing.
    #[arg(long)]
    no_editor: bool,

    /// Accepted for compatibility: the capture UI always exits after the
    /// capture. The tray comes from `--resident`.
    #[arg(long)]
    no_resident: bool,

    /// Run the tray supervisor in the background.
    ///
    /// This is what the autostart entry runs. The supervisor holds no GTK
    /// state; every capture is a separate process that exits when the editor
    /// closes.
    #[arg(long, conflicts_with = "no_resident")]
    resident: bool,

    /// Use an alternative configuration file.
    #[arg(long, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Print environment diagnostics and exit.
    #[arg(long)]
    doctor: bool,
}

fn default_config_path() -> PathBuf {
    snip_tux::config::default_path()
}

fn env_or_unknown(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| "unknown".to_owned())
}

fn is_wayland_session() -> bool {
    std::env::var("XDG_SESSION_TYPE")
        .map(|value| value.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

fn is_gnome_wayland() -> bool {
    if !is_wayland_session() {
        return false;
    }

    let desktop = [
        std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        std::env::var("XDG_SESSION_DESKTOP").unwrap_or_default(),
    ]
    .join(":");

    desktop.to_ascii_lowercase().contains("gnome")
}

fn doctor(config_path: &Path) -> ExitCode {
    println!("snip-tux {}", env!("CARGO_PKG_VERSION"));
    println!("session: {}", env_or_unknown("XDG_SESSION_TYPE"));
    println!("desktop: {}", env_or_unknown("XDG_CURRENT_DESKTOP"));
    println!(
        "wayland_display: {}",
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            "present"
        } else {
            "absent"
        }
    );
    println!(
        "x11_display: {}",
        if std::env::var_os("DISPLAY").is_some() {
            "present"
        } else {
            "absent"
        }
    );
    println!(
        "features: x11={} wayland={} portal={}",
        cfg!(feature = "x11"),
        cfg!(feature = "wayland"),
        cfg!(feature = "portal")
    );

    match Config::load(config_path) {
        Ok(config) => {
            println!(
                "config: {} (ok, version {})",
                config_path.display(),
                config.version
            );
            println!(
                "capture: mode={:?} delay={}s scope={:?}",
                config.capture.mode, config.capture.delay, config.capture.fullscreen_scope
            );
            println!(
                "save: {} ({:?}, quality {})",
                config.save.directory_path().display(),
                config.save.format,
                config.save.jpeg_quality
            );
            report_ocr(&config);
            report_autostart();
            println!(
                "tray: enabled={} asked={}",
                config.tray.enabled, config.tray.asked
            );
            let manager = snip_tux::clipboard::manager_available();
            println!(
                "clipboard: manager={} policy={:?}",
                if manager { "yes" } else { "no" },
                snip_tux::clipboard::policy(manager, config.tray.enabled)
            );
        }
        Err(error) => {
            println!("config: {} (error)", config_path.display());
            eprintln!("{error:#}");
        }
    }

    if is_gnome_wayland() {
        eprintln!(
            "error: GNOME Wayland is not supported: the shell does not allow \
             third-party screen capture or a selection overlay."
        );
        return ExitCode::from(UNSUPPORTED_EXIT_CODE);
    }

    ExitCode::SUCCESS
}

fn report_ocr(config: &Config) {
    let language = &config.ocr.language;
    match ocr::tessdata_dir() {
        Some(directory) => {
            let installed = ocr::installed_languages(&directory);
            let missing = ocr::missing_languages(&directory, language);
            println!(
                "ocr: language={language} tessdata={} installed=[{}]",
                directory.display(),
                installed.join(" ")
            );
            if !missing.is_empty() {
                println!("ocr: missing languages: {}", missing.join(" "));
            }
        }
        None => {
            println!(
                "ocr: language={language} tessdata=missing \
                 (install tesseract-ocr and the language packs)"
            );
        }
    }
}

fn report_autostart() {
    match snip_tux::autostart::path() {
        Some(path) => println!(
            "autostart: {} ({})",
            path.display(),
            if snip_tux::autostart::is_enabled() {
                "enabled"
            } else {
                "disabled"
            }
        ),
        None => println!("autostart: unknown (no XDG_CONFIG_HOME or HOME)"),
    }
}

fn init_tracing() {
    // `RUST_LOG` wins; the default keeps the application quiet in a terminal.
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}

/// Pin glibc's mmap threshold before the allocator is initialized.
///
/// A capture allocates several full-screen buffers (frames, frozen canvas,
/// composed image, editor surface). glibc raises its dynamic mmap threshold
/// after the first big free, so later buffers come from the heap and freeing
/// them no longer returns the memory to the system: measured, the resident
/// plateau after an editor closes is ~147 MB, against ~84 MB with the
/// threshold pinned. The variable is read at the first malloc, so
/// `glib::setenv` inside `main` is too late; re-exec once with it set.
#[cfg(unix)]
fn pin_malloc_tuning() {
    use std::os::unix::process::CommandExt;

    const VAR: &str = "MALLOC_MMAP_THRESHOLD_";
    if std::env::var_os(VAR).is_some() {
        return;
    }

    let Ok(executable) = std::env::current_exe() else {
        return;
    };

    let error = std::process::Command::new(executable)
        .args(std::env::args_os().skip(1))
        .env(VAR, "131072")
        .exec();
    eprintln!("warning: could not re-exec to pin the allocator: {error}");
}

#[cfg(not(unix))]
fn pin_malloc_tuning() {}

fn main() -> ExitCode {
    pin_malloc_tuning();
    init_tracing();
    let cli = Cli::parse();
    let config_path = cli.config.clone().unwrap_or_else(default_config_path);

    if cli.doctor {
        return doctor(&config_path);
    }

    if is_gnome_wayland() {
        eprintln!(
            "error: GNOME Wayland is not supported: the shell does not allow \
             third-party screen capture or a selection overlay.\n\
             Use an X11 session or GNOME's built-in screenshot tool."
        );
        return ExitCode::from(UNSUPPORTED_EXIT_CODE);
    }

    let mode = cli.mode.or({
        if cli.rect {
            Some(CaptureMode::Rectangle)
        } else if cli.window {
            Some(CaptureMode::Window)
        } else if cli.fullscreen {
            Some(CaptureMode::Fullscreen)
        } else {
            None
        }
    });

    let mode = mode.map(|mode| match mode {
        CaptureMode::Rectangle => ConfigCaptureMode::Rectangle,
        CaptureMode::Window => ConfigCaptureMode::Window,
        CaptureMode::Fullscreen => ConfigCaptureMode::Fullscreen,
        CaptureMode::Freeform => ConfigCaptureMode::Freeform,
    });

    let delay = Duration::from_secs(cli.delay);

    if cli.no_resident {
        tracing::debug!("--no-resident is the default: the capture UI does not linger");
    }

    if cli.resident {
        return ExitCode::from(
            resident::run(resident::Options {
                mode,
                delay,
                no_editor: cli.no_editor,
                config_path,
            })
            .get(),
        );
    }

    let startup = app::Startup {
        mode,
        delay,
        open_editor: !cli.no_editor,
        config_path,
    };

    ExitCode::from(app::run(startup).get())
}
