#!/usr/bin/env bash
#
# Install Snip Tux from a release tarball.
#
#   ./install.sh                    install into /usr/local
#   PREFIX=$HOME/.local ./install.sh
#   DESTDIR=/tmp/pkgroot ./install.sh
set -euo pipefail

PREFIX="${PREFIX:-/usr/local}"
DESTDIR="${DESTDIR:-}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

APP_ID="io.github.MatteoR23.snip_tux"

if [[ ! -x "${HERE}/snip-tux" ]]; then
    printf 'error: snip-tux binary not found next to install.sh\n' >&2
    exit 1
fi

install -Dm755 "${HERE}/snip-tux" "${DESTDIR}${PREFIX}/bin/snip-tux"
install -Dm644 "${HERE}/data/${APP_ID}.desktop" "${DESTDIR}${PREFIX}/share/applications/${APP_ID}.desktop"
install -Dm644 "${HERE}/data/${APP_ID}.metainfo.xml" "${DESTDIR}${PREFIX}/share/metainfo/${APP_ID}.metainfo.xml"
install -Dm644 "${HERE}/data/icons/hicolor/scalable/apps/${APP_ID}.svg" "${DESTDIR}${PREFIX}/share/icons/hicolor/scalable/apps/${APP_ID}.svg"
install -Dm644 "${HERE}/data/snip-tux.1" "${DESTDIR}${PREFIX}/share/man/man1/snip-tux.1"
for file in metadata.json extension.js protocol.js geometry.js; do
    install -Dm644 \
        "${HERE}/data/gnome-shell/snip-tux@matteor23.github.io/${file}" \
        "${DESTDIR}${PREFIX}/share/gnome-shell/extensions/snip-tux@matteor23.github.io/${file}"
done
install -Dm644 "${HERE}/data/config.toml.example" "${DESTDIR}${PREFIX}/share/doc/snip-tux/config.toml.example"
install -Dm644 "${HERE}/LICENSE" "${DESTDIR}${PREFIX}/share/doc/snip-tux/LICENSE"
install -Dm644 "${HERE}/README.md" "${DESTDIR}${PREFIX}/share/doc/snip-tux/README.md"
install -Dm644 "${HERE}/THIRD-PARTY-LICENSES.md" "${DESTDIR}${PREFIX}/share/doc/snip-tux/THIRD-PARTY-LICENSES.md"

printf 'installed snip-tux into %s%s\n' "${DESTDIR}" "${PREFIX}"
