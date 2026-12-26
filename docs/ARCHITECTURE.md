# Architecture

The React webview renders a versioned capability descriptor and invokes typed Tauri commands. Rust owns runtime discovery, validation, coordination, processes, backup and restore, mod management, recording metadata and history. The app registers no shell, HTTP, filesystem or opener plugins. The production webview CSP limits loads to bundled assets and Tauri IPC.

## CNF v1.1.7-amd

The pinned adapter uses the frozen v1.1.7-amd + PR #595 executable, reviewed wrappers and cache slot. Play checks the frozen FidelityFX SDK in its wrapper. The launcher checks the same SDK pins before exposing or starting Record. The launcher disables the wrapper watchdog in GUI-owned sessions, verifies the direct scoped child of the foreground script, and applies the agreed pressure policy itself. The F8 recording toggle leaves F9 available for the performance overlay. Positive retained-mip budget overrides are excluded from CNF adapters. See the [runtime integration checklist](RUNTIME-INTEGRATION.md) for the agreed thresholds and remaining real-runtime checks.

## v0.3 additions

Runtime discovery lists regular fork and staging directories under the known CNF roots, including larp-amd, independently of the trusted registry. A discovered item cannot supply arguments, executable or trust. Reviewed optional task recipes carry a wrapper, exact hash, fixed arguments and an audit reference. The synthetic runtime exercises benchmark and shader jobs. The registered real adapters expose no benchmark or shader-preparation recipes.

## v0.4 additions

Pre-launch checks only read host state: `/proc/bus/input/devices` for gamepad buttons, `/proc/meminfo`, the graphics memory (lowest of three readings of the AMD driver's counters, or of `nvidia-smi` with NVIDIA's driver; Intel's does not tell) and the adapter's cache tree, whose walk is cached for five minutes. Missing game files disable Play; the other checks only warn.

Gameplay sessions can hold two host settings outside the sandbox: `kde-inhibit --screenSaver --power` (or `systemd-inhibit` without KDE, whose idle inhibitors PowerDevil ignores) and `powerprofilesctl launch --profile performance`. Each tool runs `pierhead --hold <launcher pid>` as its child, which waits on a pidfd and exits with the launcher, so a crash releases the hold. Holds lead their own process group and receive SIGTERM when the session ends. Benchmarks, shader preparation and synthetic sessions take no holds. Desktop notifications use `busctl` with fixed arguments and are skipped while the launcher window has focus.

Disk usage scans never follow symbolic links and count hard links once. The games directory is view-only; folders are labelled from adapter paths, fixed launcher dependencies and `~/Games/...` references in the installed reviewed wrappers. Deleting a backup first renames it to a hidden trash name under the operation lock; leftovers are removed at startup. Session logs exclude per-frame present timing and expire with the session history.

## Runtime adapters

Reviewed descriptors are under `src-tauri/adapters/` and registered in `adapters::roster`. Each adapter supplies a stable ID, provenance, reviewed launcher and executable SHA-256 pins, fixed save/cache paths, approved wrapper arguments, settings allowlists, and optional recording and capture capabilities. To qualify a new port, review the wrapper and its mounts, pin the wrapper and executable, and register the descriptor. The frontend consumes the same contract. An update workspace cannot register a new trusted adapter.

Import first looks for `vi-runtime.json` in the selected folder. Without one, the launcher resolves each bundled descriptor's wrapper and executable from that folder and up to four parent folders, registers the nearest matching installation root and selects the runtime. Detection reads file names only: it never executes or accepts bytes, and the reviewed pins still decide whether the build is launchable. The search for the game on the first run (`game_folder.rs`) reads folder names on local disks only, each disk in its own thread, and gives up after six seconds whatever a disk does. First run imports only a layout that matches a bundled descriptor, never a `vi-runtime.json` found beside the game. Unsupported layouts require a descriptor. Research benchmarks are available only in development mode (`VI_LAUNCHER_DEV=1` or the synthetic runtime).

The CNF v1.1.7-amd adapter forwards only parameters the pinned wrapper copies into the game sandbox. It includes display and frame-rate options, Series X/S profiles, FSR quality combinations, FSR or experimental MVFG in 2× modes, the optional streaming limit, sparse buffers, alias pools and the dark-scene fix. Engine-only settings such as HDR, input prompts and alternate upscalers are absent from the host controls until an audited wrapper forwards them. CNF’s F10 menu remains available in runtime. Recording uses the dedicated CNF wrapper and its own save copy. Archive flags only change the app’s library index. The Hardware RT adapter selects the consolidated VIctory build through the shared wrapper and uses its isolated save profile. Historical descriptors are unregistered.

## Coordination and processes

The GUI takes a kernel flock in the session runtime directory (`XDG_RUNTIME_DIR`, conventionally `/run/user/<uid>`) before gameplay, a recording or capture session, a save mutation or a mod change. A session without that directory falls back to `$XDG_DATA_HOME/vi-launcher/run`, a directory only the user can create, so every launch still has a coordination lock. The launcher also locks `$XDG_DATA_HOME/vi-launcher/coordination`, so two launchers whose environments resolve different session directories still contend. Every coordination directory must be an owned real directory that is not writable by another user or group; an unsafe directory and real contention fail closed. A process started with a deliberately different, non-standard `XDG_RUNTIME_DIR` remains outside this shared protocol. Terminal workflows take the same primary lock with `flock` and retain it until their foreground process ends. The launcher also takes the CNF and VIctory wrapper locks in the session directory, so a terminal session of either family excludes a launcher session. A process scan detects active runtimes and benchmarks at entry. The names come from each descriptor’s `conflictProcesses`/`gameProcess`, and a match only counts when the process working directory, executable or an absolute argument is below a configured runtime root, installation root or game directory. Processes that ignore all these locks remain outside the race-free protocol.

The game launches using a private copy of exact reviewed wrapper bytes and a minimal host environment. The wrappers own network isolation, read-only game mounts, device exposure and systemd memory limits. The pinned install tree remains trusted infrastructure. Wrapper or executable changes require fresh review.

Each owned child starts in its own process group on a dedicated launcher thread. This thread stays alive until supervision finishes because Linux delivers Bubblewrap’s parent-death signal when the creating thread exits, including when a request worker retires. After the wrapper joins its user scope, the launcher confirms the owned child’s cgroup membership. The scope is the transient one that holds the session leader (a wrapper that `exec`s into `systemd-run --scope`) or a direct child in the leader's process group (a wrapper that stays outside, as the CNF stable-4 launcher does to judge each run). Its name is the wrapper's choice: `run-<id>.scope` from a plain `systemd-run --scope`, or one named with `--unit`, such as the CNF launchers' `cnf-<id>-<time>-<pid>.scope`. When the scope has been killed and a wrapper that stayed outside it still has not exited three grace periods after Stop, its process group gets SIGKILL. Stop sends SIGTERM to the game through an identity-safe pidfd when the game is visible in the verified scope. It falls back to SIGTERM for the scope or, during startup, the owned process group. Escalation starts after ten seconds for adapters with the CNF watchdog and eight seconds for other adapters. A startup child that has yet to enter a scope receives process-group SIGKILL. The launcher retains leases while the owned scope drains. Normal window close is blocked during supervision and exclusive operations. External sessions are never signaled. After a forced launcher exit, a new launcher detects external contention through the locks and process scan. Supervision and the GUI watchdog belong to the original launcher process and cannot resume on restart. Game-level save and quit behavior remains runtime-dependent.

Session logs are drained through bounded readers. Present rates use explicit real/generated tags. Scope RAM and memory-pressure events use cgroup v2; AMD VRAM and GTT values are device-wide. The diagnostics graphs scroll over 30 seconds. The 1% and 0.1% lows use the mean of the slowest corresponding real-frame intervals in a bounded 2,048-sample window, with minimum sample counts of 100 and 1,000. The live hitch total counts observed real-frame intervals of at least 50 ms across the session. Exit explanations use observed cgroup OOM events, signals or recognizable runtime messages. A missing counter or unclear exit remains unknown. Exported session reports include typed metadata and omit raw logs, local runtime paths and save contents. Benchmark import reads Victory and CNF reports. Comparisons require matching suite, workload, backend, pacing, profile, FPS source, binary and cache, plus comparable measurement windows.

The launcher and CNF sidecar use the same raw streams. CNF `larp_bench::present` intervals are real frames unless a line explicitly classifies the present. The five-second `larp_gpu::host` meter provides real FPS, mean frame time and CPU preparation when present intervals are absent. Session FPS from the periodic meter averages eligible report windows and excludes reports with fewer than 500 draws when that counter is available. The one-minute `larp_gpu::shadow` reports supply texture heap, retained mip and descriptor counts. Missing measurements stay empty. The frozen Play wrapper emits the periodic meter; individual hitch and percentile measurements require a wrapper that publishes present timing, such as the frozen Record wrapper. The GUI reads the existing child stream and neither starts the standalone sidecar nor changes the watchdog.

Live peak RAM uses the largest observed scope value, including kernel `memory.peak` when available. VRAM and GTT peaks are sampled once per second. The launcher keeps the latest 1,440 five-second resource samples and 240 observed hitches per session. Swap deltas accumulate between persisted samples. A hitch is timestamped when the launcher reads its frame interval. Its nearest resource sample must be within five seconds to populate the correlation readout. Correlation is based on sampling time. Traces are written atomically when the supervised process exits and expire with the 50-entry session history.

PengVIn's output has its own parser, `pengvin-v1` (`pengvin_log.rs`). PengVIn prints a line every 500 real frames, or every five seconds with frame generation; real FPS is the difference between two of them, so the first number needs two. The session average counts only reports with at least 500 draws a frame, like the CNF meter, because menus and loading screens draw far less. Until the first picture, Play shows the shader progress PengVIn prints. At the end PengVIn names its run record, which decides between *Completed*, *Stopped* and *Failed* and gives the reason, except that Stop stays *Stopped* and an observed cgroup OOM event is named first. Lows and hitches need the time of every frame. PengVIn keeps those for the last minute only when asked, which Diagnostic Play does for that session; the capture is read once, after the game has ended. Only files that this session's output names are read, with size limits and without following links. Anything unexpected in a line or file leaves the number empty.

Standalone v1.1.8-stream telemetry is available through read-only enumeration of each descriptor’s `telemetryRoot` and `telemetryPrefix`. The launcher bounds and validates CSV and version-1 JSON reads, ignores paths declared inside reports, and recognizes a pair by its shared filename. The live preview polls the selected CSV every five seconds until the report arrives. Completed pairs enter the launcher's history only on request. Sidecars provide aggregate hitch counts and resource samples. Launcher-owned present timing supplies individual hitch timestamps.

The v0.3.4 packaged mock app was profiled for eight seconds idle on Diagnostics and eight seconds monitoring the synthetic runtime under software-rendered Xvfb. Launcher and WebKit together averaged 0.37% and 5.05% of one CPU core, with 214.3 MiB and 215.8 MiB proportional set size. The launcher process alone used 0.00% and 1.72% of one core. The synthetic runtime worker was excluded. The stopped session wrote 2,601 bytes for three samples and 11 hitches. Selecting a hitch displayed the nearest resource sample and surrounding graphs.

## Save recovery

App data lives under `${XDG_DATA_HOME:-~/.local/share}/vi-launcher`. The mock app uses the sibling `vi-launcher-mock` directory. Before seeding, it checks that the resolved directory does not overlap the runtime or real app data and that the existing mock tree contains only directories and single-link regular files. Backups and reports use private permissions.

Play, recording and capture automatically snapshot an existing profile before launch. The launcher reuses an intact byte-identical pre-session snapshot. The launcher backs up regular files and directories only. New snapshots include a deterministic checksum over names, types and bytes. Restore checks profile identity and snapshot integrity, stages the replacement beside the live profile, and creates a pre-restore snapshot. Linux `renameat2(RENAME_EXCHANGE)` swaps the directories atomically using opened directory file descriptors. A symlink, corrupt snapshot, active session or unsupported atomic exchange fails before the replacement. Older backups still use their original file-count and size checks.

A backup after each session is optional and off by default (`after.rs`). When the session ends, one thread takes the operation lease and makes the backup; the next Play and every other operation wait for it instead of finding the launcher busy. It counts as automatic, like the one before a session: the two are compared with each other, so unchanged saves are kept once, and pruned together. The folder and profile come from the session itself, also when the launcher was restarted while it ran. A failure is shown as a notice and never blocks Play.

A backup can have a name, which is stored in its `metadata.json`. Pruning skips backups with a name; the saves in them and their checksum are not touched.

## Persistent data migrations

Before reading preferences, history, the registry or host configuration, the engine validates the whole document set and applies a versioned migration. `data-version.json` records the dataset schema; the documents also carry their own versions. A migration takes a private `migrations.lock`, validates every document, copies original bytes into `migrations/from-<old>-to-<new>-<timestamp>/`, writes a `pending.json` journal, replaces documents atomically and writes the dataset marker last. A later start recovers an interrupted run from the journal before retrying. Unsupported newer schemas and malformed documents abort without changing files; there is no reset-to-defaults path. The full inventory, version rules and rollback procedure are in [DATA-MIGRATION.md](DATA-MIGRATION.md).

## Runtime contract

`contract.rs` derives, without persisting anything, the facts mod management
relies on: a stable `InstallationId` per installation, the `ContractSource`
(reviewed, imported or user-supplied, assigned by the launcher and never by a
manifest), declared `RuntimeCapabilities` and a `PathPolicy` that classifies
runtime-relative paths as protected, runtime state or unclaimed. The shared
mod interfaces are in [RUNTIME-MOD-CONTRACT.md](RUNTIME-MOD-CONTRACT.md).

## Installations and state

- `registry.rs` keeps the launcher state in one document, `state.json`:
  preferences, the active installation per runtime and one record per
  installation (`installations.rs`), keyed by `InstallationId`. Every change
  is one atomic write.
- Discovery seeds new records with the derived identifier. After that the
  record is authoritative. It holds per-installation settings, executable
  acceptance, owned save backups and relocation history.
- Discovery searches the configured runtime folders and the folders of
  existing records, so an imported folder stays known without changing
  `host.json`. It passes over what the user removed (`removed` in `state.json`,
  `runtime_remove.rs`).
- Relocation is an explicit user action. A copy never inherits an identity.
  Trust the user gave the new folder (by importing it) moves with it when it
  names the executable there; backups at the new folder refuse the merge.
- An executable that differs from the reviewed pin is confirmed once on Play
  and remembered for that digest. A reviewed runtime's changed wrapper is
  never accepted; a user runtime whose wrapper changed is confirmed again on
  Play.

**Shared foundation.** Mod management uses these primitives:
- `archive.rs`: bounded extraction that rejects links and collisions;
- `staging.rs`: unique staging directories, free-space checks and
  `RENAME_NOREPLACE` commits;
- `transaction.rs`: a filesystem journal recovered at startup;
- `cancel.rs`.

**Mod management** (`mods/`, design in `docs/MOD-MANAGEMENT-DESIGN.md`):
- `library.rs`: content-addressed, read-only mod versions under
  `<data>/mods/library`, installed after a preview that also asks for code
  consent;
- `profiles.rs`: `mod-profiles.json`, keyed by installation ID; a Default
  profile is created on the first install;
- `plan.rs`: conflicts, dependencies, compatibility and load order;
- `consent.rs`: code consent bound to the exact version's digest;
- `deploy.rs`: one transactional deployment per installation under
  `<data>/mods/deploy`, never in runtime or game files. It is rebuilt when the
  active profile changed, 1.5 seconds after the last change (`ahead.rs`), and by
  Play when that has not happened yet or the folder is damaged. Play waits for
  work under way; every other operation stops it, and it is done later;
- `catalogue.rs` and `pictures.rs`: the signed [list of mods](MOD-CATALOGUE.md)
  and small copies of its pictures, in `<data>/mod-catalogue`. They install
  nothing. `community.rs` reads the list for native Linux runtimes into the same
  form;
- `offer.rs` and `package.rs`: what installing a mod from the list does, and the
  package made of the downloaded file. The rest is the way of a mod from disk;
- `native.rs` and `compile.rs`: the package of a native mod, and building one from
  its source in a container;
- `service.rs` and `commands.rs`: the Mods page IPC. Every change holds the
  operation lease and is refused during a session. `ModEvents` subscribes to
  installation changes; nothing transfers between installations.
- Availability comes only from the shared `ModSupport`. Only a runtime with a
  verified contract (today `cnf-v124-amd@3`) can start a modded session; a
  failed preparation stops the launch and never falls back to vanilla.
- Modded saves and caches live in `<data>/mod-state/<installation>/<profile>`.
  The Saves page lists and restores them separately from vanilla saves.

**Descriptor validation.** `descriptor_check.rs` backs
`--validate-descriptor`; see [RUNTIME-DESCRIPTORS.md](RUNTIME-DESCRIPTORS.md).

## Runtime installs

`runtime_list.rs` owns the list of installable projects
([RUNTIME-LIST.md](RUNTIME-LIST.md)): the file format and its checks, the copy
embedded in the build, and the newer copy fetched from the repository. An entry
is data that chooses a `Source` (host and digest check) and a `Kind` (program,
wrapper, build recipe); both are code. `vi-install.json` keeps the entry an
install came from, so an installed copy never depends on the list, and
`consent` refuses an install or update whose project page is not the one the
user saw and trusted.

`runtime_source.rs` asks a project's host about the project itself when it
refuses an install, and remembers *blocked* and *gone* for that project page.

`pengvin.rs` finds an installation made by PengVIn's own installer and writes
the descriptor for it, wrapper included. `Engine::use_pengvin` imports it like a
folder the user chose; `Engine::refresh_pengvin` renews it at start and on
Rescan. Both leave a descriptor with another provenance alone.

`pengvin_build.rs` installs or updates that PengVIn from source, through
PengVIn's own install script and into PengVIn's own folder.
`radicle.rs` finds the newest commit a Radicle project's maintainer signed and
fetches it over HTTPS. It knows nothing about PengVIn.

`runtime_install.rs` installs an entry that is a package. It reads the newest
release from the project's host through `curl` (HTTPS only, redirects included),
takes the asset's name and size from the response and its SHA-256 from GitHub's
record or the project's `SHA256SUMS.txt`, and builds
the download link from the validated repository, tag and file name. The file
is downloaded into `<data>/runtimes/.staging`, must match the digest, and is
unpacked with `archive::extract` under `Policy::RUNTIME`. `place` swaps it in
as `app/` and writes `vi-launch.sh`, `vi-runtime.json` and `vi-install.json`;
`state/` is untouched. `Engine::install_runtime` then imports the folder under
the operation lease like a user import. One install runs at a time; the
download does not hold the engine lock.

`runtime_kept.rs` does the exchange inside `place`. It keeps the replaced package
in `previous/` and puts everything back when a step fails or the launcher dies in
between. `runtime_versions.rs` lists what a project publishes and remembers, in
`runtime-versions.json`, which runtimes stay on their version and what the last
change replaced. `Engine::exchange_version` goes back, for a PengVIn by its
`current` link, and decides about trust; `Engine::way_out` decides whether Play
offers it after a failed start.

## What Play shows

`play_state.rs` turns what the engine knows into one state, and `session_status`,
which the page polls, carries it. The page only draws it. What keeps a runtime
from starting (`Engine::obstacle`) is looked at again after 15 seconds or after
anything the page changes; an executable is hashed for this only when its
identity, size or times changed. Right before a start it is always hashed again.

`known.rs` remembers those digests, also those of prepared mods, and keeps them
in `known-digests.json` for the next start of the launcher. The file only saves
time: without it, or when anything about a file differs, the file is read. What a
session runs is always read in full right before it.

A start holds the engine lock until its session exists. `Starting` is therefore
kept outside: it refuses a second start at once, says how far the first one is,
and carries the cancel token that `Active::spawn` checks until the wrapper runs.
A session counts as *preparing* until its game shows itself: by its process, its
frame rate, or after a minute without either.

## Saves that follow the user

`migration::latest` answers which vanilla profile holds the most recent
progress and whether an additive copy brings it into the selected runtime's
profile. `Player` and `SettingsProfileSettings` do not count: the game writes
them at every start, so a runtime that was only tried would otherwise look like
the latest. Play asks when it opens, after a runtime change and after a session.
The click is the ordinary `migrate_saves`, which plans again, backs up first and
only adds. When the container with the latest save has a higher version in the
target, the answer says `review` and Play opens the comparison on the Saves page
instead.

## Shortcuts and a second launcher

`shortcuts.rs` writes entries for the desktop menu and `steam.rs` those for
Steam. Both run `pierhead --play <runtime ID>`, which does nothing by itself: the
back end remembers the ID, the page takes it (`asked_runtime`), selects the
runtime and presses its own Play button. So a shortcut passes every check that a
click does. A launcher that was started this way closes its window after a
session with the outcome Completed (`Leave`).

One launcher runs at a time. Another one that is started connects to
`pierhead-<digest of the data folder>.sock` in the user's runtime folder, sends
`show` or `play <ID>` and ends; with `play` it stays until the session is over.
When it is ended before that, the session is stopped. Without an answer while
the instance lock is held, it tries for three seconds and then starts normally,
which reports the lock.

Only entries with `X-Pierhead-Runtime=` are changed or removed. At start, and
after a runtime was removed, entries are rewritten when the program or the name
changed and removed when the runtime is gone; one whose folder is only missing
keeps them. `shortcuts.vdf` is read completely before anything is written: a
file that would not be written back byte for byte is refused, because Steam
replaces one it cannot read with an empty one. Started by Steam, the launcher
starts itself again without Steam's overlay and libraries (`steam::step_out`) and
passes on only its lists of controllers that a game should not read twice.

## Controllers and the full screen

`controller.rs` reads controllers from `/dev/input` itself. WebKitGTK's own
support depends on how a distribution built it, and it does not know which
controllers Steam has replaced with one of its own; Steam says so in the variables
that `session::steam_input` reads. The devices are open only while the window has
the focus, so nothing is read during a game, and without input the thread sleeps.
It sends what was pressed (`controller` events: directions, select, back, the page
before and after, Play) and repeats a direction that is held.

`src/lib/controller.ts` decides where that leads. `aim` looks for the nearest
control in a direction, first within what scrolls around the one with the focus,
then on the rest of the page, and leaves the page for the rail or the window's
buttons only at its edge. It moves the focus of the browser and clicks, so every
page works without knowing about it; lists and menus get the keys they know. While
a controller is used, `data-pad` on the document shows the focus and hides the
pointer; the mouse or a key ends that. The layout check presses all four
directions on every control of every page and fails when one is out of reach.

`screen.rs` has the full screen: the zoom gives a page about as much room as a
window of 1060 × 660 on any screen. `Preferences::full_screen` is empty until the
user chooses; then Steam's gaming mode decides (`SteamGamepadUI`, or gamescope as
the desktop).

## Source layout

`main.rs` holds the shared types, startup and command registration;
`engine.rs` the engine; `commands/` the Tauri commands grouped by page
(setup, play, runtimes, saves, diagnostics, updates; mod commands are in
`mods/commands.rs`); `tests.rs` the engine tests.

## Updates

`commands/updates.rs` answers one question for the Updates page and the daily
check: what is newer. `check_updates` asks at the same time

- GitHub for the releases of Pierhead (`launcher_update.rs`);
- the project of each installed runtime for its versions (`runtime_versions.rs`),
  after it fetched a newer runtime list. The answers are kept in
  `runtime-versions.json`, at most ten versions of each with their notes, and
  belong to one project and one installed version: after any change there is
  nothing newer until the next check. A runtime the user keeps on its version is
  not asked about, and a pre-release is never offered;
- the publishers of the mods Play loads for their lists (`mods/catalogue.rs`).

A server that does not answer within its time limit keeps what was known about it
and is named on the page. A daily check does only what the user agreed to:
`autoCheck` is about Pierhead, `everything` adds the others. The window asks once an
hour whether it is due and the back end decides, so a launcher that stays open for
days still looks.

In the window, `useUpdates` (`components/updates.tsx`) puts the three lists
together, from what is stored and without network. **Update all** uses the same
installs as the Runtimes and Mods pages, one after the other: runtimes, mods, and
Pierhead last because it restarts. One that fails does not stop the others, but
then Pierhead does not restart by itself, so that the message can be read. What
asks the user something first (a project that moved, missing packages, a mod whose
update is not [plain](MOD-CATALOGUE.md#updates)) stays in the list with its reason.

### New versions of Pierhead

`launcher_update.rs` looks for a new version. It reads the public release list of
the official repository, by its number so that a new name does not matter
(`api.github.com/repositories/1490209194/releases`),
through the fixed `curl` boundary, parses SemVer 2.0 tags
(pre-releases rank below their release; build metadata is ignored) and offers the
newest release the selected channel allows: *stable* sees final releases only,
*pre-release* sees both. Every link shown or opened is rebuilt from a validated
tag and file name; URLs inside the API response are ignored, and `open_release_link`
accepts only links under `https://github.com/Benflex1/VI-Launcher/releases/`. The
webview's content security policy still allows no network access of its own.

State lives in `launcher-update.json` (automatic checks off by default, what they
include, channel, last result, dismissed and snoozed versions). It is disposable and deliberately
outside the migration contract: a missing, malformed or newer file restores the
defaults and can never stop startup. Automatic checks run at most once a day, back
off six hours after a failure, never run during a session and never run in
synthetic mode. A failed check keeps the last good result and shows one readable
reason. Looking for a version downloads and installs nothing.

`launcher_install.rs` installs one when the user clicks **Update and restart**, and
an AppImage also by itself once the user chose that. It accepts only a file that the
release's `SHA256SUMS` names, and that list only with the signature of the key in
`packaging/release-key.pem`. An AppImage is replaced where it is after the new one
said its version, and the old one is kept in the data folder. A package goes to
the manager that installed it (pacman, apt, dnf or zypper) through `pkexec`; asking
who owns the running program decides which one that is. Any other installation gets
the command for a terminal.
