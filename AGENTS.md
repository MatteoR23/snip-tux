# AGENTS.md

Snip Tux is a lightweight Windows 11-style screenshot tool for Linux, written in Rust with GTK4.
0.1 targets X11; Wayland lands in 0.2. GNOME Wayland is intentionally unsupported.

## Start here

- Read the newest plan in `ai/plans/`. Before starting a phase, create
  `ai/plans/YYYY-MM-DD_HHMM_<slug>.md`, commit it separately, and keep its status updated.
- Ask before changing the app ID, the GTK/libadwaita floor, dependency pins,
  supported platforms, or packaging metadata.
- Read `docs/architecture.md` and `docs/platform-support.md` before touching
  capture, overlay, display geometry, or packaging.

## Commands (Docker is the source of truth)

The Docker wrapper is added in Phase 0. Once present:

- Test: `./docker/run.sh test` (fmt + clippy + tests, headless Xvfb)
- Build: `./docker/run.sh build`
- Debian package: `./docker/run.sh deb`
- Tarball: `./docker/run.sh tarball`
- PKGBUILD check: `./docker/run.sh pkgbuild`
- Shell: `./docker/run.sh shell`

The host may have newer GTK; never rely on it for release behavior.

## Non-negotiable constraints

- API floor: GTK 4.18 and libadwaita 1.7. Enable only `v4_18` and `v1_7`;
  never use newer APIs.
- Rust 1.85.1, edition 2024. Keep `Cargo.lock`; build with `--locked`.
- Pinned crates: gtk4/gdk4 0.10.3, libadwaita 0.8.1, image 0.25.9,
  gtk4-layer-shell 0.7.1. Do not bump without a decision in the active plan.
- No GSettings/dconf. Settings are `~/.config/snip-tux/config.toml`, edited with
  `toml_edit`, preserving comments and unknown keys.
- GNOME Wayland is unsupported: detect it, print an actionable message, exit 3.
  Do not add portal or Shell-extension workarounds.
- Keep pixel source, overlay host, and window provider separate; do not couple
  X11 and Wayland logic in shared code.
- Unsafe is allowed only for shm/mmap buffer handling in `src/capture`;
  keep `#![deny(unsafe_code)]` everywhere else.
- No new dependency when `std`, `glib`, or `gio` suffice; justify it in the plan.
- Never commit secrets, personal data, generated binaries, or vendored XML
  that can be regenerated. Maintainer identity lives only in packaging metadata.

## Verification

- Geometry, DPI, rotation, and negative-coordinate changes require unit tests.
- Tests must run headless; never require a live compositor, network, or user input.
- Run `./docker/run.sh test` before every commit; clippy must be warning-free.
- UI changes: verify X11 at 1x and 2x scale and record manual checks in the plan.
- A phase is done only when its acceptance criteria are checked and the plan
  status is updated.

## Git

- Conventional commits: `type(scope): summary`.
- Branches: short hyphenated names, no `feat/` prefixes.
- Commit the phase plan first, then the implementation.
