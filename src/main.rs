#![deny(unsafe_code)]
//! Command-line entry point.
//!
//! Parsing happens before GTK is initialized so `--version`, `--doctor`, and
//! unsupported-environment errors work without a display.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, ValueEnum};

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

    /// Exit after capturing instead of staying resident.
    #[arg(long)]
    exit_after: bool,

    /// Use an alternative configuration file.
    #[arg(long, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Print environment diagnostics and exit.
    #[arg(long)]
    doctor: bool,
}

fn default_config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));

    base.join("snip-tux").join("config.toml")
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

fn doctor(config: &PathBuf) -> ExitCode {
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
    println!("config: {}", config.display());
    println!(
        "features: x11={} wayland={} portal={}",
        cfg!(feature = "x11"),
        cfg!(feature = "wayland"),
        cfg!(feature = "portal")
    );

    if is_gnome_wayland() {
        eprintln!(
            "error: GNOME Wayland is not supported: the shell does not allow \
             third-party screen capture or a selection overlay."
        );
        return ExitCode::from(UNSUPPORTED_EXIT_CODE);
    }

    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let config = cli.config.clone().unwrap_or_else(default_config_path);

    if cli.doctor {
        return doctor(&config);
    }

    if is_gnome_wayland() {
        eprintln!(
            "error: GNOME Wayland is not supported: the shell does not allow \
             third-party screen capture or a selection overlay.\n\
             Use an X11 session or GNOME's built-in screenshot tool."
        );
        return ExitCode::from(UNSUPPORTED_EXIT_CODE);
    }

    let mode = cli.mode.or_else(|| {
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

    // Phase 1 replaces this with the GTK application dispatch.
    println!(
        "snip-tux {}: mode={:?}, delay={}s, editor={}, exit_after={}, config={}",
        env!("CARGO_PKG_VERSION"),
        mode,
        cli.delay,
        !cli.no_editor,
        cli.exit_after,
        config.display()
    );

    ExitCode::SUCCESS
}
