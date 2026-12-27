# Pierhead — Roadmap to v1.0

Updated 27 December 2026. Baseline: `v0.12.0`, released 27 December 2026.
The product direction is in [docs/V1-PRODUCT-SPEC.md](docs/V1-PRODUCT-SPEC.md);
what other launchers do, and how they are built, is in
[docs/LAUNCHER-RESEARCH.md](docs/LAUNCHER-RESEARCH.md).

## Product goal

The best launcher for this runtime family on Linux: as easy as Leila and
Americas Launcher are on Windows, more complete than any Linux client, and
better where Linux is better. Choose the game folder,
press Play. Find a mod, press Install.

- **Native first.** Native Linux runtimes are the default where the hardware
  supports them; Proton runtimes are the alternative, not the other way round.
- **No homework.** If the launcher can fetch, choose, repair or prepare
  something, it does so and shows progress. It asks only when the answer is
  the user's to give.
- **Mods from inside the launcher.** Browse, install and update without a web
  browser, an archive or a folder.
- **Fast.** Waiting is either useful work with progress, or a bug.
- **Protections stay, and run by themselves.** Save backups, digest-checked
  downloads, safe extraction, network blocking, separate modded saves.
- Linux x86_64, on five distribution families: Arch, Ubuntu, Fedora, Debian
  and openSUSE Tumbleweed, with their derivatives. Windows is not planned. No
  game files, proprietary assets or runtime artifacts are distributed.

### What changed in this revision

- Native runtimes and a mod browser are part of 1.0 and gate it. The online
  mod catalogue used to be *After 1.0*.
- The runtime list (R05) moves from 0.11 to 0.10: VODKA's repository was blocked
  on 22 December and its developer ended the project on 24 December, yet
  `v0.9.4` went on offering it until `v0.9.5`, because the list is compiled in.
- A question budget (X09) and speed targets (D07) are now requirements.
- DEB and RPM packages, *Add to Steam* and controller navigation move from
  *After 1.0* into 0.12 as P1.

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
- IDs are never reused. X05 and R04 are now part of X10, and R03 of B05.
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
  - `v0.9.4` ([notes](docs/RELEASE-NOTES-v0.9.4.md)): starts without
    `libayatana-appindicator` (F01), Play says when the game keeps network
    access (F02), a failed FSR download no longer fails a VODKA update (F04),
    sessions in named scopes are supervised (F05), native Linux runtimes and
    `.so` mods from a descriptor, and session recovery (X08).
  - `v0.9.5` ([notes](docs/RELEASE-NOTES-v0.9.5.md)): VODKA, whose project
    ended, is no longer offered; an installed copy keeps working (F06).
  - `v0.9.6` ([notes](docs/RELEASE-NOTES-v0.9.6.md)): LarpCity starts again
    with a mod that has a folder of its own.
- **v0.10.0** (25 December 2026, [notes](docs/RELEASE-NOTES-v0.10.0.md)): the
  milestone below, with native play, a setup that does the work, and one-click
  updates of the launcher.
- **v0.11.0** (26 December 2026, [notes](docs/RELEASE-NOTES-v0.11.0.md)): the mod
  browser, one look for all pages, and the name Pierhead.
  - `v0.11.1` ([notes](docs/RELEASE-NOTES-v0.11.1.md)): a calmer launcher (X13),
    removing or deleting runtimes of your own (X14), and mods with their own
    pictures and readable pages (X15).
- **v0.12.0** (27 December 2026, [notes](docs/RELEASE-NOTES-v0.12.0.md)): one page
  for all updates, versions of runtimes to go back to, use with a controller and in
  full screen, and packages for Debian, Ubuntu, Fedora and openSUSE.

## 0.9.x — Fixes

What the 0.9 patch releases left open.

| ID | Priority | Deliverable |
| --- | --- | --- |
| F03 | P1 | **Built; one play session is open.** A real source build of LarpCity, run end to end and played once. The launcher gets the build tools itself, and LarpCity 1.3.1 was built and installed from nothing in 2 minutes. VODKA is dropped from this item, because the project has ended. |

## 0.10 — Native, and nothing to set up

Goal: on a fresh Linux install, choosing the game folder and pressing one
button is enough to play, natively where the graphics card allows it.

**Released** as `v0.10.0` on 25 December 2026. The two sessions of the gate, played
by a person, are still open.

| ID | Priority | Deliverable |
| --- | --- | --- |
| R05 | P0 | **Done** ([how it works](docs/RUNTIME-LIST.md)). The runtime list comes from this repository, so adding, moving or removing a runtime needs no launcher release. An entry is data: it can only use a source kind, digest or signature check and download host the launcher already implements, so a list change cannot add download or build code or a new server. No entry can turn off a check or the safety warning. It also carries the hardware each runtime needs (N03). The launcher fetches it from one HTTPS address compiled into the build, keeps the last valid copy for offline use and falls back to the compiled-in list. A list that fails the schema, or has a newer major schema version, is ignored. |
| R09 | P0 | **Done.** A source that answers *blocked* or *gone* marks its entry **No longer available**, with the reason. An installed copy keeps working and is never removed. The launcher does not look for a mirror. When a project announces a new home itself, the maintainer checks it and changes the list. |
| N01 | P0 | **Done.** Use an existing PengVIn: an installation made by PengVIn's own installer is found and offered in one click, with its saves, without a hand-written `vi-runtime.json`. Its files are not changed. |
| N02 | P0 | **Done.** Install PengVIn from the Runtimes page without a Radicle client, identity or node. The launcher downloads the release source over HTTPS from the project's Radicle seed, checks that the maintainer signed it, and builds it with progress, a time estimate and Cancel. It says beforehand how much disk space and time that takes. The previous version is kept. If the project publishes signed ready-made builds, those are used instead. |
| N03 | P0 | **Done.** The launcher picks the runtime. It recommends one for the graphics card, driver and processor, native first, and says why in one sentence. Every other runtime stays one click away. |
| X10 | P0 | **Done.** Setup does the work. What can live in the user's folder is downloaded and checked by the launcher: `umu-run`, a Proton build known to work with the runtime, a Rust toolchain for source builds. For system packages, one button shows the exact command for the distribution, runs it through the system's password prompt and continues. A list of commands is only the fallback. Absorbs X05 and R04; choosing another Proton stays possible in Settings. |
| X01 | P0 | **Done.** Play shows one state and one main action, taken from the back end: setup missing, blocked (with a button that fixes it), ready, preparing (Cancel), running (Stop), stopping, failed (reason and Retry). No double launch and no stale "ready". |
| X09 | P0 | **Done** for the first run and Play; the two mod journeys reach it with B02 and B05. The question budget of the [product spec](docs/V1-PRODUCT-SPEC.md#3-question-budget) holds: every dialog, checkbox and extra page on the four core journeys is removed, made automatic with an undo, or justified there. The game folder is looked for before the user is asked. |
| N04 | P0 | **Done.** Saves follow the user. Switching between a Proton and a native runtime offers *Continue with your latest saves* in one click, in both directions, with the existing backup and add-only rules. |
| X02 | P0 | **Done.** Quick settings on Play: preset, upscaler, frame generation and network access. They are the Graphics page's settings, not a copy; a changed-from-preset mark, Undo and Reset. Each preset says in plain words who it is for and what it gives up. PengVIn's own settings appear there and on the Graphics page. |
| N05 | P1 | **Done.** Native sessions are not second class: FPS, frame times and how the run ended, taken from what the runtime records. |
| X12 | P0 | **Done, except the name of the repository** ([why](docs/V1-PRODUCT-SPEC.md#10-decisions)). The launcher is renamed **Pierhead**: window, icon, documentation, repository and packages. The data and configuration folders and the application ID keep their names, so an upgrade finds everything, and the new package replaces the old one. The address of the runtime list (R05) keeps answering launchers released before the rename. The maintainer settled on the name on 25 December 2026. |
| D01 | P0 | **Done.** The launcher updates itself in one click, as AppImage and as Arch package, and one command installs or updates it from a terminal. Moved here from 0.12, so that 0.10 is the last version anybody has to fetch by hand. The release's checksum list is signed with a key that is not on GitHub, and nothing without that signature is installed. The new AppImage has to start once before it takes the old one's place, and the old one is kept. A setting installs new versions by itself; it is off by default. |
| X11 | P1 | **Done.** Shaders are prepared before the first play and after an update, with progress on Play, where the runtime has a command for it: VIctory Bogdy, and PengVIn, which does it in its own start. LarpCity has none. |

Gate: on a machine or container that never had the launcher, on Arch and on
Ubuntu, a new user gets from the first window to a running game without a
terminal, once with PengVIn on AMD and once with a Proton runtime; the
question budget is counted during that session; a returning user presses Play
once; a launcher killed during a session finds it again (X08).

## 0.11 — Mod browser and one look

Goal: finding, adding, updating and removing a mod takes one click each, and
the whole launcher looks like one product. The visual system comes first, so
the browser is built with it once.

**Released** as `v0.11.0` on 26 December 2026. The gate's sessions, played by a
person, and R06 and R07 are still open.

| ID | Priority | Deliverable |
| --- | --- | --- |
| X12 | P0 | **Done, except the name of the repository**; the row is under 0.10. |
| X03 | P0 | **Done.** Visual system: shared tokens (colour, type, spacing, radius, motion) and components for buttons, lists, dialogs, notices, progress, and empty, loading and error states, applied to all seven pages, the first run and every dialog. Of two directions the maintainer chose the one with lists and details, and asked for a more polished finish: every runtime has its own picture. |
| B01 | P0 | **Done** ([how it works](docs/MOD-CATALOGUE.md)). **Browse** on the Mods page: search, categories, sorting, pictures, and a page per mod with its description, licence, source and version. It opens from a local copy at once and refreshes in the background. Two catalogues: aVIary's signed registry for mods on Proton runtimes and the list of PengVIn's community for native mods. aVIary's is checked against its publisher's signature before it is used; nobody signs the other one, and the launcher says so and links the code of every mod. Pictures are fetched, size-limited and stored by the back end; the window itself still loads nothing from the internet. |
| B02 | P0 | **Done** ([how it works](docs/MOD-CATALOGUE.md#what-install-does)). **Install** in one click: downloaded, checked against the SHA-256 in the catalogue, unpacked safely, put where the catalogue says and enabled. The mod's page says that a mod runs code and who publishes it, so pressing Install is the consent; no second dialog. A file without a digest, or on a host the launcher does not know, is not installed from the browser. |
| B03 | P0 | **Done** for mods in the mods folder (209 on 25 December 2026); files next to the game's program, as VISE needs, take new modded wrappers and a test with the game. Only what works is offered. The list is filtered to the selected runtime: `.so` mods on native runtimes, `.asi`, `.dll` and script mods on runtimes that load them. Before installing, the launcher checks for file clashes, declared conflicts, shared hotkeys and a missing loader, and solves what it can. Separate launchers, multiplayer clients and tools are not listed. |
| B04 | P0 | **Done** for loaders in the mods folder, such as ViceHook; VISE as in B03. Dependencies and loaders (VISE and ViceHook are needed by most listed mods) are installed with the mod that needs them, and offered for removal when nothing uses them. |
| B05 | P0 | **Done** for mods from the list ([how it works](docs/MOD-CATALOGUE.md#updates)). Updates: a count on the Mods page, **Update** per mod and **Update all**, the release notes, one step back to the previous version, and a lock to stay on a version. Edited settings files are kept. Consent carries over while the publisher and repository stay the same, and is asked again when they change. Absorbs R03. |
| B06 | P1 | **Done** ([how it works](docs/MOD-CATALOGUE.md#lists-to-share)). Take a mod set to another runtime: mods that exist there are installed for it, and the rest are listed with the reason. |
| B07 | P1 | **Done.** When a modded session crashes, Play names the mods that changed since the last good session and offers *Turn off and retry* and *Play without mods*. |
| B08 | P0 | **Done** ([how it works](docs/MOD-CATALOGUE.md#mods-for-native-linux-runtimes)). Native mods without a ready-made file are built by the launcher, in a sandbox without network access once the sources are fetched. 62 of the 73 mods that can be installed need this. |
| B09 | P1 | **Done** as one line of text ([how it works](docs/MOD-CATALOGUE.md#lists-to-share)). Share a mod set as a file or one line of text: names, versions and digests only. Importing installs what is missing from the catalogue. |
| X04 | P0 | **Done**, except that nobody has used it with a screen reader day to day. Accessibility and layout: everything reachable by keyboard with visible focus, status never by colour alone, WCAG AA contrast, reduced motion respected, no overflow at the minimum window size and at 100–200 % scaling. |
| R06 | P1 | Live telemetry for modded sessions (#10). |
| R07 | P1 | The first modded session reuses the vanilla pipeline caches instead of compiling its own (#13). |

Local archives and folders keep working, for mods that are in no catalogue.
Install rules from a catalogue are data under the same limits as the runtime
list (R05): they can place files inside the launcher's own mod folder, never
elsewhere. aVIary's registry is MIT-licensed.

Gate: an end-to-end session on a native and on a Proton runtime: install a mod
with a dependency, play, update it, go back, remove it, play vanilla; each step
one click. Vanilla saves and the runtime's files are byte-identical
afterwards. A tampered download and a catalogue that fails its schema are
refused.

## 0.12 — Always current, everywhere

Goal: the launcher, runtimes and mods stay current without attention, the
launcher is fast, and it installs cleanly on every supported distribution.

**Released** as `v0.12.0` on 27 December 2026.

| ID | Priority | Deliverable |
| --- | --- | --- |
| X13 | P0 | **Done** in `v0.11.1`. A calmer launcher after the first look at `0.11`: Play has one row of settings, menus are the launcher's own with pictures and explanations, seldom used actions are in one menu per page, and technical details are folded away. |
| X14 | P0 | **Done** in `v0.11.1`. Remove a runtime of your own from the launcher, or delete it with its folder, which goes to the trash. |
| X15 | P0 | **Done** in `v0.11.1`. Mods show their own pictures, also those for native runtimes, and their texts are laid out: paragraphs, keys, notes and what is new. |
| R01 | P0 | **Done** ([how it works](docs/RUNTIME-DESCRIPTORS.md#installed-runtimes)). Versions for installed runtimes: install a chosen release, keep the previous version, switch back to it, and pin a version so Update stops asking. Saves and the Wine prefix are kept across a switch. If the first start after an update fails, Play offers the previous version. |
| R02 | P0 | **Done** ([how it works](docs/ARCHITECTURE.md#updates)). One place for updates: launcher, runtimes and mods in one list with release notes and **Update all**. First run asks once whether to check automatically. |
| D07 | P0 | **Done.** Speed targets, measured by `qa/speed.py` and checked on every release (see the [product spec](docs/V1-PRODUCT-SPEC.md#7-speed)). All are met. Nothing is polled while minimised, unchanged files are not hashed again, and mods are prepared before Play is pressed. |
| D02 | P0 | **Done.** Install, upgrade and uninstall that keep user data, for the AppImage on all five distribution families and the Arch package on Arch. `install.sh` does all three, and `qa/install-check.py` proves it before a release: in a fresh container of Arch, Debian 13, Fedora 45, openSUSE Tumbleweed and Ubuntu 24.04 it updates the version before, presses Play with both and removes the launcher again. |
| D10 | P1 | **Done** ([how to install them](docs/INSTALL.md#deb-and-rpm-packages)). DEB and RPM packages from the release workflow, which the launcher updates by itself, and a `PKGBUILD` ready for the AUR. |
| D09 | P1 | **Done** ([how it works](docs/ARCHITECTURE.md#shortcuts-and-a-second-launcher)). Start a runtime from the desktop menu or from Steam. It uses the same launch checks as Play and is removed cleanly. |
| D11 | P1 | **Done.** Every page can be used with a controller, which the layout check proves control by control. On a handheld or a TV, Pierhead fills the screen with larger text, by itself in Steam's gaming mode. |
| X06 | P1 | **Done.** After-play summary on Play: duration, how it ended, average FPS and 1 % low with their source, and a link to the full report in Diagnostics. |
| D03 | P1 | **Done** ([how a release is made](docs/RELEASE-SECURITY.md#making-a-release)). Release automation: source and checksum pinning, also of the tools an AppImage is made with, tag and changelog checks, installation tests on seven distributions and attestations in one workflow, and one script each to prepare and to publish. |
| D04 | P1 | **Done.** Hardware recommendation checked on AMD, NVIDIA and Intel graphics: 17 common computers are simulated in the tests, among them the ones with two graphics chips. Real NVIDIA and Intel computers follow in the community testing (E02). |
| D08 | P1 | **Done** ([how it works](docs/ARCHITECTURE.md#save-recovery)). Named save backups, and an optional backup after each session. |
| X07 | P1 | **Done** ([how to translate](docs/TRANSLATING.md)). Every text of the launcher is in one file, and a translation is another one beside it. No language is shipped yet; they come from the community. |
| R08 | P2 | **Done.** A runtime in a folder its wrapper cannot start says so on its card and on Play, with the folder that works, before Play is pressed. |

Gate: a runtime update and its rollback, and no update with the setting off; package
tests on the five distribution families; the speed targets met.

## 1.0 — Stable Linux release

Goal: confirm what is built, not add to it. 1.0 is reached when someone who has
never used a terminal can play natively, with mods, on Linux. Stable refers to
Pierhead's workflows, not to the runtimes it starts.

| ID | Priority | Deliverable |
| --- | --- | --- |
| E01 | P0 | Feature freeze and a release candidate from the release workflow. The end-to-end session on the candidate, an upgrade from every published dataset, a launcher crash with a running game, an interrupted restore and a full disk during a restore, all on disposable data. |
| E02 | P0 | Community testing by at least five people other than the maintainer, covering all five supported distribution families (Arch, Ubuntu, Fedora, Debian, openSUSE Tumbleweed), native and Proton runtimes, modded and vanilla, AMD and NVIDIA, Wayland and X11, KDE and GNOME (not every combination). Fresh installs and upgrades of the AppImage and the Arch package. Problems found are fixed and retested, and the messages and help text are improved from their feedback. |
| E03 | P0 | Security and recovery review: executable trust, runtime installs, signature checks and source builds, the runtime list and mod catalogues, archive extraction, mod deployment on native and Proton runtimes, network blocking, launcher update authentication, diagnostics redaction and every operation that deletes data. No open critical or high issue, and no open data-loss or core-workflow bug. |
| E04 | P0 | Documentation: installation, runtimes, graphics, mods, saves, troubleshooting, privacy, security reporting and a support matrix built from E02. Current screenshots. |
| E05 | P1 | A two-week candidate period with no new P0 issue. A material fix restarts the affected checks. |

## After 1.0

Prioritized by demand: Flatpak (needs its own review of access to Proton and
the game folder), translations, more mod sources, links that open a mod in the
launcher, publishing mods from the launcher, ReShade, Discord presence, custom
artwork. Windows and multiplayer are not planned.
