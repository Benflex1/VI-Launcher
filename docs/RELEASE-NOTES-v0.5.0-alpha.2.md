# VI Launcher v0.5.0-alpha.2

**Release:** 2026-12-10 as a **pre-release** Linux alpha. Publication of the
built artifacts is a separate, owner-approved step; the notes describe the
artifacts produced by the release workflow for this version.

VI Launcher is an independent desktop launcher and runtime manager for Xbox
Series compatibility runtimes. It does not bundle or redistribute runtimes,
game files or shaders. This alpha fixes the release-blocking issues found in the
release-readiness review of alpha.1 and adds the external testing
infrastructure for the 0.5.x milestone.

## Download

| Artifact | Link |
| --- | --- |
| Portable AppImage | [vi-launcher-0.5.0-alpha.2-x86_64.AppImage](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.2/vi-launcher-0.5.0-alpha.2-x86_64.AppImage) |
| Arch package | [vi-launcher-0.5.0_alpha.2-1-x86_64.pkg.tar.zst](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.2/vi-launcher-0.5.0_alpha.2-1-x86_64.pkg.tar.zst) |
| Source tarball | [vi-launcher-0.5.0_alpha.2.tar.gz](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.2/vi-launcher-0.5.0_alpha.2.tar.gz) |
| Checksums | [SHA256SUMS](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.2/SHA256SUMS) |

Verify downloads with `sha256sum -c SHA256SUMS --ignore-missing` before running
them. Unlike alpha.1, the alpha.2 artifacts are built by the release workflow and
carry GitHub build-provenance attestations:

```bash
gh attestation verify vi-launcher-0.5.0-alpha.2-x86_64.AppImage --repo Benflex1/VI-Launcher
```

The artifacts are unsigned; attestations plus SHA-256 are the supported
integrity checks. Alpha.1 artifacts predate attestations.

## Highlights

- **Import-first runtime support** — import an existing runtime in place,
  without moving or executing its files during import. Multiple installations
  per runtime keep independent settings and save profiles.
- **Reviewed built-in descriptors** for matching CNF and VIctory-xmem layouts,
  with integrity checks before launch.
- **Per-runtime graphics** with presets, advanced options and hardware-aware
  recommendations.
- **Supervised play** with live FPS/frame-time/memory/GPU telemetry, graceful
  Stop, optional memory watchdog and optional screen-awake/performance holds.
- **Save safety** with pre-session backups, atomic restore and a pre-restore
  copy, additive save migration, pruning and disk-usage reporting.
- **Diagnostics** with standalone telemetry import and privacy-safe report
  export.
- **Upstream browsing** from the runtime's original project, available in
  release builds without developer tools.
- **Portable packaging** as an AppImage, an Arch package and a deterministic
  source tarball, with attested artifacts retained by the release workflow.

## Fixed since alpha.1

- **Upstream browsing is reachable again in release builds.** The Updates page
  keeps "Check upstream", the commit list and the upstream release list without
  enabling developer tools; development-only build/approval controls stay
  hidden.
- **Startup failures no longer hang.** A migration, lock or document error now
  shows the documented native recovery dialog and exits after acknowledgement,
  instead of deadlocking the main thread before the dialog can appear.
- **A user descriptor without a Recommended/Balanced preset no longer crashes
  every startup.** It is rejected at import with a clear message, and loading an
  older bad descriptor falls back instead of panicking.
- **Importing no longer forgets an unmounted runtime root.** A configured root
  on a detached drive or share survives the import; only the implicit default
  `~/Games` is dropped when absent.
- **Descriptor `stripTopLevel` is validated** like every other native-install
  path, so a user descriptor cannot point the install root outside the version
  directory.
- **Managed `manifest.json` files get the same schema guards as user
  descriptors**, so a newer managed manifest is skipped instead of being
  normalized by this build.
- **Benchmarks are consistently developer-only.** The Benchmarks tab and
  benchmark launches are hidden unless `VI_LAUNCHER_DEV=1`; standalone telemetry
  import remains available.

## Release pipeline changes

- The workflow now retains the exact attested AppImage, Arch package and source
  tarball as GitHub Actions artifacts (90 days), and a final job downloads them,
  generates `SHA256SUMS`, re-checks the hashes and verifies each file's build
  provenance with `gh attestation verify`.
- Version checks cover `tauri.conf.json` and `.SRCINFO`, not only
  `package.json`/`Cargo.toml`/`PKGBUILD`; `.SRCINFO`'s checksum is verified
  against the tarball.
- The source-tarball rejection step uses `pipefail` and a strict single-file
  glob, so a corrupt archive fails instead of skipping the check silently.
- Release jobs have a concurrency group and timeouts. Publication remains
  manual.

## External testing

The pinned [testing guide](TESTING-GUIDE.md), the compatibility report issue
template, the [compatibility matrix](COMPATIBILITY-MATRIX.md),
[known limitations](KNOWN-LIMITATIONS.md) and the
[tester announcement](ALPHA-TESTING-ANNOUNCEMENT.md) are published with this
alpha. The highest-value reports are an alpha.1 upgrade and a supported import
on a second machine.

## Requirements

- Linux x86_64 with Wayland or X11
- WebKitGTK 4.1 and GTK 3
- `librsvg`, OpenSSL and a runtime you install/import yourself
- Optional: `libayatana-appindicator`, `xdg-desktop-portal` plus a desktop
  implementation, `bubblewrap`, `systemd`, `power-profiles-daemon`,
  `kde-inhibit`, `curl`, `libarchive`

The AppImage is built on Ubuntu 22.04 (glibc 2.35) and bundles GTK/WebKit, but
still uses the host graphics/audio stack and desktop portal.

## Verification

- `npm run check`: frontend production build, 31 Vitest tests, rustfmt, Clippy
  with warnings denied, 170 Rust tests and the synthetic `--mock-smoke` run.
- All six ignored live-host tests were executed on the maintainer host and
  passed: host capabilities, GPU enumeration, host holds, Bubblewrap scope,
  real-profile additive migration on temporary copies, and retained runtime
  read-only discovery.
- Scripted acceptance on disposable state passed 20/20 checks: alpha.1 data
  migration with backup and dataset marker, idempotent second start, malformed
  and newer-schema rejection without modifying files, recovery after restore,
  instance-lock contention, legacy coordination-lock contention and mock-mode
  reopen.
- The packaged GUI was exercised with an isolated home: runtime discovery and
  import, unsupported-folder rejection, upstream browsing in release mode,
  developer-mode visibility, and descriptor-declared telemetry discovery.
- The release-candidate workflow was dispatched from the version commit and its
  retained artifacts, `SHA256SUMS` and attestation verification were checked
  with `gh` before this alpha was offered for publication. (Run link is recorded
  in the PR.)

## Installation

See [INSTALL.md](https://github.com/Benflex1/VI-Launcher/blob/master/docs/INSTALL.md)
for AppImage, Arch and source instructions, first-run steps and dependency
details. Verify `SHA256SUMS` before running any artifact.

## License and independence

VI Launcher is an independent project, not affiliated with or endorsed by
Rockstar Games, Take-Two Interactive, Microsoft, or any runtime project. Game
and console names are descriptive compatibility references only.

MPL-2.0. Project artwork and icons are AI-generated for this project by the
owner and released under the same license. See `LICENSE`,
`THIRD-PARTY-NOTICES.md` and `docs/ASSETS.md`.
