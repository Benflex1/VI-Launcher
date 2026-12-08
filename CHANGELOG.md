# Changelog

Notable changes to VI Launcher. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
Semantic Versioning once it reaches a public release.

## [Unreleased]

### Added

- v0.5 release-foundation work: single-source version management, CI, license
  and third-party notices, asset provenance register, and repository
  documentation.

### Changed

- Development-only desktop actions are no longer installed by production
  packaging.

## [0.4.3]

### Added

- CNF v1.2.4-amd as an opt-in candidate with its own saves and caches.
- Sidecar telemetry import for CNF v1.2.4-amd sessions.

## [0.4.2]

### Added

- CNF v1.2.3-amd as an isolated opt-in candidate.
- **Saves → Add latest saves**: previews and additively copies newer save
  versions into an isolated profile after taking a backup.

## [0.4.1]

### Fixed

- Early session termination when the launch request's background worker
  exits. The thread that started the sandbox is retained until cleanup.

## [0.4.0]

### Added

- **Before you play** checks: game files, controller, free memory, VRAM held by
  other applications and shader cache details.
- Configurable automatic save snapshots, individual backup deletion and disk
  usage breakdown.
- Session logs, side-by-side session comparison and desktop notifications.
- Screen-awake and performance power-profile holds during gameplay.

## [0.3.x]

- v0.3.6: Vice City visual redesign and desktop-search improvements.
- v0.3.5: opt-in CNF v1.1.8-stream candidate and hitch timeline.
- v0.3.4: session diagnostics and exported reports.
- v0.3.3: Recommended graphics preset sent to the verified wrapper.
- v0.3.2: frozen CNF v1.1.7-amd runtime contract.
- v0.3.1: hardening and verification of runtime workflows.
- v0.3.0: runtime workflows, diagnostics and Arch packaging.

## [0.2.0]

- Initial packaged launcher build.
