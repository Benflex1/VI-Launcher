# Mod management design (M01–M07)

Status: the coordination checkpoint was approved on 12 December 2026. Phase 1
(components that need no shared API) is implemented; Phase 2 waits for the
shared runtime foundation and Phase 3 (M06 integration) for stable contracts.
Research evidence is in [MOD-SUPPORT-RESEARCH.md](MOD-SUPPORT-RESEARCH.md).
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
  `archive::extract` with `Policy::MOD` (2048 entries, 256 MiB per file,
  512 MiB total, depth 8, case-insensitive file collisions) into a private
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
- Vanilla is the absence of a selected profile, not an empty profile, so
  "Play vanilla" never depends on a deployment.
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

## Deployment and rollback (M05)

Implemented in `mods::deploy` on the shared `transaction::TransactionStore`
(`<data>/transactions`, kind `mod-deploy`). Callers hold `Engine::exclusive()`.

1. Refuse unless the plan is deployable: no blocking issue, which includes a
   reviewed mod contract (`CapabilityUnavailable`) and consent for every
   plugin. Every source version is re-verified against its library record and
   free space is checked (`staging::ensure_free_space`).
2. Build the generation in the transaction's private directory by isolated
   copy (copy-on-write clone or byte copy, never hard links) of the planned
   files, seal it read-only and record its `storage::tree_digest`.
3. `place` it at `deploy/<installation-id>/<profile>/g<NNNNNN>` (never
   replacing anything), write the new `current.json` in the transaction
   directory and `replace` the live pointer. The generation before the new
   one stays for rollback; the one before that is `remove`d in the same
   transaction. Commit.
4. Before a modded launch, `Deployments::launch` re-hashes the live generation
   and reports consent; the shared `ModLaunch::authorize` checks the contract,
   the deployment root, the installation and the digest again.

Failure model: an error at any step, or a crash, rolls the transaction back
(on drop, or by `Deployments::recover` at startup), restoring the previous
pointer and generations byte for byte; tests inject failures at the
transaction's `intent`, `rename` and `commit` checkpoints. Rollback makes the
previous generation live after verifying its digest, and keeps the replaced
generation as the new previous one so it can be undone. Undeploy removes a
profile's generations in one transaction. Nothing in the runtime tree, game
tree or prefix is ever written.

## Vanilla / modded session selection (M03, M06)

- Play shows a session-type control per installation: **Vanilla** (default)
  or the selected mod profile.
- Vanilla: today's launch path, unchanged.
- Modded: requires (a) a mods capability for the installation, (b) a
  deployable plan, (c) consent for every enabled plugin digest, (d) a
  verified generation. The session record stores `modded: {profile, digest}`
  so history and diagnostic reports show which mods ran (names only; no
  paths).
- The pre-session save snapshot is mandatory for modded sessions and labelled
  "Before modded session".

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

## UI (M06)

`src/components/mods-prototype.tsx` is a mocked prototype (not in navigation)
following the existing page anatomy: `Header` with actions, `panel` sections,
`setting-row`/`facts`, `Notice` for warnings, `confirm-dialog` for consent.
Sections:

1. Installation and session type (Vanilla / profile), capability status.
2. Profile selector with mod list: name, declared version, digest (short),
   compatibility badge (Declared / Unknown / Incompatible), enabled toggle,
   consent state.
3. Issues: conflicts with "choose winner", missing dependencies, declared
   incompatibilities, structural problems.
4. Effective load order (read-only, explained).
5. Library: import folder/archive (preview before adding), update, uninstall.
6. Recovery: current/previous generation, roll back, return to vanilla.

Runtimes without the capability show one `Notice` ("This runtime does not
support mods") and the library only.

## Implementation status

| Item | Location | Tests |
| --- | --- | --- |
| Availability only from the shared `ModSupport`/`ModContract`; research explains why each current runtime is unavailable | `mods::domain::assess` | 2 |
| `vi-mod.json` schema 1 parsing and validation | `mods::domain` | fixture manifests in `src-tauri/fixtures/mods/` |
| File classification, x64 PE32+ inspection, package scan (no links/special files, limits, per-file SHA-256) | `mods::domain` | 7 |
| Content digest, ID derivation, wrapper-folder unwrapping, case-variant folder and file-versus-folder detection | `mods::domain` | 3 |
| Content-addressed library on the shared `StagingArea`: folder and archive (shared extractor) preview, preview-bound import, isolated read-only copy, dedupe, update detection, verification, reference-checked removal, startup sweep | `mods::library` | 10 |
| Dataset 4: `mod-profiles.json` joins the migration set; 3→4 keeps it byte for byte, interrupted runs restore it, newer or malformed documents block migration unchanged | `data_migration` | 3 |
| Transactional deployment generations on the shared `TransactionStore`: sealed isolated copies, pointer swap, keep-two pruning, verification, rollback and roll-forward, undeploy, injected-failure rollback, crash recovery, deployment references, `ModLaunch` contribution checked by `ModLaunch::authorize` | `mods::deploy` | 5 |
| Digest-bound consent with metadata-sensitive identity and revocation | `mods::consent` | 4 |
| `mod-profiles.json` v1 model: per-installation profiles, vanilla default, add/update/enable/remove, resolutions, detached status, explicit relocation, modded state slots, strict persistence | `mods::profiles` | 6 |
| Conflict, dependency, incompatibility, consent, structural, folder-case, duplicate, missing-version and load-order analysis | `mods::plan` | 10 |
| Mocked Mods page with import preview, consent dialog listing code files, consent-changed state, detached-profile notice and new issue kinds (not in navigation, no IPC) | `src/components/mods-prototype.tsx` | 13 |

The module is declared in `main.rs` with `allow(dead_code)` outside tests.
Not implemented yet, by design: IPC, navigation and launch integration.

## Shared dependencies (Phase 2)

| Need | Status |
| --- | --- |
| `contract::InstallationId` | **Used**: installation keys are validated by `InstallationId::parse`; deployments are keyed by it. Relocation keeps the ID (no profile change); `ModProfiles::relocate` remains for an explicit merge of distinct IDs. |
| `mod_contract::ModSupport` / `ModContract` | **Used**: the only source of availability; plan and profile analysis take the shared contract. |
| `archive::extract` (`Policy::MOD`), `cancel::CancelToken` | **Used** for archive import. |
| `staging` (`StagingArea`, `move_noreplace`, `remove_tree`, `ensure_free_space`) | **Used** by the library and deployments; the private helpers were removed. |
| `transaction::TransactionStore` | **Used** for deployment generations, rollback, undeploy and recovery. |
| `ModLaunch` / `authorize` | **Produced** by `Deployments::launch`; authorization refuses today (no reviewed contract). Not wired into sessions. |
| `PathPolicy` | Not needed by deployment: generations live in launcher data, never in the runtime tree. Needed by M07 only for the reviewed mount. |
| `Engine::exclusive()` | Required by every mod mutation; wired with IPC in M06. |
| Dataset migration v4 | **Done** on top of the lifecycle's v3 (`bf5d2fc`): `mod-profiles.json` is in `DOCUMENTS` and `ADDED_DOCUMENTS`, validated strictly, backed up and recovered. |
| `InstallationEvents` | Implemented with IPC (M06); deployments live in launcher data, so no lifecycle change is refused for them. |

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
