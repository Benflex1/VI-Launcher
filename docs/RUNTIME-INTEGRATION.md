# Real-runtime integration checklist

v0.3.2 integrates the 2026-12-06 CNF v1.1.7-amd + PR #595 freeze. The binary, Play wrapper, Record wrapper, standalone watchdog and three FidelityFX DLLs matched the freeze checksums. The launcher pins the executable and both wrappers and checks the SDK files before enabling Record. Play verifies its SDK in the wrapper. The freeze identifies upstream base `edc9319160855d5b7832f6d1e65ccda68a37a024` and the local patches.

The installed runtime was discovered with an eligible Play wrapper, an F8 Record entry and a populated shader cache. The sandbox probe ran against the real read-only game and dependency mounts with temporary writable state. It reported loopback-only networking, a read-only game mount, the PulseAudio socket and 86 shader replacements in each heap variant. No readable controller was attached during the probe. The GUI-owned watchdog settings and F8/F9 behavior were reviewed statically. Actual hotkeys and watchdog shutdown remain manual tests.

The stable CNF v1.1.7-amd + PR #595 and VIctory-xmem Hardware RT (`hwrt-auto-consolidated`, translator 21) remain registered alongside the opt-in streaming candidate. Shared runtime files remain dependencies. Repeat the read-only discovery, cache and save inventory check from the launcher repository with these installations under `~/Games`:

```bash
cargo test --locked --manifest-path src-tauri/Cargo.toml retained_runtimes_read_only_discovery -- --ignored --nocapture
```

v0.3.3 sends Recommended to the verified wrapper as `1440p-fg-qual`, with borderless output, Series X, FSR frame generation, native sparse buffers, shared alias pools, orphan retirement and the dark-scene fix. The wrapper keeps its 240 FPS default cap. The frozen executable supplies the AMD BVH, pipeline blob and RADV transfer defaults. The launcher leaves the retained-mip override unset. The command construction test inspects the actual argument and environment builder without starting a process.

## CNF streaming candidate

v0.3.5 registers `v1.1.8-stream` as an explicit selection. The reviewed binary hash is `9522361eef4f6497e1497783630c0588b39e34472f0d1bb4a917eb2fd53d9199` and the wrapper hash is `2ff38b020452612bc0003641dff70b87a04cf71fa7765fe2850a97f9e5a09902`. The updated runtime interface documents the bounded mip cache with its eight-second quarantine and PR #595, the host RAM floor, and the CPU preparation changes. A previously selected build stays selected. The launcher skips the candidate when choosing a default.

Candidate Recommended uses `1440p-fg-qual`, the dark-scene fix and detailed frame timing. The launcher fixes `CNF_KEPT_MIPS_MB=1024` and `CNF_HOST_RAM_FLOOR_MB=768` for this reviewed adapter. **Diagnostic Play** forces timing for that session and preserves any saved custom timing choice. GUI Play sets `CNF_WATCHDOG=0` and `CNF_TELEMETRY=0` so the wrapper enters the foreground scope and the launcher owns monitoring and the watchdog.

The candidate needs an initialized `state/data-v118-stream` so each GUI launch can first back up the isolated profile. Its wrapper supports one-time seeding and mounts an empty filesystem over the stable save path inside the sandbox. The read-only discovery check and a probe with temporary writable state verified the pins, effective memory flags, loopback-only networking, read-only game mount, and stable-save mask.

- [ ] During a reserved test window, drive a repeatable urban route on v1.1.8-stream. Check texture integrity, stability, CPU preparation, frame lows, and mip hit/miss/drop/quarantine counters against the stable build.
- [ ] Verify timing, save backups, scoped Stop and watchdog escalation through real Diagnostic Play. Check that the stable profile remains intact and that the stable wrapper never forwards a retained-mip budget.
- [ ] Re-run Diagnostic Play beyond the first pipeline preload on v0.4.1. A harmless scope regression check already exercises Bubblewrap's parent-death protection past the request worker's idle timeout.
- [ ] Verify a real standalone CSV and JSON pair in Diagnostics, then import it into history and reopen the saved timeline. Imported reports provide totals and sampled resources. Timestamped hitches come from the launcher's per-frame stream.

## CNF v1.2.3-amd candidate

v0.4.2 registers `v1.2.3-amd` as a second explicit opt-in selection beside `v1.1.8-stream`. It is built from `larpcity/larp` tag `v1.2.3-linux.1` (`2de66e0`) with eight post-release `main` PRs (#2013, #2231, #1161, #2167, #1997, #1602, #1526, #2233) and the local delta in `LAUNCHER-INTERFACES.md`. The launcher pins the executable (`70dbfa1badd73abf09aa2745d826d4e27509d87302e98c7b2d9cd35873b57bdb`) and the Play wrapper (`ca3bb0b54f63ccae5824c69d40b830542090480663ee8ab1626d74bf2efb61fc`). The adapter also pins the replacement shader directory with a SHA-256 over every relative path, size and byte (247 files: 87 portable and 87 `heap-2097152` DXIL plus their interface and view files), checked before launch and again after preflight. Adding, removing, editing or linking any shader blocks launch. The wrapper checks the SDK DLLs itself.

Candidate Recommended is `1440p-fg-qual`: 2560x1440 FSR Quality, FSR 2× frame generation, Series X, the dark-scene fix, `CNF_KEPT_MIPS_MB=1024`, `CNF_HOST_RAM_FLOOR_MB=768`, orphan retirement and detailed frame timing. The verified Series X label is **Xbox Series X (DXR 1.1 / Console RT Defaults)**. With default settings, dynamic RT shadows are enabled and LOD-light RT shadows are off. The wrapper provides no ray-tracing quality switch. GUI Play sets `CNF_WATCHDOG=0` and `CNF_TELEMETRY=0`, so the wrapper `exec`s into the foreground scope and the launcher keeps stop authority, telemetry and the shared lock exactly as for v1.1.8-stream and the v0.4.1 parent-thread fix. The retained-mip budget is accepted only for these two reviewed adapters. The stable wrapper never receives it.

**Diagnostics → Recordings** uses the pinned v1.2.3 Record wrapper (`6b0801fc87e2e7e4535a61305870476b0c9c5d9ddc79129ec7dd7fb49cb9244d`) with F8. Play masks both older save profiles. Record masks all three CNF save profiles and mounts its copied checkpoint read-only while the session copy stays writable. The wrapper also accepts `--replay <name> [preset]` from the terminal. Standalone `play-cnf-v123-*` telemetry sidecar output can be imported in Diagnostics alongside v1.1.8-stream output.

**Saves → Add latest saves** copies saves from another profile, and **Import saves** from a folder or save file, into any profile with versioned saves without replacing anything. For each container it adds the source's highest complete `v<N>` only when `N` is higher than the target's and the source was written no earlier. It never touches an existing version, `settings.ini`, caches or crash logs. It skips symlinks, unreadable versions and any version number the target already uses, and it backs up the target first under the reason "Before save migration". The game keeps the highest committed version and prunes the older one after it reads the new one. **Use these saves anyway** also adds a container the target holds at a higher number, a more recent write or a clashing number, as `v<M+1>` above every number the target uses, so the game loads it; a target version already holding the same bytes counts as present, so the copy is never repeated.

- [ ] During a reserved test window, load the migrated profile on v1.2.3-amd and confirm the game reads the added versions and prunes the superseded ones. Compare an urban route against v1.1.7-amd and v1.1.8-stream.
- [ ] Verify night exposure with the dark-scene fix, particles and water on the wave-32 shaders, and RT effects. Record any device-removed errors near the VRAM target.
- [ ] Verify F8 recording, F9 overlay, checkpoint protection and scoped Stop during manual v1.2.3 acceptance.

## Locking and watchdog handoff

The launcher uses a nonblocking exclusive flock at `/run/user/<uid>/vi-runtime.lock`. Terminal operators take the same lock outside the existing command and hold it for the complete foreground operation, including cleanup. The GUI holds the shared lease and both native lock files during preflight save backup. It releases the selected family lock immediately before starting an audited wrapper that takes that family lock itself. The other family lock remains held until cleanup. Terminal commands that ignore the locks can race process discovery.

The CNF watchdog currently samples host available RAM, device-wide GTT and the game cgroup. The launcher reports its own observations from the same kernel interfaces, including PSI and cgroup OOM events. GUI Stop is owned by the launcher and uses a pidfd or a verified systemd scope. For the pinned CNF v1.1.7-amd Play and Record wrappers, the launcher sets CNF_WATCHDOG=0 and becomes the sole automatic stop authority. Standalone runs retain the wrapper default. On an owned scope, the GUI samples every five seconds and requests graceful Stop after two consecutive critical readings below 2 GiB available RAM or above 7.5 GiB device-wide GTT. The scoped Stop path allows ten seconds for cleanup before escalation. Warnings begin below 4 GiB available RAM, above 5 GiB GTT, or when scope memory comes within 3 GiB of the scope's own `MemoryMax`: 19 GiB under the larp wrappers' 22G, 23 GiB under the PengVIn launcher's 26G, and 19 GiB for a scope without a limit. The shared lock is close-on-exec.

For a new audited benchmark or shader recipe, use a foreground wrapper that holds the legacy lock and owns cancellation for all descendants. Keep the systemd scope and sandbox restrictions of the runtime launcher. Optional stdout progress records use `VI_PROGRESS <completed> <total> <phase>` with a bounded total; 0 says that it is not known yet. The launcher displays indeterminate progress for wrappers that publish no counts.

## Checklist

- [x] Confirm the shared flock path, lock ordering and watchdog ownership with the runtime agent.
- [x] Verify discovery, the frozen hashes and sandbox probe output without starting gameplay. Confirm the shared lock rejects another owner and that the wrapper refuses a held CNF family lock.
- [ ] Reserve the GPU test window before gameplay validation. Use disposable save profiles and isolated caches for fault injection.
- [ ] Confirm the installed package rejects a tampered wrapper, executable or recording SDK using a disposable test install. During real Play and Record, verify writable mount boundaries, device exposure, cgroup memory limits and swap limits.
- [ ] Review larp-amd or any other fork’s exact source provenance, build inputs, build recipe and wrapper. Verify offline game networking, read-only game mounts, device exposure, cgroup limits and isolated writable state. Register only after review.
- [ ] For an update, record an exact source commit and independent audit report in the bundled adapter, pin the wrapper and executable, and check matching cache provenance. Verify a structurally valid but unmatched artifact stays staged.
- [ ] Verify CNF and VIctory Play with the expected preset, actual render/output dimensions, preserved shader caches and the pre-session save snapshot. Confirm the snapshot is reused only while its bytes match.
- [ ] Follow the CNF freeze manifest's manual scenarios for driving and streaming, particles and transparencies, night exposure, and RT effects. Record any device-removed errors near the VRAM target. The manifest documents residual PR #595 risks when memory crosses that target or a texture uses a dedicated allocation.
- [ ] Exercise simultaneous GUI and external commands in both directions. Check gameplay, cache preparation, benchmark, update and save operations all contend on the shared lease. Test legacy lock contention and two runtime families.
- [ ] Kill a lease owner and verify acquisition works on the same lock file once all owners exit. Terminate the launcher during startup and during an active run, then reopen it. If work survives, verify the family lock or process scan blocks new work and save restoration until cleanup completes. Verify the reopened launcher leaves surviving work under its existing owner. Audit scope cleanup and the loss of GUI watchdog coverage after a forced launcher exit.
- [ ] Validate graceful normal Stop, Stop while a runtime is starting and escalation on an owned stubborn process. Verify an unrelated game or shell stays untouched and the shared lease releases after cleanup.
- [ ] Test a runtime crash both before and after scope discovery, including leaders that exit before descendants. Verify the exit explanation, retained logs, cleanup and subsequent launch eligibility. Confirm the pre-session backup remains readable after a crash.
- [ ] Compare host RAM, PSI, cgroup memory, VRAM and GTT with their kernel counters. Trigger the watchdog’s own supported dry-run harness with an isolated target before testing real automatic termination. Audit that only one component owns stop escalation.
- [ ] Test Play and Record separately for watchdog ownership. Confirm a single critical reading or a missing measurement cannot trigger escalation, recovery resets the count, and two consecutive critical samples trigger a graceful stop with a full ten-second escalation window.
- [ ] Verify CNF F8 recording and F9 performance overlay behavior, recording inventory and the isolated recording save profile.
- [ ] Verify save restore on the actual profile filesystem. Check active-runtime blocking, cross-profile and tampered backup rejection, preservation after a staging failure, atomic exchange, durability after a controlled interruption and recovery using the pre-restore backup.
- [ ] Register a real benchmark recipe only after its complete dependency chain, save isolation, executable, fixed workload, cancellation behavior and report schema are reviewed. Verify terminal contention, chart comparability and no partially cancelled result presented as valid.
- [ ] On the target Linux desktop, verify the tray host can reopen the launcher. Inspect idle, minimized and monitoring resource figures under hardware-accelerated WebKit with representative real logs.

The runtime agent confirmed this contract and identified the memory-investigation harness as a candidate. The harness requires a separate integration review for its imported modules, shared runtime mounts and descendant cleanup before a real benchmark recipe is registered.

## CNF v1.2.4-amd candidate

v0.4.3 adds this explicit opt-in build beside the retained CNF and VIctory builds. Its base is larpcity/larp v1.2.4-linux (`4674906`) with PRs #709, #1825, #2389, #2378 and #1774, plus the local delta documented in `LAUNCHER-INTERFACES.md`. The built-in adapter pins the executable, Play and Record/Replay wrappers, and all 247 files in the replacement shader directory.

Play uses `data-v124` and `cache-v124` and masks the three older CNF saves. Record masks all four CNF saves, mounts the checkpoint read-only and writes to a session copy. F8 toggles recording. The wrapper also accepts `--replay <name> [preset]` from the terminal. Both wrappers set `LARP_VIEW_HEAP=uncapped`. The launcher holds the shared outer lock and uses foreground scope ownership with `CNF_WATCHDOG=0` and `CNF_TELEMETRY=0`. Diagnostics can import standalone `play-cnf-v124-*` sidecar output.

Recommended uses `1440p-fg-qual`, the 1024 MiB retained-mip budget, 768 MiB host RAM floor, FSR dark-scene fix and memory orphans. Diagnostic Play also requests per-present timing. The graphics label remains Xbox Series X (DXR 1.1 / Console RT Defaults).

- [ ] In a reserved gameplay window, verify GUI Play and Diagnostic Play in the v1.2.4 profile, telemetry, scoped Stop and F8 recording. Compare against the stable profile using the same route and display settings.
