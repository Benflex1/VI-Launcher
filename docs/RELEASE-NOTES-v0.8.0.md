# VI Launcher v0.8.0

**Release:** 2026-12-13, a regular Linux release. Tagged `v0.8.0` on
`master`. The published artifacts are the exact bytes built, attested and
retained by release workflow run
[`49055806914`](https://github.com/Benflex1/VI-Launcher/actions/runs/49055806914).

v0.8.0 completes the mod management milestone on top of
[v0.7.0](RELEASE-NOTES-v0.7.0.md). It adds a Mods page with a local mod
library, profiles per installation, conflict and dependency checks, code
consent and transactional deployment.

## Mod support

| Runtime | Mods |
| --- | --- |
| **CNF v1.2.4-amd** with the exact reviewed executable, wrappers and protected runtime files | **Supported.** Verified contract `cnf-v124-amd@3`: the Play page offers a Modded session with a deployed profile. |
| Every other runtime, and CNF v1.2.4-amd when any pinned file differs | **Organize-only.** The mod library and profiles work, but mods are never deployed or loaded. Play starts Vanilla. |

- Modded Play is available in every build without developer settings, and
  only while the executable, both wrappers, the protected runtime inputs and
  the contract revision match the verified contract. Otherwise it fails
  closed before the session starts.
- Native plugins run only after consent bound to the exact mod version, in a
  sandbox with their own saves, caches, Wine prefix and logs. Vanilla saves
  and the installation tree are never written by a modded session.
- Each further runtime needs its own reviewed contract and real-runtime
  acceptance before it can load mods.

The contract and its evidence are described in
[RUNTIME-MOD-CONTRACT.md](RUNTIME-MOD-CONTRACT.md) and
[MOD-MANAGEMENT-DESIGN.md](MOD-MANAGEMENT-DESIGN.md).

**Managed runtime installation remains unavailable.** The launcher is still
import-first: install a runtime as its upstream project instructs, then
import its folder.

## Download

| Artifact | Link |
| --- | --- |
| Portable AppImage | [vi-launcher-0.8.0-x86_64.AppImage](https://github.com/Benflex1/VI-Launcher/releases/download/v0.8.0/vi-launcher-0.8.0-x86_64.AppImage) |
| Arch package | [vi-launcher-0.8.0-1-x86_64.pkg.tar.zst](https://github.com/Benflex1/VI-Launcher/releases/download/v0.8.0/vi-launcher-0.8.0-1-x86_64.pkg.tar.zst) |
| Source tarball | [vi-launcher-0.8.0.tar.gz](https://github.com/Benflex1/VI-Launcher/releases/download/v0.8.0/vi-launcher-0.8.0.tar.gz) |
| Checksums | [SHA256SUMS](https://github.com/Benflex1/VI-Launcher/releases/download/v0.8.0/SHA256SUMS) |

The artifacts are unsigned. Use the GitHub build-provenance attestations and
SHA-256 to check them:

```bash
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify vi-launcher-0.8.0-x86_64.AppImage --repo Benflex1/VI-Launcher
```

## Release checks

- `sha256sum --check --strict SHA256SUMS` and `gh attestation verify` passed for
  all three artifacts (tag `v0.8.0`, commit `8c8ce7b`, `release.yml`). The
  source tarball matches the pinned Arch checksum.
- The AppImage passed `--mock-smoke` from a clean HOME.
- Upgrades on copies of real launcher data: `v0.7.0` data (dataset 3) to
  dataset 4, and `v0.5.0-alpha.5` data (dataset 2) directly to dataset 4. Each
  wrote a byte-identical backup in `migrations/`, and the second start changed
  nothing.
- In an `archlinux:latest` container, the `v0.7.0` package was upgraded in
  place to `v0.8.0`. Both passed `--mock-smoke` and started from a clean HOME
  with `libayatana-appindicator` installed. Launcher data written by
  `v0.7.0` was upgraded to dataset 4.

## Upgrading

Launcher data from `v0.7.0` (dataset 3) is upgraded to dataset 4, which adds
`mod-profiles.json`. Data from `v0.5.0-alpha.1` to `v0.5.0-alpha.5` is
upgraded in one start through dataset 3. A byte-for-byte backup is written to
`migrations/` in the launcher data folder first. Older builds refuse the newer
dataset without changing it; to go back, restore that backup. See
[DATA-MIGRATION.md](DATA-MIGRATION.md).

## Highlights

- **Mods page (Alt+4).** Folder and archive import with a preview before
  anything is copied, several versions per mod, per-installation profiles,
  enable and disable, update and uninstall, conflict resolution, compatibility
  and dependency checks, and the effective load order.
- **Transactional deployment.** Deployments are verified generations with
  rollback and recovery. An unreadable or newer `mod-profiles.json` is kept
  byte for byte and blocks only mod operations, never vanilla play.
- **Safe installation changes.** Switching, relocating and removing an
  installation never transfers enabled mods or consent. A relocated
  installation with a different executable has its mods disabled and consent
  cleared. Forget is refused while a missing installation still has mod
  profiles or consent.
- **Separate modded backups.** A modded save backup belongs to the
  installation it was taken from, and the Saves page tells installations
  apart.
- **Import checks.** Files with a data name that start like a Windows program
  are refused.

The full list is in the [changelog](../CHANGELOG.md#080---2026-12-13).

## Evidence

Real-runtime acceptance with a harmless test plugin, on disposable state with
production data byte-identical throughout:

- M07 cases 0–11 on `0.8.0-dev.4`:
  [record](archive/v0.8.0-dev.4-m07-acceptance.md);
- the protected-inputs regression on `0.8.0-dev.5`:
  [record](archive/v0.8.0-dev.5-m07-regression.md);
- production-mode acceptance P1–P5 on `0.8.0-dev.6`:
  [record](archive/v0.8.0-dev.6-production-acceptance.md).

The released tree differs from `0.8.0-dev.6` only in documentation and the
version.

## Known limitations

**Arch package: install `libayatana-appindicator`.** It is listed as an
optional dependency, but the launcher exits at start without it
([#16](https://github.com/Benflex1/VI-Launcher/issues/16); also affects
earlier releases). Run `sudo pacman -S libayatana-appindicator`.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Accepted limitations of
modded sessions, planned for v0.9:

- no live telemetry for modded sessions (#10);
- modded save backups cannot be restored from the Saves page (#11);
- an executable acceptance cannot be withdrawn, which can block a relocation
  (#12);
- the first modded session compiles its own pipeline caches (#13).

Managed runtime installation and launcher self-update are not included. Linux
x86_64 only.
