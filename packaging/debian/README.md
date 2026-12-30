# Debian package

Debian packages must be built from source with the Debian toolchain. The
release `.deb` produced by `cargo-deb` is a prebuilt-binary artifact for GitHub
Releases and is not accepted by the Debian archive.

## Section

The requested `contrib` section is only for packages that require software
outside Debian `main` (Debian Policy 2.2.3). All runtime and build dependencies
of Snip Tux are in `main`: GTK 4, libadwaita, gtk4-layer-shell, Tesseract and
Leptonica. Unless a real dependency outside `main` is introduced, the package
belongs in `main`, not `contrib`.

## Rust crates

The Debian Rust Packaging Policy requires builds to use the packaged crate
sources (`librust-*-dev`) and forbids downloading sources at build time or
vendoring crates for an ordinary application. `Cargo.lock` currently contains
268 registry crates.

Audit against Debian unstable (2026-12-30) with the current pinned dependencies:

| Status | Crates |
|---|---:|
| exact upstream version available | 138 |
| newer semver-compatible version | 14 |
| Debian version older | 33 |
| semver-incompatible major/minor | 61 |
| missing (mostly Windows/wasm/target-only) | 22 |

Direct dependencies in that audit:

| Crate | Current pin | Debian unstable |
|---|---|---|
| `gtk4` / `gdk4` | 0.10.3 | 0.11.5 (requires Rust 1.92) |
| `libadwaita` | 0.8.1 | 0.9.2 (requires Rust 1.92) |
| `gio` / `glib` | 0.21.5 | 0.22.10 |
| `gtk4-layer-shell` | 0.7.1 | 0.8.0 |
| `image` | 0.25.9 | 0.25.10 |
| `leptess` | 0.14.0 | 0.14.0 |
| `x11rb` | 0.14.0 | 0.13.2 |

The upstream pins therefore cannot build against unstable. The Debian source
package carries `debian/patches/01-debian-crates.patch`: it selects the crate
versions in unstable, raises the packaging Rust requirement to 1.92, and moves
the two `glib` file-descriptor watches to the `glib-unix` crate that replaces
the old API in glib 0.22. The upstream pins in the repository are unchanged;
the patch should be proposed upstream at the next release.

`./docker/run.sh deb-src` stages the release tag with `debian/` from
`packaging/debian/`, generates the `.orig.tar.gz`, runs `dpkg-buildpackage` in
the pinned Debian unstable image and checks the result with `lintian`. The
package uses the Debian crate registry through `dh-cargo`; there is no network
access and no vendored crates. `Build-Depends` lists only the 24 direct crate
dependencies from `Cargo.toml`; each `librust-*-dev` package declares its own
transitive crate dependencies, so the closure installs all crates required by
the build without overflowing the 5000-character control field limit.

## Verification with recent versions (2026-12-31)

A temporary tree was updated to the versions available in unstable:

- `gtk4`/`gdk4` 0.11.5, `libadwaita` 0.9.2, `gio`/`glib` 0.22, `glib-unix`
  0.22, `gtk4-layer-shell` 0.8.1, `image` 0.25.10, `x11rb` 0.13.2,
  `rust-version = 1.92`;
- `glib::unix_fd_add_local` moved to `glib_unix::unix_fd_add_local` in the two
  call sites (`src/clipboard_owner/mod.rs`, `src/overlay/place/x11.rs`).

In Debian unstable with Rust 1.99.1 the tree compiles with `--all-features` and
all 222 unit tests pass. The Debian source package applies the same small
dependency adaptation as a downstream patch and builds offline from the
packaged `librust-*-dev` sources.

## Verification (2026-12-31)

- `./docker/run.sh deb-src` built the `3.0 (quilt)` source package and binary
  offline in the Debian unstable image (built from `docker/debian-sid/` with
  only the 24 direct `librust-*-dev` dependencies). Release build and all 222
  tests passed; `lintian --fail-on error` reported 0 errors. The only
  remaining warning is `initial-upload-closes-no-bugs`, which is expected
  until the ITP number is added in D3.
- The resulting `.deb` installs in a clean sid container; its dependencies are
  the system GTK 4, libadwaita, gtk4-layer-shell, Tesseract and Leptonica
  libraries, and `Built-Using`/`Static-Built-Using` list the Debian crate
  source packages. `snip-tux --version` (`0.6.0`),
  `desktop-file-validate`, `appstreamcli validate --no-net` and
  `snip-tux --doctor` pass. OCR finds `eng`/`ita` tessdata, and the optional
  GNOME Shell extension, icon, desktop entry, man page and documentation are
  installed under `/usr/share`.
- `dist/` receives the `.changes`, `.dsc`, `.buildinfo`, source tarball,
  `debian.tar.xz`, binary `.deb` and `snip-tux-dbgsym` debug package, matching
  the files listed in `.changes` for the Mentors upload.

## ITP, signing, Mentors and RFS (author steps)

The upload itself is intentionally manual: it needs the author's Debian
account, GPG key and a sponsor.

1. **ITP.** Check that no ITP exists for `snip-tux` on
   <https://wnpp.debian.net/>. Then report it with `reportbug wnpp` (or mail
   `submit@bugs.debian.org` with an `X-Debbugs-Cc: debian-devel@lists.debian.org`
   header), using this template and replacing the placeholders:

   ```text
   Subject: ITP: snip-tux -- Native Linux screenshot and annotation tool

   Package: wnpp
   Severity: wishlist
   Owner: YOUR NAME <YOUR@EMAIL>
   X-Debbugs-Cc: debian-devel@lists.debian.org

   * Package name    : snip-tux
     Version         : 0.6.0
     Upstream Author : MatteoR91 <matteorosada@gmail.com>
   * URL             : https://github.com/MatteoR23/snip-tux
   * License         : GPL-3.0-or-later
     Programming Lang: Rust
     Description     : Native Linux screenshot and annotation tool

   Snip Tux is a native screenshot and annotation tool for Linux. It captures
   a frozen screen with rectangle, window, fullscreen or free-form selection,
   opens an editor with crop, annotation, zoom and OCR, and sends the result
   to the clipboard or disk. X11 and Wayland (portal, optional GNOME Shell
   extension on GNOME) are supported.

   The package belongs in main: all build and runtime dependencies (GTK 4,
   libadwaita, gtk4-layer-shell, Tesseract, Leptonica and the Rust crates)
   are in main. I am looking for a sponsor for this package.
   ```

2. **Changelog.** Add `Closes: #NNNNNN` for the ITP number to the
   `debian/changelog` entry, rebuild with `./docker/run.sh deb-src`, and check
   the new `lintian` output.
3. **Sign.** From the directory containing the built `.changes`, sign with
   the maintainer key:

   ```bash
   debsign snip-tux_0.6.0-1_amd64.changes
   ```

4. **Mentors.** Upload the signed source and binary artefacts with:

   ```bash
   dput mentors snip-tux_0.6.0-1_amd64.changes
   ```

   Then check the package page on `mentors.debian.net` and the automatic
   pre-review.
5. **RFS.** Send a request to `debian-mentors@lists.debian.org` (or use the
   Mentors RFS page) with this template:

   ```text
   Subject: RFS: snip-tux/0.6.0-1 -- Native Linux screenshot and annotation tool

   Package: sponsorship-requests
   Severity: wishlist
   X-Debbugs-Cc: YOUR@EMAIL

   Dear mentors,

   I am looking for a sponsor for my package "snip-tux":

   * Package name    : snip-tux
     Version         : 0.6.0-1
     Upstream Author : MatteoR91 <matteorosada@gmail.com>
   * URL             : https://github.com/MatteoR23/snip-tux
   * License         : GPL-3.0-or-later
     Section         : graphics

   It builds a native Linux screenshot and annotation tool with X11 and
   Wayland (portal and optional GNOME Shell extension) support, OCR, and
   clipboard/disk export.

   To access further information about this package, please visit the
   following URL:
   https://mentors.debian.net/package/snip-tux/

   Alternatively, you can download the package with dget using this command:
   dget -x https://mentors.debian.net/debian/pool/main/s/snip-tux/snip-tux_0.6.0-1.dsc

   More information about snip-tux can be obtained from
   https://github.com/MatteoR23/snip-tux.

   Changes since the last upload:

   * Initial release. (Closes: #NNNNNN)

   Regards,
   YOUR NAME
   ```
