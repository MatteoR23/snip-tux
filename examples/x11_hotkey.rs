//! Headless check that the global shortcut is grabbed and that a second grab
//! on the same combination is refused.
//!
//! Run inside the build image with an X server:
//!
//! ```text
//! cargo run --example x11_hotkey
//! ```
//!
//! Prints `PASS` when the second attempt reports the shortcut as taken.

fn main() -> anyhow::Result<()> {
    let first = snip_tux::hotkey::Hotkey::install("<Super><Shift>s", || {})
        .map_err(|error| anyhow::anyhow!("the first grab failed: {error:#}"))?;

    match snip_tux::hotkey::Hotkey::install("<Super><Shift>s", || {}) {
        Ok(_) => anyhow::bail!("a second grab of the same shortcut must be refused"),
        Err(error) => {
            let message = format!("{error:#}");
            if !message.contains("already uses it") {
                anyhow::bail!("unexpected error for the second grab: {message}");
            }
            println!("second grab refused: {message}");
        }
    }

    drop(first);

    // A dedicated key must be usable alone: no modifiers means mask 0, which
    // is the case a user with a Print key configured relies on.
    let print = snip_tux::hotkey::Hotkey::install("Print", || {})
        .map_err(|error| anyhow::anyhow!("the bare Print key failed: {error:#}"))?;
    println!("bare Print grabbed");
    drop(print);

    println!("PASS");
    Ok(())
}
