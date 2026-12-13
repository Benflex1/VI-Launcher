# VI Launcher v0.5.0-alpha.3

**Release:** 2026-12-12 as a **pre-release** Linux alpha. Tagged
`v0.5.0-alpha.3` at merge commit `c359bfa`. The artifacts were built, attested
and retained by the tagged release workflow; the owner Play/Stop and
disposable-save acceptance passed before publication.

VI Launcher is an independent desktop launcher and runtime manager for Xbox
Series compatibility runtimes. It does not bundle or redistribute runtimes,
game files or shaders. This alpha hardens recovery, first-run and save-safety
paths found in the beta-hardening review. It is still **import-first**: managed
runtime installation, mod management and launcher self-update are not included.

## Download

| Artifact | Link |
| --- | --- |
| Portable AppImage | [vi-launcher-0.5.0-alpha.3-x86_64.AppImage](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.3/vi-launcher-0.5.0-alpha.3-x86_64.AppImage) |
| Arch package | [vi-launcher-0.5.0_alpha.3-1-x86_64.pkg.tar.zst](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.3/vi-launcher-0.5.0_alpha.3-1-x86_64.pkg.tar.zst) |
| Source tarball | [vi-launcher-0.5.0_alpha.3.tar.gz](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.3/vi-launcher-0.5.0_alpha.3.tar.gz) |
| Checksums | [SHA256SUMS](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.3/SHA256SUMS) |

The release workflow retains the exact attested bytes and re-verifies their
checksums and GitHub build provenance. The artifacts are unsigned; attestations
plus SHA-256 are the supported integrity checks. Do not publish locally rebuilt
files in their place. The owner-run Play/Stop and disposable-save checklist is
in [v0.5.0-alpha.3-owner-acceptance.md](v0.5.0-alpha.3-owner-acceptance.md).

## Highlights

- **Recoverable runtime imports.** A write-ahead journal now restores the
  previous `host.json` and registry state after a process interruption between
  the host, descriptor and active-pointer writes. An import that cannot be
  recovered fails closed and keeps the journal rather than starting half-applied.
- **More reliable Stop.** A stop request escalates a systemd scope to SIGKILL
  after the grace period even when the memory watchdog is disabled. A failed
  `systemctl` call falls back to the session process group and still records
  `Stopping`. Descendants left in the session process group keep the lease until
  they are drained. A live native runtime is reported as running without a
  discovered scope.
- **Stronger save restore.** New backups record the installation root and
  restores refuse a different installation that shares a profile name. Backups
  without an integrity digest are refused. Writes that land between the
  pre-restore backup and the directory exchange are preserved in a named
  `.vi-restore-*` folder instead of being deleted. Interrupted backup/restore
  staging and crashed launcher temporary files are swept at startup.
- **No-replace save migration.** A migrated save version is committed with a
  no-replace rename, so a concurrently created version cannot be replaced by an
  empty directory.
- **Better diagnostic reports.** Reports include safe host context matching the
  issue templates (launcher version, distribution, kernel, architecture, session
  type, desktop name, GPU name/driver and capability availability). Redaction is
  token-aware, so digests and revisions are not corrupted, and compound sensitive
  keys are removed. The preview is a modal with a copy button and an explicit save
  location; reports stay local and are never uploaded.
- **Clearer guidance.** Troubleshooting now covers session memory warnings,
  watchdog stops, persistence failures, save restore failures, preserved restore
  folders, import-journal recovery and report locations. The first-run copy now
  matches the watchdog default.
- **Launcher update notifications.** Opt-in daily or manual checks against the
  official release list, stable/pre-release channels, SemVer-correct comparison,
  release notes, validated official links, dismiss and remind-later, and graceful
  offline/rate-limit failures. Nothing is downloaded, installed or executed and
  there is no telemetry. Cached results are re-checked against the current
  channel.

## Verification performed

- `npm run check`: Vitest 58 tests, Rust 234 tests (8 ignored), clippy
  `-D warnings`, fmt and the synthetic packaged smoke path.
- All 7 applicable live-host tests on the maintainer host: capabilities, GPU
  enumeration, desktop holds, Bubblewrap/systemd scope survival, live release
  list, real save-profile migration on copies, and read-only discovery of five
  real installations.
- A real `ENOSPC` backup/restore test on a disposable 4 MiB tmpfs; live saves
  remained byte-identical.
- The tagged AppImage matched `SHA256SUMS` and its GitHub attestation; the
  certificate names `refs/tags/v0.5.0-alpha.3` at commit `c359bfa`. It repeated
  clean-HOME/XDG first-run acceptance: missing-folder creation, onboarding
  finish and reopen. The external runtime import under a path with spaces passed
  end to end on the prior alpha.2 candidate; the Wayland desktop rejects
  synthetic typing into the path field, so that UI step was not repeated on the
  final candidate (the import command and journal are covered by Rust tests).
- The tagged Arch package installed and started in an isolated
  `archlinux:latest` container with a clean HOME; `--mock-smoke` passed.
- The tagged AppImage opened a copy of alpha.2 data with no changes to
  `host.json`, `registry.json`, `preferences.json`, `data-version.json` or the
  imported descriptor.
- Owner Play/Stop acceptance passed on the validated candidate: the runtime
  entered `Running`, stopped cleanly, no descendants remained, coordination
  locks were released, and an unrelated sentinel survived. Disposable manual
  backup/restore and corrupted-backup refusal also passed.
- Hosted push CI passed every job, and the tagged five-job release workflow
  built, attested and re-verified the AppImage, Arch package and source tarball.

## Not verified

This is not a beta. The owner Play/Stop and disposable-save acceptance passed,
but the following remain open:

- Real runtime crash, real launcher-crash recovery, real remaining-descendant
  behaviour and a real watchdog auto-stop; these remain beta requirements.
- A real interrupted save restore and real-game disk-full acceptance.
- Independent compatibility reports across distributions, GPUs, sessions and
  desktops (B04).
- Update-notification acceptance against a newer published beta; none exists yet.

## Upgrade notes

- `v0.5.0-alpha.2` launcher data upgrades in place. A pre-migration backup and
  journal are still written for the dataset migration; on an already current
  dataset the documents are unchanged.
- Older data is migrated through the documented path. Downgrades are not
  automatic; restore the pre-migration backup while the older launcher is
  closed.
- Backups created by very old launchers without an integrity digest are refused
  for automatic restore. Never restore or delete the only copy of your progress.
- Managed runtime installation, mod management and launcher self-update remain
  unavailable. Runtime and game stability is outside the launcher's control.
