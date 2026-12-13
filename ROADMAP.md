# VI Launcher — Roadmap to v1.0

Updated 13 December 2026. Baseline: `v0.9.0`, published 13 December 2026.

## Product goal

The easiest, most polished Linux launcher for independently obtained
compatibility runtimes. Choose the game folder, pick a runtime, accept the
recommended settings, press Play. Mods are import → enable → Play.

- Simple things are simple, advanced things are possible.
- Sensible defaults and automatic operations over configuration and manual
  management.
- Actionable warnings over restrictions. Real protections (save safety,
  consent before running untrusted code, safe archive extraction, sandbox
  isolation) stay, and they run without the user managing them.
- Linux x86_64 is the v1.0 scope. No game files, proprietary assets or runtime
  artifacts are distributed.

## How work is tracked

- P0 blocks its milestone, P1 is planned, P2 is optional.
- A change is done when it is implemented, covered by the automated suite
  (`npm run check`) where that is meaningful, and documented if behaviour
  changed.
- Manual acceptance is one short, practical session per milestone using the
  launcher as a normal user (see [docs/TESTING-GUIDE.md](docs/TESTING-GUIDE.md)).
- Version numbers are targets, not dates.

## Completed

- **0.5 — Portability and alpha hardening.** Published as `v0.5.0-alpha.1`
  to `alpha.5`.
- **0.6 — Import-first beta work.** Skipped as a release; its outstanding
  requirements (independent first-run, crash-recovery, disk-full and
  compatibility-matrix evidence) are part of the 1.0 acceptance.
- **0.7 — Runtime contracts and installations.** Released as `v0.7.0`
  ([release notes](docs/RELEASE-NOTES-v0.7.0.md)), import-first: reviewed
  runtime descriptors, installation identities, coexisting versions,
  relocation, descriptor authoring (`--validate-descriptor`).
- **0.8 — Mod management.** Released as `v0.8.0`
  ([release notes](docs/RELEASE-NOTES-v0.8.0.md)): mod library, profiles,
  conflicts and load order, code consent, transactional deployment and modded
  Play on the verified contract `cnf-v124-amd@3`. Independent tester evidence
  for mod management is collected with the 1.0 testing.

Managed runtime installation and the source build pipeline were prototyped in
0.7 and removed in 0.9; their design remains in Git history (tag `v0.7.0`).

## 0.9 — Simplicity & Usability

Goal: a non-technical user gets from a fresh install to a running game, and
from a mod archive to a modded session, without reading documentation or
visiting advanced settings. Plan: [docs/v0.9-SIMPLIFICATION-PLAN.md](docs/v0.9-SIMPLIFICATION-PLAN.md).

| ID | Priority | Deliverable |
| --- | --- | --- |
| S01 | P0 | One-screen first run: choose the game folder; runtimes are found, imported and selected automatically with the hardware recommendation applied. |
| S02 | P0 | Trust given once: the safety warning of an install or import, or *Accept & Play* for a changed executable or wrapper, remembered per digest. A relocation is no longer blocked by trusting the moved copy. Closes #12. |
| S03 | P0 | Mods in three steps: import (with code consent) → enabled in an automatic Default profile → Play. Deployment is prepared automatically; failures are reported, never silently replaced by vanilla. |
| S04 | P0 | Simple vanilla/modded switch and runtime switch on Play. |
| S05 | P0 | Seven-page navigation (Play, Graphics, Runtimes, Mods, Saves, Diagnostics, Settings); launcher updates in Settings. Graphics changes save immediately. |
| S06 | P0 | Remove disabled and obsolete code: managed installation, developer build pipeline, unregistered runtime descriptors, mod candidate contracts, redundant legacy locks. |
| S07 | P0 | One consolidated state document with automatic migration that preserves existing user data. |
| S08 | P1 | Restore modded save backups from Saves. Closes #11. |
| S09 | P1 | Actionable error messages that point to the fix. |
| S10 | P1 | Short contributor process: automated tests plus one practical end-to-end session. |
| S11 | P1 | One-click install of the newest release of VODKA, LarpCity, larp-amd, MiniXS and VIctory-xmem, with a safety warning and digest verification; importing a runtime folder stays. |

Gate: the core workflows above work end to end on a real installation and the
automated suite passes. No silent data loss and no weakened security boundary.

Status: S01–S11 are implemented and pass the automated suite and the
end-to-end session on a real installation (all ten steps of
[docs/TESTING-GUIDE.md](docs/TESTING-GUIDE.md)). Added during that session:
user environment variables on the Graphics page, mod profile transfer
between runtimes, and mods on trusted runtimes that load them themselves
(LarpCity, VODKA). **Released as `v0.9.0`** on 13 December 2026, tagged at
`4c2d0ab` with the attested artifacts of release run `49118158054`
([release notes](docs/RELEASE-NOTES-v0.9.0.md)).

## 0.10 — Distribution

| ID | Priority | Deliverable |
| --- | --- | --- |
| D01 | P0 | Authenticated launcher updates for the AppImage; package-manager installs defer to their package manager. |
| D02 | P0 | Packaging reliability on the supported distribution baselines (AppImage, Arch), clean upgrades and uninstalls that keep user data. |
| D03 | P1 | Release automation: source/checksum pinning, tag checks, package smoke tests, attestations, changelog. |
| D04 | P1 | Hardware recommendation validated on AMD, NVIDIA and Intel. |
| D05 | P2 | Live telemetry for modded sessions (#10) and seeded modded shader caches (#13); both need a new mod-contract revision. |

## 0.11 — Automatic runtime installation

Install, update and repair runtimes from an authorized upstream source,
designed against a real upstream contract. Until one exists the launcher stays
import-first.

## 1.0 — Stable Linux release

Feature freeze, community testing on the supported configurations (including
the requirements carried from the skipped 0.6 beta), a security
and recovery review of executable trust, archive extraction, mod deployment
and update authentication, and complete user documentation. Stable refers to
VI Launcher's workflows, not to external runtimes.

## Post-1.0

Windows, Flatpak, localization, Steam Deck polish, online mod catalogues and
automatic mod downloads, mod-profile import/export. Prioritized by demand.
