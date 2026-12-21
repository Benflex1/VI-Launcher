# VI Launcher — v1.0 product specification

Updated 21 December 2026. Baseline: `v0.9.3`. The milestones and IDs are in
the [roadmap](../ROADMAP.md).

## 1. Direction

VI Launcher is the easiest, most polished Linux launcher for independently
obtained compatibility runtimes. A user chooses the game folder, picks or
installs a runtime, accepts the recommended settings and plays. Mods are
import → enable → Play.

The engineering foundations exist: installations, digest-checked installs and
source builds, transactional mod deployment, save backups, data migration,
telemetry and attested releases. What 1.0 still needs is mostly product: one
consistent look, a Play page that always says what happens next, easy updates
and rollbacks, a launcher that keeps itself current, and evidence from users
other than the maintainer.

The product stays Linux x86_64, MPL-2.0, privacy-first and free of game files,
proprietary assets and runtime artifacts. It is supported on five Linux
distribution families: Arch, Ubuntu, Fedora, Debian and openSUSE Tumbleweed,
with their derivatives (for example CachyOS, Linux Mint). Windows is not
planned.

### Who it is for

| User | What they need |
| --- | --- |
| New Linux player | From the game folder to a running session without a guide or a terminal. |
| Returning player | Play the last setup at once; see updates without being interrupted. |
| Enthusiast | Try other runtime versions and settings, compare sessions, and go back. |
| Mod user | Add mods, understand what code consent means, switch back to vanilla, keep saves safe. |
| Contributor or tester | Clear support boundaries and privacy-safe diagnostics to report problems. |

Success is measured by the workflows these users finish without help, not by
the number of pages, options or runtimes.

## 2. Principles

These were settled during 0.9 and stay fixed through 1.0.

- **Trust is given once and stays with the user.** Installing or importing a
  runtime shows one safety warning. Play asks again (*Accept & Play*) only when
  a trusted executable or wrapper has changed. There is no extra "accept this
  build" step and no review process for community runtimes.
- **Checks run without the user managing them.** Downloads must match the
  digest the source records or publishes. Mod code needs consent bound to the
  exact mod version and installation. Saves are backed up before modded
  sessions and restores. Archives are extracted safely. The game plays without
  network unless the user allows it.
- **Never fail silently.** A failed mod preparation never falls back to
  vanilla. A missing safety tool (bubblewrap) is reported. Every failed action
  points to the page that fixes it.
- **Few pages, deep features.** Play, Graphics, Runtimes, Mods, Saves,
  Diagnostics and Settings. A feature is not removed to save a tab. Advanced
  options sit behind progressive disclosure.
- **Nothing leaves the computer unasked.** No analytics. Update checks and
  runtime list fetches are opt-in or on request, and the launcher never
  updates itself unless the user turns that on. Diagnostic reports are redacted
  and shared only by the user.
- **Light process.** Automated tests plus one practical end-to-end session per
  milestone; community testing before 1.0. No per-case evidence records.

## 3. Where `v0.9.3` stands

| Area | Today | Gap to 1.0 | Roadmap |
| --- | --- | --- | --- |
| First run | One screen: choose the game folder; a runtime beside it is found, imported and selected with the hardware recommendation. | Missing requirements show up late, on Play. | X05 |
| Play | Play and Stop, runtime switch, mods switch, preflight, live telemetry. | No single state model with one main action; graphics need a page change. A launcher that crashes or is closed during a session forgets the game, so Play offers a second launch. | X01, X02, X08 |
| Graphics | Runtime-declared options, presets, environment variables, network access; saved at once. | No quick access from Play; no visible difference from the preset. | X02 |
| Runtimes | One-click install of VODKA, LarpCity and VIctory Bogdy; source builds of VODKA and LarpCity; import; relocate; delete. Native Linux runtimes are in review (#30). | Newest release only: no version choice, rollback, pin or update notice. The runtime list is compiled in, so a project that moves needs a launcher release. | R01, R02, R05 |
| Mods | Library, automatic Default profile, consent, conflicts, load order, profile transfer; modded Play on `cnf-v124-amd@3`, LarpCity and VODKA. | No updates view; no telemetry in modded sessions (#10); first modded session compiles its own caches (#13). | R03, R06, R07 |
| Saves | Profiles, automatic snapshots, restore with a "Before restore" backup, additive migration and import from a folder or file, disk usage. | No names on backups; no backup after play. | D08 |
| Diagnostics | Live graphs, session timelines, FPS, 1 % and 0.1 % lows, frame-time percentiles, session comparison, redacted report. | The results are not shown after play; they have to be looked up. | X06 |
| Look and feel | Consistent identity, but each page builds its own states. | One visual system, accessibility and scaling checks. | X03, X04 |
| Proton | Found under the usual Steam folders; otherwise set by hand in `host.json`. | More locations and a choice in Settings. | R04 |
| Updates | The launcher reports a newer release; it never installs one. | Optional AppImage self-update (off by default), verified, with rollback. | D01 |
| Platform | AppImage and Arch package, tested on Arch; the launcher exits at start without `libayatana-appindicator` (#16). | Tests and install instructions for five distribution families; community testing. | F01, D02, E02 |
| Supervision | Memory watchdog, scope limits and graceful Stop for wrappers that run the game in a `run-*.scope`. | Wrappers that name their scope differently (CNF stable-3) run without a watchdog and are stopped by signal (#30). | F05 |

## 4. Core journeys

**First run.** Choose the game folder → the launcher finds or offers a runtime
→ missing requirements are listed as required or optional, each with an
install hint → the recommended graphics are applied → Play. Nothing else has
to be decided now.

**Daily play.** The launcher opens on the last runtime and settings. If a
session from an earlier launcher start is still running, Play opens on
**Running** with Stop (X08). Play shows one state and one main action:

| State | Main action | Also shown |
| --- | --- | --- |
| Setup missing | Choose the game folder or a runtime | What is missing |
| Blocked | Button to the fix | The reason, in one sentence |
| Ready | Play | Quick settings, mods switch, last session |
| Preparing | Cancel | Progress (first-time setup, mod deployment) |
| Running | Stop | Live FPS and time played |
| Stopping | — | Progress |
| Failed | Retry | The reason and a link to the session log |

The state comes from the back end; the page never shows "ready" while a
session is starting, and a second Play cannot start a second session. Quick
settings (preset, upscaler, frame generation, network access) change the same
settings as the Graphics page.

**Runtime update and rollback.** A runtime card shows a newer release and its
notes. Update keeps the previous version; switching back is one action; a pin
stops the prompts for that runtime. Saves and the Wine prefix are kept.
Installs keep their digest checks and the single safety warning. The list of
installable runtimes comes from the project repository, so a runtime that is
added, moves or disappears reaches users without a launcher release. A list
entry can only use a source kind and digest check the launcher already
implements.

**Mods.** Choose an archive or folder → allow its code in the preview → it is
enabled in the Default profile → Play. The updates view replaces a mod with a
newer archive and asks for consent again when it contains code. On runtimes
that cannot load mods, the page says the library is organize-only and why.

**Saves.** Every backup shows its time, runtime, vanilla or modded owner and
an optional name. Restoring takes a backup first. Saves move between runtimes
only additively, as today.

**After play.** Play shows how long the session ran, how it ended, average FPS
and 1 % low with where they came from, and a link to the full report. Numbers
the runtime did not report are shown as unavailable, never estimated.

## 5. Look and feel

- **Direction.** A restrained dark interface with strong type, clear hierarchy
  and crisp controls, keeping the launcher's identity. Two directions are drawn
  for Play, Runtimes and Mods with the same content and states, and the
  maintainer picks one before X03 is built.
- **System.** Tokens for surfaces, text, accent, borders, state colours, type,
  spacing, radius, elevation and motion. Shared components for cards, buttons,
  dialogs, badges, selects, segmented choices, notices, progress, and empty,
  loading and error states. Pages use the components instead of their own
  markup.
- **Motion.** Short and tied to a state change, about 120–240 ms. Nothing
  animates while the launcher is idle. Reduced motion is respected.
- **Cost.** No large blurred or transparent surfaces where WebKitGTK renders
  them slowly; opaque fallbacks instead. The launcher must not use more CPU or
  memory while idle or minimised than `v0.9.3`, measured with the script
  described under the 0.10 gate before 0.10 starts.
- **Accessibility.** Keyboard operation with visible focus, WCAG AA contrast,
  status never by colour alone, native file pickers, no overflow at the
  minimum window size and at 100–200 % scaling on KDE and GNOME.

## 6. Performance numbers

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

## 7. Ideas taken from other launchers

On 13 December 2026 an outside review looked at six other launchers for this
runtime family (Leila, Ignition, AmericasLauncher, Classy, ViceLauncher and
SixLauncher). Their code was not run and the review was not repeated for this
document, so only the ideas are kept here, not claims about how well those
launchers work. No code or assets are copied; the GPL-licensed projects are
used for ideas only.

| Idea | Roadmap |
| --- | --- |
| A Play banner whose headline and main action follow the session state | X01 |
| A compact settings summary that expands into an editor on Play | X02 |
| Consistent materials, control feedback and section resets | X03 |
| A guided first run with clear dependency notices | X05 |
| Session reports with headline numbers and a frame-time graph | X06 |
| Version pinning, visible release notes and backups around updates | R01, R02 |
| An installed and updates view for mods with an obvious vanilla switch | R03 |
| Proton discovery in more locations | R04 |
| Named saves, desktop shortcuts | D08, D09 |
| Controller navigation, Steam integration, appearance choices, ReShade | After 1.0 |

What is deliberately not taken: hardware fit scores presented as predictions,
GPU support decided by matching model names, antivirus verdicts presented as
proof of safety, and custom GPU rendering for the interface.

## 8. Not in 1.0

Windows, Flatpak, DEB/RPM packages, an online mod catalogue with downloads,
controller and Steam Deck support, translations, Steam library integration,
Discord presence and ReShade. The roadmap's *After 1.0* section orders them.

## 9. Decisions

Settled by the maintainer on 17 December 2026:

- Windows is not planned.
- The runtime list comes from the repository (R05), so runtimes change without
  a launcher release.
- Launcher self-update (D01) is a setting, off by default.
- 1.0 supports five distribution families: Arch, Ubuntu, Fedora, Debian and
  openSUSE Tumbleweed, with their derivatives.

Still open:

- **Which of the two visual directions to build**, decided at the start of
  X03.
- **How a self-update is authenticated (D01)**, decided before 0.12 starts.
  The recommendation is a signature over `SHA256SUMS` made in the release
  workflow with a dedicated release key, using a small, widely used format
  such as minisign, with the public key compiled into the launcher. It works
  offline and needs no outside trust root. Verifying GitHub's
  build-provenance attestations inside the launcher would need a Sigstore
  client and network access to its transparency log; attestations stay for
  manual verification with `gh attestation verify`. A lost or leaked key
  needs a launcher release that ships the new public key, so the key is kept
  only as a repository secret.
- **What happens if E02 finds fewer than five outside testers**, or none on a
  distribution family. Either 1.0 waits, or that family is listed as
  "maintainer tested" in the support matrix and 1.0 ships. Decided when the
  release candidate is cut.
- **Whether native Linux runtimes (#30) are part of 1.0.** The supervision
  fix in #30 is (F05). If the native runtime and `.so` mod support is kept,
  it is covered by E03's review of mod deployment like every other mod
  path.
