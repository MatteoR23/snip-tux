//! Start at login, through the XDG autostart directory.
//!
//! A tray tool that only works after a manual launch is not resident in any
//! useful sense: the shortcut stays silent until the user remembers to start
//! it. The entry written here starts the binary with `--resident`, so the
//! session gets the tray and the grab without a capture popping up at login.
//!
//! The file is plain text in `$XDG_CONFIG_HOME/autostart`, which is what every
//! desktop reads; no systemd unit, no per-desktop API.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Name of the entry inside the autostart directory.
const FILE_NAME: &str = "snip-tux.desktop";

/// The autostart entry path, if the environment says where to put it.
pub fn path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("autostart").join(FILE_NAME))
}

/// Whether the entry is installed.
pub fn is_enabled() -> bool {
    path().is_some_and(|path| path.is_file())
}

/// Install the entry, replacing an older one.
pub fn enable() -> Result<PathBuf> {
    let path = path().context("neither XDG_CONFIG_HOME nor HOME is set")?;
    let entry = desktop_entry(&std::env::current_exe().context("locating the executable")?);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }

    // Write a sibling and rename, so a crash cannot leave a broken entry that
    // the desktop fails to parse at the next login.
    let temporary = path.with_extension("desktop.new");
    std::fs::write(&temporary, entry)
        .with_context(|| format!("writing {}", temporary.display()))?;
    std::fs::rename(&temporary, &path).with_context(|| format!("installing {}", path.display()))?;
    Ok(path)
}

/// Remove the entry. Returns whether there was one.
pub fn disable() -> Result<bool> {
    let Some(path) = path() else {
        return Ok(false);
    };
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("removing {}", path.display())),
    }
}

/// The desktop entry that starts the resident process.
fn desktop_entry(executable: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Snip Tux\n\
         Comment=Start the screenshot tool in the tray\n\
         Exec={} --resident\n\
         Terminal=false\n\
         NoDisplay=true\n\
         X-GNOME-Autostart-enabled=true\n",
        quote(executable)
    )
}

/// Quote a path for a desktop entry `Exec` key.
///
/// The Exec key uses a shell-like quoting only for spaces and quotes; an
/// unquoted absolute path is what the specification expects otherwise.
fn quote(path: &Path) -> String {
    let text = path.display().to_string();
    if text.contains([' ', '"', '\'']) {
        format!("\"{}\"", text.replace('"', "\\\""))
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_starts_the_resident_process() {
        let entry = desktop_entry(Path::new("/usr/bin/snip-tux"));

        assert!(entry.starts_with("[Desktop Entry]\n"), "{entry}");
        assert!(
            entry.contains("Exec=/usr/bin/snip-tux --resident"),
            "{entry}"
        );
        assert!(entry.contains("X-GNOME-Autostart-enabled=true"), "{entry}");
    }

    #[test]
    fn a_path_with_spaces_is_quoted() {
        let entry = desktop_entry(Path::new("/home/me/my tools/snip-tux"));
        assert!(
            entry.contains("Exec=\"/home/me/my tools/snip-tux\" --resident"),
            "{entry}"
        );
    }

    #[test]
    fn the_path_lives_in_the_xdg_autostart_directory() {
        // The test environment sets HOME, so the fallback path is available.
        let path = path().expect("an autostart path");
        assert!(path.ends_with("autostart/snip-tux.desktop"), "{path:?}");
    }
}
