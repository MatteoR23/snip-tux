# Contributing

Thanks for taking the time to improve Snip Tux. Bug reports, reproductions,
documentation fixes and focused pull requests are all welcome.

## Before you start

- For a bug, open an issue with the bug report form. Include the output of
  `snip-tux --doctor`, your distribution, desktop and session type.
- For a larger change, open an issue first so the design can be discussed
  before the code is written.
- Do not include secrets, personal data or screenshots with private content in
  an issue or a pull request.

## Build and test

The reference build is Docker, pinned by digest in `docker/image.lock`:

```bash
./docker/run.sh test      # fmt, clippy, tests, asset validation
./docker/run.sh build
./docker/run.sh deb
./docker/run.sh tarball
```

Host builds are useful during development but are not the release environment:

```bash
cargo build --release --locked
```

The API floor is GTK 4.18 and libadwaita 1.7. Do not use newer APIs.

## Style

- Rust 2024, `rustfmt` defaults.
- Clippy must be warning-free with all features and targets.
- `unsafe` is allowed only for the shm/mmap buffer handling in `src/capture`;
  the rest of the tree keeps `#![deny(unsafe_code)]`.
- Keep the pixel source, overlay host and window provider separate.
- A widget callback must not hold its own widget or an ancestor strongly; use
  weak references.
- Do not clone a full image per event; a crop is a view, not a copy.
- No new dependency when `std`, `glib` or `gio` suffice. Justify a new crate in
  the issue or pull request.

## Commits

Use conventional commits:

```
feat(editor): add a dashed ellipse outline
fix(capture): release the shm buffer on error
docs(install): document the Debian package
```

Keep a commit focused. Do not mix a refactor with a behaviour change. Release
notes are generated from the commit log: `feat`, `fix`, `perf`, `revert` and
breaking changes (`!` or `BREAKING CHANGE:`) appear in the notes, while
`docs`, `chore`, `ci`, `test`, `style`, `refactor` and `build` stay out.

## Releases

Releases are prepared from GitHub Actions:

1. Run the **Prepare Release** workflow and choose the version bump.
2. Review the generated `release/v<version>` pull request: version files,
   AppStream metainfo, man page and notes are already updated.
3. Merge the pull request. The **Release** workflow tags the commit, builds the
   packages, publishes the draft release and pins packaging.

Do not edit version files, release notes or packaging pins by hand.

## Pull requests

- Describe the problem and the chosen fix.
- List the tests you ran, including `./docker/run.sh test`.
- Add or update tests for geometry, DPI, rotation and coordinate changes.
- Update the README or docs when the user-visible behaviour changes.
- Keep the pull request small enough to review.

## Translations

The desktop entry and the metainfo file carry English and Italian strings. A new
translation should update both files and keep the application ID unchanged.

## License

By contributing, you agree that your contribution is licensed under
GPL-3.0-or-later, the same license as the project.
