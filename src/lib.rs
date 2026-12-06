#![deny(unsafe_code)]
//! Snip Tux library crate.
//!
//! The binary in `src/main.rs` is intentionally thin: capture, overlay, editor,
//! and configuration logic live here so they can be tested without a display.

pub mod app;
pub mod autostart;
pub mod capture;
pub mod clipboard;
pub mod clipboard_owner;
pub mod config;
pub mod display;
pub mod editor;
pub mod overlay;
pub mod resident;
pub mod tray;
pub mod ui;
pub mod windows;
