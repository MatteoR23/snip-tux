# Fedora source package

`snip-tux.spec` is the Fedora source package used by COPR and, once the
dependency review is done, by the official Fedora package review. It builds
Snip Tux from the tagged source tarball using Fedora's Rust macros and links the
Fedora system libraries. It is separate from `packaging/rpm/snip-tux.spec`,
which packages the prebuilt binary for the GitHub release RPM.

## Build the SRPM

```bash
./docker/run.sh fedora-srpm
```

The target fetches the source tarball of the tag matching `Cargo.toml`, creates
`dist/snip-tux-<version>-vendor.tar.xz` from `Cargo.lock`, and writes
`dist/snip-tux-<version>-1.fc42.src.rpm` (the `fc42` suffix comes from the
pinned Fedora 42 image). Both files are build artifacts and are gitignored.

Inspect the result with:

```bash
rpm -qip dist/snip-tux-*.src.rpm
rpmlint packaging/fedora/snip-tux.spec dist/snip-tux-*.src.rpm
```

## Vendored crates

The packaged application statically links 225 crates on Linux while
`Cargo.lock` contains 268 crates including platform-specific dependencies. The
spec uses the Fedora vendored-dependency path, which is the supported last
resort for applications when dependencies are not available in Fedora:

- `%cargo_prep -v vendor` builds offline from `Source1`;
- `%cargo_vendor_manifest` generates `cargo-vendor.txt`, listed as `%license`,
  so RPM's dependency generator emits the required `Provides:
  bundled(crate(...)) = ...`;
- `%cargo_license_summary` and `%cargo_license` generate
  `LICENSE.dependencies`, and the `License` tag contains the SPDX expression of
  the linked crates.

The `License` expression and the crate count must be refreshed when the lock
file changes. Do not add prebuilt binaries to the source RPM.

## COPR

Create the project once with an account that has a Fedora account (FAS) and a
COPR API token, then upload the SRPM to the Fedora chroots:

```bash
copr-cli create matteor23/snip-tux \
  --chroot fedora-42-x86_64 \
  --chroot fedora-rawhide-x86_64
copr-cli build matteor23/snip-tux dist/snip-tux-<version>-1.fc42.src.rpm
```

COPR builds offline in its chroots. Test on a clean Fedora 42+ system:

```bash
sudo dnf copr enable matteor23/snip-tux
sudo dnf install snip-tux
snip-tux --doctor
```

## Official Fedora package review

The same SRPM is the input for Fedora's Package Review. Before filing the
Bugzilla request, make `spec` and `SRPM` publicly downloadable and publish the
vendor tarball as a release asset (or another stable URL) so the `Source1` URL
in the spec resolves. The review will check, among other things:

- that no prebuilt binaries are packaged and the build runs from source;
- that the vendoring is justified and every bundled crate is declared through
  `cargo-vendor.txt`;
- that the SPDX `License` tag covers the linked crates;
- that `desktop-file-validate`, `appstreamcli validate` and the `%check` smoke
  test pass;
- that `rpmlint` and `fedora-review` report no blocking errors.

Filing the review request requires a Fedora account and Bugzilla access; this
step is intentionally manual and is tracked in the active plan.

## Verification (2026-12-31)

`./docker/run.sh fedora-srpm` produced `dist/snip-tux-0.6.0-1.fc42.src.rpm` and
`dist/snip-tux-0.6.0-vendor.tar.xz` (24 MB and 23 MB). A clean
`rpmbuild --rebuild` in the pinned Fedora 42 image completed with `%check`
green (`snip-tux --version` → `snip-tux 0.6.0`, desktop entry and AppStream
metadata valid), automatic `Requires` on the GTK, libadwaita, layer-shell,
Leptonica and Tesseract libraries, and `Provides: bundled(crate(...))` for the
vendored crates. `rpmlint packaging/fedora/snip-tux.spec dist/snip-tux-*.src.rpm`
reports 0 errors and 0 warnings.
