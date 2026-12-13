# Known limitations — v0.8.0

The list below is what the build deliberately does not do, and which known
risks remain. It is the list referenced by the
[testing guide](TESTING-GUIDE.md). Items marked **beta** are compatibility and
reliability requirements carried into the v1.0 acceptance (E01–E03); there is
no separate 0.6 beta release.

The entries listed under
[Resolved on the beta-hardening branch](#resolved-on-the-beta-hardening-branch)
shipped in `v0.5.0-alpha.3` and are included in this release.

## Product scope

- **Import-first. Managed runtime installation remains unavailable.** The
  launcher does not download, install or update runtimes for you. No evaluated
  upstream distribution has an authorized install contract (see
  [RUNTIME-LIFECYCLE-DESIGN.md](RUNTIME-LIFECYCLE-DESIGN.md) §6), so
  `LifecyclePolicy::CURRENT.managed_install` stays off, upstream release
  entries are shown for reference and marked *Import-only*, and the backend
  refuses every managed download, activation and rollback. Managed
  installation is carried forward to a later milestone.
- **Mods: one verified runtime.** The Mods page keeps a mod library,
  profiles, conflicts, load order and code consent per installation. Modded
  Play is available only on CNF v1.2.4-amd, through the verified contract
  `cnf-v124-amd@3`, and only while the installation has the exact reviewed
  executable, wrappers and protected runtime files. Every other runtime is
  organize-only: its reviewed wrapper sets `LARP_NO_MODS=1`. Each further
  runtime needs its own reviewed contract and real-runtime acceptance.
  Accepted limitations of modded sessions, planned for v0.9:
  - no live telemetry in the launcher (#10);
  - modded save backups cannot be restored from the Saves page (#11);
  - an executable acceptance cannot be withdrawn, which can block a
    relocation (#12);
  - the first modded session compiles its own pipeline caches (#13).
- A mod file with a data name (`.txt`, `.bin`, …) that starts like a Windows
  program is refused at import.
- No shader compilation UI.
- No launcher self-update and no remote catalogue. The launcher shows update *notifications* only: it never downloads, installs or runs an update.
- Linux x86_64 only. Windows, macOS and ARM are out of scope.
- Runtime and game stability is outside the launcher's control. A launcher
  crash report does not imply the runtime is supported.
- Save migration is additive only: it adds a newer committed save beside the
  target's existing saves, backs the target up first and never deletes or
  rewrites existing files. Downgrades are not automatic.

## Security and trust

- Artifacts are unsigned. Provenance relies on GitHub OIDC build attestations
  and published SHA-256 checksums. `v0.5.0-alpha.1` and `v0.5.0-alpha.2`
  artifacts have their own published checksums; the published
  `v0.5.0-alpha.3` artifacts are attested by the tagged release workflow, and
  the published `v0.5.0-alpha.4` artifacts are the exact bytes attested by the
  release-candidate workflow run for the tagged commit. The published
  `v0.5.0-alpha.5`, `v0.7.0` and `v0.8.0` artifacts are likewise the exact
  attested bytes of their release workflow runs.
- There is no repository signing key. `gh attestation verify` is the documented
  verification path.
- The AppImage is not bit-reproducible. The source tarball is deterministic
  (`git archive` with normalized metadata), so its checksum can be reproduced
  from the tag.
- A user-supplied `vi-runtime.json` is untrusted input. Descriptors are rejected
  for unsafe paths, reserved environment variables and missing presets, and
  recognition never grants launch trust. A descriptor is still configuration,
  not a security boundary.
- Launch wrappers run as a copy in the launcher's data folder and start the
  installation their descriptor declares in `launchRoot`:
  `"environment"` (the folder in `VI_INSTALLATION_ROOT`) or
  `{"home": "<folder>"}` (always that folder below the home directory). The
  bundled CNF and Victory runtimes declare `{"home": "Games"}`, so a reviewed
  layout imported from any other folder is recognised but cannot be played.
  For a user descriptor without `launchRoot`, the launcher only checks that
  the wrapper text mentions `VI_INSTALLATION_ROOT` or the selected folder; this
  catches configuration mistakes but does not prove what the wrapper does.
- The launcher reads telemetry from the descriptor-declared `telemetryRoot`
  only. Values shown are runtime-reported, not authenticated.
- Diagnostic reports omit runtime log lines and environment variables by
  default, and redaction covers the home directory and configured runtime roots
  only. Review absolute paths outside those roots before sharing a report.
- **beta:** the coordination directory at `$TMPDIR/vi-launcher-<uid>` is
  predictable. A pre-created unsafe directory is now skipped in favour of the
  user-private fallback, so it no longer blocks a launch. A real lock held by
  another process still blocks, fail-closed. Recovery instructions are in
  [TROUBLESHOOTING.md](TROUBLESHOOTING.md).
- **beta:** two new launchers contend through every runtime/temp/logind/private
  path they can resolve, and through the private data directory even when their
  `XDG_RUNTIME_DIR` and `TMPDIR` differ. Two installations with different
  `XDG_DATA_HOME` values are separate data sets and do not share the private
  lock; an old release started with a different runtime and temp directory can
  also bypass the new lock. The runtime's own legacy lock remains the last line of
  defence.
- **beta:** `lifecycle_download` accepts the asset URL from the webview and
  constrains extraction, but does not re-derive the asset list server-side.
  The webview loads only bundled content. Since `v0.5.0-alpha.4` the backend
  refuses every managed download, activation and rollback, whatever the
  webview requests, until an authorized install contract is verified (see
  [RUNTIME-LIFECYCLE-DESIGN.md](RUNTIME-LIFECYCLE-DESIGN.md)). Managed repair
  downloads the exact recorded asset again; archives are not kept for offline
  repair.
- **0.7:** legacy executable acceptance that cannot be tied to exactly one
  installation stays unassigned after the dataset-3 upgrade, so a runtime with
  several installations asks for acceptance again. Save backups made by
  launchers that did not record their source folder are shown as shared, not
  owned by one installation.
- **0.7:** a moved external installation is not re-attached automatically. Use
  **Settings → Runtimes → Missing installations → Relocate**. Relocation of managed
  installations is not supported.
- **0.7:** a reviewed runtime declares the folder its pinned wrapper starts
  (`launchRoot`). A second installation of it in another folder, for example
  a library root on another drive, still shows Play, and Play is then refused
  before the wrapper runs because the wrapper names a different folder. The
  card does not yet show this in advance.
- **0.7:** a managed release installed before dataset 3 has no launcher record.
  It can be removed but not activated or repaired.
- **beta:** a restore request requires an integrity digest in the backup
  metadata. Backups written by very old launchers that never recorded one cannot
  be verified and are refused rather than replacing live saves.
- **beta:** a launcher crash while a native/prepared runtime is running can leave
  that runtime alive. Locks are released with the process; reopening the launcher
  detects it only through the legacy runtime lock or a matching process under a
  configured root. There is no persisted "session was running" record yet.
- **beta:** a wrapper that exits before its systemd scope becomes discoverable
  can leave that scope running after an immediate Stop. This needs a real-runtime
  acceptance run and a wrapper that changes process group or session.

## Packaging

- The Arch package lists `libayatana-appindicator` as optional, but the
  launcher exits at start without it
  ([#16](https://github.com/Benflex1/VI-Launcher/issues/16); also in earlier
  releases). Install it with `sudo pacman -S libayatana-appindicator`.

## Release pipeline

- The AppImage job runs on `ubuntu-24.04` inside a digest-pinned `ubuntu:22.04`
  container, so the glibc 2.35 baseline no longer depends on the retiring
  `ubuntu-22.04` runner image. The container digest must be refreshed
  deliberately (security updates arrive via `apt` at build time).
- The Arch package builds in `archlinux:latest` with `pacman -Syu`, so package
  contents are not bit-reproducible.
- Action pins are full SHAs at current Node 24-era major versions; review them each release.
- The release workflow retains artifacts for 90 days. Publishing the retained
  attested bytes is a manual, owner-approved step; rebuilding locally produces
  unattested files that must not be published in their place.

## Platform observations

- GPU enumeration, cgroup, ntsync, Bubblewrap, systemd and Proton detection are
  read-only probes. A missing optional tool is reported as unavailable and does
  not block Standard execution.
- Proton detection searches `compatibilitytools.d`,
  `steamapps/compatibilitytools.d` and `steamapps/common` below
  `~/.steam/steam`, `~/.local/share/Steam` and `/usr/share/steam`. A Proton
  build installed elsewhere is not found; set `"proton"` in `host.json` to its
  folder.
- The capture-session path exists in the backend but no bundled descriptor
  declares `captureDriver`/`captureOutput`, so capture sessions are currently
  unavailable for shipped runtimes.
- Disk-usage labels derived from wrapper scripts cover configured roots below
  `$HOME`; installations under `/opt` or `/mnt` show no per-folder labels.
- `host.json` rejects unknown fields, so a future schema addition from a newer
  build fails deserialization rather than reporting "update VI Launcher". The
  data-version documents do produce the update message.
- Benchmarks are developer tooling: the Benchmarks tab and benchmark launches
  are hidden unless `VI_LAUNCHER_DEV=1` (or mock mode). Standalone telemetry
  import remains available in release builds.

## Data migration

- Supported upgrade path: `v0.5.0-alpha.1` to `v0.5.0-alpha.5` data and
  `v0.7.0` data → `v0.8.0`. Dataset 2 is upgraded to dataset 3 (installation
  records) and dataset 3 to dataset 4 (`mod-profiles.json`); see
  [DATA-MIGRATION.md](DATA-MIGRATION.md). The migration takes a byte-for-byte
  backup, writes a journal, rewrites known documents, and writes the dataset
  marker last.
- Supported downgrade path: none automatic. Restore the pre-migration backup;
  older builds refuse newer data without changing it.
- Malformed and newer-schema documents stop startup, name the file and are left
  byte-for-byte unchanged. The dialog explains how to restore from the
  migration backup.
- Mock mode uses a separate data directory (`vi-launcher-mock`) and never reads
  or writes the standard one.

## Resolved on the beta-hardening branch

These were open in alpha.2 and are fixed on `v0.6.x-beta-hardening` with
regression tests. They shipped in `v0.5.0-alpha.3` (published 2026-12-12).

- **Import rollback.** A failed runtime import restored `host.json` with a
  best-effort write and left the active-runtime pointer changed. Both
  `host.json` and `registry.json` are now snapshotted and restored with atomic
  writes, and a failed restore names the file that needs attention. A
  write-ahead journal now makes the same recovery possible after the process is
  killed between the host, descriptor and registry writes; it is replayed before
  migration or discovery on the next start.
- **Session stop and descendants.** A stop request now escalates a systemd scope
  to SIGKILL after the grace period even when the memory watchdog is disabled, a
  failed `systemctl` call falls back to the session process group and still
  records `Stopping`, a live child is reported as `Running` without a discovered
  scope, and descendants left in the session process group keep the lease until
  they are drained.
- **Save restore safety.** New backups record the installation root and restores
  refuse a different installation that shares a profile name. A backup without a
  digest is refused. Writes that land between the pre-restore backup and the
  directory exchange are preserved in a named `.vi-restore-*` folder instead of
  being deleted. Interrupted backup/restore staging and crashed launcher temp
  files are swept at startup.
- **Save migration commit.** A migrated version is committed with a
  no-replace rename, so a version created concurrently cannot be replaced by an
  empty directory.
- **Diagnostic reports.** Reports now carry safe host context useful for issue
  triage (launcher/distribution/kernel/architecture/session/desktop/GPU/
  capabilities), and the UID redaction no longer corrupts digests or revisions.
- **Coordination directory.** A predictable `$TMPDIR/vi-launcher-<uid>`
  directory pre-created by another user no longer prevents the runtime lease. An
  unsafe predictable directory is skipped, the session lock and a lock in the
  user's private data directory still apply, and without a logind session the
  session directory itself moves into the private data directory. Unsafe session
  or logind directories and real contention still fail closed.
- **Download URLs.** `lifecycle_download` now derives the repository from the
  runtime descriptor and accepts only an exact release-download URL of that
  repository, with a checksum that belongs to the same release and asset.
  (Managed installation itself remains disabled; see Product scope.)
- **Disk-usage labels.** Installations outside `$HOME` (`/opt`, `/mnt`, other
  drives) are labelled through their absolute root path.
- **Upstream errors.** Offline, rate-limited, missing or private upstream
  projects and malformed answers are shown as one actionable sentence instead
  of raw `curl` or JSON output; a failing commit list no longer hides the
  release list.
- **Host configuration errors.** An unreadable or invalid `host.json` now says
  what is wrong, how to recover without losing data, and no longer shows
  data-migration advice.
- **First run.** A missing default folder can be created from the setup wizard
  and Settings, folder checks distinguish missing, unreadable, read-only and
  file paths, the wizard can import an installed runtime, capability checks
  carry recovery hints, and unsupported architectures are explained.
- **CI.** `shellcheck` and the glibc-baseline tests now run in CI.
