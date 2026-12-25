# What the best launchers do, and what we take from it

Checked on 25 December 2026 from project pages, repositories, release files and
public feeds. No other launcher was installed or run, so this says what they
offer, not how well it works. It feeds the [roadmap](../ROADMAP.md) and the
[product spec](V1-PRODUCT-SPEC.md).

## The leaders of this runtime family

Downloads are the sum over each project's five most recent releases, which
cover different time spans, so read them as an order of magnitude.

| Launcher | Stars | Downloads | Built with | What makes it good | Linux |
| --- | --- | --- | --- | --- | --- |
| **Leila** (tshadofr) | 832 | 266,000 | Tauri, Rust, TypeScript | One file, three steps: open, add the game folder, Launch. Suggests a preset for the PC; each preset says who it is for and what it gives up; Undo | No |
| **Americas Launcher** (isaac-btw) | 3,764 | 201,000 | C#, .NET 8, WPF | The hub: many runtimes, Quick Play on the first page, fetches its own build tools, self-update switch, 16 languages, mods from PortWatch with a preview before install | A separate repository, marked "work in progress" |
| **VILauncher** (dazacode) | 1,173 | 73,000 | Tauri 2, Rust, React | Session reports, one-step rollback, known-problem fixes, 12 languages, server browser | AppImage, DEB, RPM; its mod loader is Windows-only; no self-update |
| **ViceLauncher** (LuckyHead11) | 410 | 9,500 | Rust, C# and WPF; Python and GTK 4 on Linux | The most complete Linux client: 36 runtimes, mods with tester verdicts, version pinning, named saves, "launch without mods" | AppImage (updates itself), DEB, RPM, Steam Deck layout, controller |
| **Launcher do Rafa** (RParagon) | 850 | 3,200 | C#, .NET, Avalonia | Always fetches the newest version, says when a project is gone | One file; supports PengVIn, which its author says was built but not yet played |

Two mod managers matter as much as the launchers:

| Mod manager | Built with | What makes it good | Linux |
| --- | --- | --- | --- |
| **aVIary** (11,900 downloads) | Tauri 2, Rust, React | "No folders, no READMEs, no DLLs to understand." A reviewed, signed list; mod lists shared as one line of text; older versions selectable | No |
| **Palm** (3,100 downloads) | Tauri, Rust | Checks a mod before installing it: file clashes, double loading, missing loader, shared hotkeys; one-click updates that keep edited settings and can be undone; copies a mod set to another runtime | No |

**PengVIn's own launcher** (Rust, Linux) is both a rival and a dependency: it
has settings, a mod browser, Steam shortcuts and updates that restore the
previous version, but it starts only PengVIn, and installing it needs a
Radicle client, an identity, a running node and a build from source.

### Linux is open

PortWatch lists 52 launchers and mod tools, 51 of them on GitHub. 42 of those
still answered, and **six had a Linux file**: ViceLauncher, Launcher do Rafa,
VIctory Launcher, lyox-launcher, Lucid and VI Launcher. The two launchers with
the most downloads have no finished Linux version. SixLauncher, once the usual
advice for Linux, is gone. ViceLauncher is the one to beat.

## What this means for us

1. **Copy Leila's three steps.** The most downloaded launcher is not the one
   with the most features. It is the one that asks for a folder and starts.
2. **Native is the Linux advantage.** PengVIn is Linux-only and leads the
   community ranking (34.3 FPS on average, score 96.9 on 20 December; reported
   by players, not measured under equal conditions). The hard part is
   installing it. Taking that away is worth more than any setting.
3. **A mod browser is standard.** Americas, ViceLauncher, PengVIn, aVIary and
   Palm have one. Matching it is needed; separate modded saves, clean removal
   and no file juggling is where we can be better.
4. **Fetch it, do not list it.** The leaders download build tools, loaders and
   missing libraries. A list of missing packages is the fallback.
5. **Say it in plain words.** Leila's presets state what they cost. That is
   more useful than twenty options.
6. **AppImage first.** It is the most downloaded Linux file of both rivals that
   publish several (ViceLauncher 2.6.3: 872 AppImage, 96 RPM, 84 DEB;
   VILauncher 2.5.5: 340, 252, 153). Self-update matters there most.
7. **Upstreams disappear.** VODKA's repository was blocked (HTTP 451) on
   22 December 2026, and two days later its developer ended the project. A
   compiled-in runtime list turns that into a broken button until the next
   release.
8. **The stack is right.** Leila, VILauncher, aVIary and Palm use Tauri and
   Rust as we do. Nothing here is a reason to rewrite.

## Mod catalogues we could read

| Source | Contents | Strong at | Weak at |
| --- | --- | --- | --- |
| **aVIary registry** (MIT) | 412 mods and frameworks in a signed index, updated daily | Every file has a SHA-256; 407 entries say which file goes where; dependencies, conflicts and hotkeys are declared; changes are reviewed before they are listed | Windows mods only (`.asi`, `.dll`, scripts); a small project; 21 files are hosted outside GitHub |
| **PengVIn catalogue** (`catalog.json` on the project's `mods` branch) | 36 native `.so` mods in the 19 December copy | Made for the native runtime; declares dependencies; pinned SHA-256 for ready-made files | Only 3 of 36 were ready-made; the rest are built on the user's computer and need Rust |
| **PortWatch** (`/data/mods.json`) | 378 mods, 319 with a release | The only source with "did it work?" answers per runtime (251 mods have at least one) | No file names, digests or install rules; no published terms or API promise |

So: aVIary's registry for Proton runtimes and PengVIn's catalogue for native
ones. (On 25 December 2026 PengVIn's `mods` branch was gone from Radicle and no
longer among the refs its maintainer signs.) PortWatch is not used: its ratings are not needed, and its feed has no
terms.

## Beyond this family

A short look at general launchers, for patterns only.

| Launcher | Built with | Worth copying |
| --- | --- | --- |
| **Prism Launcher** | C++, Qt 6 | A per-mod update lock and a release-channel filter |
| **Modrinth App**, **Gale** | Tauri, Rust | A mod is installed with its dependencies; profiles shared as a code or file |
| **Heroic** | TypeScript, Electron | Proton builds downloaded in the app; full-screen controller mode |
| **umu-launcher** | Python | Fetches the Steam runtime, and a Proton build when none is set |
| **Nexus Mods App** | C# | A warning: ended in January 2026 because one team could not keep two mod managers going |

## What we do not take

- **Following a blocked project to a mirror or a private backup.** Some
  launchers do this. Ours says the project is no longer available and leaves
  installed copies alone.
- **Multiplayer and server browsers.** The game plays without network by
  default, and that stays.
- **Trainers installed by default**, public leaderboards, fit scores shown as
  predictions, remote control by AI agents, seasonal decorations and custom
  GPU-drawn interfaces.

## Sources

Family: the GitHub pages, releases and project files of the launchers named
above; the aVIary registry's README, `builds.json` and published index;
PengVIn 0.3.1's README, `mods/mods.md` and installer; the PortWatch mods page
and feed; launcher comparisons on togame.io, neoncache.net and makezaa.com; the
runtime ranking on gtaviinsider.com.

General: the GitHub pages of the projects; the Prism 12.0.0 release notes;
Modrinth's developer documentation; Gale's wiki; GamingOnLinux on Heroic 2.21
and 3.0. The Nexus announcement itself could not be opened; its reason is taken
from search extracts of it.
