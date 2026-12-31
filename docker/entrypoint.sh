#!/usr/bin/env bash
#
# Entry point for the Snip Tux build container.
#
# Targets:
#   test          fmt + clippy + tests + asset validation  (default)
#   test-x11      headless Xvfb capture check
#   build         release build
#   deb           release build + .deb into dist/
#   deb-src       Debian source package + lintian into dist/
#   rpm           release build + Fedora .rpm into dist/
#   fedora-srpm   Fedora source RPM + vendor tarball into dist/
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

# Background processes and temporary directories to tear down on exit. Plain
# strings rather than arrays so the trap works regardless of shell options.
CLEANUP_PIDS=""
CLEANUP_DIRS=""

cleanup() {
    local pid
    for pid in ${CLEANUP_PIDS}; do
        kill "${pid}" 2>/dev/null || true
    done
    local dir
    for dir in ${CLEANUP_DIRS}; do
        rm -rf "${dir}"
    done
}

trap cleanup EXIT

crate_version() {
    sed -n 's/^version = "\([^"]*\)"/\1/p' "${ROOT}/Cargo.toml" | head -n 1
}

dist_arch() {
    if command -v dpkg >/dev/null 2>&1; then
        case "$(dpkg --print-architecture)" in
            amd64) echo "x86_64" ;;
            arm64) echo "aarch64" ;;
            *) dpkg --print-architecture ;;
        esac
    else
        uname -m
    fi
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
    if command -v rpmbuild >/dev/null 2>&1; then
        rpmbuild --version
    fi

    log "libraries (pkg-config)"
    for lib in gtk4 libadwaita-1 gtk4-layer-shell-0 tesseract lept; do
        printf '%-18s %s\n' "$lib" "$(pkg-config --modversion "$lib")"
    done

    log "OCR"
    command -v tesseract && tesseract --version | head -n 2
    printf 'tessdata: %s\n' "$(tesseract --list-langs 2>/dev/null | tail -n +2 | tr '\n' ' ')"

    log "system"
    . /etc/os-release && echo "${PRETTY_NAME}"
    echo "glibc $(ldd --version | head -n1 | awk '{print $NF}')"
    echo "cargo target dir: ${CARGO_TARGET_DIR:-unset}"
}

cmd_check_assets() {
    log "desktop entry"
    desktop="$(find "${ROOT}/data" -maxdepth 1 -name '*.desktop' -print -quit)"
    require_file "${desktop}"
    find "${ROOT}/data" -maxdepth 1 -name '*.desktop' \
        -exec desktop-file-validate {} +

    log "AppStream metadata"
    metainfo="$(find "${ROOT}/data" -maxdepth 1 -name '*.metainfo.xml' -print -quit)"
    require_file "${metainfo}"
    find "${ROOT}/data" -maxdepth 1 -name '*.metainfo.xml' \
        -exec appstreamcli validate --no-net {} +

    log "man page"
    require_file "${ROOT}/data/snip-tux.1"
    [[ -s "${ROOT}/data/snip-tux.1" ]] || fail "man page is empty"

    log "icon"
    icon="$(find "${ROOT}/data/icons/hicolor/scalable/apps" -maxdepth 1 \
        -name '*.svg' -print -quit)"
    require_file "${icon}"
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

# Headless checks on Xvfb:
#   1. a known window colour comes back unchanged, the root behind it stays black;
#   2. the selection overlay covers the whole canvas, keeps the chosen region
#      pixel-exact, and dims everything around it.
cmd_test_x11() {
    log "building the X11 examples"
    cargo build --locked --examples --bins

    local display=":99"
    local out
    out="$(mktemp -d)"
    CLEANUP_DIRS="${CLEANUP_DIRS} ${out}"

    log "starting Xvfb on ${display}"
    Xvfb "${display}" -screen 0 1280x720x24 +extension RANDR >/dev/null 2>&1 &
    CLEANUP_PIDS="${CLEANUP_PIDS} $!"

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
    local overlay="${CARGO_TARGET_DIR:-target}/debug/examples/x11_overlay"
    local sni_probe="${CARGO_TARGET_DIR:-target}/debug/examples/sni_probe"

    log "mapping the test window"
    DISPLAY="${display}" "${test_window}" '#00ff00' >"${out}/window.log" 2>&1 &
    local window_pid=$!
    CLEANUP_PIDS="${CLEANUP_PIDS} ${window_pid}"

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

    # Fill the screen so the overlay's coverage can be checked at a far corner,
    # not just next to the selection.
    kill "${window_pid}" 2>/dev/null || true
    sleep 0.3

    log "filling the screen with the test window"
    DISPLAY="${display}" "${test_window}" '#00ff00' --rect=0,0,1280,720 \
        >"${out}/fullscreen.log" 2>&1 &
    CLEANUP_PIDS="${CLEANUP_PIDS} $!"

    ready=0
    for _ in $(seq 1 50); do
        if grep -q '^ready:' "${out}/fullscreen.log" 2>/dev/null; then
            ready=1
            break
        fi
        sleep 0.1
    done
    if (( ready != 1 )); then
        cat "${out}/fullscreen.log" >&2
        fail "the full-screen window did not map on ${display}"
    fi
    sleep 0.2

    log "showing the selection overlay"
    # The cairo renderer keeps the frozen capture pixel-exact; there is no GL on
    # a bare Xvfb.
    DISPLAY="${display}" GSK_RENDERER=cairo GDK_BACKEND=x11 \
        "${overlay}" --demo-rect=150,150,200,150 --hold=5 >"${out}/overlay.log" 2>&1 &
    CLEANUP_PIDS="${CLEANUP_PIDS} $!"

    ready=0
    for _ in $(seq 1 80); do
        if grep -q '^mapped:' "${out}/overlay.log" 2>/dev/null; then
            ready=1
            break
        fi
        sleep 0.1
    done
    if (( ready != 1 )); then
        cat "${out}/overlay.log" >&2
        fail "the overlay did not map on ${display}"
    fi
    sleep 0.5

    local selected dimmed corner
    selected="$(DISPLAY="${display}" "${capture}" "${out}" --probe=200,200 | sed -n 's/^probe: //p')"
    dimmed="$(DISPLAY="${display}" "${capture}" "${out}" --probe=120,120 | sed -n 's/^probe: //p')"
    corner="$(DISPLAY="${display}" "${capture}" "${out}" --probe=1200,700 | sed -n 's/^probe: //p')"

    log "selected ${selected:-<none>}, dimmed ${dimmed:-<none>}, far corner ${corner:-<none>}"
    [[ "${selected}" == "#00ff00" ]] \
        || fail "inside the selection the capture must be untouched, got ${selected:-<none>}"
    [[ "${dimmed}" != "#00ff00" ]] \
        || fail "outside the selection the capture must be dimmed, got ${dimmed:-<none>}"
    # Same shade at the far corner means the canvas really spans the desktop and
    # the window manager did not shrink it.
    [[ "${corner}" == "${dimmed}" ]] \
        || fail "the canvas does not cover the far corner: ${corner:-<none>} vs ${dimmed:-<none>}"

    grep '^mapped:' "${out}/overlay.log" | sed 's/^/  overlay /'

    # The tray talks to a StatusNotifier watcher over D-Bus. A private session
    # bus keeps the check independent from the developer's desktop.
    #
    # dbus-daemon asks the password database for the uid of the process, and a
    # CI runner's uid has no entry in /etc/passwd: the lookup fails and the bus
    # refuses to start. That is an environment limitation, not a defect, so the
    # check is skipped there and stays strict everywhere a bus can exist.
    log "checking the tray item"
    if ! getent passwd "$(id -u)" >/dev/null 2>&1; then
        printf '  tray SKIP: uid %s has no passwd entry, dbus-daemon cannot start\n' "$(id -u)"
    elif ! dbus-run-session -- "${sni_probe}" >"${out}/sni.log" 2>&1; then
        cat "${out}/sni.log" >&2
        fail "the tray probe failed"
    else
        grep '^PASS' "${out}/sni.log" | sed 's/^/  tray /'
    fi

    # The clipboard owner needs a running supervisor, a private session bus and
    # a display. A large PNG exercises INCR; the probe decodes it with GDK in a
    # separate process and compares the content.
    log "checking the clipboard owner"
    if ! getent passwd "$(id -u)" >/dev/null 2>&1; then
        printf '  clipboard SKIP: uid %s has no passwd entry, dbus-daemon cannot start\n' "$(id -u)"
    else
        local clipboard_config="${out}/clipboard.toml"
        local clipboard_probe="${CARGO_TARGET_DIR:-target}/debug/examples/x11_clipboard"
        local supervisor="${CARGO_TARGET_DIR:-target}/debug/snip-tux"
        printf '[tray]\nenabled = true\nasked = true\n' >"${clipboard_config}"
        if ! dbus-run-session -- bash -c "
            DISPLAY='${display}' '${supervisor}' --resident --config '${clipboard_config}' &
            supervisor_pid=\$!
            trap 'kill \$supervisor_pid 2>/dev/null' EXIT
            sleep 1
            DISPLAY='${display}' '${clipboard_probe}' '${clipboard_config}'
        " >"${out}/clipboard.log" 2>&1; then
            cat "${out}/clipboard.log" >&2
            fail "the clipboard probe failed"
        fi
        grep '^PASS' "${out}/clipboard.log" | sed 's/^/  clipboard /'
    fi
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

cmd_deb_src() {
    local version tag work
    version="$(crate_version)"
    tag="v${version}"
    git -C "${ROOT}" rev-parse -q --verify "refs/tags/${tag}" >/dev/null \
        || fail "missing tag ${tag}: the Debian source package is built from a release tag"
    require_file "${ROOT}/packaging/debian/control"

    work="$(mktemp -d)"
    CLEANUP_DIRS="${CLEANUP_DIRS} ${work}"
    mkdir -p "${work}/snip-tux-${version}"
    git -C "${ROOT}" archive --format=tar --prefix="snip-tux-${version}/" "${tag}" \
        | gzip -n > "${work}/snip-tux_${version}.orig.tar.gz"
    git -C "${ROOT}" archive --format=tar "${tag}" \
        | tar -x -C "${work}/snip-tux-${version}"
    mkdir -p "${work}/snip-tux-${version}/debian"
    cp -a "${ROOT}/packaging/debian/." "${work}/snip-tux-${version}/debian/"

    log "dpkg-buildpackage"
    (
        cd "${work}/snip-tux-${version}"
        dpkg-buildpackage -us -uc -sa
    )

    log "lintian"
    lintian --fail-on error "${work}"/snip-tux_*.changes

    mkdir -p "${ROOT}/dist"
    install -m 0644 "${work}"/snip-tux_"${version}"-1* "${ROOT}/dist/"
    install -m 0644 "${work}"/snip-tux_"${version}".orig.tar.* "${ROOT}/dist/"
    local dbgsym
    for dbgsym in "${work}"/snip-tux-dbgsym_"${version}"-1*.deb; do
        [[ -e "${dbgsym}" ]] || continue
        install -m 0644 "${dbgsym}" "${ROOT}/dist/"
    done
    ls -lh "${ROOT}"/dist/snip-tux_"${version}"-1* \
        "${ROOT}"/dist/snip-tux_"${version}".orig.tar.* \
        "${ROOT}"/dist/snip-tux-dbgsym_"${version}"-1*.deb
}

cmd_rpm() {
    cmd_build

    local version arch top rpm
    version="$(crate_version)"
    arch="$(dist_arch)"
    top="$(mktemp -d)"
    CLEANUP_DIRS="${CLEANUP_DIRS} ${top}"

    log "staging RPM sources"
    mkdir -p "${top}/BUILD" "${top}/RPMS" "${top}/SOURCES" "${top}/SPECS" "${top}/SRPMS" "${top}/rpmdb"
    cp "${ROOT}/packaging/rpm/snip-tux.spec" "${top}/SPECS/snip-tux.spec"
    install -m 0755 "${CARGO_TARGET_DIR:-target}/release/snip-tux" \
        "${top}/SOURCES/snip-tux"
    install -m 0644 \
        "${ROOT}/data/io.github.MatteoR23.snip_tux.desktop" \
        "${ROOT}/data/io.github.MatteoR23.snip_tux.metainfo.xml" \
        "${ROOT}/data/icons/hicolor/scalable/apps/io.github.MatteoR23.snip_tux.svg" \
        "${ROOT}/data/snip-tux.1" \
        "${ROOT}/data/config.toml.example" \
        "${ROOT}/LICENSE" \
        "${ROOT}/README.md" \
        "${ROOT}/THIRD-PARTY-LICENSES.md" \
        "${top}/SOURCES/"
    mkdir -p "${top}/SOURCES/gnome-shell"
    install -m 0644 \
        "${ROOT}/data/gnome-shell/snip-tux@matteor23.github.io/"*.js \
        "${ROOT}/data/gnome-shell/snip-tux@matteor23.github.io/metadata.json" \
        "${top}/SOURCES/gnome-shell/"

    log "rpmbuild"
    rpmbuild -bb \
        --define "_topdir ${top}" \
        --define "_dbpath ${top}/rpmdb" \
        --define "snip_version ${version}" \
        --target "${arch}-linux" \
        "${top}/SPECS/snip-tux.spec"

    rpm="$(find "${top}/RPMS" -type f -name "snip-tux-${version}-1.*.rpm" -print -quit)"
    [[ -n "${rpm}" ]] || fail "rpmbuild did not produce an RPM for ${arch}"
    mkdir -p "${ROOT}/dist"
    install -m 0644 "${rpm}" "${ROOT}/dist/"
    ls -lh "${ROOT}/dist/$(basename "${rpm}")"
}

cmd_fedora_srpm() {
    local version top srpm vendor
    version="$(crate_version)"
    top="$(mktemp -d)"
    CLEANUP_DIRS="${CLEANUP_DIRS} ${top}"

    log "fetching Fedora source tarball"
    mkdir -p "${top}/BUILD" "${top}/RPMS" "${top}/SOURCES" "${top}/SPECS" \
        "${top}/SRPMS" "${top}/rpmdb"
    curl -fsSL -o "${top}/SOURCES/snip-tux-${version}.tar.gz" \
        "https://github.com/MatteoR23/snip-tux/archive/refs/tags/v${version}.tar.gz"
    tar -xzf "${top}/SOURCES/snip-tux-${version}.tar.gz" -C "${top}/BUILD"

    log "vendoring crates from Cargo.lock"
    (
        cd "${top}/BUILD/snip-tux-${version}"
        cargo vendor --locked vendor >/dev/null
    )
    tar --sort=name --mtime='UTC 2020-01-01' --owner=0 --group=0 \
        --numeric-owner -C "${top}/BUILD/snip-tux-${version}" \
        -cJf "${top}/SOURCES/snip-tux-${version}-vendor.tar.xz" vendor

    log "staging Fedora spec"
    cp "${ROOT}/packaging/fedora/snip-tux.spec" "${top}/SPECS/snip-tux.spec"

    log "rpmbuild -bs"
    rpmbuild -bs \
        --define "_topdir ${top}" \
        --define "_dbpath ${top}/rpmdb" \
        "${top}/SPECS/snip-tux.spec"

    srpm="$(find "${top}/SRPMS" -type f -name "snip-tux-${version}-*.src.rpm" -print -quit)"
    vendor="${top}/SOURCES/snip-tux-${version}-vendor.tar.xz"
    [[ -n "${srpm}" ]] || fail "rpmbuild did not produce an SRPM"
    mkdir -p "${ROOT}/dist"
    install -m 0644 "${srpm}" "${ROOT}/dist/"
    install -m 0644 "${vendor}" "${ROOT}/dist/"
    ls -lh "${ROOT}/dist/$(basename "${srpm}")" \
        "${ROOT}/dist/$(basename "${vendor}")"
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
    install -m 0644 "${ROOT}/README.md" "${ROOT}/LICENSE" "${ROOT}/THIRD-PARTY-LICENSES.md" "${stage}/${name}/"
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
    deb-src) cmd_deb_src ;;
    rpm) cmd_rpm ;;
    fedora-srpm) cmd_fedora_srpm ;;
    tarball) cmd_tarball ;;
    pkgbuild) cmd_pkgbuild ;;
    check-assets) cmd_check_assets ;;
    test-x11) cmd_test_x11 ;;
    gui) cmd_gui "$@" ;;
    doctor) cmd_doctor ;;
    shell) cmd_shell "$@" ;;
    -h | --help | help) sed -n '3,20p' "$0" | sed 's/^# \{0,1\}//' ;;
    *) fail "unknown target: ${TARGET} (try: help)" ;;
esac
