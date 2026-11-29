//! GTK application shell.
//!
//! Phase 1 wires this module to `gtk::Application`, actions, and single-instance
//! handling. The constants are shared with the desktop file and AppStream
//! metadata, so keep them in sync.

pub const APP_ID: &str = "io.github.MatteoR23.SnipTux";
pub const APP_NAME: &str = "Snip Tux";
