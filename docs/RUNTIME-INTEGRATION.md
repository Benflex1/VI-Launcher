# Real-runtime integration checklist

v0.3.0 was verified with synthetic workloads only. Run the following checks after GPU access is available and the runtime agent has released the test window.

## Locking and watchdog handoff

The launcher uses a nonblocking exclusive flock at `/run/user/<uid>/vi-runtime.lock`. Terminal operators take the same lock outside the existing command and hold it for the complete foreground operation, including cleanup. The GUI holds the shared lease and both native lock files during preflight save backup. It releases the selected family lock immediately before starting an audited wrapper that takes that family lock itself. The other family lock remains held until cleanup. Terminal commands that ignore the locks can race process discovery.

The CNF watchdog currently samples host available RAM, device-wide GTT and the game cgroup. The launcher reports its own observations from the same kernel interfaces, including PSI and cgroup OOM events. GUI Stop is owned by the launcher and uses a pidfd or a verified systemd scope. Treat any wrapper-owned watchdog as the sole automatic stop authority until a reviewed contract transfers that responsibility. The launcher does not start the current standalone PID-based watchdog.

For a new audited benchmark or shader recipe, use a foreground wrapper that holds the legacy lock and owns cancellation for all descendants. Keep the systemd scope and sandbox restrictions of the runtime launcher. Optional stdout progress records use `VI_PROGRESS <completed> <total> <phase>` with bounded positive totals. The launcher displays indeterminate progress for wrappers that publish no counts.

## Checklist

- [ ] Agree with the runtime agent on the shared flock path, lock ordering, watchdog ownership and a GPU test window.
- [ ] Review larp-amd or any other fork’s exact source provenance, build inputs, build recipe and wrapper. Verify offline game networking, read-only game mounts, device exposure, cgroup limits and isolated writable state. Register only after review.
- [ ] For an update, record an exact source commit and independent audit report in the bundled adapter, pin the wrapper and executable, and check matching cache provenance. Verify a structurally valid but unmatched artifact stays staged.
- [ ] Verify CNF and VIctory Play with the expected preset, actual render/output dimensions, preserved shader caches and the pre-session save snapshot. Confirm the snapshot is reused only while its bytes match.
- [ ] Exercise simultaneous GUI and external commands in both directions. Check gameplay, cache preparation, benchmark, update and save operations all contend on the shared lease. Test legacy lock contention and two runtime families.
- [ ] Validate graceful normal Stop, Stop while a runtime is starting and escalation on an owned stubborn process. Verify an unrelated game or shell stays untouched and the shared lease releases after cleanup.
- [ ] Compare host RAM, PSI, cgroup memory, VRAM and GTT with their kernel counters. Trigger the watchdog’s own supported dry-run harness with an isolated target before testing real automatic termination. Audit that only one component owns stop escalation.
- [ ] Verify the pinned VIctory t13 shader-preparation recipe using an isolated test cache and record expected log/progress behavior. Compare cache fingerprints before and after the intended write.
- [ ] Register a real benchmark recipe only after its complete dependency chain, save isolation, executable, fixed workload, cancellation behavior and report schema are reviewed. Verify terminal contention, chart comparability and no partially cancelled result presented as valid.
- [ ] On the target Linux desktop, verify the tray host can reopen the launcher. Inspect idle, minimized and monitoring resource figures under hardware-accelerated WebKit with representative real logs.

The active runtime agent was asked to review the locking and watchdog boundary via Orca. Real benchmark activation remains conditional on that review and the checks above.
