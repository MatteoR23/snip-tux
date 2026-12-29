# Launch checklist

## Soft launch

- [x] `0.4.0` release notes written.
- [x] Version bumped in `Cargo.toml`, `Cargo.lock` and AppStream.
- [x] App ID aligned with the repository in 0.4.1.
- [x] `./docker/run.sh test` green.
- [x] `.deb` and tarball built and checked.
- [x] README has at least one overlay screenshot and one editor screenshot.
- [x] A demo GIF exists and is linked from the README.
- [x] AppStream has at least two screenshots.
- [x] Issue template asks for distro, desktop, session type and `--doctor`.
- [x] Discussions open.
- [x] GitHub Pages landing page live.
- [ ] Social card uploaded in GitHub settings.
- [ ] Five to ten testers invited directly.
- [ ] Mastodon, Bluesky and X posts published.
- [ ] Italian communities informed.
- [x] `v0.4.0` release published with `.deb`, tarball and checksums.
- [x] `v0.4.1` release published with the aligned App ID.
- [x] `v0.4.2` release published with the single-window fix.
- [x] `v0.4.3` release published with the OCR/Ctrl+C fix and APT repository.
- [x] Pinned feedback issue opened.
- [x] No HN, no r/linux, no press yet.

## Flathub

- [x] Manifest builds with `flatpak-builder`.
- [x] `cargo-sources.json` generated from `Cargo.lock`.
- [x] Tesseract and language data available inside the sandbox.
- [ ] Portal capture works.
- [ ] Layer-shell tested; fallback documented if blocked.
- [ ] Clipboard and tray tested; limits documented.
- [x] AppStream screenshots and metadata valid.
- [ ] Manifest rewritten by a human (Flathub forbids AI-generated manifests).
- [ ] PR opened by a human in the GitHub web interface (AI agents must not automate it).
- [ ] Review comments answered.

## Hard launch

- [ ] Flathub package installable.
- [ ] `0.4.2` published with soft-launch fixes.
- [ ] Demo video published.
- [ ] Press kit page live.
- [ ] Show HN posted on a weekday morning, US Eastern time.
- [ ] Reddit posts adapted to each community, not copy-pasted.
- [ ] Press tips sent.
- [ ] AlternativeTo and LibHunt entries created.
- [ ] Awesomeness list PRs opened only where the project fits.
- [ ] Maintainer available to answer comments for 48 hours.

## Weekly review

- [ ] Stars, downloads, Flathub installs, issues and referrers recorded.
- [ ] Issues triaged and labelled.
- [ ] Top complaint turned into a fix or a documented limit.
- [ ] Next release date decided.
- [ ] No P0 open at the next launch step.
