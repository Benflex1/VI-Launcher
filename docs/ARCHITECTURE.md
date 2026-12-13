# Architecture

The React webview renders a versioned capability descriptor and invokes typed Tauri commands. Rust owns runtime discovery, validation, coordination, processes, backup and restore, recording metadata, history and upstream access. The app registers no shell, HTTP, filesystem or opener plugins. The production webview CSP limits loads to bundled assets and Tauri IPC.

## CNF v1.1.7-amd

The pinned adapter uses the frozen v1.1.7-amd + PR #595 executable, reviewed wrappers and cache slot. Play checks the frozen FidelityFX SDK in its wrapper. The launcher checks the same SDK pins before exposing or starting Record. The launcher disables the wrapper watchdog in GUI-owned sessions, verifies the direct scoped child of the foreground script, and applies the agreed pressure policy itself. The F8 recording toggle leaves F9 available for the performance overlay. Positive retained-mip budget overrides are excluded from CNF adapters. See the [runtime integration checklist](RUNTIME-INTEGRATION.md) for the agreed thresholds and remaining real-runtime checks.

## v0.3 additions

Runtime discovery lists regular fork and staging directories under the known CNF roots, including larp-amd, independently of the trusted registry. A discovered item cannot supply arguments, executable or trust. Reviewed optional task recipes carry a wrapper, exact hash, fixed arguments and an audit reference. The synthetic runtime exercises benchmark and shader jobs. The registered real adapters expose no benchmark or shader-preparation recipes.

An activation now requires an exact source commit and independent review reference in the bundled adapter in addition to its prior executable, wrapper and cache checks. A PE header and hash remain inspection facts. See [the real-runtime checklist](RUNTIME-INTEGRATION.md) for shared lock ordering and watchdog ownership.

## v0.4 additions

Pre-launch checks only read host state: `/proc/bus/input/devices` for gamepad buttons, `/proc/meminfo`, the AMD device's VRAM counters (lowest of three readings) and the adapter's cache tree, whose walk is cached for five minutes. Missing game files disable Play; the other checks only warn.

Gameplay sessions can hold two host settings outside the sandbox: `kde-inhibit --screenSaver --power` (or `systemd-inhibit` without KDE, whose idle inhibitors PowerDevil ignores) and `powerprofilesctl launch --profile performance`. Each tool runs `vi-launcher --hold <launcher pid>` as its child, which waits on a pidfd and exits with the launcher, so a crash releases the hold. Holds lead their own process group and receive SIGTERM when the session ends. Benchmarks, shader preparation and synthetic sessions take no holds. Desktop notifications use `busctl` with fixed arguments and are skipped while the launcher window has focus.

Disk usage scans never follow symbolic links and count hard links once. The games directory is view-only; folders are labelled from adapter paths, fixed launcher dependencies and `~/Games/...` references in the installed reviewed wrappers. Deleting a backup or a downloaded update first renames it to a hidden trash name under the operation lock; leftovers are removed at startup. Session logs exclude per-frame present timing and expire with the session history.

## Runtime adapters

Reviewed descriptors are under `src-tauri/adapters/` and registered in `adapters::roster`. Each adapter supplies a stable ID, provenance, reviewed launcher and executable SHA-256 pins, fixed save/cache paths, approved wrapper arguments, settings allowlists, and optional recording and capture capabilities. To qualify a new port, review the wrapper and its mounts, pin the wrapper and executable, and register the descriptor. The frontend consumes the same contract. An update workspace cannot register a new trusted adapter.

Import first looks for `vi-runtime.json` in the selected folder. Without one, the launcher resolves each bundled descriptor's wrapper and executable from that folder and up to four parent folders, registers the nearest matching installation root and selects the runtime. Detection reads file names only: it never executes or accepts bytes, and the reviewed pins still decide whether the build is launchable. Unsupported layouts require a descriptor. Developer research folders and the source download/build pipeline are available only in development mode (`VI_LAUNCHER_DEV=1` or the synthetic runtime).

The CNF v1.1.7-amd adapter forwards only parameters the pinned wrapper copies into the game sandbox. It includes display and frame-rate options, Series X/S profiles, FSR quality combinations, FSR or experimental MVFG in 2× modes, the optional streaming limit, sparse buffers, alias pools and the dark-scene fix. Engine-only settings such as HDR, input prompts and alternate upscalers are absent from the host controls until an audited wrapper forwards them. CNF’s F10 menu remains available in runtime. Recording uses the dedicated CNF wrapper and its own save copy. Archive flags only change the app’s library index. The Hardware RT adapter selects the consolidated VIctory build through the shared wrapper and uses its isolated save profile. Historical descriptors are unregistered.

## Coordination and processes

The GUI takes a kernel flock in the session runtime directory (`XDG_RUNTIME_DIR`, conventionally `/run/user/<uid>`) before gameplay, a recording or capture session, a save mutation, or the download, build, validation, activation and rollback steps. A session without that directory falls back to `$XDG_DATA_HOME/vi-launcher/run`, a directory only the user can create, so Standard execution still has a coordination lock. A new launcher also locks `/run/user/<uid>` when it exists, the stable `$TMPDIR/vi-launcher-<uid>` fallback and `$XDG_DATA_HOME/vi-launcher/coordination`, so older releases that know only one of the legacy paths contend instead of bypassing exclusion. Every coordination directory must be an owned real directory that is not writable by another user or group. The predictable `$TMPDIR` fallback is the only directory that is skipped when another user pre-created it or it is unsafe, so it cannot be used to prevent launching; an unsafe session or logind directory, and real contention, still fail closed. A process started with a deliberately different, non-standard `XDG_RUNTIME_DIR` remains outside this shared protocol. Terminal workflows take the same primary lock with `flock` and retain it until their foreground process ends. The launcher also probes the existing CNF and VIctory wrapper locks and retains the other family’s lock for gameplay. Both legacy locks remain held during pre-session save preparation. Save and update mutations retain both family locks. A process scan detects active runtimes and benchmarks at entry. The names come from each descriptor’s `conflictProcesses`/`gameProcess`, and a match only counts when the process working directory, executable or an absolute argument is below a configured runtime root, installation root or game directory. Processes that ignore all these locks remain outside the race-free protocol.

The game launches using a private copy of exact reviewed wrapper bytes and a minimal host environment. The wrappers own network isolation, read-only game mounts, device exposure and systemd memory limits. The pinned install tree remains trusted infrastructure. Wrapper or executable changes require fresh review.

Each owned child starts in its own process group on a dedicated launcher thread. This thread stays alive until supervision finishes because Linux delivers Bubblewrap’s parent-death signal when the creating thread exits, including when a request worker retires. After the wrapper joins its user scope, the launcher confirms the owned child’s cgroup membership. Stop sends SIGTERM to the game through an identity-safe pidfd when the game is visible in the verified scope. It falls back to SIGTERM for the scope or, during startup, the owned process group. Escalation starts after ten seconds for adapters with the CNF watchdog and eight seconds for other adapters. A startup child that has yet to enter a scope receives process-group SIGKILL. The launcher retains leases while the owned scope drains. Normal window close is blocked during supervision and exclusive operations. External sessions are never signaled. After a forced launcher exit, a new launcher detects external contention through the locks and process scan. Supervision and the GUI watchdog belong to the original launcher process and cannot resume on restart. Game-level save and quit behavior remains runtime-dependent.

Session logs are drained through bounded readers. Present rates use explicit real/generated tags. Scope RAM and memory-pressure events use cgroup v2; AMD VRAM and GTT values are device-wide. The diagnostics graphs scroll over 30 seconds. The 1% and 0.1% lows use the mean of the slowest corresponding real-frame intervals in a bounded 2,048-sample window, with minimum sample counts of 100 and 1,000. The live hitch total counts observed real-frame intervals of at least 50 ms across the session. Exit explanations use observed cgroup OOM events, signals or recognizable runtime messages. A missing counter or unclear exit remains unknown. Exported session reports include typed metadata and omit raw logs, local runtime paths and save contents. Benchmark import reads Victory and CNF reports. Comparisons require matching suite, workload, backend, pacing, profile, FPS source, binary and cache, plus comparable measurement windows.

The launcher and CNF sidecar use the same raw streams. CNF `larp_bench::present` intervals are real frames unless a line explicitly classifies the present. The five-second `larp_gpu::host` meter provides real FPS, mean frame time and CPU preparation when present intervals are absent. Session FPS from the periodic meter averages eligible report windows and excludes reports with fewer than 500 draws when that counter is available. The one-minute `larp_gpu::shadow` reports supply texture heap, retained mip and descriptor counts. Missing measurements stay empty. The frozen Play wrapper emits the periodic meter; individual hitch and percentile measurements require a wrapper that publishes present timing, such as the frozen Record wrapper. The GUI reads the existing child stream and neither starts the standalone sidecar nor changes the watchdog.

Live peak RAM uses the largest observed scope value, including kernel `memory.peak` when available. VRAM and GTT peaks are sampled once per second. The launcher keeps the latest 1,440 five-second resource samples and 240 observed hitches per session. Swap deltas accumulate between persisted samples. A hitch is timestamped when the launcher reads its frame interval. Its nearest resource sample must be within five seconds to populate the correlation readout. Correlation is based on sampling time. Traces are written atomically when the supervised process exits and expire with the 50-entry session history.

Standalone v1.1.8-stream telemetry is available through read-only enumeration of each descriptor’s `telemetryRoot` and `telemetryPrefix`. The launcher bounds and validates CSV and version-1 JSON reads, ignores paths declared inside reports, and recognizes a pair by its shared filename. The live preview polls the selected CSV every five seconds until the report arrives. Completed pairs enter the launcher's history only on request. Sidecars provide aggregate hitch counts and resource samples. Launcher-owned present timing supplies individual hitch timestamps.

The v0.3.4 packaged mock app was profiled for eight seconds idle on Diagnostics and eight seconds monitoring the synthetic runtime under software-rendered Xvfb. Launcher and WebKit together averaged 0.37% and 5.05% of one CPU core, with 214.3 MiB and 215.8 MiB proportional set size. The launcher process alone used 0.00% and 1.72% of one core. The synthetic runtime worker was excluded. The stopped session wrote 2,601 bytes for three samples and 11 hitches. Selecting a hitch displayed the nearest resource sample and surrounding graphs.

## Save recovery

App data lives under `${XDG_DATA_HOME:-~/.local/share}/vi-launcher`. The mock app uses the sibling `vi-launcher-mock` directory. Before seeding, it checks that the resolved directory does not overlap the runtime or real app data and that the existing mock tree contains only directories and single-link regular files. Backups and reports use private permissions.

Play, recording and capture automatically snapshot an existing profile before launch. The launcher reuses an intact byte-identical pre-session snapshot. The launcher backs up regular files and directories only. New snapshots include a deterministic checksum over names, types and bytes. Restore checks profile identity and snapshot integrity, stages the replacement beside the live profile, and creates a pre-restore snapshot. Linux `renameat2(RENAME_EXCHANGE)` swaps the directories atomically using opened directory file descriptors. A symlink, corrupt snapshot, active session or unsupported atomic exchange fails before the replacement. Older backups still use their original file-count and size checks.

## Persistent data migrations

Before reading preferences, history, the registry or host configuration, the engine validates the whole document set and applies a versioned migration. `data-version.json` records the dataset schema; the documents also carry their own versions. A migration takes a private `migrations.lock`, validates every document, copies original bytes into `migrations/from-<old>-to-<new>-<timestamp>/`, writes a `pending.json` journal, replaces documents atomically and writes the dataset marker last. A later start recovers an interrupted run from the journal before retrying. Unsupported newer schemas and malformed documents abort without changing files; there is no reset-to-defaults path. The full inventory, version rules and rollback procedure are in [DATA-MIGRATION.md](DATA-MIGRATION.md).

## Update lifecycle

1. **Check** reads commits and releases from fixed HTTPS repositories. CNF tracks `linux-test`; VIctory tracks its default branch.
2. **Download** saves a commit archive and records its SHA-256 in app-private storage.
3. **Build offline** extracts source in Bubblewrap and cross-compiles it with the existing cargo-xwin, DXC, pinned Rust toolchain and read-only dependency and SDK caches. It uses a fresh source, Cargo-home and target tree with no host home, game files, GPU devices or network. A bounded user scope and timeout limit the build. Missing dependencies or submodules fail the build and produce a local build log. Real cross-builds were left unrun during mock verification.
4. **Validate** checks the candidate’s x64 PE header and SHA-256 without executing it. Static validation does not establish provenance or runtime compatibility.
5. **Approve and activate** repeats validation and requires the explicit approval dialog. Rust activates only an installed adapter with the exact executable hash, an exact source commit and independent review record, and a currently verified launcher and cache contract. An unmatched candidate stays staged until an audited adapter and installation are reviewed separately. Activation records the previous selection atomically, and rollback re-verifies the previous installation. The existing runtime trees are not replaced.

All reconstructed update stages, including approval and rollback, can be exercised with the synthetic upstream. The game retains its offline sandbox during any future real play.

## Runtime contract (v0.7 C01)

`contract.rs` derives, without persisting anything, the facts lifecycle and mod
management may rely on: a stable `InstallationId` per installation, the
`ContractSource` (reviewed, imported, user-supplied or managed — assigned by
the launcher, never by a manifest), declared `RuntimeCapabilities`, and a
`PathPolicy` that classifies runtime-relative paths as protected, runtime
state or unclaimed. `LifecyclePolicy::CURRENT` is a compiled-in switch that
keeps managed installation, managed activation/rollback and the native launch
path disabled; with it off, a prepared native install never bypasses the
reviewed-wrapper checks. The design and the shared mod-management interfaces
are in [RUNTIME-LIFECYCLE-DESIGN.md](RUNTIME-LIFECYCLE-DESIGN.md) and
[RUNTIME-MOD-CONTRACT.md](RUNTIME-MOD-CONTRACT.md).

## Installations and the managed store (v0.7 C02a–C05)

**Identity and selection.**
- `registry.rs` keeps the launcher state in one document, `state.json`:
  preferences, the active installation per runtime and one record per
  installation (`installations.rs`), keyed by `InstallationId`. Every change
  is one atomic write, so a runtime import needs no journal.
- Discovery seeds new records with the derived identifier. After that the
  record is authoritative. It holds per-installation settings, executable
  acceptance, owned save backups and relocation history.
- Discovery searches the configured runtime folders and the folders of
  existing records, so an imported folder stays known without changing
  `host.json`.
- Relocation is an explicit user action. A copy never inherits an identity.

**Shared foundation.** Mod management uses the same primitives:
- `archive.rs`: bounded extraction that rejects links and collisions;
- `staging.rs`: unique staging directories, free-space checks and
  `RENAME_NOREPLACE` commits;
- `transaction.rs`: a filesystem journal recovered at startup;
- `cancel.rs`.

**Mod management** (`mods/`, design in `docs/MOD-MANAGEMENT-DESIGN.md`):
- `library.rs`: content-addressed, read-only mod versions under
  `<data>/mods/library`, imported only after a preview;
- `profiles.rs`: `mod-profiles.json`, keyed by installation ID;
- `plan.rs`: conflicts, dependencies, compatibility and load order;
- `consent.rs`: code consent bound to the exact version's digest;
- `deploy.rs`: transactional deployment generations under
  `<data>/mods/deploy` on the shared journal, never in runtime or game files;
- `service.rs` and `commands.rs`: the Mods page IPC. Every change holds the
  operation lease and is refused during a session. `ModEvents` subscribes to
  installation changes; nothing transfers between installations.
- Availability comes only from the shared `ModSupport`. No runtime has it
  today, so deployment and modded launch are refused and vanilla play never
  reads mod state.

**Managed store** (`managed.rs`):
- Install, repair and removal are transactions.
- Launcher records live in `managed-records/`, outside runtime files.
- Persistent state lives in `runtime-state/<installation-id>/`, so a repair
  replaces a whole generation without touching saves.
- Everything stays behind `LifecyclePolicy`.

**Descriptor validation.** `descriptor_check.rs` backs
`--validate-descriptor`; see [RUNTIME-DESCRIPTORS.md](RUNTIME-DESCRIPTORS.md).

## Launcher update notifications

`launcher_update.rs` is notification only. It reads the public release list of
the official repository (`api.github.com/repos/Benflex1/VI-Launcher/releases`)
through the same `curl` boundary as upstream browsing, parses SemVer 2.0 tags
(pre-releases rank below their release; build metadata is ignored) and offers the
newest release the selected channel allows: *stable* sees final releases only,
*pre-release* sees both. Every link shown or opened is rebuilt from a validated
tag and file name; URLs inside the API response are ignored, and `open_release_link`
accepts only links under `https://github.com/Benflex1/VI-Launcher/releases/`. The
webview's content security policy still allows no network access of its own.

State lives in `launcher-update.json` (automatic checks off by default, channel,
last result, dismissed and snoozed versions). It is disposable and deliberately
outside the migration contract: a missing, malformed or newer file restores the
defaults and can never stop startup. Automatic checks run at most once a day, back
off six hours after a failure, never run during a session and never run in
synthetic mode. A failed check keeps the last good result and shows one readable
reason. Nothing is downloaded, installed or executed by the launcher.
