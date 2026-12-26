# Security policy

## Supported versions

Pierhead is pre-release. Security fixes are applied to the current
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
  runtime installs, the list of installable runtimes, the
  [mod catalogue](docs/MOD-CATALOGUE.md) and its own updates. The runtime list is one public file of this repository, read
  at most once an hour when a page that shows it is opened. The update check reads the public release
  list of this repository (`api.github.com/repositories/1490209194/releases`)
  on request, or once a day if the user opted in; automatic checks are off by
  default. A check on request, and a daily one if the user included them, also
  asks the project of each installed runtime for its releases and fetches the
  lists that the installed mods are from. It sends no identifiers, versions or
  usage data, and builds every link
  it shows from validated names. The check itself downloads and installs nothing.
- The launcher installs a new version of itself when the user clicks **Update and
  restart**, and an AppImage also by itself if the user chose that; it is off by
  default. The release's `SHA256SUMS` must carry an Ed25519 signature of the
  key in `packaging/release-key.pem`, whose private half is not on GitHub, and
  the downloaded file must match the digest in it. An AppImage is replaced only
  after the new one started once, and the old one is kept. A package is
  installed by the system's package manager after its password prompt. The one-line command
  (`install.sh`) checks the same signature.
- Runtime installs (Runtimes page) cover the projects of the
  [runtime list](docs/RUNTIME-LIST.md) and start only after the user confirms
  the safety warning for the project. The list is data: it can name a project
  on a host the launcher knows, but no other host, script or digest, and it
  cannot turn a check or the warning off. It is protected by HTTPS and by who
  can merge into this repository; it is not signed yet. If it names another
  project for an installed runtime, the user is asked to trust that project
  before the next update. The launcher
  reads the release from the project's host, builds the download link from
  validated tag and file names, refuses a file without a SHA-256 published by
  the project or its host or that does not match it, unpacks archives with the bounded
  extractor and runs nothing until Play. Confirming the warning records the
  installed executable and wrapper as trusted; Play asks again only if they
  change later. Importing a runtime folder shows the same warning.
  The digest proves transport integrity only; the projects are not reviewed.
- The list of Windows mods is used only with its publisher's Ed25519 signature,
  whose key is compiled in, and never replaced by an older one. Its pictures are
  decoded by the launcher with size and memory limits, and the window gets a
  newly drawn copy. A mod from the list is checked against the SHA-256 in it
  before it is opened, and installed only as the user was shown.
- The list of native Linux mods is one public project of PengVIn's community. It
  is protected by HTTPS and by who can merge there; nobody signs it or reviews the
  mods, and the launcher tells the user to verify a mod first. Files come from
  GitHub with a SHA-256 in the list, sources from the commit the list was read
  at. Its pictures come from aVIary's list or the README of the mod's project, only
  from addresses at GitHub, and are decoded like the others. A symbol in the list
  is an SVG file, which the window shows as a picture: nothing in it runs or loads.
  A mod that has to be built is built in a container that holds the system's
  programs, Rust and the build's own folder, and has no network while code of the
  mod's author runs. See [how a mod is built](docs/MOD-CATALOGUE.md#how-a-mod-is-built).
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
