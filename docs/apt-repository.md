# APT repository

Snip Tux publishes a signed APT repository for Debian 13 at:

<https://matteor23.github.io/snip-tux/apt/>

The landing page and the repository share the same GitHub Pages site:
`docs/` is served at the root and `apt/` is generated during the Pages
workflow.

## Layout

```text
apt/
  pool/main/s/snip-tux/snip-tux_0.4.3-1_amd64.deb
  pool/main/s/snip-tux/snip-tux_0.4.3-1_arm64.deb
  dists/trixie/InRelease
  dists/trixie/Release
  dists/trixie/Release.gpg
  dists/trixie/main/binary-amd64/Packages
  dists/trixie/main/binary-amd64/Packages.gz
  dists/trixie/main/binary-arm64/Packages
  dists/trixie/main/binary-arm64/Packages.gz
  snip-tux-archive-keyring.gpg
  snip-tux-archive-keyring.asc
```

- Suite and codename: `trixie`.
- Component: `main`.
- Architectures: `amd64` and `arm64`; an architecture is omitted if the
  release has no package for it.
- Retention: the latest two stable (non-draft, non-prerelease) GitHub Releases
  with `.deb` assets. Older release assets remain on GitHub Releases but are
  not part of the APT index.
- The repository is generated from the existing release assets; it does not
  rebuild packages and does not touch the pinned Debian 13 image.

## Signing

The archive key is dedicated to APT signing:

```text
Snip Tux Archive <apt@snip-tux.invalid>
DF7D A55F 2F04 0560 C70A  7C77 DEAB CE5A F64F 2B04
```

The private key is stored in the `APT_GPG_PRIVATE_KEY` secret of the
`apt-release` GitHub environment. An encrypted offline backup is kept by the
maintainer; it is never committed to the repository. The public key is exported
to `snip-tux-archive-keyring.gpg` and `.asc` in the generated repository.

`InRelease` is clearsigned and `Release.gpg` is a detached SHA-256 signature of
`Release`. Users install the key in `/etc/apt/keyrings/snip-tux.gpg` and select
it with `signed-by`; `apt-key` is not used.

### Key rotation

1. Generate a new dedicated key offline and back it up.
2. Store its private key in `APT_GPG_PRIVATE_KEY` in the `apt-release`
   environment (and its passphrase in `APT_GPG_PASSPHRASE`, if used).
3. Redeploy the Pages workflow, verify the new keyring and signature, and
   update the fingerprint in `docs/install.md` and README.
4. Ask users to re-download `/apt/snip-tux-archive-keyring.gpg`; `apt update`
   rejects the new signature until the keyring is refreshed.
5. Revoke the old key once the new one is published.

## Workflow

`.github/workflows/pages.yml` builds and deploys the site. It runs:

- on pushes to `main` that change `docs/**`, `tools/apt-repo.sh` or the
  workflow itself;
- after a successful `Release` workflow run (`workflow_run`), so a new tag
  updates the repository automatically;
- manually via `workflow_dispatch`.

The build job uses the `apt-release` environment and imports the signing key
into a temporary `GNUPGHOME`. It downloads the `.deb` assets of the latest two
stable releases, builds the repository with `tools/apt-repo.sh`, copies the
landing from `docs/` and uploads the Pages artifact. The deploy job uses the
`github-pages` environment.

The repositories Pages settings must publish with **GitHub Actions** as the
source (`build_type: workflow`); the legacy `main:/docs` source cannot run the
signing workflow.

## Local checks

```bash
shellcheck tools/apt-repo.sh tests/apt-repo.sh
sudo -E bash tests/apt-repo.sh
```

The test builds fixture `.deb` packages, signs a temporary repository with an
ephemeral key, verifies `InRelease`/`Release.gpg` with `gpgv`, and runs
`apt-get update`, install simulation, package download and a tampered-index
rejection in a temporary apt root.

To regenerate a local repository from already downloaded release assets:

```bash
export GNUPGHOME=/path/to/archive-gnupg
tools/apt-repo.sh \
  --debs /path/to/debs \
  --output /tmp/apt-site \
  --key-id DF7DA55F2F040560C70A7C77DEABCE5AF64F2B04 \
  --suite trixie \
  --component main \
  --origin "Snip Tux" \
  --label "Snip Tux" \
  --description "Snip Tux APT repository for Debian 13"
```

The generated output still needs to be served over HTTPS alongside the
landing; the Pages workflow does that by copying `docs/` to the site root and
placing the repository at `apt/`.
