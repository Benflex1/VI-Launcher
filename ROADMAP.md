# VI Launcher — Roadmap to v1.0

Updated 21 December 2026. Baseline: `v0.9.3`, published 19 December 2026.
The product direction behind this roadmap is in
[docs/V1-PRODUCT-SPEC.md](docs/V1-PRODUCT-SPEC.md).

## Product goal

The easiest, most polished Linux launcher for independently obtained
compatibility runtimes. Choose the game folder, pick or install a runtime,
accept the recommended settings, press Play. Mods are import → enable → Play.

- Simple things are simple, advanced things are possible.
- Sensible defaults and automatic operations over configuration and manual
  management.
- Actionable warnings over restrictions. Real protections (save safety,
  consent before running mod code, digest-checked downloads, safe archive
  extraction, network blocking, sandbox isolation) stay, and they run without
  the user managing them.
- Linux x86_64 is the product, supported on five distribution families:
  Arch, Ubuntu, Fedora, Debian and openSUSE Tumbleweed, with their
  derivatives. Windows is not planned. No game files,
  proprietary assets or runtime artifacts are distributed.

## How work is tracked

- P0 blocks its milestone, P1 is planned, P2 is optional.
- Only P0 items gate 1.0. A P1 or P2 item that is not done when the release
  candidate (E01) is cut moves to *After 1.0* in that commit, so the scope of
  1.0 is always written down and never decided by a slipped date.
- A change is done when it is implemented, covered by the automated suite
  (`npm run check`) where that is meaningful, and documented if behaviour
  changed.
- Manual acceptance is one short, practical session per milestone using the
  launcher as a normal user (see [docs/TESTING-GUIDE.md](docs/TESTING-GUIDE.md)).
  Version 1.0 adds community testing (E02).
- Version numbers are targets, not dates. Patch releases (`0.x.y`) ship fixes
  whenever they are ready.

## Completed

- **0.5 — Portability and alpha hardening.** Published as `v0.5.0-alpha.1`
  to `alpha.5`.
- **0.6 — Import-first beta.** Skipped as a release; its outstanding
  requirements are part of the 1.0 acceptance (E01–E03).
- **0.7 — Runtime contracts and installations.** Released as `v0.7.0`
  ([release notes](docs/RELEASE-NOTES-v0.7.0.md)).
- **0.8 — Mod management.** Released as `v0.8.0`
  ([release notes](docs/RELEASE-NOTES-v0.8.0.md)): mod library, profiles,
  conflicts, code consent, transactional deployment and modded Play on the
  verified contract `cnf-v124-amd@3`.
- **0.9 — Simplicity & Usability.** Released as `v0.9.0`
  ([release notes](docs/RELEASE-NOTES-v0.9.0.md), plan:
  [docs/v0.9-SIMPLIFICATION-PLAN.md](docs/v0.9-SIMPLIFICATION-PLAN.md)):
  one-screen first run, trust given once, mods in three steps, seven pages,
  one-click runtime installs, one state document, modded backup restore
  (#11), relocation no longer blocked by trust (#12).
  - `v0.9.1` ([notes](docs/RELEASE-NOTES-v0.9.1.md)): build VODKA and
    LarpCity from source, VIctory Bogdy, LarpCity from its own forge,
    unavailable projects removed, **Use these saves anyway**, **Delete**.
  - `v0.9.2` ([notes](docs/RELEASE-NOTES-v0.9.2.md)): installed runtimes play
    without network, FSR for VODKA, packages that cannot be traced to their
    source are flagged.
  - `v0.9.3` ([notes](docs/RELEASE-NOTES-v0.9.3.md)): **Import saves** from a
    folder or file, and **Add latest saves** on every profile with versioned
    saves.
  - `v0.9.4` ([notes](docs/RELEASE-NOTES-v0.9.4.md)): F01, F02, F04 and F05
    below, native Linux runtimes, and session recovery (X08) ahead of 0.10.

## 0.9.x — Fixes

Patch releases on top of `v0.9.3` while 0.10 is built. F01, F02, F04 and F05
shipped in `v0.9.4`; F03 needs a real runtime and game and is still open.

| ID | Priority | Deliverable |
| --- | --- | --- |
| F01 | P0 | The launcher starts without `libayatana-appindicator`: the tray is skipped when neither appindicator library can be loaded, and Minimize falls back to minimizing the window (#16). This covers the AppImage and source builds as well as the Arch package; the library stays an optional dependency. |
| F02 | P1 | When the game keeps network access (no bubblewrap or no namespace), Play says so, not only the session log. |
| F03 | P1 | A real source build of VODKA and LarpCity, run end to end and played once. Until now only stand-in projects were built. |
| F04 | P1 | A failed FSR download during a VODKA Update leaves the runtime updated and says FSR is missing, instead of failing the whole Update. |
| F05 | P0 | Sessions in a named transient scope are supervised (#30). The CNF wrappers name their scope `cnf-<id>-<time>-<pid>.scope`, which the launcher did not recognise, so on stable-3 neither memory watchdog ran, no memory figures were recorded and Stop signalled the process group. The same change adds native Linux runtimes and `.so` package mods; those are reviewed as features, not as part of the fix. |

## 0.10 — The Play experience

Goal: the launcher feels like one finished product. Routine play needs only
the Play page, and every page looks and behaves the same way. Appearance work
does not rewrite the session, runtime or mod back end.

| ID | Priority | Deliverable |
| --- | --- | --- |
| X01 | P0 | Play shows one state and one main action, taken from the back end: setup missing, blocked (with a button to the fix), ready, preparing (Cancel), running (Stop), stopping, failed (reason and Retry). No double launch and no stale "ready". |
| X08 | P0 | **Shipped in `v0.9.4`.** Session recovery: the launcher records a running session (process, scope, runtime, mods on or off) before the game starts, so after a launcher crash or restart Play finds the game as **Running** with a working Stop, instead of offering a second Play. Saves, backups and the mod deployment of that session are left as they were. Moved from 0.12 (was D06), because X01's "no double launch" depends on it. |
| X02 | P0 | Quick settings on Play: preset, upscaler, frame generation and network access for the selected runtime. They are the Graphics page's settings, not a copy; a changed-from-preset mark and Reset. |
| X03 | P0 | Visual system: shared tokens (colour, type, spacing, radius, motion) and components for cards, buttons, dialogs, badges, notices, progress, and empty, loading and error states, applied to all seven pages. Two directions are compared on Play, Runtimes and Mods before one is chosen. Keep the launcher's identity. |
| X04 | P0 | Accessibility and layout: everything reachable by keyboard with visible focus, status never by colour alone, WCAG AA contrast, reduced motion respected, no overflow at the minimum window size and at 100–200 % scaling. |
| X05 | P1 | Requirements explained up front: first run and the Runtimes page list what is missing (Proton, `umu-run`, bubblewrap, build tools…), marked required or optional, each with how to install it on the user's distribution. |
| X06 | P1 | After-play summary on Play: duration, how it ended, average FPS and 1 % low with their source, and a link to the full report in Diagnostics. |
| X07 | P2 | User-facing strings kept in one place, so the launcher can be translated later. |

Before X03 starts, `v0.9.3` is measured once with a script kept in the
repository: the launcher and its WebKit processes, sampled from `/proc` for
five minutes idle on Play and five minutes minimised, reporting median CPU
time per minute and total PSS. The same script checks 0.10 and, with D07,
every release after it.

Gate: an end-to-end session as a new user and as a returning user, on the
visual system, including a launcher killed during a session and started again
(X08); no feature lost; idle and minimised CPU and memory no higher than the
`v0.9.3` measurement.

## 0.11 — Runtimes and mods

Goal: keeping runtimes and mods current is easy, and going back is always
possible.

| ID | Priority | Deliverable |
| --- | --- | --- |
| R01 | P0 | Versions for installed runtimes: install a chosen release, keep the previous version, switch back to it, and pin a version so Update stops asking. Saves and the Wine prefix are kept across a switch. |
| R02 | P0 | Update notices on each runtime card, with the upstream release notes. Checks run when the user asks or, if they opt in, on start. |
| R05 | P0 | The runtime list comes from this repository, so adding, moving or removing a runtime needs no launcher release. An entry is data: it can only use a source kind, digest check and download host the launcher already implements, so a list change cannot add download or build code or send a download to a new server; a new host needs a launcher release. No entry can turn off a check or the safety warning. The launcher fetches the list from one HTTPS address compiled into the build, when it checks for runtime updates, keeps the last valid copy for offline use and falls back to the compiled-in list. A list that fails the schema, or has a newer major schema version than the launcher knows, is ignored and the previous copy kept. |
| R03 | P0 | Mods: installed and updates view; update a mod from a newer archive (code consent asked again for the new version); a clear explanation on runtimes where mods are organize-only. |
| R04 | P1 | Proton: found in more places (Flatpak Steam, system packages, custom folders), and chosen in Settings instead of `host.json`. |
| R06 | P1 | Live telemetry for modded sessions (#10). |
| R07 | P1 | The first modded session reuses the vanilla pipeline caches instead of compiling its own (#13). |
| R08 | P2 | A reviewed runtime installed in a folder its wrapper cannot start shows this on its card, not only when Play is refused. |

Gate: every runtime and mod action on the pages works and can be undone; an
end-to-end session including a runtime switch back and a mod update. Consent,
digest checks, save separation and network blocking are unchanged.

## 0.12 — Reliability and distribution

Goal: the launcher keeps itself current safely, and installs, upgrades and
uninstalls cleanly on every supported distribution family.

| ID | Priority | Deliverable |
| --- | --- | --- |
| D01 | P0 | Launcher self-update for the AppImage, behind an **Update automatically** setting that is off by default. Off, the launcher only reports a new release, as today. On, it downloads the release, verifies it against a signature made by the release workflow with a key whose public half is compiled into the launcher (see the open question in the [product spec](docs/V1-PRODUCT-SPEC.md#9-decisions)), replaces the AppImage at the next start and keeps the previous one to go back. A failed check, a folder the launcher cannot write to, or a running session changes nothing. Package-manager installs do not show the setting and defer to their package manager. |
| D02 | P0 | Packaging: install, upgrade and uninstall that keep user data, for the AppImage on all five supported distribution families and the Arch package on Arch. The install guide names each family's packages for Proton, `umu-run`, bubblewrap and the tray. |
| D03 | P1 | Release automation: source and checksum pinning, tag checks, package smoke tests, attestations and changelog in one workflow. |
| D04 | P1 | Hardware recommendation checked on AMD, NVIDIA and Intel graphics. |
| D07 | P1 | Resource budget: limits for the launcher's idle and minimised CPU and memory, set from the 0.10 measurement and checked each release; no polling while minimised. |
| D08 | P1 | Named save backups, and an optional backup after each session. |
| D09 | P1 | Desktop shortcut to play a runtime directly. It uses the same launch checks as Play and is removed cleanly. |

D05 of the previous roadmap (modded telemetry and caches) is now R06 and R07,
and D06 (crash recovery) is now X08 in 0.10.

Gate: a self-update and a rollback with the release workflow's own
artifacts, a tampered download that is refused, and no update with the
setting off; package tests on the five distribution families.

## 1.0 — Stable Linux release

Goal: confirm what is built, not add to it. Stable refers to VI Launcher's
workflows, not to the runtimes it starts.

| ID | Priority | Deliverable |
| --- | --- | --- |
| E01 | P0 | Feature freeze and a release candidate from the release workflow. The end-to-end session on the candidate, an upgrade from every published dataset, a launcher crash with a running game, an interrupted restore and a full disk during a restore, all on disposable data. |
| E02 | P0 | Community testing by at least five people other than the maintainer, covering all five supported distribution families (Arch, Ubuntu, Fedora, Debian, openSUSE Tumbleweed), AMD and NVIDIA, Wayland and X11, KDE and GNOME (not every combination). Fresh installs and upgrades of the AppImage and the Arch package. Problems found are fixed and retested, and the messages and help text are improved from their feedback. |
| E03 | P0 | Security and recovery review: executable trust, runtime installs and source builds, archive extraction, mod deployment, network blocking, launcher update authentication, diagnostics redaction and every operation that deletes data. No open critical or high issue, and no open data-loss or core-workflow bug. |
| E04 | P0 | Documentation: installation, runtimes, graphics, mods, saves, troubleshooting, privacy, security reporting and a support matrix built from E02. Current screenshots. |
| E05 | P1 | A two-week candidate period with no new P0 issue. A material fix restarts the affected checks. |

## After 1.0

Prioritized by demand: Flatpak (needs its own review of access to Proton and
the game folder), DEB/RPM packages, controller navigation and Steam Deck,
translations, an online mod catalogue with downloads, mod profile export to a
file, adding runtimes to the Steam library, Discord presence, ReShade, custom
artwork. Windows is not planned.
