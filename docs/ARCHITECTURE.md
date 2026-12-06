# Architecture

The React webview renders a versioned capability descriptor and invokes typed Tauri commands. Rust owns runtime discovery, validation, coordination, processes, backup and restore, recording metadata, history and upstream access. The app registers no shell, HTTP, filesystem or opener plugins. The production webview CSP limits loads to bundled assets and Tauri IPC.

## CNF v1.1.7-amd

The pinned adapter uses the frozen v1.1.7-amd + PR #595 executable, reviewed wrappers and cache slot. Play checks the frozen FidelityFX SDK in its wrapper. The launcher checks the same SDK pins before exposing or starting Record. The launcher disables the wrapper watchdog in GUI-owned sessions, verifies the direct scoped child of the foreground script, and applies the agreed pressure policy itself. The F8 recording toggle leaves F9 available for the performance overlay. Positive retained-mip budget overrides are excluded from CNF adapters. See the [runtime integration checklist](RUNTIME-INTEGRATION.md) for the agreed thresholds and remaining real-runtime checks.

## v0.3 additions

Runtime discovery lists regular fork and staging directories under the known CNF roots, including larp-amd, independently of the bundled trusted registry. A discovered item cannot supply arguments, executable or trust. Reviewed optional task recipes carry a wrapper, exact hash, fixed arguments and an audit reference. The synthetic runtime exercises benchmark and shader jobs. The pinned VIctory t13 adapter exposes its existing warm entry point. Real benchmark recipes remain disabled pending runtime integration.

An activation now requires an exact source commit and independent review reference in the bundled adapter in addition to its prior executable, wrapper and cache checks. A PE header and hash remain inspection facts. See [the real-runtime checklist](RUNTIME-INTEGRATION.md) for shared lock ordering and watchdog ownership.

## Runtime adapters

Reviewed descriptors are under `src-tauri/adapters/` and registered in `adapters::roster`. Each adapter supplies a stable ID, provenance, reviewed launcher and executable SHA-256 pins, fixed save/cache paths, approved wrapper arguments, settings allowlists, and optional recording and capture capabilities. To qualify a new port, review the wrapper and its mounts, pin the wrapper and executable, and register the descriptor. The frontend consumes the same contract. An update workspace cannot register a new trusted adapter.

The CNF v1.1.6 adapter forwards only parameters the pinned sandbox wrapper copies into the game sandbox. It includes the documented display and frame-rate options, Series X/S profiles, FSR quality combinations, FSR or experimental MVFG in 2× modes, the optional streaming limit, sparse buffers, alias pools and the dark-scene fix. Engine-only settings such as HDR, input prompts and alternate upscalers are absent from the host controls until an audited wrapper forwards them. CNF’s F10 menu remains available in runtime. Recording uses the dedicated CNF or VIctory wrapper and its own save copy. Archive flags only change the app’s library index. Stage remains detected and disabled because its wrapper shares Final saves.

## Coordination and processes

The GUI takes a kernel flock at `/run/user/<uid>/vi-runtime.lock` before gameplay, a recording or capture session, a save mutation, or the download, build, validation, activation and rollback steps. Terminal workflows take the same lock with `flock` and retain it until their foreground process ends. The launcher also probes the existing CNF and VIctory wrapper locks and retains the other family’s lock for gameplay. Both legacy locks remain held during pre-session save preparation. Save and update mutations retain both family locks. A process scan detects known legacy launchers and benchmark processes at entry. Processes that ignore all these locks remain outside the race-free protocol.

The game launches using a private copy of exact reviewed wrapper bytes and a minimal host environment. The wrappers own network isolation, read-only game mounts, device exposure and systemd memory limits. The pinned install tree remains trusted infrastructure. Wrapper or executable changes require fresh review.

Each owned child starts in its own process group. After the wrapper joins its user scope, the launcher confirms the owned child’s cgroup membership. Stop sends SIGTERM to the game through an identity-safe pidfd when the game is visible in the verified scope. It falls back to SIGTERM for the scope or, during startup, the owned process group. Escalation starts after ten seconds for CNF v1.1.7-amd and eight seconds for other adapters. A startup child that has yet to enter a scope receives process-group SIGKILL. The launcher retains leases while the owned scope drains. Normal window close is blocked during supervision and exclusive operations. External sessions are never signaled. After a forced launcher exit, a new launcher detects external contention through the locks and process scan. Supervision and the GUI watchdog belong to the original launcher process and cannot resume on restart. Game-level save and quit behavior remains runtime-dependent.

Session logs are drained through bounded readers. Present rates use explicit real/generated tags. Scope RAM and memory-pressure events use cgroup v2; AMD VRAM and GTT values are device-wide. The diagnostics graphs scroll over 30 seconds. The 1% and 0.1% lows use the mean of the slowest corresponding real-frame intervals in a bounded 2,048-sample window, with minimum sample counts of 100 and 1,000. Hitches count real-frame intervals of at least 50 ms in the same window. Exit explanations use observed cgroup OOM events, signals or recognizable runtime messages. A missing counter or unclear exit remains unknown. Exported session reports include typed metadata and omit raw logs, local runtime paths and save contents. Benchmark import reads Victory and CNF reports. Comparisons require matching suite, workload, backend, pacing, profile, FPS source, binary and cache, plus comparable measurement windows.

## Save recovery

App data lives under `${XDG_DATA_HOME:-~/.local/share}/vi-launcher`. The mock app uses the sibling `vi-launcher-mock` directory. Before seeding, it checks that the resolved directory does not overlap the runtime or real app data and that the existing mock tree contains only directories and single-link regular files. Backups and reports use private permissions.

Play, recording and capture automatically snapshot an existing profile before launch. The launcher reuses an intact byte-identical pre-session snapshot. The launcher backs up regular files and directories only. New snapshots include a deterministic checksum over names, types and bytes. Restore checks profile identity and snapshot integrity, stages the replacement beside the live profile, and creates a pre-restore snapshot. Linux `renameat2(RENAME_EXCHANGE)` swaps the directories atomically using opened directory file descriptors. A symlink, corrupt snapshot, active session or unsupported atomic exchange fails before the replacement. Older backups still use their original file-count and size checks.

## Update lifecycle

1. **Check** reads commits and releases from fixed HTTPS repositories. CNF tracks `linux-test`; VIctory tracks its default branch.
2. **Download** saves a commit archive and records its SHA-256 in app-private storage.
3. **Build offline** extracts source in Bubblewrap and cross-compiles it with the existing cargo-xwin, DXC, pinned Rust toolchain and read-only dependency and SDK caches. It uses a fresh source, Cargo-home and target tree with no host home, game files, GPU devices or network. A bounded user scope and timeout limit the build. Missing dependencies or submodules fail the build and produce a local build log. Real cross-builds were left unrun during mock verification.
4. **Validate** checks the candidate’s x64 PE header and SHA-256 without executing it. Static validation does not establish provenance or runtime compatibility.
5. **Approve and activate** repeats validation and requires the explicit approval dialog. Rust activates only an installed adapter with the exact executable hash, an exact source commit and independent review record, and a currently verified launcher and cache contract. An unmatched candidate stays staged until an audited adapter and installation are reviewed separately. Activation records the previous selection atomically, and rollback re-verifies the previous installation. The existing runtime trees are not replaced.

All reconstructed update stages, including approval and rollback, can be exercised with the synthetic upstream. The game retains its offline sandbox during any future real play.
