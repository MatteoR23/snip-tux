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
# The image is tagged with the host UID/GID so artifacts written into the bind
# mount belong to the invoking user. Changing the UID/GID builds a new image.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

UID_HOST="$(id -u)"
GID_HOST="$(id -g)"
IMAGE="${SNIP_TUX_IMAGE:-snip-tux-dev:${UID_HOST}-${GID_HOST}}"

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

# CI builds the image once with the GitHub Actions layer cache and then reuses
# it; rebuilding inside the wrapper would bypass that cache.
if [[ "${SNIP_TUX_SKIP_IMAGE_BUILD:-0}" == "1" ]]; then
    printf '==> using existing image %s\n' "${IMAGE}"
else
    printf '==> building %s\n' "${IMAGE}"
    docker build \
        --file "${ROOT}/docker/Dockerfile" \
        --tag "${IMAGE}" \
        --build-arg "USER_UID=${UID_HOST}" \
        --build-arg "USER_GID=${GID_HOST}" \
        --quiet \
        "${ROOT}"
fi

mkdir -p "${CARGO_CACHE}" "${DOCKER_TARGET_DIR}"

run_args=(
    --rm
    --init
    --user "${UID_HOST}:${GID_HOST}"
    --env CARGO_HOME=/cache/cargo
    --env CARGO_TARGET_DIR=/build/.docker-target
    --env CARGO_TERM_COLOR=always
    --env XDG_CACHE_HOME=/cache
    --volume "${ROOT}:/build"
    --volume "${CARGO_CACHE}:/cache/cargo"
    --workdir /build
)

# X11 passthrough for the GUI target. The socket and the authority file are
# mounted read-write and read-only respectively.
if [[ "${TARGET}" == "gui" ]]; then
    : "${DISPLAY:?DISPLAY is not set; run this from an X11 session}"
    run_args+=(
        --env "DISPLAY=${DISPLAY}"
        --volume /tmp/.X11-unix:/tmp/.X11-unix
    )
    if [[ -n "${XAUTHORITY:-}" && -f "${XAUTHORITY}" ]]; then
        run_args+=(
            --env "XAUTHORITY=${XAUTHORITY}"
            --volume "${XAUTHORITY}:${XAUTHORITY}:ro"
        )
    fi
fi

printf '==> %s\n' "${TARGET}"
exec docker run "${run_args[@]}" "${IMAGE}" "${TARGET}" "$@"
