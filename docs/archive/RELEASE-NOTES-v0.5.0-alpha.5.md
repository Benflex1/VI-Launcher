# VI Launcher v0.5.0-alpha.5

**Release:** 2026-12-12 as a **pre-release** Linux alpha. Tagged
`v0.5.0-alpha.5` at `f795f63`. The published artifacts are the exact bytes
built, attested and retained by release-candidate run `49009020264`. Owner
acceptance passed on those bytes before publication; see
[v0.5.0-alpha.5-owner-acceptance.md](v0.5.0-alpha.5-owner-acceptance.md).

This is a security maintenance release on top of `v0.5.0-alpha.4`. It fixes
two defects found during the v0.7 runtime lifecycle owner acceptance. It has no
data migration and adds no features. The launcher is still **import-first**:
managed runtime installation, mod management and launcher self-update are not
included.

## Download

| Artifact | Link |
| --- | --- |
| Portable AppImage | [vi-launcher-0.5.0-alpha.5-x86_64.AppImage](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.5/vi-launcher-0.5.0-alpha.5-x86_64.AppImage) |
| Arch package | [vi-launcher-0.5.0_alpha.5-1-x86_64.pkg.tar.zst](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.5/vi-launcher-0.5.0_alpha.5-1-x86_64.pkg.tar.zst) |
| Source tarball | [vi-launcher-0.5.0_alpha.5.tar.gz](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.5/vi-launcher-0.5.0_alpha.5.tar.gz) |
| Checksums | [SHA256SUMS](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.5/SHA256SUMS) |

The artifacts are unsigned. Use the GitHub build-provenance attestations and
SHA-256 to check them:

```bash
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify vi-launcher-0.5.0-alpha.5-x86_64.AppImage --repo Benflex1/VI-Launcher
```

These are the exact attested bytes from the release-candidate run. Locally
rebuilt files are not equivalent and are not published.

## Security fixes

- **A launch starts only the installation the launcher verified.** Launch
  wrappers run as a copy in the launcher's data folder. A wrapper that names a
  fixed folder, as the reviewed CNF and Victory wrappers do with
  `$HOME/Games`, therefore started that folder's copy even when the selected
  installation was elsewhere, for example a reviewed layout imported from
  another folder. The launcher verified the executable and backed up the saves
  of one installation, while the wrapper ran another executable and wrote other
  saves.
  - Descriptors declare which installation their wrapper starts:
    `"launchRoot": "environment"` (the folder in the new `VI_INSTALLATION_ROOT`
    variable) or `{"home": "<folder>"}`. The launcher compares folders before
    any wrapper runs.
  - Every registered reviewed runtime declares `{"home": "Games"}`. Each
    declaration was checked against the exact pinned wrapper bytes,
    including recording wrappers and every launch mode; see
    [LAUNCH-ROOT-REVIEW.md](LAUNCH-ROOT-REVIEW.md). A reviewed descriptor
    without a declaration never launches.
  - A user descriptor without `launchRoot` gets a check that its wrapper
    mentions `VI_INSTALLATION_ROOT` or the selected folder. This catches
    configuration mistakes but is not a security guarantee; declare
    `launchRoot` instead.
  - Descriptors can no longer set variables starting with `VI_`.

## Fixed

- **A changed wrapper can be accepted again.** When the wrapper of a user or
  imported runtime changed after its executable was accepted, Play asked for
  the current wrapper to be accepted, but the Runtimes page offered no button.
  It now offers "Accept this build". Reviewed runtimes still never accept a
  changed wrapper.

## Behaviour changes

- A reviewed CNF or Victory layout imported from a folder other than
  `~/Games` is still recognised, but Play is refused with an explanation,
  because its wrapper would start the copy in `~/Games`.
- A user wrapper written against a fixed folder other than its own is
  refused. Write it against `$VI_INSTALLATION_ROOT` and declare
  `"launchRoot": "environment"`.
- Launchers without this release reject a descriptor that contains
  `launchRoot` as an unknown field instead of misreading it.

## Verification performed

- `npm run check` passes: version consistency, the frontend build, 60 Vitest
  tests, `cargo fmt --check`, Clippy `-D warnings`, 245 Rust tests (8
  ignored) and the synthetic smoke test.
- New tests cover:
  - the contract and its parsing, and the reserved prefix;
  - every descriptor file against the launch-root review;
  - the refusal shown before Play;
  - an engine refusal of an undeclared fixed-folder wrapper and of a declared
    folder whose wrapper text names `VI_INSTALLATION_ROOT`;
  - re-acceptance in the runtime view and on the Runtimes page.

## Owner acceptance

Passed on the CI-built AppImage with real runtimes, in an environment isolated
from production data and saves:

- [x] `gh attestation verify` and `SHA256SUMS` on all candidate artifacts.
- [x] alpha.4 launcher data opens unchanged (91 files, identical hashes).
- [x] Reviewed runtime Play/Stop from `~/Games` (CNF v1.2.3-amd), and Play/Stop
      of a user runtime accepted under alpha.4 (CNF v1.3.0) without new
      acceptance.
- [x] Wrong-installation refusal: CNF v1.2.3-amd imported from a copy outside
      `~/Games` was refused before anything ran; neither tree was written.
- [x] Changed-wrapper re-acceptance: after the CNF v1.3.1 user runtime's
      wrapper changed, its card offered "Accept this build"; after acceptance
      it played and stopped in its own tree.
- [x] Locks released after Stop; no processes or scopes remain; production
      data and saves unchanged (417 files).

The Proton discovery limitation from alpha.4 still applies: set `"proton"` in
`host.json` if the launcher reports "No Proton installation found".

## Upgrade notes

- alpha.4 data opens unchanged. The dataset is the same and no migration
  runs, so downgrading to alpha.4 is also supported.
- Descriptors that add `launchRoot` cannot be read by alpha.4 or older.
