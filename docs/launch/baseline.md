# Baseline before the 0.4 launch

Snapshot taken on 2026-12-09. These numbers are the starting point for the
launch plan; update them only with a new dated snapshot.

## Repository

| Item | Value |
|---|---|
| Repository | `MatteoR23/snip-tux`, public |
| Stars / forks | 1 / 0 |
| Issues / discussions | 0 / 0 |
| Release downloads, `v0.3.2` | 0 on every asset |
| Views, last 14 days | 1 unique |
| Clones, last 14 days | 738 total, 226 unique |
| Referrers | none |
| Homepage | empty |
| Social preview | GitHub default |
| Screenshots in README | none |
| Screenshots in AppStream | none |
| Packaging | `.deb` and tarball in releases; AUR and Flatpak not published |
| Community files | no contributing guide, issue templates, security policy or code of conduct |

The clone count has no referrer and does not match the view count. Treat it as
automation, not as interest.

## Product

- Latest release: `0.3.2`, published 2026-12-09.
- X11 capture and editor are covered by the headless suite.
- GNOME and KDE Wayland are exercised by container harnesses; the real-session
  matrix is delegated to users.
- Known limits: window mode on Wayland, a selection spanning two monitors, and
  the GNOME Shell portal dialog outside a real session.

## Decisions taken for 0.4

- `0.4.0` is a **public beta**, published as a normal GitHub release.
- Flathub is the primary installation channel; `.deb` and tarball stay on
  GitHub Releases.
- AUR and PPA are out of scope for this launch.
- Soft launch is limited to testers and small communities; the hard launch
  waits for Flathub.
- Asset copy avoids vendor names and trademarks; the product is described by
  what it does.

## After the snapshot

On 2026-12-10 the repository description, homepage, topics, Discussions and
GitHub Pages were updated. `v0.4.0` was tagged and the release workflow
published the `.deb` and tarball assets. `v0.4.1` aligned the App ID with the
repository and updated the desktop file, metainfo, icon and Flatpak manifest.
`v0.4.2` is the single-window and single-capture patch. `v0.4.3` fixes OCR
on annotated captures, text selection/Ctrl+C and publishes the APT repository.
Feedback issue #1 is pinned. The social preview still has to be uploaded from
the repository settings; the image is `docs/assets/social-card.png`.

## What success means

The targets are in the plan, section 8. At 90 days the project should have at
least one external mention, a working Flathub package, and a few hundred real
downloads. Stars are a lagging indicator, not the goal.
