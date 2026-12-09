# VI Launcher v0.5.0-alpha.1 release notes

Status: release candidate, prepared locally. **Not published or tagged.** This
document describes the intended first v0.5 alpha artifact.

## Highlights

- Linux-native launcher and runtime manager for Xbox Series compatibility
  runtimes, without bundling or redistributing runtime binaries, game files or
  shaders.
- Runtime discovery across configurable roots, in-place imports, and multiple
  installations per runtime. Imports are transactional and never execute
  imported files.
- Per-runtime graphics presets, advanced options, hardware-aware
  recommendations and persistent settings.
- Supervised play: live telemetry, graceful stop, optional memory watchdog,
  optional desktop holds and optional sandbox/scope execution.
- Save backups before play, atomic restore with a pre-restore backup, additive
  save migration, retention and disk-usage reporting.
- Upstream release discovery with explicit user action, HTTPS-only downloads,
  safety checks on archives, upstream checksums when published, managed
  versioned installs, activation and rollback.
- Privacy-safe diagnostic reports with redaction preview.
- Reproducible source tarball, checksummed AppImage, Arch PKGBUILD and a
  release-candidate workflow that publishes nothing automatically.

## Supported runtime workflows

- **Import an existing runtime** in place, including builds that have no
  launcher descriptor yet.
- **Use a built-in descriptor** for a matching reviewed CNF or VIctory-xmem
  layout. Integrity pins are checked before launch.
- **Browse upstream releases** for reference. Automatic native install remains
  disabled for runtimes without a verified native launch contract; those
  releases are Import-only.
- **Manage installed versions** only where the native contract has been
  validated. Saves and settings are kept outside version directories.

## Important limitations

- Linux x86_64 only in this release. Windows support is designed but not
  shipped.
- An imported runtime is user-supplied code. Importing does not sandbox it;
  launch only builds you trust. Sandboxing is optional and never silently
  downgrades.
- The AppImage is portable but not a self-contained runtime environment; it uses
  the host driver, audio and desktop portal.
- No runtime currently declares a verified native install contract, so upstream
  releases are shown as Import-only.
- VIctory Flatpak layouts are import-only.
- Delta updates, launcher self-update, a remote runtime catalogue and Windows
  execution are out of scope for this alpha.
- The AppImage is checksummed but not bit-for-bit reproducible. The source
  tarball is deterministic per commit.
- The launcher is not code-signed. Verify the published SHA-256 checksums.

## Verification status

Automated: frontend build, version consistency, rustfmt, Clippy with warnings
denied, Rust tests, synthetic runtime smoke test, save integrity/restore tests,
import atomicity and persistence tests, and read-only discovery against the
maintainer's existing installations.

Manual gates still required before publication:

1. Interactive GUI pass on a real KDE/Wayland session: import through the
   picker, graphics save and restart, diagnostic preview/export, and
   release-gating visibility.
2. One supervised real Play/Stop in a reserved GPU window, including live
   metrics, graceful cleanup, no orphan process and a successful next launch.
3. Save backup/restore on a disposable profile only.

These are tracked in `docs/v0.5.0-qa.md` and
`docs/v0.5.0-release-readiness.md`.

## Installation

See [INSTALL.md](INSTALL.md). Verify `SHA256SUMS` before running any artifact.

## License

MPL-2.0, approved by the project owner for this release. Project artwork and
icons are AI-generated for this project and released under the same license.
Third-party notices and font licenses are included with the package; see
`docs/ASSETS.md` and `THIRD-PARTY-NOTICES.md`.
