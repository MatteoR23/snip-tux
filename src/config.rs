//! TOML configuration.
//!
//! Path: `${XDG_CONFIG_HOME:-$HOME/.config}/snip-tux/config.toml`.
//!
//! The file is parsed with `serde` defaults. Unknown keys are ignored for
//! forward compatibility. Runtime updates use `toml_edit` so comments and
//! unknown keys survive. There is no GSettings or dconf dependency.

// Implementation lands in Phase 1.
