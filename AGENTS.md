# AGENTS.md

Snip Tux is a lightweight screenshot and annotation tool for Linux, written in Rust with GTK4.
0.1 and 0.2 target X11. GNOME Xorg is supported through the X11 backend.
Wayland is the current target: GNOME Wayland and KDE Wayland through the
desktop portal, with an overlay over the frozen capture (fullscreen on GNOME,
layer-shell on KDE), plus an optional GNOME-only Shell extension that provides
the compositor freeze and cross-monitor selection. When the extension is not
installed, enabled or compatible, Snip Tux falls back to the portal native UI
(`interactive: true`). When neither X11 nor the desktop portal is available,
the binary exits 3 with an actionable message.

## Start here

- Read the newest plan in `ai/plans/`; closed phases are archived in
  `ai/plans/completed/`. Before starting a phase, create
  `ai/plans/YYYY-MM-DD_HHMM_<slug>.md`, commit it separately, push it, and keep
  its progress block and status updated. Then stop and wait for the author's
  explicit ok: no implementation starts before that reply.
- Ask before changing the app ID, the GTK/libadwaita floor, dependency pins,
  supported platforms, or packaging metadata.
- Read `docs/architecture.md` and `docs/platform-support.md` before touching
  capture, overlay, display geometry, or packaging.

## Working style

- Narrate the work while it happens: say what you are about to change, what you
  found, what failed and why, and what the next step is. Tool calls alone are
  not an update; the author must be able to follow the work without opening the
  diff.
- When something breaks, name the cause before changing code again. If the
  cause is unclear, say so and look it up instead of trying variations.

## Long-running commands

- Start commands that may take more than about 90 seconds (builds, full test
  runs, Docker image builds, packaging, downloads, servers) directly with
  `background: true` instead of stopping to ask the author to background them.
  Announce the command, then check its logs/status or the completion
  notification before reporting the result.
- If unsure whether a command will be long, leave it in the foreground: after
  120 s the timeout moves it to the background automatically. Do not ask for
  confirmation.
- Automatic status/estimate checks (periodic polling, `sleep` followed by a
  check) always start with `background: true`; do not wait for them in the
  foreground.
- Use `persistent: true` only when the process must stay alive after the task
  ends (for example a server).

## Plan progress

Every plan opens with a `## Stato avanzamento` section directly after the title,
before any other heading. It is the first thing a reader sees, and it must be
true: update it in the same commit that changes what it reports.

Required shape:

```markdown
## Stato avanzamento

- Stato: pronto | in corso | bloccato | completato
- Avanzamento: 3/9 passi (33%)
- Ultimo aggiornamento: 2026-11-30 01:47
- In corso: M2 — overlay rettangolo e freeform
- Bloccato da: —
- Prossima azione: una riga sola

| Passo | Stato |
|---|---|
| M1 — Shell applicativa | fatto |
| M2 — Overlay | in corso |
| M3 — Cattura → documento | da fare |
```

Rules:

- A new or updated plan is committed, pushed and then parked. Writing the
  plan is the last action of that turn: implementation starts only after the
  author answers with an explicit ok. This applies to every plan, including
  small ones.
- `Stato` owns the phase state. Do not repeat it in the metadata bullets below;
  one field, one meaning.
- Step states: `fatto`, `in corso`, `da fare`, `saltato`, `bloccato`. `saltato`
  always carries a reason in the plan body.
- `Avanzamento` counts steps, not effort. `fatto` and `saltato` are closed, `in
  corso` is not.
- `Ultimo aggiornamento` is `YYYY-MM-DD HHMM`, local time.
- `Prossima azione` names exactly one thing, never a list.
- Keep it scannable: one row per step, no prose, no history. Detail belongs in
  the plan body.
- When the phase closes, set `Stato: completato`, count every step, and leave the
  table in place as a record. Move the file to `ai/plans/completed/` with
  `git mv` in that same commit.

## Commands (Docker is the source of truth)

The wrapper mounts the repository into the published build image:

- Test: `./docker/run.sh test` (fmt + clippy + tests, headless Xvfb)
- Build: `./docker/run.sh build`
- Debian package: `./docker/run.sh deb`
- Debian source package: `./docker/run.sh deb-src` (pinned Debian unstable image)
- Fedora RPM: `./docker/run.sh rpm` (pinned Fedora 42 image)
- Fedora source RPM: `./docker/run.sh fedora-srpm` (pinned Fedora 42 image)
- Tarball: `./docker/run.sh tarball`
- PKGBUILD check: `./docker/run.sh pkgbuild`
- Shell: `./docker/run.sh shell`
- Rebuild the image: `./docker/run.sh image` (only when `docker/**` changes)

The images are GHCR packages pinned by digest in `docker/image.lock`,
`docker/fedora/image.lock` and `docker/debian-sid/image.lock`. Every target
pulls its image and never rebuilds it; only `image` builds locally.

The host may have newer GTK; never rely on it for release behavior.

## Non-negotiable constraints

- API floor: GTK 4.18 and libadwaita 1.7. Enable only `v4_18` and `v1_7`;
  never use newer APIs.
- Rust 1.85.1, edition 2024. Keep `Cargo.lock`; build with `--locked`.
- Pinned crates: gtk4/gdk4 0.10.3, libadwaita 0.8.1, image 0.25.9,
  gtk4-layer-shell 0.7.1. Do not bump without a decision in the active plan.
- No GSettings/dconf. Settings are `~/.config/snip-tux/config.toml`, edited with
  `toml_edit`, preserving comments and unknown keys.
- Wayland support means GNOME and KDE through the desktop portal: pixels from
  `org.freedesktop.portal.Screenshot`, overlay over the frozen capture
  (fullscreen window on GNOME, layer-shell surface on KDE), selection and
  editing unchanged. On GNOME Wayland an **optional** GNOME-only Shell
  extension may provide compositor freeze and cross-monitor selection when
  installed and enabled; if it is absent, disabled or incompatible, Snip Tux
  must fall back automatically to the portal interactive UI. No extension is
  provided for KDE/wlroots, and Flatpak never bundles or installs it.
  Per-version GNOME maintenance is accepted only for that optional extension,
  with declared `shell-version` values and the portal fallback always working.
  When neither X11 nor the portal is available, the binary exits 3 with an
  actionable message.
- Keep pixel source, overlay host, and window provider separate; do not couple
  X11 and Wayland logic in shared code.
- Unsafe is allowed only for shm/mmap buffer handling in `src/capture`;
  keep `#![deny(unsafe_code)]` everywhere else.
- No new dependency when `std`, `glib`, or `gio` suffice; justify it in the plan.
- Memory is a constraint, not an afterthought: apply Rust and GTK/GLib best
  practices to keep the footprint as low as possible. A widget callback must
  not hold its own widget or an ancestor strongly (use weak references); full
  images are not cloned per event; a crop is a view, not a copy; large buffers
  must go back to the OS when freed.
- Never commit secrets, personal data, generated binaries, or vendored XML
  that can be regenerated. Maintainer identity lives only in packaging metadata.

## Verification

- Geometry, DPI, rotation, and negative-coordinate changes require unit tests.
- Tests must run headless; never require a live compositor, network, or user input.
- Run tests in proportion to the change: code, dependency, or harness changes
  require `./docker/run.sh test`; packaging, manifest, or docs-only changes
  require the relevant validation (Flatpak build, JSON parse, reference
  checks) instead of the full suite. Clippy must be warning-free when run.
- UI changes: verify X11 at 1x and 2x scale and record manual checks in the plan.
- Memory: measure PSS before and after any change that touches capture, overlay,
  editor, or clipboard, with the protocol of the active plan; a regression
  blocks the phase.
- A phase is done only when its acceptance criteria are checked and the plan
  status is updated.

## Git

- Conventional commits: `type(scope): summary`. `feat`, `fix`, `perf`, `revert`
  and breaking changes feed the generated release notes; `docs`, `chore`, `ci`,
  `test`, `style`, `refactor` and `build` do not.
- Work on a short hyphenated feature branch, never directly on `main`; no
  `feat/` prefixes. Releases are the exception: version bumps, generated
  release notes, tags and packaging pins are produced by the Release workflows
  from the prepared release pull request.
- Commit the phase plan first, then the implementation.
- When the work is done, request a pull request. Review always belongs to the
  author: never merge the PR yourself.
- Pull request titles and descriptions are always written in English.
