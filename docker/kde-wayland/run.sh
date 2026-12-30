#!/usr/bin/env bash
#
# Run the KDE Wayland session inside a disposable container.
#
# Usage:
#   ./docker/kde-wayland/run.sh
#
# It builds the release binary with the official image first, so the binary is
# linked against the GTK 4.18 floor, then starts the KDE Wayland image with the
# repository mounted and collects the evidence in docker/kde-wayland/out/.
#
# This is a test harness, not the release environment: releases still come from
# the published image in docker/Dockerfile.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
IMAGE="${SNIP_TUX_KDE_WAYLAND_IMAGE:-snip-tux-kde-wayland:1}"
OUT="${ROOT}/docker/kde-wayland/out"

if ! docker info >/dev/null 2>&1; then
    printf 'error: the Docker daemon is not reachable\n' >&2
    exit 1
fi

if ! docker image inspect "${IMAGE}" >/dev/null 2>&1; then
    printf '==> building %s\n' "${IMAGE}"
    docker build \
        --file "${ROOT}/docker/kde-wayland/Dockerfile" \
        --tag "${IMAGE}" \
        --quiet \
        "${ROOT}"
fi

printf '==> building the release binary with the official image\n'
"${ROOT}/docker/run.sh" build

# The image has no passwd entry for arbitrary host uids, and a private D-Bus
# session refuses to start without one. In that case run as root; evidence is
# then owned by root.
user_args=(--user "$(id -u):$(id -g)")
if ! docker run --rm --network none --entrypoint getent "${IMAGE}" passwd "$(id -u)" >/dev/null 2>&1; then
    printf 'warning: uid %s has no passwd entry in the image; running as root\n' "$(id -u)" >&2
    user_args=(--user 0)
fi

if ! compgen -G "/dev/dri/renderD*" >/dev/null; then
    printf 'error: a DRM render node (/dev/dri/renderD*) is required: KWin virtual needs OpenGL for the KDE screenshot portal\n' >&2
    exit 1
fi

mkdir -p "${OUT}"

printf '==> running the KDE Wayland session\n'
exec docker run --rm \
    "${user_args[@]}" \
    --cap-add SYS_NICE \
    --device /dev/dri \
    --env HOME=/tmp \
    --volume "${ROOT}:/build" \
    --volume "${OUT}:/evidence" \
    "${IMAGE}" "$@"
