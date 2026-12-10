# Known limitations — v0.5.0-alpha.2

This is an alpha. The list below is what the build deliberately does not do, and
which known risks remain. It is the list referenced by the
[testing guide](TESTING-GUIDE.md). Items marked **beta** are planned to be
closed before the 0.6 beta gate; managed runtime installation is **not** a
beta item, it belongs to the 0.7 runtime-lifecycle milestone (C02).

The `v0.6.x-beta-hardening` branch resolves several entries below; they are
listed under [Resolved on the beta-hardening branch](#resolved-on-the-beta-hardening-branch)
and remain open here until a beta release ships them.

## Product scope

- **Import-first.** The launcher does not download, install or update runtimes
  for you. No bundled runtime declares a verified native install contract, so
  upstream release entries are shown for reference and marked *Import-only*.
  (0.7: managed installs for verified layouts; not a beta requirement)
- No mod management, load-order tooling or shader compilation UI.
- No launcher self-update and no remote catalogue. The beta-hardening branch adds update *notifications* only: the launcher never downloads, installs or runs an update.
- Linux x86_64 only. Windows, macOS and ARM are out of scope for 0.5.x.
- Runtime and game stability is outside the launcher's control. A launcher
  crash report does not imply the runtime is supported.
- Save migration is additive only: it adds a newer committed save beside the
  target's existing saves, backs the target up first and never deletes or
  rewrites existing files. Downgrades are not automatic.

## Security and trust

- Artifacts are unsigned. Provenance relies on GitHub OIDC build attestations
  and published SHA-256 checksums. `v0.5.0-alpha.1` artifacts predate
  attestations; `v0.5.0-alpha.2` artifacts are attested by the release
  workflow.
- There is no repository signing key. `gh attestation verify` is the documented
  verification path.
- The AppImage is not bit-reproducible. The source tarball is deterministic
  (`git archive` with normalized metadata), so its checksum can be reproduced
  from the tag.
- A user-supplied `vi-runtime.json` is untrusted input. Descriptors are rejected
  for unsafe paths, reserved environment variables and missing presets, and
  recognition never grants launch trust. A descriptor is still configuration,
  not a security boundary.
- The launcher reads telemetry from the descriptor-declared `telemetryRoot`
  only. Values shown are runtime-reported, not authenticated.
- **beta:** the coordination directory at `$TMPDIR/vi-launcher-<uid>` is
  predictable. Another local user who pre-creates it can prevent the launcher
  from taking the runtime lease (fail-closed, no data loss) until the directory
  is removed or the host reboots. Recovery instructions are in
  [TROUBLESHOOTING.md](TROUBLESHOOTING.md).
- **beta:** `lifecycle_download` accepts the asset URL from the webview and
  constrains extraction, but does not re-derive the asset list server-side.
  The webview loads only bundled content; a compromised webview could still
  request a download into the managed store.
- **beta:** import rollback restores `host.json` with a best-effort write (not
  the atomic JSON writer) and does not roll back the active-runtime pointer.
  A crash during rollback can leave configuration drift.

## Release pipeline

- The AppImage job builds on `ubuntu-22.04` to keep the glibc 2.35 baseline.
  Those runners are deprecated (2026-09-17) and retire 2027-04-17. **beta:**
  move to a pinned glibc 2.35 container before that date.
- The Arch package builds in `archlinux:latest` with `pacman -Syu`, so package
  contents are not bit-reproducible.
- Action pins are full SHAs but currently target Node 20 action releases; a
  future forced Node 24 runtime change is a maintenance risk. **beta:** move to
  the current major versions and re-pin.
- The release workflow retains artifacts for 90 days. Publishing the retained
  attested bytes is a manual, owner-approved step; rebuilding locally produces
  unattested files that must not be published in their place.
- CI does not run `shellcheck`; `docs/v0.5.0-release-readiness.md` still lists it
  as a manual gate.

## Platform observations

- GPU enumeration, cgroup, ntsync, Bubblewrap, systemd and Proton detection are
  read-only probes. A missing optional tool is reported as unavailable and does
  not block Standard execution.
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

- Supported upgrade path: `v0.5.0-alpha.1` data → `v0.5.0-alpha.2`. The
  migration takes a byte-for-byte backup, writes a journal, rewrites known
  documents, and writes the dataset marker last.
- Supported downgrade path: none automatic. Restore the pre-migration backup;
  older builds refuse newer data without changing it.
- Malformed and newer-schema documents stop startup, name the file and are left
  byte-for-byte unchanged. The dialog explains how to restore from the
  migration backup.
- Mock mode uses a separate data directory (`vi-launcher-mock`) and never reads
  or writes the standard one.

## Resolved on the beta-hardening branch

These were open in alpha.2 and are fixed on `v0.6.x-beta-hardening` with
regression tests. They ship with the next pre-release.

- **Import rollback.** A failed runtime import restored `host.json` with a
  best-effort write and left the active-runtime pointer changed. Both
  `host.json` and `registry.json` are now snapshotted and restored with atomic
  writes, and a failed restore names the file that needs attention.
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
