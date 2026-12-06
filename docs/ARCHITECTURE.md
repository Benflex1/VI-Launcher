# Architecture

The React webview renders a versioned capability descriptor and invokes typed Tauri commands. Rust owns runtime discovery, validation, process supervision, backups, history and upstream access. The app registers no shell, HTTP, filesystem or opener plugins. The production webview CSP limits loads to bundled assets and Tauri IPC.

## Adapter contract v1

The reviewed descriptors are under `src-tauri/adapters/` and registered in `adapters::roster`. Each descriptor supplies:

- A stable ID, family, source attribution and revision.
- Paths relative to the existing Games root and SHA-256 pins for the launcher and executable.
- Cache path and, where the wrapper uses one, its exact compatibility marker.
- The save profile and its fixed data path.
- Launchable mode tuples and named preset mappings. Each approved tuple maps directly to one wrapper argument.
- Per-setting defaults and accepted values, optional feature dependencies and a fixed mapping to a wrapper environment variable.
- Optional recording and capture support, where the audited wrapper exposes it.

To add a port, review the wrapper and its paths, qualify its sandbox and cache isolation, pin the wrapper and executable, add a descriptor and register it in the Rust roster. A new wrapper family may need a Rust lock/preflight profile and optional diagnostics hooks. The frontend consumes the same contract. App data and downloaded updates cannot register or change a reviewed adapter.

Some wrappers use runtime-owned state and caches during normal gameplay. Checking readiness only inspects cache population and any known compatibility marker. **Present** indicates files were found, with no assurance that every shader is warm. Internal resolutions shown for FSR are nominal estimates. Fixed wrapper behaviors appear as read-only values.

## Process and isolation

Play starts only a vetted wrapper with a typed preset argument and the minimal host environment needed by its Wayland, audio and systemd contracts. The launcher executes a private temporary copy of the exact hashed wrapper bytes so a file change between review and execution cannot swap the script. Existing wrappers remain responsible for their executable and SDK verification where implemented, namespace isolation, read-only game mounts, device exposure and systemd memory limits. The pinned install tree remains trusted local infrastructure. Changes within that tree require review.

An app instance lock and operation lock serialize VI Launcher instances and mutations. For gameplay, the app holds the other runtime family's lock while the selected wrapper obtains its own lock. During save changes, both runtime locks are held. A same-user process scan detects known game, runtime and benchmark processes before launch. Tools that do not honor a shared lock can still race a launch if started externally at the same instant.

Each owned child starts in a separate process group. Once the audited wrapper enters its systemd scope, Rust confirms the owned child is a member of its new transient scope and stops that unit on request. Before scope creation, Stop signals the owned process group. The UI prevents a normal window close while a supervised session is active. The app never adopts or signals an externally started session.

Session logs are drained through bounded readers and kept in memory. Persisted session summaries include time, build, mode, exit status and available metrics. A failed exit is recorded even when the runtime publishes no crash artifact. Report export writes only typed session metadata and excludes raw logs, environment variables, paths into the runtime tree, recordings and save content.

For VIctory present telemetry, the parser uses tagged real and generated present records and their reported intervals. They are submission rates, not a count of physical display refreshes. The memory figures represent cgroup memory and device-wide AMD VRAM/GTT when those counters are available. Historical benchmark comparison requires matching workload, backend, pacing, profile, source, executable hash and cache set, plus two valid runs. Benchmark JSON is imported without running the harness.

## Saves and app data

Real operational files live in `${XDG_DATA_HOME:-~/.local/share}/vi-launcher`. Synthetic fixtures, settings, backup files and sessions use the sibling `vi-launcher-mock` directory. Backups and reports live under the respective app-data directory and use private permissions.

Save backups copy regular files and directories from allowlisted profiles. Restore stages a copy beside the target, creates a pre-restore backup, and exchanges the directory with Linux `renameat2(RENAME_EXCHANGE)`. On filesystems that lack atomic exchange, restore fails with the live profile intact. The UI requires explicit confirmation. CNF recording invokes the existing script that copies saves into separate checkpoint/session data. Final and Hardware RT have distinct profiles.

## Update lifecycle

1. **Check** queries fixed upstream repositories using HTTPS. CNF tracks `linux-test`; VIctory tracks the repository default branch. The frontend presents commit messages and release notes as text.
2. **Download** saves a source archive for a full commit SHA under `updates/<repository>/<commit>.tar.gz` and reports its SHA-256. A transport hash helps identify the archive and does not attest to its safety.
3. **Build** starts with a separate private workspace for the selected commit. Follow the generated BUILD.txt to inspect the archive and use a locally reviewed build recipe in a sandbox. The existing CNF and VIctory build wrappers write into shared trees and are intentionally not run by the launcher.
4. **Validate** checks the x64 PE32+ header and SHA-256 of the fixed workspace output file without executing it. Review the candidate and wrapper independently, pin their hashes and document their provenance and cache compatibility. Give changed storage layouts their own data roots and never reuse a cache across translator versions without evidence.
5. **Activate** by shipping the reviewed descriptor and selecting the detected build in Runtimes. Rollback reselects the previous reviewed installation without replacing its files.

The upstream checks and downloads run in the launcher host process. The game retains the wrapper's network isolation.
