#!/usr/bin/env bash
#
# Docker wrapper. This is the source of truth for build and test.
#
# Usage:
#   ./docker/run.sh [target] [args...]
#
# Targets are defined in docker/entrypoint.sh; `./docker/run.sh help` lists
# them. With no target, `test` runs.
#
# The images are published to GHCR and pinned by digest in docker/image.lock
# (Debian 13: test, build, .deb, tarball) and docker/fedora/image.lock
# (Fedora 42: .rpm). This wrapper pulls them and never builds them.
# `./docker/run.sh image` is the one explicit local build, for when docker/**
# changes.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

LOCAL_IMAGE="snip-tux-local:dev"
LOCAL_FEDORA_IMAGE="snip-tux-local:fedora"
LOCAL_DEBIAN_SID_IMAGE="snip-tux-local:debian-sid"

CACHE_DIR="${XDG_CACHE_HOME:-${HOME}/.cache}/snip-tux-docker"
CARGO_CACHE="${CACHE_DIR}/cargo"

DOCKER_TARGET_DIR="${ROOT}/.docker-target"

TARGET="${1:-test}"
if (( $# > 0 )); then
    shift
fi

if ! docker info >/dev/null 2>&1; then
    printf 'error: the Docker daemon is not reachable\n' >&2
    printf 'hint: start it (systemctl start docker) or add your user to the docker group\n' >&2
    exit 1
fi

image_present() {
    docker image inspect "$1" >/dev/null 2>&1
}

# The only local build. Everything else consumes the published images.
if [[ "${TARGET}" == "image" ]]; then
    printf '==> building %s\n' "${LOCAL_IMAGE}"
    docker build \
        --file "${ROOT}/docker/Dockerfile" \
        --tag "${LOCAL_IMAGE}" \
        --quiet \
        "${ROOT}"
    printf '==> building %s\n' "${LOCAL_FEDORA_IMAGE}"
    docker build \
        --file "${ROOT}/docker/fedora/Dockerfile" \
        --tag "${LOCAL_FEDORA_IMAGE}" \
        --quiet \
        "${ROOT}"
    printf '==> building %s\n' "${LOCAL_DEBIAN_SID_IMAGE}"
    docker build \
        --file "${ROOT}/docker/debian-sid/Dockerfile" \
        --tag "${LOCAL_DEBIAN_SID_IMAGE}" \
        --quiet \
        "${ROOT}"
    printf 'run them with: SNIP_TUX_IMAGE=%s ./docker/run.sh test\n' "${LOCAL_IMAGE}"
    printf 'rpm: SNIP_TUX_FEDORA_IMAGE=%s ./docker/run.sh rpm\n' "${LOCAL_FEDORA_IMAGE}"
    printf 'deb-src: SNIP_TUX_DEBIAN_SID_IMAGE=%s ./docker/run.sh deb-src\n' "${LOCAL_DEBIAN_SID_IMAGE}"
    exit 0
fi

# Image resolution.
#
# SNIP_TUX_IMAGE (or the Fedora / Debian sid overrides for their targets) is
# used verbatim and never pulled: that is how a local build or a throwaway
# override is selected. Otherwise the matching image.lock provides the
# published image, pinned by digest so two machines cannot silently run
# different layers.
if [[ "${TARGET}" == "rpm" || "${TARGET}" == "fedora-srpm" ]]; then
    LOCK_FILE="${ROOT}/docker/fedora/image.lock"
    LOCK_IMAGE_KEY="SNIP_TUX_FEDORA_IMAGE"
    LOCK_DIGEST_KEY="SNIP_TUX_FEDORA_DIGEST"
    OVERRIDE_IMAGE="${SNIP_TUX_FEDORA_IMAGE:-}"
    TARGET_CACHE_SUBDIR="fedora"
elif [[ "${TARGET}" == "deb-src" ]]; then
    LOCK_FILE="${ROOT}/docker/debian-sid/image.lock"
    LOCK_IMAGE_KEY="SNIP_TUX_DEBIAN_SID_IMAGE"
    LOCK_DIGEST_KEY="SNIP_TUX_DEBIAN_SID_DIGEST"
    OVERRIDE_IMAGE="${SNIP_TUX_DEBIAN_SID_IMAGE:-}"
    TARGET_CACHE_SUBDIR="debian-sid"
else
    LOCK_FILE="${ROOT}/docker/image.lock"
    LOCK_IMAGE_KEY="SNIP_TUX_IMAGE"
    LOCK_DIGEST_KEY="SNIP_TUX_DIGEST"
    OVERRIDE_IMAGE="${SNIP_TUX_IMAGE:-}"
    TARGET_CACHE_SUBDIR=""
fi

if [[ -n "${OVERRIDE_IMAGE}" ]]; then
    IMAGE_REF="${OVERRIDE_IMAGE}"
    PULL=0
else
    [[ -r "${LOCK_FILE}" ]] || {
        printf 'error: %s is missing\n' "${LOCK_FILE}" >&2
        printf 'hint: wait for the image workflow to pin it, or set %s\n' "${LOCK_IMAGE_KEY}" >&2
        exit 1
    }
    # Plain KEY=value parsing instead of sourcing: the lock is data, and an
    # unexpected line must not become a shell command.
    lock_value() {
        sed -n "s/^$1=//p" "${LOCK_FILE}" | head -n 1
    }
    LOCK_IMAGE="$(lock_value "${LOCK_IMAGE_KEY}")"
    LOCK_DIGEST="$(lock_value "${LOCK_DIGEST_KEY}")"
    [[ -n "${LOCK_IMAGE}" ]] || {
        printf 'error: %s must set %s\n' "${LOCK_FILE}" "${LOCK_IMAGE_KEY}" >&2
        exit 1
    }
    if [[ -n "${LOCK_DIGEST}" ]]; then
        IMAGE_REF="${LOCK_IMAGE}@${LOCK_DIGEST}"
    else
        # Bootstrap: the image has not been published with this workflow yet.
        IMAGE_REF="${LOCK_IMAGE}"
        printf 'warning: no digest in %s, using the moving tag %s\n' \
            "${LOCK_FILE}" "${LOCK_IMAGE}" >&2
        printf 'hint: ./docker/run.sh image builds the images locally\n' >&2
    fi
    PULL=1
fi

if image_present "${IMAGE_REF}"; then
    printf '==> using %s\n' "${IMAGE_REF}"
elif (( PULL == 0 )); then
    printf 'error: image %s is not present locally\n' "${IMAGE_REF}" >&2
    printf 'hint: ./docker/run.sh image builds it\n' >&2
    exit 1
elif [[ "${SNIP_TUX_SKIP_PULL:-0}" == "1" ]]; then
    printf 'error: image %s is not present and SNIP_TUX_SKIP_PULL=1\n' "${IMAGE_REF}" >&2
    exit 1
else
    printf '==> pulling %s\n' "${IMAGE_REF}"
    if ! docker pull --quiet "${IMAGE_REF}"; then
        printf '\nerror: cannot pull %s\n' "${IMAGE_REF}" >&2
        printf 'hint: docker login ghcr.io if the package is private\n' >&2
        printf 'hint: ./docker/run.sh image builds the images locally instead\n' >&2
        exit 1
    fi
fi

mkdir -p "${CARGO_CACHE}" "${DOCKER_TARGET_DIR}"
if [[ -n "${TARGET_CACHE_SUBDIR}" ]]; then
    mkdir -p "${DOCKER_TARGET_DIR}/${TARGET_CACHE_SUBDIR}"
    TARGET_DIR="/build/.docker-target/${TARGET_CACHE_SUBDIR}"
else
    TARGET_DIR="/build/.docker-target"
fi

# The image carries one fixed user; the host identity is applied here so files
# written into the bind mount belong to the invoking user. HOME points at /tmp
# because the arbitrary uid has no passwd entry.
run_args=(
    --rm
    --init
    --user "$(id -u):$(id -g)"
    --env HOME=/tmp
    --env CARGO_HOME=/cache/cargo
    --env "CARGO_TARGET_DIR=${TARGET_DIR}"
    --env CARGO_TERM_COLOR=always
    --env XDG_CACHE_HOME=/cache
    --volume "${ROOT}:/build"
    --volume "${CARGO_CACHE}:/cache/cargo"
    --workdir /build
)

# CI can disable incremental compilation without changing local defaults.
if [[ -n "${CARGO_INCREMENTAL:-}" ]]; then
    run_args+=(--env "CARGO_INCREMENTAL=${CARGO_INCREMENTAL}")
fi

# X11 passthrough for the GUI target. The socket and the authority file are
# mounted read-write and read-only respectively.
if [[ "${TARGET}" == "gui" ]]; then
    : "${DISPLAY:?DISPLAY is not set; run this from an X11 session}"
    run_args+=(
        --env "DISPLAY=${DISPLAY}"
        --volume /tmp/.X11-unix:/tmp/.X11-unix
        # The X cookie is stored per hostname, so the container must present
        # the host name or the server rejects the connection.
        --hostname "$(uname -n)"
    )
    if [[ -n "${XAUTHORITY:-}" && -f "${XAUTHORITY}" ]]; then
        run_args+=(
            --env "XAUTHORITY=${XAUTHORITY}"
            --volume "${XAUTHORITY}:${XAUTHORITY}:ro"
        )
    fi

    # The tray icon and the resident mode need the session bus. Without it the
    # application warns "no StatusNotifier host" and shows no icon, which looks
    # like a bug in the tray rather than a missing socket.
    if [[ -n "${XDG_RUNTIME_DIR:-}" && -S "${XDG_RUNTIME_DIR}/bus" ]]; then
        run_args+=(
            --env "XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR}"
            --volume "${XDG_RUNTIME_DIR}/bus:${XDG_RUNTIME_DIR}/bus"
        )
        if [[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]]; then
            run_args+=(--env "DBUS_SESSION_BUS_ADDRESS=${DBUS_SESSION_BUS_ADDRESS}")
        fi
    else
        printf 'warning: no session bus; the tray icon will not be available\n' >&2
    fi
fi

# Use the entrypoint from the checkout, not the copy baked into the image, so a
# change to the harness is exercised by the same run that changes it.
run_args+=(--entrypoint /build/docker/entrypoint.sh)

printf '==> %s\n' "${TARGET}"
exec docker run "${run_args[@]}" "${IMAGE_REF}" "${TARGET}" "$@"
