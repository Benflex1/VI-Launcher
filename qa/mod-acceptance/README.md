# Real-runtime mod acceptance (M07), CNF v1.2.4-amd

A focused, interactive session that runs the candidate mod contract
`cnf-v124-amd@1` on a lawful CNF v1.2.4-amd runtime with a self-built
harmless plugin and disposable state. It is the acceptance in
[docs/MOD-MANAGEMENT-DESIGN.md](../../docs/MOD-MANAGEMENT-DESIGN.md#real-runtime-acceptance-plan-prepared-not-run),
run jointly with the runtime lifecycle owner and with the owner at the machine
for Play.

The candidate is **not verified**. Attesting the acceptance build does not
verify it either. Production builds never offer it: the contract is
available only in a `-dev` launcher version started with
`VI_LAUNCHER_DEV=1` and `VI_LAUNCHER_MOD_CANDIDATE=cnf-v124-amd@1`. The UI
labels it "Mod acceptance candidate · Not verified". The launcher also logs
one line at start-up and names it in diagnostic reports.

## Files

| File | Purpose |
| --- | --- |
| `launch-cnf-v124-modded.sh` | The candidate S3 modded wrapper. Its SHA-256 is pinned in `CNF_V124_MODDED_WRAPPER_HASH`, and a unit test keeps the two in step. It is derived from the pinned vanilla wrapper (`a592fc27…`). The header lists every difference. |
| `prepare.sh` | Builds the disposable tree under `VI_ACCEPT` from reflink copies and builds the plugin fresh. It verifies both runtime pins and the modded wrapper pin. |
| `start.sh` | Starts the acceptance build as a transient user service with an isolated `HOME` and XDG directories. It sets the candidate opt-in for that service only. |
| `manifest.sh` | Writes a read-only SHA-256 manifest of production launcher data, the real CNF save profiles and the vanilla pins. |
| `evidence.sh` | Records loader and plugin lines, the modded state tree, hashes of both installations' vanilla state, and any remaining game processes and session scopes after each case. |

## Prerequisites

- A lawful CNF v1.2.4-amd runtime and game build in `VI_ACCEPT_SOURCE`
  (default `~/Games`) with the pinned wrapper and executable.
- A btrfs filesystem shared by the source and `VI_ACCEPT`, for reflinks.
- `x86_64-w64-mingw32-gcc`, `bwrap`, Proton CachyOS SLR, as for vanilla play.
- The attested `0.8.0-dev.2` acceptance build from the release-candidate
  workflow, its SHA-256 checked against `SHA256SUMS` and its attestation
  verified (`gh attestation verify`).
- No other CNF session running. The wrapper takes the shared
  `$XDG_RUNTIME_DIR/cnf-larp.lock`.

## Session

```bash
export VI_ACCEPT=~/.cache/vi-accept/m07          # empty, disposable
qa/mod-acceptance/manifest.sh > "$VI_ACCEPT.before.sha"
qa/mod-acceptance/prepare.sh
qa/mod-acceptance/start.sh vi-m07 ./vi-launcher-0.8.0-dev.2-x86_64.AppImage
```

1. Check `$VI_ACCEPT/logs/vi-m07.log` for the line `mod contract candidate
   cnf-v124-amd@1 is enabled for internal acceptance testing; it is not
   verified`.
2. Installation P is discovered in the isolated `~/Games`. Import the second
   copy `$VI_ACCEPT/second` as installation S.
3. On the Mods page, import the folder `$VI_ACCEPT/plugin/vi-test-plugin`
   and run the cases in the design document in order. Run
   `qa/mod-acceptance/evidence.sh <case>` after each case.
4. Stop the launcher (`systemctl --user stop vi-m07`). Then compare
   `qa/mod-acceptance/manifest.sh` with `$VI_ACCEPT.before.sha`. The two
   must be identical.

Where to look:

- The plugin writes `%TEMP%\vi-test-plugin.log`. In a modded session that is
  inside the modded Wine prefix slot:
  `<data>/mod-state/<installation>/<profile>/04-wine-prefix/drive_c/users/steamuser/AppData/Local/Temp/`.
- Modded larp logs are in the `05-logs` slot. Vanilla logs stay in each
  installation's `cnf-eval/runtime/state/logs`.
- Live telemetry is not shown in the launcher for a modded session. The
  wrapper writes it to the modded logs slot, not the descriptor's
  `telemetryRoot` (review note b in `docs/MOD-WRAPPER-REVIEW.md`). Record this
  in the acceptance notes; it is not a failure.
- The wrapper's `probe` preset prints the mods mount, the masked prefix mods
  folder and `LARP_NO_MODS: unset` without starting the game.

## Pass criteria and outcome

Every case in the design document must pass, and the two production manifests
must be identical. A passing run is written up as an acceptance record:
the cases, the evidence directory listing and the reviewers.

Only after that record is reviewed is a `ContractVerification` proposed in
`verified_contracts()`. It binds the adapter, release, executable digest,
vanilla and modded wrapper digests and contract revision. Any change to the
contract or the modded wrapper is a new revision and needs its own
acceptance.

A failing case is a defect against the candidate. Fix it, bump the contract
revision and run the acceptance again.

Remove the disposable tree afterwards with `rm -rf "$VI_ACCEPT"`, after
checking that the path is the session directory.
