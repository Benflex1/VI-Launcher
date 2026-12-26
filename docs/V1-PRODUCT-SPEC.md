# Pierhead — v1.0 product specification

Updated 25 December 2026. Baseline: `v0.9.4`. The milestones and IDs are in
the [roadmap](../ROADMAP.md); the comparison with other launchers is in
[LAUNCHER-RESEARCH.md](LAUNCHER-RESEARCH.md).

## 1. Direction

Pierhead is the best launcher for this runtime family on Linux. It is as
easy as the leading Windows launchers: choose the game folder, press Play; find
a mod, press Install. It is better where Linux is better: native runtimes,
isolation, and saves that are never mixed up.

The foundations exist: installations, digest-checked installs and source
builds, native runtimes and `.so` mods from a descriptor, transactional mod
deployment, save backups, session recovery, telemetry and attested releases.
What is missing is that the launcher still leaves too much to the user: getting
PengVIn, getting Proton and `umu-run`, finding mods in a web browser, moving
saves by hand, and answering questions it could answer itself.

The product stays Linux x86_64, MPL-2.0, privacy-first and free of game files,
proprietary assets and runtime artifacts. It is supported on five Linux
distribution families: Arch, Ubuntu, Fedora, Debian and openSUSE Tumbleweed,
with their derivatives (for example CachyOS, Linux Mint). Windows is not
planned.

### Who it is for

| User | What they need |
| --- | --- |
| New Linux player | From the game folder to a running session without a guide, a terminal or a decision they cannot judge. |
| Returning player | Play the last setup at once; see updates without being interrupted. |
| Enthusiast | Try other runtime versions and settings, compare sessions, and go back. |
| Mod user | Find a mod, press Install, play; switch back to vanilla; keep saves safe. |
| Contributor or tester | Clear support boundaries and privacy-safe diagnostics to report problems. |

Success is measured by the workflows these users finish without help, not by
the number of pages, options or runtimes.

## 2. Principles

- **Do it, do not ask.** A step the launcher can do safely is done, with
  progress and an undo. A question is asked only when the answer is a matter of
  trust, taste or data loss.
- **Native first.** Where the hardware supports a native runtime, it is the
  recommendation. Every feature is finished for native and Proton runtimes, or
  the page says what is missing.
- **Trust is given once, where it is decided.** Installing a runtime shows one
  safety warning. Pressing Install on a mod's page is the consent to run that
  mod. Play asks again only when a trusted executable or wrapper has changed.
- **Checks run without the user managing them.** Downloads must match the
  digest the source records or publishes. Saves are backed up before modded
  sessions and restores. Archives are extracted safely. The game plays without
  network unless the user allows it.
- **Never fail silently, never fail without a way on.** A failed mod
  preparation never falls back to vanilla by itself. Every failed action has a
  button that fixes it or goes back.
- **Few pages, deep features.** Play, Graphics, Runtimes, Mods, Saves,
  Diagnostics and Settings. Advanced options sit behind progressive disclosure.
- **Nothing leaves the computer unasked.** No analytics. First run asks once
  whether to check for updates. Opening the mod browser is a request for its
  catalogue; the launcher fetches the list and pictures and sends nothing about
  the user. Reports are redacted and shared only by the user.
- **Light process.** Automated tests plus one practical end-to-end session per
  milestone; community testing before 1.0. No per-case evidence records.

## 3. Question budget

The four core journeys, counted in decisions: a click, a dialog or a trip to
another program that the user has to get right. X09 holds the launcher to the
last column, and the end-to-end session of each milestone counts them.

| Journey | `v0.9.4` | 1.0 |
| --- | --- | --- |
| **First run to a running game** | Choose the game folder; pick a runtime; confirm the warning; install `umu-run` and Proton by hand if they are missing; go to Play; Play. For PengVIn: set up Radicle, build it, write a descriptor, then import. | **3:** confirm the game folder that was found (or choose it), confirm the recommended runtime and its warning, Play |
| **Play again** | Play | **1:** Play |
| **Add a mod** | Find it on the web, pick the right file, download it, choose the archive, tick *Let this mod run code*, Install; do the same for its loader | **1:** Install |
| **Update mods** | Notice it yourself, download, import, *Use this version*, allow its code again; for each mod | **1:** Update all |

Whether to check for updates is a checkbox on the same first-run screen, not a
step. A system password prompt comes on top, once, and only when system
packages are missing.

What is still asked on these journeys, and why (X09):

| Question | Why it stays |
| --- | --- |
| *I trust it, install* on the first-run screen, with the whole warning | Trust: the runtime runs with the user's permissions and nobody reviewed it. The question is open from the start, so there is no click before it. |
| Which copy of the game, or where it is | Asked only when the launcher finds several or none. One copy is used at once: the folder is only remembered, and *Choose another folder* is beside it. |
| **Continue to Play** on the first-run screen | Only when everything was there from the start. Otherwise the user would never see the screen and the update checkbox on it. After any decision, the screen goes to Play by itself. |
| **Accept & Play** | Trust: the files of a runtime changed since it was trusted, other than through the launcher. |
| *Continue with your latest saves* on Play | An offer, not a step: Play works without it. |
| *Let this mod run code* for an archive from disk | Trust: nobody but the user knows where it came from. Install from the mod browser replaces it for listed mods (B02); archives keep it (section 10). |
| Allowing the code of a new mod version from disk | The same, for the new files (B05 for listed mods). |
| *Import existing setup* | Copies data of an earlier installation. Only shown when there is some. |

## 4. Where `v0.9.4` stands

| Area | Today | Gap to 1.0 | Roadmap |
| --- | --- | --- | --- |
| First run | One screen: the game is found, a runtime beside it is imported, otherwise the one for this computer is offered with its warning, and then comes Play. | — | — |
| Native runtimes | An existing PengVIn is found and used in one click, or built from its signed source; `.so` mods and state per mod profile. | Build tools are the user's job. | X10 |
| Play | Play and Stop, runtime switch, mods switch, preflight, live telemetry, session recovery; one state with one main action; quick settings; shaders prepared before the first start, with progress, where the runtime can. | — | — |
| Runtimes | One-click install of LarpCity and VIctory Bogdy; VODKA ended on 24 December; source builds; import; relocate; delete. | The list is compiled in, so a project that ended stays offered. Newest release only: no version choice, rollback, pin or update notice. | F06, R05, R09, R01, R02 |
| Mods | Library, profiles, consent, conflicts, load order, sharing a set of mods and taking it to another runtime; modded Play on `cnf-v124-amd@3`, LarpCity, VODKA and native runtimes that declare it; a browser with one-click install and updates for mods that live in the mods folder, and for native mods, which are built where needed. | Mods that need files next to the game's program. | B03, R06, R07 |
| Saves | Profiles, automatic snapshots before and, when chosen, after each session, backups with names, restore with a "Before restore" backup, additive import and migration, disk usage; changing runtime offers the latest saves. | Nothing. | D08 |
| Diagnostics | Live graphs, timelines, FPS, 1 % and 0.1 % lows, percentiles, session comparison, redacted report. Play sums up the last session and opens its report. | Nothing. | X06 |
| Look and feel | One visual system on every page; layout, contrast, keyboard access and what a screen reader gets are checked in CI. | — | — |
| Updates | One page lists new versions of the launcher, runtimes and mods, with *Update all* and an optional daily check. | Nothing. | R02 |
| Platform | AppImage and packages for Arch, Debian, Ubuntu, Fedora and openSUSE, checked on these families before a release. Runtimes start from the desktop menu and from Steam. Every page works with a controller, in full screen on a handheld. | Community testing. | E02 |

## 5. Core journeys

**First run.** The launcher looks for the game folder in the usual places and
offers what it found. It names one runtime for this computer, with the reason:
PengVIn on AMD RDNA 2 or newer with AVX2, a Proton runtime otherwise. NVIDIA
moves to native as soon as a PengVIn release supports it; that is a change in
the runtime list, not in the launcher. The safety warning is on the same
screen. The launcher then fetches everything, shows one progress bar with the
current step, and ends on Play. A source build says how long it will take; the
user can play a Proton runtime meanwhile.

**Daily play.** The launcher opens on the last runtime and settings. Play shows
one state and one main action:

| State | Main action | Also shown |
| --- | --- | --- |
| Setup missing | Set up | What will be fetched |
| Blocked | Button that fixes it | The reason, in one sentence |
| Ready | Play | Quick settings, mods switch, last session |
| Preparing | Cancel | Progress (first-time setup, shaders, mods) |
| Running | Stop | Live FPS and time played |
| Stopping | — | Progress |
| Failed | Retry, or what went back to working last time | The reason and a link to the session log |

The state comes from the back end; the page never shows "ready" while a session
is starting, and a second Play cannot start a second session.

**Changing runtime.** Choosing another runtime offers *Continue with your
latest saves*, from Proton to native and back. The target is backed up first
and nothing in it is replaced. If the target has progress of its own that would
stop loading, the button shows both sides first.

**Finding a mod.** Mods opens on what is installed, with **Browse** beside it.
The list shows what works on the selected runtime. A mod's page has its
pictures, description, publisher and licence, what else it needs, and one
button. After Install the button says *Installed · on*, and Play
loads the mod.

**Updating.** One list holds updates for the launcher, runtimes and mods, with
release notes. *Update all* does them in order, never during a session. Each
can be taken back one step. If a runtime does not start after its update, Play
offers the previous version.

**When it goes wrong.** After a crash with mods, Play names the mods that
changed since the last good session and offers to turn them off or to play
without mods. A project that disappeared is marked *No longer available*; what
is installed keeps working.

**After play.** Play shows how long the session ran, how it ended, average FPS
and 1 % low with where they came from, and a link to the full report. Numbers
the runtime did not report are shown as unavailable, never estimated.

## 6. Look and feel

- **Direction.** Polished, modern and premium. Every runtime has its own place in
  an invented beach city in Florida at sunset, photographic and in motion: a
  strip, a race on the bay, an airboat in the wetlands. Play is that picture, filling the window, with one large
  button; the other pages are a quiet dark sheet lying on it, so that lists and
  numbers are easy to read. One typeface, and one warm accent for what is on or
  comes next. Pages with several things of a kind are a list with details
  beside it.
- **System.** Tokens for surfaces, text, accent, borders, state colours, type,
  spacing, radius, elevation and motion. Shared components for cards, buttons,
  dialogs, badges, selects, segmented choices, notices, progress, and empty,
  loading and error states. Pages use the components instead of their own
  markup.
- **Motion.** Short and tied to a state change, about 120–240 ms. Nothing
  animates while the launcher is idle. Reduced motion is respected.
- **Cost.** No large blurred or transparent surfaces where WebKitGTK renders
  them slowly; opaque fallbacks instead. The limits are in section 7.
- **Accessibility.** Keyboard operation with visible focus, WCAG AA contrast,
  status never by colour alone, native file pickers, no overflow at the
  minimum window size and at 100–200 % scaling on KDE and GNOME.

## 7. Speed

Targets on the reference machine, checked with `qa/speed.py` (D07) before every
release. A target that turns out to be wrong is changed here, in writing. The
baseline is the published `v0.9.4`, measured on 25 December 2026.

| What | Target | `v0.9.4` |
| --- | --- | --- |
| Launcher start to a usable Play page | under 1 second when started before, under 2 seconds after a reboot | 0.70 s; 0.75 s with its files dropped from memory |
| Play pressed to the runtime starting, nothing to prepare | under 1 second | 0.17 s with a 150 MB program |
| Changing page | no visible wait: at most 0.3 seconds | 0.07 to 0.23 s; 0.32 s back to Play |
| Mod browser opens and searches | at once, from the local copy | — |
| Installing a 10 MB mod | download time plus 1 second | — |
| Idle on Play | no animation, no more CPU or memory than `v0.9.4` | 18 % of one core for a drifting background picture, 262 MiB |
| Minimised | no polling, no animation | under 0.1 % of one core |

The script runs the launcher in a virtual X server that renders in software, so
a desktop with a graphics card is faster, and the idle figure is mostly the
drawing a graphics card would do. "Dropped from memory" is the closest it gets
to a reboot without administrator rights: libraries that other programs use
stay loaded. Memory moves with what else is running, 262 to 311 MiB for
`v0.9.4` on the same day, so two builds are compared one right after the other.

After `v0.9.5` the background picture stands still, which takes the idle figure
to 2.5 % of one core. Since X01 the last checks before launch stay for the next
visit instead of arriving after the page, so going back to Play takes 0.08 s.

Since `0.12` the size of a runtime's program does not matter any more: with
600 MB, a start takes 0.8 s instead of 1.05 s. An unchanged mod of 800 MB is read
once when Play is pressed, not four times, and preparing a changed one, 1.6 s,
happens before that. Processors without SHA instructions take about four times
as long to read either.

How: an executable whose identity, size and change time are the same is not
hashed again, also not after the launcher was started again; mods are prepared
when they change, not when Play is pressed; a minimised window has no timer
running; downloads run side by side; long work never blocks a page.

## 8. Performance numbers

- Each session records the runtime and version, GPU, driver, graphics settings,
  resolution, upscaler and frame-generation state.
- Rendered and generated FPS are shown separately only when the runtime reports
  both. Frame-time percentiles and periodic FPS samples are labelled as
  different measurements.
- Comparison is offered between sessions with matching settings; otherwise the
  page says why a comparison is limited.
- The launcher may say a stutter happened at the same time as memory pressure
  or swapping. It does not claim a cause, and it never changes kernel or system
  settings.
- Reports stay on the computer until the user exports one.

## 9. Not in 1.0

Windows, multiplayer, Flatpak, a mod catalogue of our own, publishing mods,
translations beyond what the community sends, ReShade and Discord presence. The
roadmap's *After 1.0* section orders them. What other launchers do and we
deliberately do not is in
[LAUNCHER-RESEARCH.md](LAUNCHER-RESEARCH.md#what-we-do-not-take).

## 10. Decisions

Settled by the maintainer on 17 December 2026:

- Windows is not planned.
- The runtime list comes from the repository (R05).
- Launcher self-update (D01) is a setting, off by default.
- 1.0 supports five distribution families.

Settled on 25 December 2026:

- Native Linux builds are part of 1.0.
- A mod browser is part of 1.0.
- The launcher does the work instead of handing it to the user.
- The mod browser shows no community ratings.
- The launcher is renamed **Pierhead** (X12). Another launcher is called
  VILauncher, and guides already treat the two names as one project. The GitHub
  repository keeps its name for now: 0.10 and older do not follow the redirect
  GitHub answers with after a rename, so their update check would fail and nobody
  using them would hear of the new version. Pierhead asks by the number of the
  repository and is not affected. The address of the runtime list keeps working
  after a rename.
- **The visual direction** (X03) is the one in section 6. It started as the second
  of two drafts, with lists and details; America's Launcher is the reference for
  how finished it should look, not a template.
- **Native runtimes get every mod on PengVIn's list** (B01, B08), although the list
  no longer carries its maintainer's signature. The launcher says that nobody
  signed or reviewed them and asks the user to check a mod before installing it.
  It reads the list where the community keeps it, in one repository on a forge the
  launcher uses for nothing else (approved on 25 December 2026, after a look at
  what is in it). Files from other projects of that forge are not fetched.
- **The runtime list only chooses among servers built into the launcher** (R05). A
  new server takes a release, so an edit of the list cannot send users to a
  stranger's download.
- **Set up may turn on Ubuntu's own AppArmor profile for bubblewrap** (X10), with
  the user's password. Without it no container starts on Ubuntu 24.04.
- **Mod consent moves to the Install button** (B02, B05). Today it is given
  separately for each exact version on each installation. From the browser,
  Install is the consent, and it stays valid for updates from the same
  publisher and repository whose digest matches the catalogue. The risk: an
  author who turns malicious, or whose account is taken over, reaches users
  through an update without a new question. The catalogue's review, one-step
  rollback and the update lock soften that; they do not remove it. Archives
  from disk keep today's rule.

Proposed in this revision, and settled when it is merged:

- **Self-update is authenticated by a signature** (D01), whose signature
  check cannot be turned off. The public key is compiled into the launcher; the
  private key stays with the owner and signs on their computer, so that access
  to the repository is not enough to ship an update. A lost or leaked key needs
  a release that ships a new one.

Still open:

- **What happens if E02 finds fewer than five outside testers**, or none on a
  distribution family. Either 1.0 waits, or that family is listed as
  "maintainer tested" in the support matrix. Decided when the release candidate
  is cut.
