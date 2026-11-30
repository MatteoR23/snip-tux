#!/usr/bin/env bash
#
# Entry point for the Snip Tux build container.
#
# Targets:
#   test          fmt + clippy + tests + asset validation  (default)
#   build         release build
#   deb           release build + .deb into dist/
#   tarball       release build + tarball into dist/
#   pkgbuild      lint packaging/arch/PKGBUILD
#   check-assets  validate desktop entry, AppStream metadata, man page
#   shell         interactive shell, or run the remaining arguments
#   gui           run the binary against the mounted X11 socket
#   doctor        print tool and library versions
set -euo pipefail

ROOT=/build

TARGET="${1:-test}"
shift || true

log() {
    printf '\n==> %s\n' "$*"
}

fail() {
    printf '\nerror: %s\n' "$*" >&2
    exit 1
}

crate_version() {
    sed -n 's/^version = "\([^"]*\)"/\1/p' "${ROOT}/Cargo.toml" | head -n 1
}

dist_arch() {
    case "$(dpkg --print-architecture)" in
        amd64) echo "x86_64" ;;
        arm64) echo "aarch64" ;;
        *) dpkg --print-architecture ;;
    esac
}

require_file() {
    [[ -e "$1" ]] || fail "missing: $1"
}

cmd_doctor() {
    log "toolchain"
    rustc --version
    cargo --version
    cargo fmt --version
    cargo clippy --version
    cargo deb --version

    log "libraries (pkg-config)"
    for lib in gtk4 libadwaita-1 gtk4-layer-shell-0; do
        printf '%-18s %s\n' "$lib" "$(pkg-config --modversion "$lib")"
    done

    log "system"
    . /etc/os-release && echo "${PRETTY_NAME}"
    echo "glibc $(ldd --version | head -n1 | awk '{print $NF}')"
    echo "cargo target dir: ${CARGO_TARGET_DIR:-unset}"
}

cmd_check_assets() {
    log "desktop entry"
    require_file "${ROOT}/data/io.github.MatteoR23.SnipTux.desktop"
    desktop-file-validate "${ROOT}"/data/*.desktop

    log "AppStream metadata"
    require_file "${ROOT}/data/io.github.MatteoR23.SnipTux.metainfo.xml"
    appstreamcli validate --no-net "${ROOT}"/data/*.metainfo.xml

    log "man page"
    require_file "${ROOT}/data/snip-tux.1"
    [[ -s "${ROOT}/data/snip-tux.1" ]] || fail "man page is empty"

    log "icon"
    require_file "${ROOT}/data/icons/hicolor/scalable/apps/io.github.MatteoR23.SnipTux.svg"
}

cmd_test() {
    log "cargo fmt --check"
    cargo fmt --all -- --check

    log "cargo clippy"
    cargo clippy --locked --all-targets --all-features -- -D warnings

    log "cargo test"
    cargo test --locked --all-features

    cmd_check_assets
}

cmd_build() {
    log "cargo build --release"
    cargo build --release --locked
    file "${CARGO_TARGET_DIR:-target}/release/snip-tux"
}

cmd_deb() {
    cmd_build
    log "cargo deb"
    mkdir -p "${ROOT}/dist"
    cargo deb --no-build --output "${ROOT}/dist"
    ls -lh "${ROOT}"/dist/*.deb
}

cmd_tarball() {
    cmd_build

    local version arch name stage
    version="$(crate_version)"
    arch="$(dist_arch)"
    name="snip-tux-${version}-linux-${arch}"
    stage="$(mktemp -d)"

    log "staging ${name}"
    mkdir -p "${stage}/${name}"
    install -m 0755 "${CARGO_TARGET_DIR:-target}/release/snip-tux" "${stage}/${name}/snip-tux"
    install -m 0644 "${ROOT}/README.md" "${ROOT}/LICENSE" "${stage}/${name}/"
    install -m 0755 "${ROOT}/packaging/tarball/install.sh" "${stage}/${name}/install.sh"
    mkdir -p "${stage}/${name}/data"
    cp -r "${ROOT}/data/." "${stage}/${name}/data/"

    mkdir -p "${ROOT}/dist"
    tar -C "${stage}" -czf "${ROOT}/dist/${name}.tar.gz" "${name}"
    rm -rf "${stage}"

    log "checksum"
    ( cd "${ROOT}/dist" && sha256sum "${name}.tar.gz" | tee "${name}.tar.gz.sha256" )
}

cmd_pkgbuild() {
    local pkgbuild="${ROOT}/packaging/arch/PKGBUILD"
    if [[ ! -f "${pkgbuild}" ]]; then
        fail "packaging/arch/PKGBUILD does not exist yet (Phase 5)"
    fi

    log "shellcheck"
    shellcheck "${pkgbuild}"

    log "required variables"
    local var
    for var in pkgname pkgver pkgrel arch source sha256sums; do
        grep -qE "^${var}=" "${pkgbuild}" || fail "PKGBUILD is missing ${var}"
    done

    printf '\nnote: full validation needs makepkg; run it in an Arch container.\n'
}

cmd_gui() {
    [[ -n "${DISPLAY:-}" ]] || fail "DISPLAY is not set; run docker/run.sh gui from an X11 session"
    require_file "${CARGO_TARGET_DIR:-target}/release/snip-tux"
    log "running on DISPLAY=${DISPLAY}"
    exec "${CARGO_TARGET_DIR:-target}/release/snip-tux" "$@"
}

cmd_shell() {
    if (( $# > 0 )); then
        exec "$@"
    fi
    exec bash
}

cd "${ROOT}"

case "${TARGET}" in
    test) cmd_test ;;
    build) cmd_build ;;
    deb) cmd_deb ;;
    tarball) cmd_tarball ;;
    pkgbuild) cmd_pkgbuild ;;
    check-assets) cmd_check_assets ;;
    gui) cmd_gui "$@" ;;
    doctor) cmd_doctor ;;
    shell) cmd_shell "$@" ;;
    -h | --help | help) sed -n '3,18p' "$0" | sed 's/^# \{0,1\}//' ;;
    *) fail "unknown target: ${TARGET} (try: help)" ;;
esac
