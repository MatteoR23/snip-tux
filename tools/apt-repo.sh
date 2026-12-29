#!/usr/bin/env bash
#
# Build a signed APT repository from a directory of .deb files.
#
# Usage:
#   tools/apt-repo.sh --debs DIR --output DIR --key-id KEYID [options]
#
# Options:
#   --debs DIR            Directory containing the .deb files to publish
#   --output DIR          Output repository root (pool/, dists/, keyrings)
#   --key-id KEYID        GPG key used to sign the repository
#   --suite NAME          APT suite and codename (default: trixie)
#   --component NAME      APT component (default: main)
#   --origin TEXT         Release Origin (default: Snip Tux)
#   --label TEXT          Release Label (default: Snip Tux)
#   --description TEXT    Release Description
#
# The signing key must already be in GNUPGHOME. If the key has a passphrase,
# pass it in APT_GPG_PASSPHRASE. The public key is exported next to the
# repository as snip-tux-archive-keyring.gpg and .asc.
set -euo pipefail

usage() {
    sed -n '3,22p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}

debs=""
output=""
key_id=""
suite="trixie"
component="main"
origin="Snip Tux"
label="Snip Tux"
description="Snip Tux APT repository"

while (( $# > 0 )); do
    case "$1" in
        --debs)
            [[ $# -ge 2 ]] || die "--debs needs a value"
            debs="$2"
            shift 2
            ;;
        --output)
            [[ $# -ge 2 ]] || die "--output needs a value"
            output="$2"
            shift 2
            ;;
        --key-id)
            [[ $# -ge 2 ]] || die "--key-id needs a value"
            key_id="$2"
            shift 2
            ;;
        --suite)
            [[ $# -ge 2 ]] || die "--suite needs a value"
            suite="$2"
            shift 2
            ;;
        --component)
            [[ $# -ge 2 ]] || die "--component needs a value"
            component="$2"
            shift 2
            ;;
        --origin)
            [[ $# -ge 2 ]] || die "--origin needs a value"
            origin="$2"
            shift 2
            ;;
        --label)
            [[ $# -ge 2 ]] || die "--label needs a value"
            label="$2"
            shift 2
            ;;
        --description)
            [[ $# -ge 2 ]] || die "--description needs a value"
            description="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            die "unknown argument: $1"
            ;;
    esac
done

[[ -n "${debs}" ]] || die "--debs is required"
[[ -n "${output}" ]] || die "--output is required"
[[ -n "${key_id}" ]] || die "--key-id is required"
[[ -d "${debs}" ]] || die "not a directory: ${debs}"
[[ -n "${GNUPGHOME:-}" ]] || die "GNUPGHOME is not set"

case "${output}" in
    ""|"/")
        die "refusing to use ${output} as output directory"
        ;;
esac

for tool in dpkg-deb dpkg-scanpackages apt-ftparchive gpg gzip; do
    command -v "${tool}" >/dev/null 2>&1 || die "missing tool: ${tool}"
done

gpg --batch --no-tty --list-secret-keys "${key_id}" >/dev/null 2>&1 ||
    die "secret key ${key_id} is not available in GNUPGHOME"

mapfile -t debs_files < <(
    find "${debs}" -maxdepth 1 -type f -name '*.deb' -print | LC_ALL=C sort
)
(( ${#debs_files[@]} > 0 )) || die "no .deb files found in ${debs}"

mkdir -p "${output}"
rm -rf "${output}/pool" "${output}/dists"
rm -f "${output}/snip-tux-archive-keyring.gpg" \
    "${output}/snip-tux-archive-keyring.asc"

declare -A seen_arch=()

for deb in "${debs_files[@]}"; do
    package="$(dpkg-deb -f "${deb}" Package)" ||
        die "cannot read Package from ${deb}"
    version="$(dpkg-deb -f "${deb}" Version)" ||
        die "cannot read Version from ${deb}"
    arch="$(dpkg-deb -f "${deb}" Architecture)" ||
        die "cannot read Architecture from ${deb}"
    [[ -n "${package}" && -n "${version}" && -n "${arch}" ]] ||
        die "incomplete control fields in ${deb}"
    [[ "${package}" =~ ^[a-z0-9][a-z0-9+.-]*$ ]] ||
        die "invalid package name '${package}' in ${deb}"
    case "${arch}" in
        amd64|arm64)
            ;;
        *)
            die "unsupported architecture '${arch}' in ${deb}"
            ;;
    esac

    pool_dir="${output}/pool/${component}/${package:0:1}/${package}"
    mkdir -p "${pool_dir}"
    target="${pool_dir}/$(basename "${deb}")"
    if [[ -e "${target}" ]]; then
        cmp -s "${deb}" "${target}" ||
            die "conflicting file already in pool: ${target}"
    else
        cp "${deb}" "${target}"
    fi
    seen_arch["${arch}"]=1
done

mapfile -t architectures < <(
    printf '%s\n' "${!seen_arch[@]}" | LC_ALL=C sort
)
(( ${#architectures[@]} > 0 )) || die "no supported packages found"

release_dir="${output}/dists/${suite}"
rm -rf "${release_dir}"
mkdir -p "${release_dir}"

for arch in "${architectures[@]}"; do
    binary_dir="${release_dir}/${component}/binary-${arch}"
    mkdir -p "${binary_dir}"
    (
        cd "${output}"
        LC_ALL=C dpkg-scanpackages --multiversion --arch "${arch}" \
            "pool/${component}" /dev/null
    ) > "${binary_dir}/Packages"
    [[ -s "${binary_dir}/Packages" ]] ||
        die "empty Packages for architecture ${arch}"
    gzip -9n -c "${binary_dir}/Packages" > "${binary_dir}/Packages.gz"
done

release_tmp="$(mktemp "${output}/.Release.XXXXXX")"
trap 'rm -f "${release_tmp}"' EXIT
LC_ALL=C apt-ftparchive \
    -o "APT::FTPArchive::Release::Origin=${origin}" \
    -o "APT::FTPArchive::Release::Label=${label}" \
    -o "APT::FTPArchive::Release::Suite=${suite}" \
    -o "APT::FTPArchive::Release::Codename=${suite}" \
    -o "APT::FTPArchive::Release::Architectures=${architectures[*]}" \
    -o "APT::FTPArchive::Release::Components=${component}" \
    -o "APT::FTPArchive::Release::Description=${description}" \
    release "${release_dir}" > "${release_tmp}"
mv "${release_tmp}" "${release_dir}/Release"
trap - EXIT

sign() {
    local args=(
        --batch --yes --no-tty --pinentry-mode loopback
        --digest-algo SHA256 --local-user "${key_id}"
    )
    if [[ -n "${APT_GPG_PASSPHRASE:-}" ]]; then
        printf '%s' "${APT_GPG_PASSPHRASE}" |
            gpg "${args[@]}" --passphrase-fd 0 "$@"
    else
        gpg "${args[@]}" "$@"
    fi
}

sign --clearsign --output "${release_dir}/InRelease" \
    "${release_dir}/Release"
sign --armor --detach-sign --output "${release_dir}/Release.gpg" \
    "${release_dir}/Release"

gpg --batch --yes --no-tty --export "${key_id}" \
    > "${output}/snip-tux-archive-keyring.gpg"
gpg --batch --yes --no-tty --armor --export "${key_id}" \
    > "${output}/snip-tux-archive-keyring.asc"
[[ -s "${output}/snip-tux-archive-keyring.gpg" ]] ||
    die "empty keyring export"
[[ -s "${output}/snip-tux-archive-keyring.asc" ]] ||
    die "empty armored keyring export"

printf 'repository ready: %s\n' "${output}"
printf 'suite: %s, component: %s, architectures: %s\n' \
    "${suite}" "${component}" "${architectures[*]}"
