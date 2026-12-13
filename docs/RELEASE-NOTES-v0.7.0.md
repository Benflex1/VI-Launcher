# VI Launcher v0.7.0

**Release:** 2026-12-13, a regular Linux release. Tagged `v0.7.0` on the
`release/0.7` branch, on top of `33aeea2` (the completed v0.7 runtime
lifecycle milestone, including PR #9). The published artifacts are the exact
bytes built, attested and retained by release workflow run
[`49055471677`](https://github.com/Benflex1/VI-Launcher/actions/runs/49055471677).

v0.7.0 completes the runtime lifecycle milestone. The launcher now keeps a
record of every runtime installation, so several installations of one runtime
can coexist safely, and a moved installation can be re-attached or forgotten
without losing its settings or backups.

**Managed runtime installation remains unavailable.** The launcher is
**import-first**: it does not download, install or update runtimes. No
evaluated upstream distribution currently has an authorized install contract,
and the requirements are not weakened to enable one. Install a runtime as its
upstream project instructs, then import its folder. Upstream releases are shown
for reference and marked *Import-only*. Mod management is not part of this
release.

## Download

| Artifact | Link |
| --- | --- |
| Portable AppImage | [vi-launcher-0.7.0-x86_64.AppImage](https://github.com/Benflex1/VI-Launcher/releases/download/v0.7.0/vi-launcher-0.7.0-x86_64.AppImage) |
| Arch package | [vi-launcher-0.7.0-1-x86_64.pkg.tar.zst](https://github.com/Benflex1/VI-Launcher/releases/download/v0.7.0/vi-launcher-0.7.0-1-x86_64.pkg.tar.zst) |
| Source tarball | [vi-launcher-0.7.0.tar.gz](https://github.com/Benflex1/VI-Launcher/releases/download/v0.7.0/vi-launcher-0.7.0.tar.gz) |
| Checksums | [SHA256SUMS](https://github.com/Benflex1/VI-Launcher/releases/download/v0.7.0/SHA256SUMS) |

The artifacts are unsigned. Use the GitHub build-provenance attestations and
SHA-256 to check them:

```bash
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify vi-launcher-0.7.0-x86_64.AppImage --repo Benflex1/VI-Launcher
```

## Release checks

- `sha256sum --check --strict SHA256SUMS` and `gh attestation verify` passed for
  all three artifacts (tag `v0.7.0`, commit `2a61466`, `release.yml`). The
  source tarball matches the pinned Arch checksum.
- The AppImage passed `--mock-smoke` from a clean HOME.
- Upgrade: a copy of `v0.5.0-alpha.5` launcher data (dataset 2) was upgraded to
  dataset 3 on first start, with a byte-identical backup in `migrations/`. The
  second start changed nothing.
- The Arch package installed and passed `--mock-smoke` in an
  `archlinux:latest` container, and started from a clean HOME with
  `libayatana-appindicator` installed.

## Upgrading

Launcher data from `v0.5.0-alpha.1` to `v0.5.0-alpha.5` is upgraded to
dataset 3 on first start. A byte-for-byte backup is written to
`migrations/` in the launcher data folder first. Older builds refuse dataset 3
without changing it; to go back, restore that backup. See
[DATA-MIGRATION.md](DATA-MIGRATION.md#dataset-3-installation-records).

Executable acceptance that cannot be tied to exactly one installation stays
unassigned after the upgrade, so a runtime with several installations asks for
acceptance again once.

## Highlights

- **Installation records.** Each installation has a stable identifier and
  keeps its own settings, executable acceptance and save-backup ownership. The
  Saves page names the installation each backup belongs to, and a backup is
  never restored into another installation.
- **Missing installations.** A moved installation is re-attached with an
  explicit, verified **Relocate**. Acceptance carries over only for an
  identical executable, and backups taken before the move can be restored at
  the new folder. **Forget** removes the record of an installation that is no
  longer used and keeps its backups without an owner. When the selected
  installation is missing, the Play page and runtime card say which
  installation Play uses instead.
- **Compatibility catalogue.** The Runtimes page distinguishes Reviewed,
  Imported, User-supplied and Managed sources, shows whether a runtime is
  supported here, and marks managed installation as unavailable.
- **Launch-root contract.** Descriptors declare the installation their wrapper
  starts (`launchRoot`), and the launcher compares folders before any wrapper
  runs. Every bundled declaration was checked against its pinned wrapper
  bytes; see [LAUNCH-ROOT-REVIEW.md](archive/LAUNCH-ROOT-REVIEW.md).
- **Descriptor validation.** `vi-launcher --validate-descriptor <file> [--json]`
  checks a runtime descriptor offline. Reference:
  [RUNTIME-DESCRIPTORS.md](RUNTIME-DESCRIPTORS.md).
- **Safer lifecycle foundation.** Archive extraction, staging, no-replace
  commits, free-space checks and a recoverable filesystem transaction journal.
  An unreadable, newer or failed journal blocks the operations that depend on
  it and is reported at startup.

## Fixed

- The bundled CNF runtimes (v1.1.7, v1.1.8-stream, v1.2.3, v1.2.4) now receive
  the `GTA6-Build` folder when the configured game directory differs from the
  runtime folder. Before, the wrapper found no game files and exited with code
  1 without a message (PR #9).
- Proton detection also searches `compatibilitytools.d` in the Steam root and
  `/usr/share/steam/compatibilitytools.d`, so GE-Proton installed through Steam
  or ProtonUp-Qt and packages such as `proton-cachyos` are found.
- A user-supplied descriptor registers only the folders it was imported from.
- A backup is owned only by an installation whose runtime uses the backup's
  save profile.

The full list is in the [changelog](../CHANGELOG.md#070---2026-12-13).

## Evidence

Owner acceptance of the attested `0.7.0-dev.1` candidates on isolated data is
recorded in [v0.7.0-dev.1-owner-acceptance.md](archive/v0.7.0-dev.1-owner-acceptance.md).
The final internal candidate `0.7.0-dev.3` passed the owner re-check, including
a restore check. The released tree adds only the PR #9 game-directory fix and
the version change.

## Known limitations

**Arch package: install `libayatana-appindicator`.** It is listed as an
optional dependency, but the launcher exits at start without it
([#16](https://github.com/Benflex1/VI-Launcher/issues/16); also affects
earlier releases). Run `sudo pacman -S libayatana-appindicator`.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). In short: managed runtime
installation, mod management and launcher self-update are not included; Linux
x86_64 only; a reviewed runtime's second installation outside its declared
folder is refused at Play rather than marked in advance.
