# Security policy

## Supported versions

VI Launcher is pre-release. Security fixes are applied to the current
development line; older packaged versions may not receive updates.

## Reporting a vulnerability

Please report security issues privately, not in a public issue. Use GitHub's
private security advisory channel for this repository
(https://github.com/Benflex1/VI-Launcher/security/advisories/new). If advisories
are unavailable, open an issue asking for a private contact channel without
disclosing details.

Include the version or commit, your distribution and desktop session, the
steps to reproduce, and the impact. You will get an acknowledgement and a
coordinated fix and disclosure.

## Scope

In scope: the launcher application, runtime manifest handling, the update and
import pipeline, save backup/restore, and the launcher's own packaging.

Out of scope: vulnerabilities in a game runtime, wrapper, Wine/Proton, graphics
driver or the game itself. Report those to their upstream projects. The
launcher does not distribute runtime binaries and cannot patch them.

## Security-relevant design

- No telemetry is sent. Diagnostic reports are created only on request and
  previewed before they are saved.
- The launcher contacts the network only for explicit upstream browsing,
  runtime installs and launcher update notifications. The update check reads the public release
  list of this repository (`api.github.com/repos/Benflex1/VI-Launcher/releases`)
  on request, or once a day if the user opted in; automatic checks are off by
  default. It sends no identifiers, versions or usage data, builds every link
  it shows from validated names, and never downloads, installs or runs anything.
- Runtime installs (Runtimes page) cover five fixed upstream projects and
  start only after the user confirms the safety warning for the project. The launcher
  reads the release from `api.github.com`, builds the download link from
  validated tag and file names, refuses a file without a SHA-256 recorded by
  GitHub or that does not match it, unpacks archives with the bounded
  extractor and runs nothing until Play. Confirming the warning records the
  installed executable and wrapper as trusted; Play asks again only if they
  change later. Importing a runtime folder shows the same warning.
  The digest proves transport integrity only; the projects are not reviewed.
- Sandboxing is optional. When sandboxing is explicitly requested and fails,
  the launcher reports the failure; it does not silently run unsandboxed.
- Untrusted runtime manifests are data-only and cannot supply executable code.
- The launcher's webview has a strict content security policy and registers no
  shell, filesystem or HTTP plugins.
- CI runs `npm audit` and `cargo audit`; a scheduled workflow repeats the scans
  weekly. GitHub Actions are pinned to commit SHAs with least-privilege
  permissions.
- Release candidates are built by the release workflow, which never publishes.
  CI-built artifacts receive GitHub build-provenance attestations. Published
  artifacts must be the attested bytes for provenance to match.
- v0.5.0-alpha.1 artifacts predate attestations and remain checksum-only.
- Launcher data migrations validate the complete document set, keep
  byte-for-byte backups and a recovery journal, and stop without changing files
  when data is malformed or newer than this build. See
  [DATA-MIGRATION.md](docs/DATA-MIGRATION.md).
