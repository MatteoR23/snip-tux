#!/usr/bin/env python3
"""Generate THIRD-PARTY-LICENSES.md from the Cargo registry sources.

Run inside the development image, where the registry sources are available:

    cargo metadata --locked --offline --format-version 1 --all-features \
        --filter-platform x86_64-unknown-linux-gnu > /tmp/meta.json
    python3 tools/third-party-licenses.py /tmp/meta.json THIRD-PARTY-LICENSES.md

The file covers the Rust crates linked into the binaries and the native
libraries the packages depend on. It is committed so the release packages can
ship it without regenerating it on every build.
"""

import glob
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REGISTRY = os.environ.get("CARGO_REGISTRY_SRC", "/cache/cargo/registry/src")
LICENSE_DIRS = "/usr/share/common-licenses"

HEADER = """# Third-party licenses

Snip Tux itself is licensed under the GNU General Public License, version 3 or
later; see `LICENSE`. This file lists the third-party components distributed
with, or linked by, the binary packages, and reproduces their license notices.

The release source is the tag that matches the package version in the public
repository.

## Rust crates

The Rust dependency versions are pinned by `Cargo.lock`. The text below is
copied from the crate archives in the build image.
"""

NATIVE = """
## Native libraries

The packages link these libraries dynamically and do **not** bundle them. On a
distribution they come from the system packages, whose `/usr/share/doc/<package>/copyright`
carries the complete notices; the licenses and upstream projects are:

| Library | License | Upstream |
|---|---|---|
| GNU C Library (glibc) | LGPL-2.1-or-later | https://www.gnu.org/software/libc/ |
| GTK 4 | LGPL-2.1-or-later | https://gitlab.gnome.org/GNOME/gtk |
| libadwaita | LGPL-2.1-or-later | https://gitlab.gnome.org/GNOME/libadwaita |
| gtk4-layer-shell | MIT | https://github.com/wmww/gtk4-layer-shell |
| Wayland | MIT | https://gitlab.freedesktop.org/wayland/wayland |
| libxkbcommon | MIT | https://github.com/xkbcommon/libxkbcommon |
| Tesseract OCR | Apache-2.0 | https://github.com/tesseract-ocr/tesseract |
| Leptonica | BSD-2-Clause | http://www.leptonica.org/ |

The LGPL-2.1 text follows. The MIT, Apache-2.0 and BSD-2-Clause texts are
included with the Rust crates below.
"""


def find_crate(name: str, version: str) -> str | None:
    candidates = glob.glob(os.path.join(REGISTRY, "*", f"{name}-{version}"))
    if not candidates:
        # Versions such as 1.2.3+spec-1.1.0 may be stored without the suffix.
        base = version.split("+", 1)[0]
        candidates = glob.glob(os.path.join(REGISTRY, "*", f"{name}-{base}"))
    return candidates[0] if candidates else None


def license_files(directory: str) -> list[str]:
    found = []
    for entry in sorted(os.listdir(directory)):
        lower = entry.lower()
        if lower.startswith(("license", "copying", "notice", "unlicense")):
            path = os.path.join(directory, entry)
            if os.path.isfile(path):
                found.append(path)
    return found


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2

    metadata = json.load(open(sys.argv[1]))
    output = sys.argv[2]
    root = None
    packages = []
    for package in metadata["packages"]:
        if package["name"] == "snip-tux":
            root = package
            continue
        if not package.get("source", "").startswith("registry+"):
            continue
        packages.append(package)

    parts = [HEADER]
    if root:
        parts.append(f"\nSnapshot: `{root['name']} {root['version']}`.\n")

    for package in sorted(packages, key=lambda p: (p["name"], p["version"])):
        directory = find_crate(package["name"], package["version"])
        parts.append(f"\n### {package['name']} {package['version']}\n")
        parts.append(f"License: {package.get('license') or 'see the crate archive'}\n")
        if package.get("repository"):
            parts.append(f"Repository: {package['repository']}\n")
        if directory is None:
            parts.append("\nThe crate archive was not available in this build image; "
                         "the license text is in the published crate and in the "
                         "source repository above.\n")
            continue
        files = license_files(directory)
        if not files:
            parts.append("\nThe crate archive has no separate license file; the "
                         "license identifier above applies.\n")
            continue
        for path in files:
            with open(path, encoding="utf-8", errors="replace") as handle:
                text = handle.read()
            parts.append(f"\n`{os.path.basename(path)}`:\n\n~~~text\n{text.strip()}\n~~~\n")

    parts.append(NATIVE)
    lgpl = os.path.join(LICENSE_DIRS, "LGPL-2.1")
    if os.path.exists(lgpl):
        with open(lgpl, encoding="utf-8", errors="replace") as handle:
            parts.append("\n### LGPL-2.1\n\n~~~text\n" + handle.read().strip() + "\n~~~\n")
    else:
        parts.append("\nThe LGPL-2.1 text is available at "
                     "https://www.gnu.org/licenses/old-licenses/lgpl-2.1.html.\n")

    with open(output, "w", encoding="utf-8") as handle:
        handle.write("".join(parts))
    print(f"wrote {output} ({os.path.getsize(output)} bytes, {len(packages)} crates)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
