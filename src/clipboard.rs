//! Clipboard integration.
//!
//! Images are offered as `texture/png` through the GDK clipboard. On X11 the
//! application must stay alive to own the selection unless a clipboard manager
//! is running, which is why the resident mode exists: when no manager is
//! present, the supervisor holds the image so the copy survives the editor.

use anyhow::{Context, Result, bail};
use gtk4::prelude::*;
use image::RgbaImage;

/// How one capture reaches the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// GDK copies and the clipboard manager takes the selection over when the
    /// UI process exits.
    ViaManager,
    /// The supervisor is handed the image and keeps the selection alive.
    OwnSelection,
    /// No automatic copy: the capture can only be saved.
    SaveOnly,
}

/// Whether a clipboard manager currently owns the `CLIPBOARD_MANAGER`
/// selection.
///
/// This is the X11 convention: managers that implement `SAVE_TARGETS` claim
/// that selection. A missing display means no manager we can reach.
#[cfg(feature = "x11")]
pub fn manager_available() -> bool {
    use x11rb::protocol::xproto::ConnectionExt as _;

    let Ok((connection, _screen)) = x11rb::connect(None) else {
        return false;
    };
    let Some(atom) = connection
        .intern_atom(false, b"CLIPBOARD_MANAGER")
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .map(|reply| reply.atom)
    else {
        return false;
    };

    matches!(
        connection
            .get_selection_owner(atom)
            .ok()
            .and_then(|cookie| cookie.reply().ok()),
        Some(reply) if reply.owner != x11rb::NONE
    )
}

#[cfg(not(feature = "x11"))]
pub fn manager_available() -> bool {
    false
}

/// The effective clipboard policy for one capture.
///
/// `tray` is the user's consent to keep a supervisor in the background. The
/// caller still has to attempt the handoff and fall back to GDK when the
/// supervisor cannot be reached.
pub fn policy(manager: bool, tray: bool) -> Policy {
    if manager {
        Policy::ViaManager
    } else if tray {
        Policy::OwnSelection
    } else {
        Policy::SaveOnly
    }
}

/// Put an RGBA image on the clipboard.
///
/// The image is taken by value so its buffer can back the texture without a
/// second full-size copy.
pub fn copy_image(image: RgbaImage) -> Result<()> {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        bail!("nothing to copy: the image is empty");
    }

    let display = gdk4::Display::default().context("no display: cannot reach the clipboard")?;

    let texture = gdk4::MemoryTexture::new(
        width as i32,
        height as i32,
        gdk4::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(image.into_raw()),
        width as usize * 4,
    );

    display.clipboard().set_texture(&texture);
    Ok(())
}

/// Put plain text on the clipboard, used by OCR results.
pub fn copy_text(text: &str) {
    if let Some(display) = gdk4::Display::default() {
        display.clipboard().set_text(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manager_always_wins() {
        assert_eq!(policy(true, true), Policy::ViaManager);
        // Even without consent, a manager makes the copy survive: no reason to
        // keep a process.
        assert_eq!(policy(true, false), Policy::ViaManager);
    }

    #[test]
    fn consent_without_a_manager_uses_the_supervisor() {
        assert_eq!(policy(false, true), Policy::OwnSelection);
    }

    #[test]
    fn no_manager_and_no_consent_saves_only() {
        assert_eq!(policy(false, false), Policy::SaveOnly);
    }
}
