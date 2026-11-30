#!/usr/bin/env bash
#
# Entry point for the Snip Tux build container.
#
# Targets:
#   test          fmt + clippy + tests + asset validation  (default)
#   test-x11      headless Xvfb capture check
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
    cmd_test_x11
}

# Headless capture check: a known window colour on Xvfb must come back
# unchanged, and the root behind it must stay black.
cmd_test_x11() {
    log "building the X11 examples"
    cargo build --locked --examples

    local display=":99"
    local out
    out="$(mktemp -d)"

    log "starting Xvfb on ${display}"
    Xvfb "${display}" -screen 0 1280x720x24 +extension RANDR >/dev/null 2>&1 &
    local xvfb_pid=$!
    trap 'kill '"${xvfb_pid}"' 2>/dev/null || true; rm -rf '"${out}" EXIT

    # xsetroot doubles as the readiness probe: it fails until the server accepts
    # connections.
    local ready=0
    for _ in $(seq 1 50); do
        if DISPLAY="${display}" xsetroot -solid '#000000' 2>/dev/null; then
            ready=1
            break
        fi
        sleep 0.1
    done
    (( ready == 1 )) || fail "Xvfb did not become ready on ${display}"

    local capture="${CARGO_TARGET_DIR:-target}/debug/examples/x11_capture"
    local test_window="${CARGO_TARGET_DIR:-target}/debug/examples/x11_test_window"

    log "mapping the test window"
    DISPLAY="${display}" "${test_window}" '#00ff00' >"${out}/window.log" 2>&1 &
    local window_pid=$!
    trap 'kill '"${xvfb_pid}"' '"${window_pid}"' 2>/dev/null || true; rm -rf '"${out}" EXIT

    ready=0
    for _ in $(seq 1 50); do
        if grep -q '^ready:' "${out}/window.log" 2>/dev/null; then
            ready=1
            break
        fi
        sleep 0.1
    done
    if (( ready != 1 )); then
        cat "${out}/window.log" >&2
        fail "the test window did not map on ${display}"
    fi

    local inside outside
    inside="$(DISPLAY="${display}" "${capture}" "${out}" --probe=300,250 | sed -n 's/^probe: //p')"
    outside="$(DISPLAY="${display}" "${capture}" "${out}" --probe=10,10 | sed -n 's/^probe: //p')"

    log "window pixel ${inside:-<none>}, root pixel ${outside:-<none>}"
    [[ "${inside}" == "#00ff00" ]] \
        || fail "expected #00ff00 inside the test window, captured ${inside:-<none>}"
    [[ "${outside}" == "#000000" ]] \
        || fail "expected #000000 outside the test window, captured ${outside:-<none>}"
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
    test-x11) cmd_test_x11 ;;
    gui) cmd_gui "$@" ;;
    doctor) cmd_doctor ;;
    shell) cmd_shell "$@" ;;
    -h | --help | help) sed -n '3,18p' "$0" | sed 's/^# \{0,1\}//' ;;
    *) fail "unknown target: ${TARGET} (try: help)" ;;
esac
