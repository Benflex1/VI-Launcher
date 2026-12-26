# Release security and artifact authenticity

## What CI checks

- Every push and pull request runs the frontend build and Vitest suite, Rust
  formatting, Clippy with warnings denied, the Rust test suite and the synthetic
  runtime smoke test.
- A dependency audit job runs `npm audit --audit-level=high` and
  `cargo audit --file src-tauri/Cargo.lock`. It is also scheduled weekly and can
  be run manually.
- GitHub Actions are pinned to full commit SHAs with the release version in a
  comment. Workflows use `permissions: contents: read` except the release
  metadata job, which needs `contents: write` to correct an existing release
  flag, and artifact attestation steps, which need `id-token: write` and
  `attestations: write`.
- `npm ci` installs from the committed lockfile. The Rust toolchain is pinned by
  `rust-toolchain.toml` and Cargo uses `--locked`.

## Release candidate workflow

`.github/workflows/release.yml` builds and verifies candidates on a tag or by
manual dispatch. It does **not** create a GitHub release, upload release assets
or publish anything.

- `scripts/verify-release-tag.sh` fails when the tag does not match the
  `package.json` and `src-tauri/Cargo.toml` version, when the tracked tree is
  dirty, or when the version is a placeholder. Manual dispatch prints a
  candidate-only warning.
- The source tarball uses `git archive HEAD`, so uncommitted files and
  untracked development artifacts cannot enter it. It excludes `qa/` and
  `packaging/arch/`, avoiding the PKGBUILD checksum circularity.
- The Arch source tarball checksum is verified against the committed PKGBUILD
  with `scripts/pin-arch-checksum.sh --check`. `scripts/pin-arch-checksum.sh`
  regenerates the pin from a clean tagged commit; `packaging/arch` is excluded
  from the tarball, so the pin does not depend on itself.
- Every job that makes a file for the release creates GitHub build-provenance attestations for
  it.
- The AppImage job builds inside a pinned `ubuntu:22.04` container (digest in
  the workflow) on a current runner, keeping the glibc 2.35 baseline without the
  retiring `ubuntu-22.04` runner image. `scripts/glibc-baseline.sh` then scans
  every bundled ELF file of the AppDir with `objdump` (nothing is executed) and
  fails the job if any file needs a newer glibc than 2.35 or if no ELF file was
  found. `scripts/test-glibc-baseline.sh` and `shellcheck` run in CI.
- `scripts/package-deb-rpm.sh` packs the program of that job as DEB and RPM. Both
  name the libraries they need as `dpkg-shlibdeps` and `rpmbuild` read them from
  the program. The files in the packages, `scripts/install-files.sh`, are the same
  as in the Arch package. They run no script at installation.

The last step before publishing is `scripts/sign-release.sh <folder> <private key>`.
It checks the downloaded artifacts against `SHA256SUMS` and writes
`SHA256SUMS.sig`, an Ed25519 signature that the launcher and `install.sh` require.
The private key stays with the owner and is not on GitHub, so access to the
repository, its workflows or its releases is not enough to give users another
file. The public key is `packaging/release-key.pem`; it is compiled into the
launcher and repeated in `install.sh`. A release without the signature can only be
installed by hand. If the key is lost, users have to install one release by hand,
because the launchers they have do not know a new key.

The launcher takes a file only if the signed list names it, its name says the
version of the release, and that version is newer than its own, so an older
signed file cannot be passed off as an update. For a package, the
administrator's part copies the file to a folder only root can write to and checks
it again before the package manager gets it.

Publication remains an owner-approved manual step. Publish the exact CI-built
artifacts if you want the attestations to match the published bytes. AppImage
builds are not bit-for-bit reproducible, so a separately built AppImage will not
match a CI attestation. The source tarball is deterministic for a commit.

## The AUR

`packaging/arch/PKGBUILD` is also the one for the AUR: it takes the published source
tarball and compares it with the pinned checksum. After a release is published,
`scripts/publish-aur.sh` shows what would change there, and with `--push` it
publishes that. It needs an AUR account with an SSH key of this computer, and it
refuses when the published tarball is not the pinned one.

## Verifying a published artifact

Always verify the checksum first:

```bash
sha256sum -c SHA256SUMS --ignore-missing
```

For releases built by the release workflow, also verify provenance:

```bash
gh attestation verify pierhead-<version>-x86_64.AppImage \
  --repo Benflex1/VI-Launcher
gh attestation verify pierhead_<version>_amd64.deb \
  --repo Benflex1/VI-Launcher
gh attestation verify pierhead-<version>-1.x86_64.rpm \
  --repo Benflex1/VI-Launcher
gh attestation verify pierhead-<version>_<channel>-1-x86_64.pkg.tar.zst \
  --repo Benflex1/VI-Launcher
gh attestation verify pierhead-<version>_<channel>.tar.gz \
  --repo Benflex1/VI-Launcher
```

A valid checksum proves the download was not corrupted or altered in transit. A
provenance attestation binds the artifact digest to this repository's release
workflow. Neither proves that a runtime, wrapper or game file is safe.

## Pre-release metadata

`.github/workflows/release-metadata.yml` runs when a release is published or by
manual dispatch. It classifies the tag:

- `vX.Y.Z-alpha*`, `vX.Y.Z-beta*` and `vX.Y.Z-rc*` must have
  `prerelease: true`.
- Other `vX.Y.Z` tags must have `prerelease: false`.

It patches only the existing release flag. It never creates, publishes or
uploads a release. The v0.5.0-alpha.1 release was corrected to a GitHub
pre-release on 10 December 2026.

## Remaining limitations

- v0.5.0-alpha.1 artifacts predate build attestations. Use their published
  SHA-256 checksums.
- There is no repository signing key. Provenance relies on GitHub OIDC
  attestations when the release workflow builds the published artifact.
- The release candidate workflow retains each attested artifact (AppImage,
  DEB, RPM and Arch package, source tarball and the aggregate `SHA256SUMS`) as a GitHub
  Actions artifact for 90 days. To publish attested bytes, the owner downloads
  the artifacts of the approved run, re-verifies the checksums and runs
  `gh attestation verify` against them, and only then attaches those exact
  files to the release. Locally rebuilt artifacts are checksum-only and must
  not be published in their place.
- `chrono` remains an unmaintained transitive warning where applicable; track
  it through dependency updates.
- Dependency audits detect published advisories, not newly introduced unsafe
  code. Runtime wrappers and upstream artifacts remain outside the launcher's
  trust boundary.
