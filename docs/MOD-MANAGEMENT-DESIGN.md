# Mod management design (M01–M07)

Status: the coordination checkpoint was approved on 12 December 2026. Phase 1
(components that need no shared API) is implemented; Phase 2 waits for the
shared runtime foundation and Phase 3 (M06 integration) for stable contracts.
Research evidence is in [MOD-SUPPORT-RESEARCH.md](archive/MOD-SUPPORT-RESEARCH.md).
Nothing is integrated into navigation, IPC, the adapter schema, sessions or the
data-migration set yet.

## Agreed shared architecture (checkpoint decisions)

- Installation identity is the runtime lifecycle's `InstallationId`
  (`<runtime-id>.<hex16>`, persisted in C03 and seeded from the derived value).
  It moves only through the lifecycle's explicit, verified relocation; no
  marker is written into external folders.
- Profiles of an installation that disappears are kept as *detached* and
  never deleted automatically.
- Mod state lives in its own versioned `mod-profiles.json`. Dataset migration
  v3 belongs to C02/C03; v4 is reserved for M03.
- Mod management uses the shared reviewed mod capability (typed
  `ModSupport::Reviewed(ModContract)` in `contract.rs`), the protected-path
  policy, the shared archive extractor, the transaction primitives and the
  `Engine::exclusive()` lease. It adds no second extractor, transaction engine
  or lock protocol.
- Vanilla sessions never depend on mod deployment. Modded sessions use mutable
  state that is separate from vanilla.
- Compatibility is never advertised without a reviewed and verified runtime
  contract. Real modded launch stays disabled until a separately reviewed,
  authorized runtime contract exists.

## Principles

1. **Capability-driven.** A runtime has mod support only if its reviewed
   contract says so. Today none does (every reviewed CNF wrapper sets
   `LARP_NO_MODS=1`; VIctory has no mechanism). The UI says "unavailable"
   rather than guessing.
2. **Non-destructive.** Mods never touch the game directory, a runtime
   installation, pinned files or the Wine prefix. A modded session sees a
   launcher-staged, read-only folder bound into the sandbox by a reviewed
   wrapper mode. Vanilla is the unchanged reviewed wrapper.
3. **Consent for code.** Every supported mod format is native code. Each mod
   version needs explicit execution consent bound to its digest.
4. **Honest metadata.** The runtime knows no versions, dependencies or
   compatibility. Declarations come from an optional `vi-mod.json` and are
   shown as declarations. Unknown is shown as Unknown.
5. **Reuse, don't duplicate.** Archive extraction (`lifecycle::safe_extract_generic`),
   path validation (`lifecycle::validate_entry_path`), tree digests
   (`storage::tree_digest` for saves; mod versions use `domain::content_digest`), atomic writes (`storage::write_json`), coordination
   leases and the data-migration engine are reused. The mod domain adds no
   second extractor, transaction journal or lock protocol.

## Components

```text
                       ┌──────────────────────────────┐
 Mods page (M06) ──IPC─┤ mods::service  (M02–M05)      │
                       │  library · profiles · deploy  │
                       └──┬───────────┬───────────┬────┘
                          │           │           │
              mods::domain│  mods::plan│           │ Shared (runtime lifecycle)
   (types, validation,    │ (conflicts,│           ├─ InstallationId / capability
    classification) ──────┘  load order)│           ├─ protected paths
                                        │           ├─ extraction + staging txn
                                        │           ├─ session lock / idle check
                                        │           └─ launch: vanilla | modded(mount)
```

- `mods::domain` (implemented now): pure types, `vi-mod.json` validation, file
  classification, PE inspection. No I/O beyond reading a staged tree.
- `mods::plan` (implemented now): conflict, dependency and load-order analysis
  for a profile against a runtime capability. Pure, deterministic, tested.
- `mods::service` (M02–M05, after coordination): library store, profile
  document, deployment generations, IPC.

## Data model

### Library (M02)

```text
$XDG_DATA_HOME/vi-launcher/mods/
  library/<digest>/                 immutable, 0500 dirs / 0400 files
    content/…                       isolated copy of the package
    record.json                     ModRecord: id, source, imported_at, manifest, files, digest
  staging/op-<pid>-…/               shared StagingArea (imports, archive unpacking)
  deploy/<installation-id>/<profile-id>/g000007/       sealed generation (the mods folder)
  deploy/<installation-id>/<profile-id>/current.json   Pointer { current, previous }
$XDG_DATA_HOME/vi-launcher/transactions/               shared TransactionStore journals
```

- **Identity:** `ModId` = manifest `id`, else a slug of the folder/archive name
  (validated with `storage::id`); the user may edit it only when there is no
  manifest. A version is identified by its content digest
  (`domain::content_digest`: SHA-256 over every file's path, size and SHA-256,
  ignoring empty folders and file modes). Two imports with identical bytes are
  the same version; an "update" is a new digest for the same `ModId`.
- **Implemented layout:** `mods/library/<digest>/{content/, record.json}`, with
  `content/` an isolated copy sealed read-only (folders 0500, files 0400).
  Copies use copy-on-write cloning (`FICLONE`) when the filesystem supports it
  and a byte copy otherwise, **never hard links**, so neither the user's source
  folder nor a deployment can change library bytes through a shared inode.
- **Preview binding:** an import names the digest the user previewed. It is
  refused if the folder or archive changed since, and the copy is scanned
  again and must produce the same digest before it is committed with
  `StagingDir::commit` (a no-replace rename).
- **Archives:** `.zip`, `.tar.gz` and `.tgz` are unpacked only by the shared
  `archive::extract` with `Policy::MOD` (16,384 entries, 1 GiB per file,
  2 GiB total, depth 8, case-insensitive file collisions) into a private
  shared staging folder, then scanned and imported like a folder. Folders
  that differ only in case are refused by the extractor and, for folder
  imports, by the package scan.
- **Record:** source kind (`folder` | `archive`), original name only (no
  absolute path, for privacy), byte size, file list with per-file SHA-256 and
  classification, the validated manifest or `None`.
- Library content is never deleted while a profile or a kept deployment
  generation references it (`ModProfiles::referenced_digests` ∪
  `Deployments::referenced_digests`); removal moves the version aside with
  `staging::move_noreplace` and deletes it with `staging::remove_tree`.

### Mod profiles (M03)

New versioned document `mod-profiles.json` (schema 1) added to the
data-migration `DOCUMENTS` set as DATA-MIGRATION.md already anticipates.
**Shared:** touching `data_migration.rs` is coordinated with the lifecycle
owner because it also adds `active-versions.json` changes.

```jsonc
{
  "version": 1,
  "installations": {
    "<installation-key>": {
      "selected": "default" | null,          // null = vanilla
      "profiles": {
        "default": {
          "name": "Default",
          "mods": [ { "id": "example-overlay", "digest": "…", "enabled": true } ],
          "resolutions": { "conflict:<file>": "<mod-id>" },
        }
      },
      "consent": { "<consent-identity>": { "modId": "…", "digest": "…", "codeFiles": ["…"], "grantedAt": 0 } }
    }
  }
}
```

- Consent grants are stored per installation, keyed by the consent identity
  (see below), not inside a profile.
- Keyed by **installation**, not runtime ID: two installations of the same
  runtime keep separate profiles (M03). `installation-key` comes from the
  shared interface below.
- Whether Play loads mods is a launcher preference (`playWithMods`, on by
  default), not a profile, so "Play without mods" never depends on a
  deployment. Since v0.9 the profile selection only names the profile
  modded Play uses; without one it is **Default**.
- Profile edits are refused while a session or exclusive operation holds the
  coordination lease (M03 "prevent changes during an active session").

## Execution consent (implemented)

`mods::consent` binds a grant to a *consent identity*: SHA-256 over the
record's mod ID and display name, the content digest, each code file's path,
SHA-256 and PE machine, and the security-relevant manifest declarations (ID,
name, version, authors, homepage, requires, conflicts and declared runtimes).
Any change produces a new identity, so consent is revoked by construction when
content or relevant metadata changes. The UI distinguishes *Required* from
*Changed since consent*. `ConsentLedger::prune` drops grants that no current
library record matches. Import time and source name are deliberately excluded.

## Mod formats (from research)

| Kind | Accepted | Notes |
| --- | --- | --- |
| `nativePlugin` (`.dll`, `.asi` at the package top level) | CNF with a mods-capable reviewed wrapper | Must be an x64 PE32+ DLL; anything else is structurally incompatible. Requires consent. |
| `data` (other regular files, any depth below top level) | yes | Copied beside the plugins; never loaded by the runtime itself. Counted for conflicts. |
| `installer` (`.exe .msi .bat .cmd .ps1 .sh .vbs .com .scr .lnk .reg`) | **rejected** | Never auto-run (M02). |
| `protectedName` (`winmm.dll`, `d3d12.dll`, `d3d12core.dll`, `dxgi.dll`, `d3dcompiler_47.dll`, `mfgunlocker.dll`, `amd_fidelityfx_*.dll`, `sl.*.dll`, `larp.exe`) | **rejected** | Would shadow wrapper-provided or loader-special modules. |
| `shaderReplacement` (`*.dxil`, `*.views`, `*.interface`) | **rejected** | Shader set is integrity-pinned. |
| `gameArchive` (`*.rpf`) | **rejected** | No runtime mechanism; game mount is read-only. |

Package normalization: if an archive has a single top-level folder and no
loose root files, that folder is the package root (same rule the lifecycle
code uses for upstream archives). Plugins must then be at the package root
because the CNF loader does not recurse; a plugin found deeper is reported as
"not loaded by this runtime" and blocks import unless the user picks a
different root.

## Optional mod manifest `vi-mod.json` (schema 1)

Launcher convention, not an upstream format. Optional; absent means every
field is Unknown.

```json
{
  "schema": 1,
  "id": "example-overlay",
  "name": "Example overlay",
  "version": "1.2.0",
  "authors": ["Example Author"],
  "license": "MIT",
  "description": "Short text.",
  "runtimes": [{ "family": "cnf", "releases": ["1.2.3-amd", "1.2.4-amd"] }],
  "requires": ["example-core"],
  "conflicts": ["other-overlay"],
  "homepage": "https://example.org/mod"
}
```

Validation rules (implemented in `mods::domain`): unknown fields
rejected; `id` per `storage::id`; strings bounded and free of control
characters; at most 32 entries per list; `requires`/`conflicts` must not name
the mod itself; `homepage` must be `https://`; `runtimes[].releases` must name
reviewed release strings to be considered a match, otherwise compatibility is
"declared for an unknown release" and shown as Unknown.

Compatibility result per mod and installation: `Incompatible` (structural,
e.g. 32-bit PE, or runtime lacks the capability), `Declared` (manifest names
this release; still the author's claim), `Unknown`.

## Conflicts, dependencies and load order (M04)

Implemented in `mods::plan::analyse(profile, capability)`:

- **Case and nesting:** inside one package and across enabled mods, folders
  whose names differ only in case (`Data/` and `data/`), a file and a folder
  with the same case-insensitive path, and the same mod enabled twice all
  block, because the Windows runtime folds case.
- **File collisions:** case-insensitive collision of any top-level name between
  enabled mods. For plugins this is a hard conflict because CNF silently loads
  only the first; for data files it is a conflict because the staged folder can
  hold only one. Resolution is explicit: the user picks the winning mod; an
  unresolved collision blocks deployment.
- **Declared dependencies:** a `requires` entry that is not enabled →
  `MissingDependency` (blocking). Disabled-but-installed is reported distinctly.
  No automatic resolution (deferred per roadmap).
- **Declared incompatibilities:** `conflicts` naming an enabled mod →
  `DeclaredIncompatibility` (blocking); symmetric.
- **Load order:** computed, displayed, not editable. Within the single staged
  folder CNF sorts by file name; the plan reports the effective order. If a
  future capability declares `asiHosts` (v1.3.x ViceHook), `.asi` files are
  shown as "loaded by <host>" when the host is present.
- **Unknown compatibility** is a warning, never silently a pass or a block.

## Deployment (M05, automatic since v0.9)

Implemented in `mods::deploy` on the shared `transaction::TransactionStore`
(`<data>/transactions`, kind `mod-deploy`). Callers hold `Engine::exclusive()`.
Users never deploy by hand: `ModService::prepare` runs under the operation
lease right before every modded Play and deploys only when the active
profile's plan fingerprint differs from the live generation's, or that
generation fails verification.

1. Refuse unless the plan is deployable: no blocking issue, which includes a
   reviewed mod contract (`CapabilityUnavailable`) and consent for every
   plugin. Every source version is re-verified against its library record and
   free space is checked (`staging::ensure_free_space`).
2. Build the generation in the transaction's private directory by isolated
   copy (copy-on-write clone or byte copy, never hard links) of the planned
   files, seal it read-only and record its `storage::tree_digest` and the
   plan's fingerprint (`Plan::fingerprint`: every staged path with the
   library version and bytes that supply it).
3. `place` it at `deploy/<installation-id>/<profile>/g<NNNNNN>` (never
   replacing anything), write the new `current.json` in the transaction
   directory and `replace` the live pointer. Earlier generations, including
   one a v0.8 launcher kept for rollback, are `remove`d in the same
   transaction. Commit.
4. Before a modded launch, `Deployments::launch` re-hashes the live generation
   and reports consent; the shared `ModLaunch::authorize` checks the contract,
   the deployment root, the installation and the digest again.

Failure model: an error at any step, or a crash, rolls the transaction back
(on drop, or by `Deployments::recover` at startup), restoring the previous
pointer and generations byte for byte; tests inject failures at the
transaction's `intent`, `rename` and `commit` checkpoints. Deleting a profile
removes its generations in one transaction. Nothing in the runtime tree, game
tree or prefix is ever written. User-facing rollback, verify and undeploy were
removed in v0.9: the next modded Play would rebuild the profile as it is, so
the way back is to disable a mod.

## Mods on Play (M03, M06; simplified in v0.9)

- **Install → enable → Play.** `mods_import` (`ModService::install`) imports
  the previewed package, adds it to the installation's active profile
  (creating **Default** when there is none) and enables it. Native code is
  granted only when the user ticked *Allow its code to run* in the preview;
  the grant is for the previewed content digest. A mod that would add a
  blocking issue (code not allowed, a collision, a declared conflict) stays
  disabled and the issues are returned and shown.
- The Play page shows a **Mods** field (`ModsField` in
  `src/components/play.tsx`) for the runtime's active installation: *On* or
  *Off*, stored as `playWithMods`. Play is modded when mods are on, the
  runtime contract reports `available` support and the active profile has
  enabled mods. It is never downgraded to vanilla because the mods need
  attention: the launch then fails with the reason. Without support or
  enabled mods the field is disabled and says why, and Play is vanilla.
- `ModService` is the registered `LaunchContribution`
  (`Engine::launch_contribution()`). The engine asks only after the runtime
  contract reports verified support. `prepare` brings the active profile's
  deployment up to date, or fails with a clear error (no enabled mods,
  blocking issues, an unreadable document). `for_launch` then answers with
  the live deployment, and `ModLaunch::authorize` checks consent and the
  deployment digest. Only `cnf-v124-amd@3` is verified today.
- Vanilla: today's launch path, unchanged.
- Modded: requires (a) a mods capability for the installation, (b) a
  deployable plan, (c) consent for every enabled plugin digest, (d) a
  verified generation. The session record stores which mods ran (see below), so
  history and diagnostic reports show them, without paths.
- The pre-session save snapshot is mandatory for modded sessions and labelled
  "Before modded session".

Every modded session keeps what it loaded: installation, profile, and the ID,
name, version and digest of each mod (`mods` in `sessions.json`, an unknown
field that older launchers preserve). When a session fails, `mods/suspects.rs`
compares that list with the last session of the same profile that went well, so
later edits of the profile do not matter. The offer to take the changes back is
made only if the remaining mods can be deployed.

## Shared interfaces required from the runtime lifecycle owner

These are requests, not changes made by this branch.

| # | Interface | Needed for | Proposed shape |
| --- | --- | --- | --- |
| S1 | **Installation identity** | Profiles, deployments | A stable, path-independent `InstallationId` (e.g. adapter ID + SHA-256 of canonical root, or a registry-assigned UUID persisted in `active-versions.json`), surviving rescan and launcher upgrade; plus an event/hook when an installation is removed so its mod profiles can be archived. Current identity is `(runtime id, root path)` in `registry::Runtime::same_installation`. |
| S2 | **Mod capability in the reviewed contract** | Capability gating, UI | Either an adapter descriptor block or a C01 catalogue entry: `mods: { mechanism: "cnf-native-plugins", formats: ["dll","asi"], arch: "x64", asiHosts: [], modded: { wrapper, wrapperHash, mountPoint: "/app-cnf/mods", saveProfile, cacheRoot } }`. Absent = unavailable. Delivered as `mod_contract::ModContract` (compiled-in, reviewed); mod management consumes it directly. |
| S3 | **Reviewed modded wrapper mode** | Any real mod loading | A pinned wrapper (or reviewed argument) that: does **not** set `LARP_NO_MODS=1`; binds one launcher-provided directory read-only at `/app-cnf/mods`; masks `%LOCALAPPDATA%\larp\mods` with `--tmpfs`; keeps every existing mount, mask and network restriction; optionally uses a separate save profile and cache slot. Wrapper review is the lifecycle owner's process. |
| S4 | **Protected path set** | Import validation, deploy | A function returning protected absolute paths and protected module names for an installation (game dir, required files, wrapper, binary, shader set, recording files, cache, save path, wrapper-provided DLL names), so mods and lifecycle code share one definition. |
| S5 | **Extraction and staging transaction** | M02, M05 | Confirm `lifecycle::safe_extract_generic` / `validate_entry_path` remain the shared API (with configurable limits, e.g. a 512 MiB mod cap) and expose the C02 staging/commit/rollback helper for reuse. |
| S6 | **Session lock / idle check** | M03, M05 | A public "exclusive operation" guard built on `session::idle_locks` + coordination lease, usable by mod operations, and a session-start hook that receives `SessionKind::{Vanilla, Modded{mount_dir, digest}}`. |
| S7 | **Launch extension** | Modded Play | `LaunchContext` gains an optional, reviewed "extra read-only bind" handed only to the S3 wrapper (never a free-form env/arg). |
| S8 | **Migration slot** | `mod-profiles.json` | Agreement on adding the document to `data_migration::DOCUMENTS` and the dataset version bump ordering relative to C-series changes. |

## UI (M06, implemented)

`src/components/mods.tsx` is in the navigation (Alt+3) and talks to the mod
service over IPC (`src/lib/mods.ts`); there is no mock data. It follows the
existing page anatomy (`Header`, `panel` sections, `setting-row`, `Notice`,
`confirm-dialog`) and sections:

1. On an unsupported installation, one notice says why mods do not load
   (from the shared `ModSupport`) and that Play starts without them; the
   page is marked **Organize only**.
2. Install a mod: folder or archive, then a preview with the files and their
   class, problems that block import, the mod ID (editable without
   `vi-mod.json`) and the *Allow its code to run* checkbox.
3. Mod profiles: which profile Play uses, rename, delete and create.
4. Your mods: the active profile's mods with update, code consent, enable
   and remove, and whether they are ready for Play. Below them, sharing them as
   a line of text, using them on another runtime and adding somebody's line
   ([MOD-CATALOGUE.md](MOD-CATALOGUE.md#lists-to-share)).
5. Needs attention, shown only when the plan has issues, with an explicit
   winner per collision.
6. Advanced (collapsed): installation picker, add from the library, the
   effective load order, the prepared copy, library verification, the library with its
   versions and uninstall, and profiles of missing installations (kept
   unchanged, moved here only on request with mods disabled and consent
   cleared, or deleted after confirmation).

Every change is refused while a session runs, and the controls are disabled.
The page was checked in the packaged release build under Xvfb with a synthetic
user runtime and synthetic plugin packages, and the real `App` was rendered in
headless Chromium from 740 to 2560 px wide, with and without the live-session
and update chips.

## Installation changes (implemented)

`mods::service::ModEvents` is registered in `Engine::installation_events`.

| Change | Mod management |
| --- | --- |
| Activate (switch installation) | Nothing moves; each installation keeps its own profiles, consent and deployments. |
| Repair | Nothing changes; the reviewed contract and identity stay. |
| Remove or delete a runtime | The user is told that its profiles go: profiles, code consent and deployments are deleted. Mods stay in the library, and modded state is kept without an owner. Refused only while the profiles cannot be read. |
| Its folder is missing | Profiles stay, shown as detached and read-only, until moved or deleted on request. |
| Relocate, executable identical | Profiles stay attached under the kept ID. |
| Relocate, executable changed or unknown | Mods disabled, consent cleared, deployments removed; the profile contents stay. |
| Explicit "Move here" of detached profiles | Mods disabled, consent cleared, old deployments removed. |
| Forget a missing installation | Refused while it has profiles or code consent; the Mods page shows them under its folder and deletes them on request. Afterwards any remaining deployment under the ID is removed and modded state is kept without an owner. |

Enabled mods and consent never move to another installation silently.

Forget is refused rather than cleaning up, because installation IDs are
derived from the folder: importing the same folder again after a Forget
yields the same ID, and profiles or consent kept under it would apply to a
copy nobody has accepted since. When launches fall back from a missing
selected installation to another one, the modded contribution is the
fallback installation's own selection, never the missing one's.

## Modded state

A modded session gets `<data>/mod-state/<installation-id>/<mod profile>`
(`Deployments::state_base`), resolved by `ModLaunch::authorize` against the
contract's `ModdedState` declaration: one directory per declared slot (saves,
caches, Wine prefix and so on), never the vanilla save path, and a separate
save-backup profile. Only the verified contract `cnf-v124-amd@3` declares
one (seven slots, see below).

## Acceptance (M07)

Evidence on synthetic data only; no runtime, installation or save is used.

- **Malformed or newer profile documents** (malformed JSON, a newer version
  with unknown fields, an inconsistent selection, no version) are kept byte
  for byte. Every profile, consent, deploy, version-removal, adopt and
  forget operation fails closed with an error; the library and an
  existing deployment's verification keep working. A changed executable
  reported while the document is unreadable still removes that
  installation's deployments and leaves a disarm marker
  (`<data>/mods/disarm/<id>`) that is applied before the document is next
  used, so stale consent never returns.
- **Consent reuse**: the same plugin bytes with changed authors, or changed
  data files, read as changed since consent; the old identity cannot be
  replayed and deployment is refused. Consent never carries to another
  installation.
- **Disguised executables**: a file classified as data that starts with the
  `MZ` signature is refused at import (`hiddenExecutable`), so code cannot
  escape the consent list under a data name.
- **State isolation** (`modded_state_is_isolated_from_vanilla_and_between_profiles`):
  each installation and profile gets its own saves, cache, shader cache,
  configuration and Wine prefix under `<data>/mod-state`, disjoint from each
  other and from deployments, the library, runtime state and backups, with a
  backup profile distinct from vanilla. A link planted in the state root is
  refused and the vanilla file it points to is unchanged.
- **End to end under Wine** (`synthetic_plugin_runs_only_in_the_isolated_modded_session`,
  ignored by default; see `qa/mod-e2e/README.md`): a self-built harmless
  plugin and an independent test host are imported, consented, deployed and
  authorized against a synthetic verified contract, then run in a bubblewrap
  sandbox with the deployment read-only at `/app-cnf/mods` and every state
  slot bound from `<data>/mod-state`. The modded session loads the top-level
  plugins in byte order and writes only modded state; a vanilla session loads
  nothing; neither touches the other's saves or Wine prefix; the deployment
  still verifies.

What this does not prove: behaviour of a real runtime. That needs the
reviewed S3 wrapper, a registered `ModContract` and an exact acceptance
record in `verified_contracts()`, each reviewed separately. The S3 wrapper must resolve the `installation`
anchor and the game binary against `VI_INSTALLATION_ROOT`, which every
wrapper launch receives. Modded wrappers follow PR #3's fixed
`"environment"` launch-root contract: the launcher does not read their
text, so this is confirmed only by the S3 review bound to the pinned
wrapper digest (RUNTIME-MOD-CONTRACT §7). Real acceptance therefore
includes two installations of one runtime: a modded session on the second
copy runs that copy, anchors its modded state there and leaves the first
copy byte-identical. The synthetic Wine run binds
the installation at a fixed sandbox path and does not cover this.

### Real-runtime acceptance plan

**Result:** run on `0.8.0-dev.4` against `cnf-v124-amd@2`. Cases 0–11 pass and the
production manifests match; see
[v0.8.0-dev.4-m07-acceptance.md](archive/v0.8.0-dev.4-m07-acceptance.md). The owner
approved that functional acceptance, including its deviations. Revision 3 adds
only the protected runtime inputs (note f). Its focused regression
(R0–R4 in `qa/mod-acceptance/README.md`) passed on `0.8.0-dev.5`
([v0.8.0-dev.5-m07-regression.md](archive/v0.8.0-dev.5-m07-regression.md)), which
proposes the `ContractVerification` for revision 3. The owner approved that
record exactly as proposed, and it is applied from `0.8.0-dev.6`:
`cnf-v124-amd@3` is the only verified and reviewed contract, and no candidate
remains. A focused production-mode acceptance (P1–P5 in
`qa/mod-acceptance/README.md`) checked it without any developer variable
and passed
([v0.8.0-dev.6-production-acceptance.md](archive/v0.8.0-dev.6-production-acceptance.md)).

Runs jointly with the runtime lifecycle session, with the owner at the
machine for Play, once PR #3's final candidate is verified and the runtime
locks are free.

**Prerequisites**, each reviewed on its own:

1. A reviewed descriptor and pinned vanilla wrapper for the runtime under
   test (`cnf-v124-amd` today; v1.3.1 after its reviewed descriptor, see
   MOD-SUPPORT-RESEARCH Finding 5).
2. The S3 modded wrapper `src-tauri/wrappers/launch-cnf-v124-modded.sh`
   (candidate, pinned as `CNF_V124_MODDED_WRAPPER_HASH`), reviewed with the
   fixed `"environment"` launch-root contract (the launcher does not inspect
   its text). It starts the installation in `VI_INSTALLATION_ROOT` and checks
   the pinned executable digest. It does not set `LARP_NO_MODS`, and binds the
   deployment read-only at the loader's executable-directory `mods` folder
   (`/app-cnf/mods`). The larp-root `mods` folder does not exist in the
   sandbox, and the prefix `AppData\Local\larp\mods` is masked. It binds
   exactly the seven reviewed `VI_MOD_STATE_*` slots in order (saves, cache,
   two shader caches, Wine prefix, logs, home), mounts no vanilla state and
   keeps every other vanilla mount, mask and network restriction. Revision 2
   runs no host-side helper. The memory watchdog and telemetry scripts are
   removed, along with their switches. The sandbox always runs in the
   foreground under Pierhead's own supervision: scope memory limits, the
   launcher's CNF memory watchdog and its stop handling. Modded sessions
   therefore show no live telemetry, which is accepted as a limitation.
   Revision 2 passed an independent byte review as an acceptance candidate
   ([MOD-WRAPPER-REVIEW.md](archive/MOD-WRAPPER-REVIEW.md)). The owner accepted
   notes c–e. Contract revision 3 resolves note f by pinning the
   runtime-local inputs (protected inputs, see
   [RUNTIME-MOD-CONTRACT.md](RUNTIME-MOD-CONTRACT.md)).
3. The candidate contract `cnf-v124-amd@3` (`candidate_contracts()`), bound
   to release `1.2.4-amd`, the executable digest, the vanilla and modded
   wrapper digests, the protected inputs and revision 3. It is registered in every build but
   available only under the candidate gate below, and always reported as
   "Mod acceptance candidate · Not verified". A modded session starts only
   the exact executable the contract names, with no fallback to a build the
   user accepted for vanilla play.
4. The harmless plugin `qa/mod-e2e/real-plugin.c`, built fresh for the run
   (KERNEL32 only; it appends one line with its PID and load path to
   `%TEMP%\vi-test-plugin.log` and does nothing else).

**Disposable state** (`qa/mod-acceptance/README.md`). The launcher runs as
a transient `systemd-run --user` service with an isolated `HOME` and `XDG_*`
directories. Two reflink copies of the runtime serve as installations: P in
the isolated `~/Games`, and S outside it. No save is copied. A manifest of
production launcher data and every real save profile is taken before and
after, and the two must be identical.

**Cases and evidence:**

| # | Case | Pass when |
| --- | --- | --- |
| 0 | Candidate gate | The launcher log has the one-line candidate notice; the Mods page and the runtime tags say "Mod acceptance candidate · Not verified", never a verified or trust label. |
| 1 | Import, preview, consent, deploy on P | Preview lists `vi-test-plugin.dll` as x64 code; deploy is refused before consent; the deployment verifies afterwards. |
| 2 | Modded Play on P | larp logs the plugin as loaded from below the deployment mount; the plugin's line is in P's modded prefix slot under `<data>/mod-state/<P>/<profile>`; P's vanilla saves and prefix and all of S are byte-identical. |
| 3 | Vanilla Play on P right after, then Modded again | Vanilla: no loader line and no plugin line anywhere; vanilla saves are used. Modded again: the plugin loads and the modded saves of case 2 are still there. |
| 4 | Switching to S | P's consent, profiles and selection do not apply to S; Modded stays unavailable until a profile is deployed on S; deploying there asks for consent again. |
| 5 | Wrong installation and launch root | A modded session on S starts S's executable and S's modded state, never P's (process command line, state folders). Because the modded wrapper is `"environment"`-rooted, a modded session on S is allowed although S is outside `~/Games`. Vanilla Play on S is refused before anything starts, because v1.2.4's vanilla wrapper declares `{"home": "Games"}`. |
| 6 | Save ownership | The pre-session backup of modded saves uses the profile `<contract profile>-<mod profile>`, is shown with its installation as owner, and cannot be restored into vanilla saves. |
| 7 | Consent | Updating the plugin bytes, or revoking consent, refuses the next modded launch until consent is granted again. |
| 8 | Deployment integrity | A byte changed in the live deployment is detected before the next modded Play, which rebuilds the profile from the verified library; a changed library version refuses the launch. (v0.8 refused the launch and offered rollback.) |
| 9 | Recovery | The launcher killed during a deployment recovers on the next start, with the previous generation live and no partial files. |
| 10 | Relocation and Forget | Relocating S to a changed executable disables its mods and clears consent; Forget of a missing S is refused until its profiles are deleted. |
| 11 | Process cleanup | After a modded session ends by quitting the game, and after one is stopped from the launcher, no `larp.exe`, `wineserver` or `bwrap` process and no session scope remain. The shared CNF lock is free, and a vanilla session starts at once. |

Only when every case passes, and the before and after production manifests
match, is an acceptance record written. A `ContractVerification` for exactly
the accepted revision (adapter, release, executable digest, vanilla and
modded wrapper digests, protected inputs, revision) is then proposed for review in
`verified_contracts()`, and the contract moves to `reviewed_contracts()`.
Any change to the contract or the modded wrapper is a new revision and needs
its own acceptance.

**Candidate gate (decided).** Cases 1–11 need the contract to be available,
while production modded execution stays off. `ModPolicy::current()` reads
the launcher's own process environment once at start-up. A candidate is
considered only when all of these hold:

- the compiled-in version (`CARGO_PKG_VERSION`) is a `-dev` version, so no
  release build can enable one;
- `VI_LAUNCHER_DEV=1` is set;
- `VI_LAUNCHER_MOD_CANDIDATE` names the exact `<adapter>@<revision>`.

Descriptors and the webview cannot set either variable. Without the gate
the contract reports `notVerified`. The 0.8.0-dev.3 acceptance build is
attested and retained but not published, and attestation does not verify
the contract.

**Modded backup owner (case 6), resolved.** Backups were given an owner
only when their recorded folder lay inside an installation, so backups of
modded saves (in `<data>/mod-state/<installation>/…`) had none, and two
installations' modded backups looked the same on the Saves page. A backup
recorded below `<data>/mod-state/<id>/` now belongs to `<id>` while that
record exists (`installations::containing`, agreed with PR #3). Restore was
already safe: the profile name differs from vanilla, so a modded backup is
refused for vanilla saves.

**Accepted limitations, tracked for v0.9** (owner decision, 2026-12-13;
milestone v0.9):
- modded sessions show no live telemetry in the launcher (#10);
- a backup of modded saves cannot be restored from the Saves page (#11;
  resolved in v0.9: the Saves page lists each mod profile's saves, tagged
  "Mods", and restores its backups there; modded saves can now be
  a source for "Add latest saves", with a warning);
- an executable acceptance cannot be withdrawn, so a moved copy that was
  accepted before relocating blocks the relocation (#12);
- modded sessions compile their own pipeline and shader caches, separate from
  vanilla (#13).

## Implementation status

| Item | Location | Tests |
| --- | --- | --- |
| Availability only from the shared `ModSupport`/`ModContract`; research explains why each current runtime is unavailable | `mods::domain::assess` | 2 |
| `vi-mod.json` schema 1 parsing and validation | `mods::domain` | fixture manifests in `src-tauri/fixtures/mods/` |
| File classification, x64 PE32+ inspection, package scan (no links/special files, limits, per-file SHA-256), executables under data names refused | `mods::domain` | 8 |
| Content digest, ID derivation, wrapper-folder unwrapping, case-variant folder and file-versus-folder detection | `mods::domain` | 3 |
| Content-addressed library on the shared `StagingArea`: folder and archive (shared extractor) preview, preview-bound import, isolated read-only copy, dedupe, update detection, verification, reference-checked removal, startup sweep | `mods::library` | 10 |
| Dataset 4: `mod-profiles.json` joins the migration set; 3→4 keeps it byte for byte, interrupted runs restore it, newer or malformed documents never block migration or startup; direct upgrade from the dataset-3 release fixture and a 2→3→4 chain | `data_migration` | 5 |
| Transactional deployment generations on the shared `TransactionStore`: sealed isolated copies, pointer swap, only the live generation kept, plan fingerprints, v0.8 pointers read and cleaned up, verification, undeploy, injected-failure rollback, crash recovery, deployment references, `ModLaunch` contribution checked by `ModLaunch::authorize`, modded state isolation | `mods::deploy` | 6 |
| Digest-bound consent with metadata-sensitive identity and revocation | `mods::consent` | 4 |
| `mod-profiles.json` v1 model: per-installation profiles, vanilla default, add/update/enable/remove, resolutions, detached status, explicit relocation, modded state slots, strict persistence | `mods::profiles` | 6 |
| Conflict, dependency, incompatibility, consent, structural, folder-case, duplicate, missing-version and load-order analysis | `mods::plan` | 10 |
| Mod service: views, preview, install into the Default profile with consent from the preview, prepare before a modded Play, edits, consent grant and revoke, adopt and forget detached profiles, startup sweep; organize-only on unsupported installations; tampered content, changed consent, interrupted and disk-full operations; unreadable documents kept and fail closed; consent not reused after metadata or data changes | `mods::service` | 13 |
| Synthetic Wine end-to-end acceptance, and the real-acceptance plugin importing as consented x64 code (both ignored by default) | `mods::service`, `qa/mod-e2e` | 2 |
| IPC commands (lease-held, refused during a session) and missing-path errors | `mods::commands` | 1 |
| Installation-change subscriber: no transfer on any change, disarm on a changed executable, Forget refused while profiles or consent remain, a re-import of the same folder starts clean, a fallback installation never uses the missing one's selection | `mods::service::ModEvents`, engine tests in `tests.rs` | 4 |
| Mods page in navigation, on IPC | `src/components/mods.tsx` | 15 + 1 app test |
| Play Mods field and modded launch call, gated on contract support and enabled mods, never downgraded to vanilla | `src/components/play.tsx`, `src/app.tsx` | 5 + 1 app test |
| Registered launch contribution (selected live deployment, fail-closed) | `mods::service`, engine test in `tests.rs` | 2 |

Modded launch in production is enabled only for the verified contract
`cnf-v124-amd@3` (CNF v1.2.4-amd, with its exact executable, wrappers and
protected inputs). Every other runtime stays organize-only. Another runtime
or revision needs its own real-runtime acceptance, review and approved
record in `verified_contracts()`.

## Shared dependencies (Phase 2)

| Need | Status |
| --- | --- |
| `contract::InstallationId` | **Used**: installation keys are validated by `InstallationId::parse`; deployments are keyed by it. Relocation keeps the ID (no profile change); `ModProfiles::relocate` remains for an explicit merge of distinct IDs. |
| `mod_contract::ModSupport` / `ModContract` | **Used**: the only source of availability; plan and profile analysis take the shared contract. |
| `archive::extract` (`Policy::MOD`), `cancel::CancelToken` | **Used** for archive import. |
| `staging` (`StagingArea`, `move_noreplace`, `remove_tree`, `ensure_free_space`) | **Used** by the library and deployments; the private helpers were removed. |
| `transaction::TransactionStore` | **Used** for deployment generations, rollback, undeploy and recovery. |
| `ModLaunch` / `authorize` | **Produced** by `Deployments::launch` with the mod profile and authorized against `<data>/mod-state`; `ModService` is registered as the launch contribution for the S7 session builder. Refused today (no reviewed contract). |
| `PathPolicy` | Not needed by deployment: generations live in launcher data, never in the runtime tree. Needed by M07 only for the reviewed mount. |
| `Engine::exclusive()` | **Used** by every mod IPC mutation, which is also refused during a session. |
| Dataset migration v4 | **Done** on top of the lifecycle's v3: `mod-profiles.json` is in `DOCUMENTS` and `ADDED_DOCUMENTS`, backed up and recovered, and never validated by migration. |
| `InstallationEvents` | **Used**: `ModEvents` is registered in `Engine::installation_events`; deployments live in launcher data, so no lifecycle change is refused for them. |
| Transaction journal gate | **Inherited**: deployments use the shared `TransactionStore`, whose `begin()` refuses while any journal is unresolved. |

## Execution plan M02–M07 (after the checkpoint)

| Step | Milestone | Work | Depends on |
| --- | --- | --- | --- |
| 1 | M02 | Library store, folder/archive import with preview and normalization using the shared extractor; record files, source, digest. Tests: traversal, links, oversized, installers, protected names, PE arch. | S5, S4 |
| 2 | M03 | `mod-profiles.json` schema + migration fixture; enable/disable/update/uninstall; per-installation profiles; lease-guarded edits. | S1, S6, S8 |
| 3 | M04 | Wire `mods::plan` to profiles; conflict resolution persistence; capability-aware load-order display. | S2 |
| 4 | M05 | Generation builder, verification, rollback, sweeper; injected failures (ENOSPC tmpfs, interrupted rename, digest tamper). | S5, S6 |
| 5 | M06 | IPC commands (`mods_state`, `mods_import_preview`, `mods_import`, `mods_profile_update`, `mods_consent`, `mods_deploy`, `mods_rollback`), Mods page in navigation, Play session-type control, consent dialog. Frontend tests. | Steps 1–4, S7 |
| 6 | M07 | Self-built test plugin; real acceptance on CNF v1.2.4-amd with the S3 wrapper: import, consent, modded launch (marker in log), vanilla launch (no marker), update, conflict, uninstall, rollback, protected-file rejection, crash/ENOSPC recovery; independent tester evidence. | S3, S7 |

Until S2/S3 exist, the milestone can ship steps 1–3 and the page behind the
"unavailable" capability state, which is the honest state for every current
runtime.
