#!/usr/bin/env bash
#
# Headless test for tools/apt-repo.sh: build a signed repository with fixture
# packages, validate the metadata and exercise apt against a temporary root.
set -euo pipefail

if (( EUID != 0 )); then
    if command -v sudo >/dev/null 2>&1 && sudo -n true 2>/dev/null; then
        exec sudo -E bash "$0" "$@"
    fi
    printf 'error: the APT test needs root or passwordless sudo\n' >&2
    exit 1
fi

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "${TMP}"' EXIT

fail() {
    printf 'FAIL: %s\n' "$*" >&2
    exit 1
}

assert_file() {
    [[ -s "$1" ]] || fail "missing or empty: $1"
}

export GNUPGHOME="${TMP}/gnupg"
mkdir -m 700 "${GNUPGHOME}"

cat > "${TMP}/gnupg.conf" <<'EOF'
Key-Type: RSA
Key-Length: 3072
Key-Usage: sign
Name-Real: Snip Tux Test
Name-Email: test@example.invalid
Expire-Date: 0
%no-protection
%commit
EOF
gpg --batch --no-tty --generate-key "${TMP}/gnupg.conf" >/dev/null 2>&1
KEY_ID="$(gpg --batch --with-colons --list-secret-keys |
    awk -F: '$1 == "fpr" { print $10; exit }')"
[[ -n "${KEY_ID}" ]] || fail "could not create the test GPG key"

mkdir -p "${TMP}/debs" "${TMP}/debs-amd64" "${TMP}/debs-arm64-only"

make_deb() {
    local version="$1"
    local arch="$2"
    local target_dir="$3"
    local stage="${TMP}/stage-${version}-${arch}"

    mkdir -p "${stage}/DEBIAN"
    cat > "${stage}/DEBIAN/control" <<EOF
Package: snip-tux
Version: ${version}
Architecture: ${arch}
Maintainer: Snip Tux Test <test@example.invalid>
Description: Snip Tux APT test fixture
EOF
    dpkg-deb --build "${stage}" \
        "${target_dir}/snip-tux_${version}_${arch}.deb" >/dev/null
}

for arch in amd64 arm64; do
    make_deb 0.0.1-1 "${arch}" "${TMP}/debs"
    make_deb 0.0.2-1 "${arch}" "${TMP}/debs"
done
cp "${TMP}/debs/snip-tux_0.0.1-1_amd64.deb" "${TMP}/debs-amd64/"
cp "${TMP}/debs/snip-tux_0.0.1-1_arm64.deb" "${TMP}/debs-arm64-only/"

"${ROOT_DIR}/tools/apt-repo.sh" \
    --debs "${TMP}/debs" \
    --output "${TMP}/repo" \
    --key-id "${KEY_ID}" \
    --suite trixie \
    --component main \
    --origin "Snip Tux" \
    --label "Snip Tux" \
    --description "Snip Tux test repository"

REPO="${TMP}/repo"
RELEASE_DIR="${REPO}/dists/trixie"

for arch in amd64 arm64; do
    assert_file "${REPO}/pool/main/s/snip-tux/snip-tux_0.0.1-1_${arch}.deb"
    assert_file "${REPO}/pool/main/s/snip-tux/snip-tux_0.0.2-1_${arch}.deb"
    assert_file "${RELEASE_DIR}/main/binary-${arch}/Packages"
    assert_file "${RELEASE_DIR}/main/binary-${arch}/Packages.gz"
done
assert_file "${RELEASE_DIR}/Release"
assert_file "${RELEASE_DIR}/InRelease"
assert_file "${RELEASE_DIR}/Release.gpg"
assert_file "${REPO}/snip-tux-archive-keyring.gpg"
assert_file "${REPO}/snip-tux-archive-keyring.asc"

gpgv --keyring "${REPO}/snip-tux-archive-keyring.gpg" \
    "${RELEASE_DIR}/InRelease" >/dev/null 2>&1 ||
    fail "InRelease signature does not verify"
gpgv --keyring "${REPO}/snip-tux-archive-keyring.gpg" \
    "${RELEASE_DIR}/Release.gpg" "${RELEASE_DIR}/Release" >/dev/null 2>&1 ||
    fail "Release.gpg signature does not verify"

grep -qx 'Suite: trixie' "${RELEASE_DIR}/Release" ||
    fail "Suite missing from Release"
grep -qx 'Codename: trixie' "${RELEASE_DIR}/Release" ||
    fail "Codename missing from Release"
grep -qx 'Components: main' "${RELEASE_DIR}/Release" ||
    fail "Components missing from Release"
grep -qx 'Architectures: amd64 arm64' "${RELEASE_DIR}/Release" ||
    fail "Architectures missing from Release"
grep -q '^SHA256:' "${RELEASE_DIR}/Release" ||
    fail "SHA256 checksums missing from Release"

for arch in amd64 arm64; do
    packages="${RELEASE_DIR}/main/binary-${arch}/Packages"
    grep -qx 'Package: snip-tux' "${packages}" ||
        fail "Package missing from ${arch} Packages"
    grep -qx 'Version: 0.0.1-1' "${packages}" ||
        fail "old version missing from ${arch} Packages"
    grep -qx 'Version: 0.0.2-1' "${packages}" ||
        fail "new version missing from ${arch} Packages"
    grep -qx "Filename: pool/main/s/snip-tux/snip-tux_0.0.2-1_${arch}.deb" \
        "${packages}" ||
        fail "wrong Filename in ${arch} Packages"
    gzip -dc "${packages}.gz" | cmp -s - "${packages}" ||
        fail "Packages.gz differs from Packages for ${arch}"
done
if grep -q 'arm64' "${RELEASE_DIR}/main/binary-amd64/Packages"; then
    fail "amd64 Packages contains an arm64 entry"
fi
if grep -q 'amd64' "${RELEASE_DIR}/main/binary-arm64/Packages"; then
    fail "arm64 Packages contains an amd64 entry"
fi

"${ROOT_DIR}/tools/apt-repo.sh" \
    --debs "${TMP}/debs-amd64" \
    --output "${TMP}/repo-amd64" \
    --key-id "${KEY_ID}" >/dev/null
grep -qx 'Architectures: amd64' "${TMP}/repo-amd64/dists/trixie/Release" ||
    fail "single-architecture Release should list only amd64"
[[ ! -d "${TMP}/repo-amd64/dists/trixie/main/binary-arm64" ]] ||
    fail "arm64 directory should not exist for an amd64-only repository"

# Exercise apt itself in an isolated root: update, resolve and download the
# package from the signed file:// repository.
apt_root="${TMP}/apt-root"
mkdir -p "${apt_root}/etc/apt" \
    "${apt_root}/var/lib/apt/lists/partial" \
    "${apt_root}/var/cache/apt/archives/partial" \
    "${apt_root}/var/lib/dpkg"
: > "${apt_root}/var/lib/dpkg/status"
cp "${REPO}/snip-tux-archive-keyring.gpg" "${apt_root}/keyring.gpg"
cat > "${apt_root}/etc/apt/sources.list" <<EOF
deb [signed-by=${apt_root}/keyring.gpg] file:${REPO} trixie main
EOF

apt_opts=(
    -o "Dir::Etc::sourcelist=${apt_root}/etc/apt/sources.list"
    -o "Dir::Etc::sourceparts=-"
    -o "Dir::Etc::trusted=${apt_root}/keyring.gpg"
    -o "Dir::Etc::trustedparts=-"
    -o "Dir::State::status=${apt_root}/var/lib/dpkg/status"
    -o "Dir::State::lists=${apt_root}/var/lib/apt/lists"
    -o "Dir::Cache=${apt_root}/var/cache/apt"
    -o "Dir::Log=${apt_root}/var/log/apt"
    -o "APT::Sandbox::User=root"
    -o "Debug::NoLocking=1"
)
mkdir -p "${apt_root}/var/log/apt"

apt-get "${apt_opts[@]}" update >/dev/null ||
    fail "apt-get update failed against the generated repository"
apt-get "${apt_opts[@]}" -s install snip-tux > "${TMP}/simulate.log" ||
    fail "apt-get -s install failed"
grep -q '^Inst snip-tux (0.0.2-1 ' "${TMP}/simulate.log" ||
    fail "apt did not select the newest version"
(
    cd "${TMP}"
    mkdir -p download
    cd download
    apt-get "${apt_opts[@]}" download snip-tux >/dev/null ||
        fail "apt-get download failed"
    assert_file snip-tux_0.0.2-1_amd64.deb
)

# A tampered index must be rejected by apt.
tampered="${TMP}/repo-tampered"
cp -a "${REPO}" "${tampered}"
sed -i 's/^Suite: trixie$/Suite: tampered/' \
    "${tampered}/dists/trixie/Release" \
    "${tampered}/dists/trixie/InRelease"
sed "s#${REPO}#${tampered}#" "${apt_root}/etc/apt/sources.list" \
    > "${apt_root}/etc/apt/sources-tampered.list"
tamper_opts=("${apt_opts[@]}")
tamper_opts[0]="-o Dir::Etc::sourcelist=${apt_root}/etc/apt/sources-tampered.list"
if apt-get "${tamper_opts[@]}" update >/dev/null 2>&1; then
    fail "apt accepted a tampered repository index"
fi

# An unsupported architecture must be rejected instead of silently ignored.
mkdir -p "${TMP}/debs-bad" "${TMP}/bad-stage/DEBIAN"
cat > "${TMP}/bad-stage/DEBIAN/control" <<'EOF'
Package: snip-tux
Version: 0.0.1-1
Architecture: riscv64
Maintainer: Snip Tux Test <test@example.invalid>
Description: Snip Tux APT test fixture
EOF
dpkg-deb --build "${TMP}/bad-stage" \
    "${TMP}/debs-bad/snip-tux_0.0.1-1_riscv64.deb" >/dev/null
if "${ROOT_DIR}/tools/apt-repo.sh" \
    --debs "${TMP}/debs-bad" \
    --output "${TMP}/repo-bad" \
    --key-id "${KEY_ID}" >/dev/null 2>&1; then
    fail "unsupported architecture was accepted"
fi

printf 'ok: APT repository generator, signatures and apt checks passed\n'
