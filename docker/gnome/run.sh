#!/usr/bin/env bash
#
# Run the GNOME X11 session inside a disposable container.
#
# Usage:
#   ./docker/gnome/run.sh                 # every scenario
#   ./docker/gnome/run.sh rect window     # a subset
#
# It builds the release binary with the official image first, so the binary is
# linked against the GTK 4.18 floor, then starts the GNOME image with the
# repository mounted and collects the evidence in docker/gnome/out/.
#
# This is a test harness, not the release environment: releases still come from
# the published image in docker/Dockerfile.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
IMAGE="${SNIP_TUX_GNOME_IMAGE:-snip-tux-gnome-x11:1}"
OUT="${ROOT}/docker/gnome/out"

if ! docker info >/dev/null 2>&1; then
    printf 'error: the Docker daemon is not reachable\n' >&2
    exit 1
fi

if ! docker image inspect "${IMAGE}" >/dev/null 2>&1; then
    printf '==> building %s\n' "${IMAGE}"
    docker build \
        --file "${ROOT}/docker/gnome/Dockerfile" \
        --tag "${IMAGE}" \
        --quiet \
        "${ROOT}"
fi

printf '==> building the release binary with the official image\n'
"${ROOT}/docker/run.sh" build

printf '==> building the X11 test window example\n'
"${ROOT}/docker/run.sh" shell -- cargo build --locked --example x11_test_window

mkdir -p "${OUT}"

printf '==> running the GNOME session\n'
exec docker run --rm \
    --user "$(id -u):$(id -g)" \
    --env HOME=/tmp \
    --volume "${ROOT}:/build" \
    --volume "${OUT}:/evidence" \
    "${IMAGE}" "$@"
