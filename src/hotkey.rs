//! Global shortcut on X11.
//!
//! A capture tool is useless if it needs a terminal first, so the configured
//! accelerator is grabbed on the root window with `XGrabKey`. The grab is
//! process-wide: it fires while the application is resident, not only when a
//! window has focus.
//!
//! Everything here is X11 by design. Wayland has no equivalent without the
//! `GlobalShortcuts` portal, which belongs to the Wayland phase.

use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::rc::Rc;

use anyhow::{Context, Result, bail};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, ModMask, Window};
use x11rb::rust_connection::RustConnection;

/// A modifier in an accelerator string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    Super,
    Shift,
    Control,
    Alt,
}

/// The key part of an accelerator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Named(&'static str),
}

/// A parsed accelerator such as `<Super><Shift>s`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accelerator {
    pub modifiers: Vec<Modifier>,
    pub key: Key,
}

impl Accelerator {
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        if text.is_empty() {
            bail!("the accelerator is empty");
        }

        let mut modifiers = Vec::new();
        let mut rest = text;

        while let Some(stripped) = rest.strip_prefix('<') {
            let Some(end) = stripped.find('>') else {
                bail!("unbalanced `<` in accelerator `{text}`");
            };
            let name = stripped[..end].trim().to_ascii_lowercase();
            let modifier = match name.as_str() {
                "super" | "win" | "meta" => Modifier::Super,
                "shift" => Modifier::Shift,
                "ctrl" | "control" => Modifier::Control,
                "alt" | "mod1" => Modifier::Alt,
                other => bail!("unknown modifier `{other}` in accelerator `{text}`"),
            };
            if !modifiers.contains(&modifier) {
                modifiers.push(modifier);
            }
            rest = &stripped[end + 1..];
        }
        rest = rest.trim();

        if rest.is_empty() {
            bail!("accelerator `{text}` has modifiers but no key");
        }
        if rest.starts_with('<') {
            bail!("the key must be the last part of accelerator `{text}`");
        }
        let key = if rest.chars().count() == 1 {
            Key::Char(rest.chars().next().unwrap().to_ascii_lowercase())
        } else {
            let name = rest.to_ascii_lowercase();
            let key = named_key(&name)
                .with_context(|| format!("unknown key `{rest}` in accelerator `{text}`"))?;
            Key::Named(key)
        };

        if modifiers.is_empty() && !dedicated(key) {
            // A bare letter would steal a key from every application. Dedicated
            // keys such as Print have no other job, so they may stand alone.
            bail!(
                "accelerator `{text}` needs at least one modifier such as <Super>; \
                 only dedicated keys (Print, Pause, ScrollLock) may be used alone"
            );
        }

        Ok(Self { modifiers, key })
    }

    fn keysym(&self) -> u32 {
        match self.key {
            Key::Char(character) => character as u32,
            Key::Named(name) => named_keysym(name),
        }
    }

    fn modifier_masks(&self) -> u16 {
        let mut mask = 0u16;
        for modifier in &self.modifiers {
            mask |= match modifier {
                Modifier::Super => u16::from(ModMask::M4),
                Modifier::Shift => u16::from(ModMask::SHIFT),
                Modifier::Control => u16::from(ModMask::CONTROL),
                Modifier::Alt => u16::from(ModMask::M1),
            };
        }
        mask
    }
}

/// Keys that exist to trigger an action, so grabbing one steals nothing.
fn dedicated(key: Key) -> bool {
    matches!(key, Key::Named(name) if matches!(name, "print" | "pause" | "scrolllock"))
}

fn named_key(name: &str) -> Option<&'static str> {
    const KEYS: &[&str] = &[
        "space",
        "return",
        "enter",
        "tab",
        "escape",
        "esc",
        "backspace",
        "delete",
        "insert",
        "home",
        "end",
        "pageup",
        "pagedown",
        "up",
        "down",
        "left",
        "right",
        "print",
        "pause",
        "scrolllock",
        "f1",
        "f2",
        "f3",
        "f4",
        "f5",
        "f6",
        "f7",
        "f8",
        "f9",
        "f10",
        "f11",
        "f12",
    ];
    KEYS.iter().copied().find(|candidate| *candidate == name)
}

fn named_keysym(name: &str) -> u32 {
    match name {
        "space" => 0x0020,
        "return" | "enter" => 0xff0d,
        "tab" => 0xff09,
        "escape" | "esc" => 0xff1b,
        "backspace" => 0xff08,
        "delete" => 0xffff,
        "insert" => 0xff63,
        "home" => 0xff50,
        "end" => 0xff57,
        "pageup" => 0xff55,
        "pagedown" => 0xff56,
        "up" => 0xff52,
        "down" => 0xff54,
        "left" => 0xff51,
        "right" => 0xff53,
        "print" => 0xff61,
        "pause" => 0xff13,
        "scrolllock" => 0xff14,
        other if other.starts_with('f') => {
            let number: u32 = other[1..].parse().unwrap_or(1);
            0xffbe + number.saturating_sub(1)
        }
        _ => 0,
    }
}

/// A live grab. Dropping it releases the key, so an application that exits
/// cannot leave the shortcut stuck.
pub struct Hotkey {
    grabs: Rc<Grabs>,
    source: Option<glib::SourceId>,
    /// The descriptor the source watches must outlive the source itself.
    _fd: OwnedFd,
}

impl Hotkey {
    /// Grab `text` and call `on_press` whenever it fires.
    ///
    /// Fails when another application already owns the combination; the caller
    /// turns that into a message and keeps running without the shortcut.
    pub fn install<F>(text: &str, on_press: F) -> Result<Self>
    where
        F: Fn() + 'static,
    {
        let accelerator = Accelerator::parse(text)?;

        let (connection, screen) =
            x11rb::connect(None).context("connecting to the X server from $DISPLAY")?;
        let root = connection.setup().roots[screen].root;
        let keycodes = keycodes_for(&connection, accelerator.keysym())
            .with_context(|| format!("mapping `{text}` to a keycode"))?;
        if keycodes.is_empty() {
            bail!("the key in `{text}` does not exist on this keyboard layout");
        }

        let numlock = numlock_mask(&connection);
        let grabs = Rc::new(Grabs {
            connection,
            root,
            keycodes,
            accelerator,
            numlock,
        });

        grabs.grab()?;

        let callback: Rc<dyn Fn()> = Rc::new(on_press);
        let fd = grabs.connection.stream().as_fd().try_clone_to_owned()?;
        let raw = fd.as_raw_fd();
        let source = {
            let grabs = Rc::clone(&grabs);
            glib::unix_fd_add_local(raw, glib::IOCondition::IN, move |_, _| {
                grabs.dispatch(&callback);
                glib::ControlFlow::Continue
            })
        };

        Ok(Self {
            grabs,
            source: Some(source),
            _fd: fd,
        })
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        // `SourceId::remove` takes ownership, so the field is taken first.
        if let Some(source) = self.source.take() {
            source.remove();
        }
        self.grabs.ungrab();
    }
}

struct Grabs {
    connection: RustConnection,
    root: Window,
    keycodes: Vec<u8>,
    accelerator: Accelerator,
    /// Modifier bit for NumLock, discovered from the modifier map.
    numlock: u16,
}

impl Grabs {
    /// The four mask variants a grab needs: plain, NumLock, CapsLock, both.
    fn masks(&self) -> Vec<ModMask> {
        let base = self.accelerator.modifier_masks();
        let caps = u16::from(ModMask::LOCK);
        let mut masks = vec![
            base,
            base | self.numlock,
            base | caps,
            base | self.numlock | caps,
        ];
        masks.dedup();
        masks.into_iter().map(ModMask::from).collect()
    }

    fn grab(&self) -> Result<()> {
        for keycode in &self.keycodes {
            for mask in self.masks() {
                let cookie = self
                    .connection
                    .grab_key(
                        false,
                        self.root,
                        mask,
                        *keycode,
                        GrabMode::ASYNC,
                        GrabMode::ASYNC,
                    )
                    .context("asking the X server for the shortcut")?;
                if let Err(error) = cookie.check() {
                    self.ungrab();
                    bail!(
                        "cannot grab the shortcut: another application already uses it ({error}). \
                         Change [hotkey].accelerator in the configuration"
                    );
                }
            }
        }
        Ok(())
    }

    fn ungrab(&self) {
        for keycode in &self.keycodes {
            for mask in self.masks() {
                let _ = self.connection.ungrab_key(*keycode, self.root, mask);
            }
        }
        let _ = self.connection.flush();
    }

    /// Drain the X queue: key presses trigger a capture, mapping changes
    /// re-grab the shortcut so it survives a keyboard layout switch.
    fn dispatch(&self, on_press: &Rc<dyn Fn()>) {
        loop {
            match self.connection.poll_for_event() {
                Ok(Some(event)) => match event {
                    x11rb::protocol::Event::KeyPress(_) => on_press(),
                    x11rb::protocol::Event::MappingNotify(_) => {
                        self.ungrab();
                        if let Err(error) = self.grab() {
                            tracing::warn!("could not re-grab the shortcut: {error:#}");
                        }
                    }
                    _ => {}
                },
                Ok(None) => break,
                Err(error) => {
                    tracing::warn!("the X connection reported an error: {error}");
                    break;
                }
            }
        }
    }
}

/// Every keycode that produces `keysym` in any shift level.
fn keycodes_for(connection: &RustConnection, keysym: u32) -> Result<Vec<u8>> {
    let setup = connection.setup();
    let first = setup.min_keycode;
    let count = setup
        .max_keycode
        .saturating_sub(setup.min_keycode)
        .saturating_add(1);

    let mapping = connection
        .get_keyboard_mapping(first, count)?
        .reply()
        .context("the X server did not return the keyboard mapping")?;

    let per_keycode = usize::from(mapping.keysyms_per_keycode.max(1));
    let mut keycodes = Vec::new();
    for (index, chunk) in mapping.keysyms.chunks(per_keycode).enumerate() {
        if chunk.contains(&keysym) {
            keycodes.push(first + index as u8);
        }
    }
    Ok(keycodes)
}

/// Find the modifier bit that carries NumLock, defaulting to Mod2.
fn numlock_mask(connection: &RustConnection) -> u16 {
    const XK_NUM_LOCK: u32 = 0xff7f;

    let Ok(cookie) = connection.get_modifier_mapping() else {
        return u16::from(ModMask::M2);
    };
    let Ok(mapping) = cookie.reply() else {
        return u16::from(ModMask::M2);
    };
    if mapping.keycodes_per_modifier() == 0 {
        return u16::from(ModMask::M2);
    }

    for (bit, keycodes) in mapping
        .keycodes
        .chunks(usize::from(mapping.keycodes_per_modifier()))
        .enumerate()
    {
        for keycode in keycodes.iter().copied().filter(|code| *code != 0) {
            if keycode_keysym(connection, keycode) == Some(XK_NUM_LOCK) {
                return 1u16 << bit;
            }
        }
    }
    u16::from(ModMask::M2)
}

fn keycode_keysym(connection: &RustConnection, keycode: u8) -> Option<u32> {
    let mapping = connection
        .get_keyboard_mapping(keycode, 1)
        .ok()?
        .reply()
        .ok()?;
    mapping.keysyms.first().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typical_accelerator_parses() {
        let parsed = Accelerator::parse("<Super><Shift>s").unwrap();
        assert_eq!(parsed.modifiers, vec![Modifier::Super, Modifier::Shift]);
        assert_eq!(parsed.key, Key::Char('s'));
        assert_eq!(
            parsed.modifier_masks(),
            u16::from(ModMask::M4) | u16::from(ModMask::SHIFT)
        );
    }

    #[test]
    fn modifiers_are_case_insensitive_and_unique() {
        let parsed = Accelerator::parse("<CTRL><ctrl><Alt>Print").unwrap();
        assert_eq!(parsed.modifiers, vec![Modifier::Control, Modifier::Alt]);
        assert_eq!(parsed.key, Key::Named("print"));
    }

    #[test]
    fn an_empty_accelerator_is_rejected() {
        assert!(Accelerator::parse("  ").is_err());
    }

    #[test]
    fn a_missing_key_is_rejected() {
        let error = Accelerator::parse("<Super>").unwrap_err().to_string();
        assert!(error.contains("no key"), "{error}");
    }

    #[test]
    fn a_bare_key_is_rejected_because_it_would_be_stolen() {
        let error = Accelerator::parse("s").unwrap_err().to_string();
        assert!(error.contains("at least one modifier"), "{error}");
    }

    #[test]
    fn a_bare_function_key_is_still_rejected() {
        let error = Accelerator::parse("F5").unwrap_err().to_string();
        assert!(error.contains("at least one modifier"), "{error}");
    }

    #[test]
    fn dedicated_keys_may_be_used_alone() {
        let parsed = Accelerator::parse("Print").unwrap();
        assert!(parsed.modifiers.is_empty());
        assert_eq!(parsed.key, Key::Named("print"));
        assert_eq!(parsed.keysym(), 0xff61);
        assert_eq!(parsed.modifier_masks(), 0);

        assert!(Accelerator::parse("ScrollLock").is_ok());
        assert!(Accelerator::parse("Pause").is_ok());
    }

    #[test]
    fn an_unknown_modifier_is_rejected() {
        let error = Accelerator::parse("<Hyper>s").unwrap_err().to_string();
        assert!(error.contains("unknown modifier"), "{error}");
    }

    #[test]
    fn function_keys_have_consecutive_keysyms() {
        assert_eq!(named_keysym("f1"), 0xffbe);
        assert_eq!(named_keysym("f12"), 0xffc9);
    }
}
