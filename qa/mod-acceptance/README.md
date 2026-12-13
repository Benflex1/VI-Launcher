# Real-runtime mod acceptance (M07), CNF v1.2.4-amd

Focused, interactive sessions that run the mod contract `cnf-v124-amd@3` on
a lawful CNF v1.2.4-amd runtime with a self-built harmless plugin and
disposable state. They are the acceptance in
[docs/MOD-MANAGEMENT-DESIGN.md](../../docs/MOD-MANAGEMENT-DESIGN.md#real-runtime-acceptance-plan).

The contract was accepted as a candidate (cases 0–11 on `0.8.0-dev.4`, R0–R4
on `0.8.0-dev.5`). From `0.8.0-dev.6` it is **verified**: its approved
`ContractVerification` is compiled in, so no developer variable is needed or
honoured. `start.sh` starts the launcher in production mode and removes
`VI_LAUNCHER_DEV` and `VI_LAUNCHER_MOD_CANDIDATE` from its environment. The
production-mode cases P1–P5 are listed below.

## Files

| File | Purpose |
| --- | --- |
| `launch-cnf-v124-modded.sh` | The candidate S3 modded wrapper. Its SHA-256 is pinned in `CNF_V124_MODDED_WRAPPER_HASH`, and a unit test keeps the two in step. It is derived from the pinned vanilla wrapper (`a592fc27…`). The header lists every difference. |
| `prepare.sh` | Builds the disposable tree under `VI_ACCEPT` from reflink copies and builds the plugin fresh. It verifies both runtime pins and the modded wrapper pin. |
| `start.sh` | Starts the acceptance build as a transient user service with an isolated `HOME` and XDG directories. It runs in production mode, without `VI_LAUNCHER_DEV` or `VI_LAUNCHER_MOD_CANDIDATE`. |
| `manifest.sh` | Writes a read-only SHA-256 manifest of production launcher data, the real CNF save profiles and the vanilla pins. |
| `evidence.sh` | Run after each case. It records evidence and prints automated verdicts: process and scope cleanup (it waits up to 30 s), the CNF lock, plugin output only in modded state, no plugin file in an installation tree, and what changed since the previous case in deployments, modded saves, each installation's vanilla saves and the pins. |
| `protected-inputs.py` | Prints the contract's protected runtime inputs (file SHA-256s and tree digests, as the launcher computes them) for an installation, to check the pinned values independently. |
| `finish.sh` | Stops the launcher, runs a final `evidence.sh`, and compares the production fingerprint with the one taken before. |

## Prerequisites

- A lawful CNF v1.2.4-amd runtime and game build in `VI_ACCEPT_SOURCE`
  (default `~/Games`) with the pinned wrapper and executable.
- A btrfs filesystem shared by the source and `VI_ACCEPT`, for reflinks.
- `x86_64-w64-mingw32-gcc`, `bwrap`, Proton CachyOS SLR, as for vanilla play.
- The attested `0.8.0-dev.3` acceptance build from the release-candidate
  workflow, its SHA-256 checked against `SHA256SUMS` and its attestation
  verified (`gh attestation verify`).
- No other CNF session running. The wrapper takes the shared
  `$XDG_RUNTIME_DIR/cnf-larp.lock`.

## Session

Set up (the agent runs this part):

```bash
export VI_ACCEPT=~/.cache/vi-accept/m07          # must not exist yet, or be empty
qa/mod-acceptance/manifest.sh > "$VI_ACCEPT.before.sha"
qa/mod-acceptance/prepare.sh
qa/mod-acceptance/start.sh vi-m07 <path>/vi-launcher-0.8.0-dev.5-x86_64.AppImage
```

Then go through the cases in order. **You** carry out the launcher and game
actions. After each case, run `qa/mod-acceptance/evidence.sh <case>` and
write what the launcher showed in `notes.txt` in that evidence folder. In
the table, "Changed" and "Unchanged" refer to the `changes:` lines of the
summary.

| # | You do | Pass when (you see) | Pass when (summary) |
| --- | --- | --- | --- |
| 0 | Open the launcher. Look at the Runtimes page tags for CNF v1.2.4-amd, and at the Mods page for installation P. | "Mod acceptance candidate" and "Not verified", with no verified or trusted label anywhere. | The launcher log tail has `mod contract candidate cnf-v124-amd@3 is enabled …`. |
| 1 | Mods page, P: import the folder `$VI_ACCEPT/plugin/vi-test-plugin`. Check the preview, add it to the default profile and try **Deploy**. Then allow it and deploy again, then **Verify**. | The preview lists `vi-test-plugin.dll` as x64 code. Deploy is refused before consent. After consent, deploy and Verify succeed. | `deployments.sha` changed (first generation); no plugin file in either installation tree. |
| 2 | Select the profile for modded sessions. On Play, choose Session **Modded · Default** and Play. Reach the game menu, then quit the game. | The game starts and quits normally. | `plugin: PASS output only below mod-state` with at least one line. `loader-lines.txt` names the plugin below `/app-cnf/mods`. Vanilla P, vanilla S and the pins are unchanged. Processes and lock PASS. |
| 3 | On Play, choose **Vanilla** and Play, then quit. Then choose **Modded** again, Play and quit. | Both start. | After vanilla: no new plugin line and modded saves unchanged. After modded again: one more plugin line, and the earlier modded saves are still there. |
| 4 | Import `$VI_ACCEPT/second` as installation S and select it. Open the Mods page and Play for S. | S has no profile or consent from P. Modded is unavailable on Play until a profile is deployed on S. Deploying the plugin on S asks for consent again. | P's deployment is unchanged. |
| 5 | With S selected: Play **Vanilla**. Then deploy on S, choose **Modded** and Play, then quit. | Vanilla Play on S is refused before anything starts, because S is outside `~/Games`. Modded Play on S starts. | The new plugin line is below `mod-state/<S>/…`. Vanilla P and S and P's modded saves are unchanged. |
| 6 | Saves page. | Pre-session backups of modded saves have the profile `cnf-v124-modded-default`, and each is shown with its own installation as owner. Restoring one into vanilla saves, or while the other installation is selected, is refused with nothing changed. | Vanilla P and S are unchanged. |
| 7 | On S, revoke consent for the plugin and try modded Play. Then grant it again. | Modded Play is refused while consent is revoked and works again after. | Deployments unchanged. |
| 8 | The agent changes one byte in S's live deployment (`tamper` below). Try modded Play, then **Verify**, then **Roll back** (or redeploy), then modded Play. | The launch is refused, Verify reports the change, and after recovery the launch works. | `deployments.sha` changed, then back to a verified generation. |
| 9 | Start **Deploy** on P and have the agent kill the launcher during it (`kill-during-deploy` below). Start the launcher again with `start.sh`. | P shows either the previous or the new generation as live, and it verifies, with no partial deployment. A one-file deployment may finish before the kill; that is recorded, not failed. Interrupted deployment is also covered by the synthetic tests. | Deployments show no partial generation. |
| 10 | The agent moves S to a new folder and changes its executable copy (`relocate` below). In the launcher, relocate S. Then try Forget on the old record. | Mods on S are disabled and consent is cleared. Forget is refused while S still has mod profiles. | P unchanged. |
| 11 | Start a modded session and stop it from the launcher with **Stop** (do not quit in game). | The session ends. | `processes: PASS none left`, `lock: PASS free`. A vanilla Play then starts at once. |

Cases 0–11 passed for revision 2 on `0.8.0-dev.4`
([record](../../docs/v0.8.0-dev.4-m07-acceptance.md)). Revision 3 only adds
the protected runtime inputs, so it gets the focused regression below on
`0.8.0-dev.5` instead of a full rerun. The regression reuses the same prepared
folder: P with its deployed `default` profile, and S as left by case 10. Take
a fresh `manifest.sh > "$VI_ACCEPT.before.sha"` first.

| # | You do | Pass when (you see) | Agent checks |
| --- | --- | --- | --- |
| R0 | Open the launcher. | Mods for P: "Mod acceptance candidate · Not verified". | Log line names `cnf-v124-amd@3`. |
| R1 | Modded Play on P, reach the menu, Stop. | The game starts. | Plugin line in P's modded prefix. Processes and lock PASS. |
| R2 | The agent changes one protected input (`protect` below). Try modded Play on P after each of the three changes. | Refused before anything starts, naming the changed path. | No session, no new plugin line. |
| R3 | After the agent restores the inputs, Vanilla Play on P, then modded Play on P, Stop each. | Both start. | Pins and protected inputs as reviewed. |
| R4 | Mods page, P: **Deploy** again, then **Roll back**, then **Verify**, then modded Play and Stop. | The rollback succeeds to `g000001`, Verify passes, and the plugin loads. | `current.json` names `g000001` with `g000002` as previous. Both are intact. |

Agent-run steps for R2 (only inside `VI_ACCEPT`, on P's reflink copy;
replacing files never writes into shared extents):

- `protect` 1: append a newline to
  `victory-xmem-build-97c995c/deps/mesa-inst/share/drirc.d/00-mesa-defaults.conf`
  (changed file in a tree);
- `protect` 2: restore it, and add an empty `extra.dll` to
  `victory-xmem-runtime-97c995c/app/dxc` (added file in a tree);
- `protect` 3: remove it, and move `victory-xmem-runtime-97c995c/app/d3d12.dll`
  aside (missing file);
- then move it back and check `protected-inputs.py` against the contract.

### Production mode (0.8.0-dev.6, verified contract)

A focused check that the verified contract works as a normal user gets it:
the launcher starts from `start.sh` with no developer variable. The session
reuses the prepared folder (P with its deployed `default` profile). Take a
fresh `manifest.sh > "$VI_ACCEPT.before.sha"` first.

| # | You do | Pass when (you see) | Agent checks |
| --- | --- | --- | --- |
| P1 | Open the launcher. Look at P's Mods page and the runtime tags. | Mods are supported. Nothing says candidate, unverified or not verified. | The launcher process has neither variable in its environment. No candidate line in its log. |
| P2 | Modded Play on P, reach the menu, Stop. | The game starts. | A new plugin line in P's modded prefix and a loader line. |
| P3 | Vanilla Play on P, Stop. Then modded Play on P again, Stop. | Both start. | Vanilla: no new plugin line. Modded: one more. |
| P4 | The agent appends a newline to `mesa-inst/share/drirc.d/00-mesa-defaults.conf` in P's copy. Try modded Play. The agent restores the file. | Refused before start, naming the mesa-inst path. | No session. Inputs equal the pins again after the restore. |
| P5 | Nothing. The agent runs `finish.sh`. | | Processes and lock PASS after every case, and `production: PASS fingerprint identical`. |

Finish with `qa/mod-acceptance/finish.sh vi-m07`. It must print
`production: PASS fingerprint identical`.

Agent-run steps for cases 8–10 (only inside `VI_ACCEPT`):

- `tamper`: append one byte to the plugin in S's live deployment generation
  under `$VI_ACCEPT/data/vi-launcher/mods/deploy/<S>/<profile>/`. Keep the
  file and folder read-only as found.
- `kill-during-deploy`: `systemctl --user kill -s KILL vi-m07` while the
  deployment runs.
- `relocate`: `mv "$VI_ACCEPT/second" "$VI_ACCEPT/second-moved"`. Then
  replace the executable in the moved copy with a byte-changed copy of
  itself, which only affects that reflink copy. Do not accept the moved
  copy's build before relocating: a target with its own acceptance cannot
  take over the old record. From then on, run `evidence.sh` and `finish.sh`
  with `VI_ACCEPT_SECOND=<S's new folder name>`.

The runtime has no in-game quit; end sessions with the launcher's **Stop**.

Where to look:

- The plugin writes `%TEMP%\vi-test-plugin.log`. In a modded session that is
  inside the modded Wine prefix slot:
  `<data>/mod-state/<installation>/<profile>/04-wine-prefix/drive_c/users/steamuser/AppData/Local/Temp/`.
- Modded larp logs are in the `05-logs` slot. Vanilla logs stay in each
  installation's `cnf-eval/runtime/state/logs`.
- Live telemetry is not shown in the launcher for a modded session. Revision
  2 runs no telemetry helper (see `docs/MOD-WRAPPER-REVIEW.md`). This is an
  accepted limitation, not a failure.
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
