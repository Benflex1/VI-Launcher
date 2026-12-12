# Modded wrapper review

Byte reviews of modded (S3) wrappers, in the style of the launch-root review
for vanilla wrappers. A review is bound to the exact wrapper digest. Passing
review makes a wrapper an **acceptance candidate** only. A contract is
verified only by real-runtime acceptance of that exact contract revision
(`verified_contracts()`, see
[MOD-MANAGEMENT-DESIGN.md](MOD-MANAGEMENT-DESIGN.md#real-runtime-acceptance-plan-prepared-not-run)).

## `launch-cnf-v124-modded.sh` (cnf-v124-amd@1)

| Field | Value |
| --- | --- |
| File | `qa/mod-acceptance/launch-cnf-v124-modded.sh`, installed as `cnf-eval/runtime/launch-cnf-v124-modded.sh` |
| SHA-256 | `aa29e088d64302f38ab4daf4e365c1755764a2eae3d8541883585cf5eb149ba9` (`CNF_V124_MODDED_WRAPPER_HASH`) |
| Derived from | pinned vanilla `launch-cnf-v124.sh`, `a592fc2700797efbcae4952aa82939029ce8394feff61593e585883d89acd91f` |
| Executable | `app-cnf-v124/larp-v124.exe`, `57f74952e7c90f97dff19777ba7f798608616a9b52e315d65ded6b84932bd03e` (the descriptor's `binaryHash`) |
| Launch root | `"environment"` (`VI_INSTALLATION_ROOT`) |
| Reviewed at | `09df317` on `feat/mod-management`, 2026-12-12, by the runtime lifecycle owner (PR #3), against a diff to the vanilla wrapper; `bash -n` clean |
| Result | **Passes as an acceptance candidate.** Not verified. |

**Confirmed**

1. **Root and paths.**
   - The wrapper refuses to start without `VI_SESSION=modded`.
   - It also refuses unless `VI_INSTALLATION_ROOT` is absolute and exists, and then resolves it with `realpath -e`.
   - The runtime base, the pinned VIctory runtime, the FidelityFX SDK, Mesa and the default game folder all derive from that root and are quoted.
   - No `$HOME/Games` or user-specific path remains.
2. **Executable.**
   - The larp pin is unchanged and equals the descriptor's `binaryHash`.
   - The in-wrapper SHA-256 check and the pinned FidelityFX checks run before launch.
   - Separately, the launcher refuses a modded session unless the executable matches the contract's digest right before spawning.
3. **Contract checks.**
   - The seven state slots (kind, anchor, path) are compared exactly and in order, and each source is an absolute directory that is not a link.
   - The mount (`/app-cnf/mods`) and the isolated Wine prefix are checked.
   - The deployment must be an absolute directory that is not a link.
4. **Isolation.**
   - `LARP_NO_MODS` is removed in both exec paths.
   - The deployment is bound read-only at `/app-cnf/mods`.
   - The prefix's `AppData\Local\larp\mods` is masked by a tmpfs placed after the prefix bind.
   - `/home/cnf/state` is a tmpfs that holds only the six bound slots, and the home slot is `/home/cnf`.
   - No vanilla state is mounted and modded saves are never seeded.
5. **Options.** `CNF_*` overrides only pass values. None redirects a path. `CNF_CONTROLLER` keeps the vanilla joystick device check.

**Notes (none blocking; to resolve or record before "verified")**

a. The host-side helpers `cnf-mem-watchdog.sh` and `cnf-telemetry.py` run from the installation's runtime folder without a pin. That is the same trust as vanilla. For an installation outside `~/Games`, they now come from that installation's tree. Pin them, or run them only from the reviewed tree, before the contract is proposed as verified.

b. Telemetry is written to the modded logs slot, while the descriptor's `telemetryRoot` is `cnf-eval/runtime/state/logs`. A modded session therefore shows no live telemetry in the launcher. This is functional, not a security issue. Note it in the acceptance record, or map the telemetry root for modded sessions in a later revision.

c. `passwd`, `group` and `machine-id` are still generated in `cnf-eval/runtime/etc` of the installation, as in vanilla.

d. If the folder `drive_c/users/steamuser/AppData/Local/larp/mods` is missing, bubblewrap creates it as a mount point inside the launcher-owned prefix slot. It writes nowhere else.

e. The shared `cnf-larp.lock` is unchanged, so vanilla and modded sessions still exclude each other.
