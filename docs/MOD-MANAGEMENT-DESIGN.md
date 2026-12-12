# Mod management design (M01–M07)

Status: architecture proposal at the coordination checkpoint, 12 December 2026.
Research evidence is in [MOD-SUPPORT-RESEARCH.md](MOD-SUPPORT-RESEARCH.md).
Nothing in this document is integrated into navigation, IPC, the adapter
schema or the data-migration set yet. Items marked **Shared** need agreement
with the v0.7 runtime lifecycle owner before implementation.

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
   (`storage::tree_digest`), atomic writes (`storage::write_json`), coordination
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
  library/<mod-id>/<digest>/        immutable, 0500 dirs / 0400 files
    files/…                         normalized mod content (flat plugin set + data)
    record.json                     ModRecord: source, imported_at, manifest, files, digest
  staging/                          extraction targets (swept at startup like other staging)
  deploy/<installation-key>/<profile-id>/<generation>/   read-only staged folder
  deploy/<installation-key>/<profile-id>/current.json    { generation, digest }
```

- **Identity:** `ModId` = manifest `id`, else a slug of the folder/archive name
  (validated with `storage::id`). A version is identified by `digest`
  (`storage::tree_digest` over `files/`). Two imports with identical bytes are
  the same version; an "update" is a new digest for the same `ModId`.
- **Record:** source kind (`folder` | `archive`), original name only (no
  absolute path, for privacy), byte size, file list with per-file SHA-256 and
  classification, the validated manifest or `None`.
- Library content is never deleted while a profile or a deployment generation
  references it; uninstall moves to the `.trash-` convention used by
  `storage::remove_tree`.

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
          "consent": { "<mod-id>@<digest>": 1765500000 }
        }
      }
    }
  }
}
```

- Keyed by **installation**, not runtime ID: two installations of the same
  runtime keep separate profiles (M03). `installation-key` comes from the
  shared interface below.
- Vanilla is the absence of a selected profile, not an empty profile, so
  "Play vanilla" never depends on a deployment.
- Profile edits are refused while a session or exclusive operation holds the
  coordination lease (M03 "prevent changes during an active session").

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

Deployment is building an immutable folder and pointing at it:

1. Under the coordination lease (refuse during sessions), validate the profile
   plan; any blocking issue aborts with no change.
2. Build `deploy/<key>/<profile>/<generation>/` in staging by hard-linking (or
   copying when cross-device) the chosen library files. Make it read-only,
   compute `tree_digest`, `fsync`.
3. Atomically replace `current.json` (`storage::write_json`). The previous
   generation stays until the next successful launch; older ones are swept.
4. Immediately before a modded launch, re-verify the generation digest (like
   `ShaderSet::verify`) and the consent set; mismatch blocks launch.

Failure model: a crash or disk-full before step 3 leaves an orphaned staging
folder (swept at startup) and the old `current.json`. Rollback is selecting
the previous generation. Nothing in the runtime tree, game tree or prefix is
ever modified, so there are no originals to restore. **Shared:** this reuses
the lifecycle staging/transaction helper once C02 defines it rather than a
new journal.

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
| S2 | **Mod capability in the reviewed contract** | Capability gating, UI | Either an adapter descriptor block or a C01 catalogue entry: `mods: { mechanism: "cnf-native-plugins", formats: ["dll","asi"], arch: "x64", asiHosts: [], modded: { wrapper, wrapperHash, mountPoint: "/app-cnf/mods", saveProfile, cacheRoot } }`. Absent = unavailable. The launcher-side mirror is `mods::domain::ModCapability`. |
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

## Implementation status at this checkpoint

| Item | Location | Tests |
| --- | --- | --- |
| Capability assessment from research (`assess`): every reviewed runtime is unavailable; a declared capability must match the reviewed adapter and release | `src-tauri/src/mods/domain.rs` | `no_reviewed_runtime_has_mods_available_…`, `a_declared_capability_must_match_…` |
| `vi-mod.json` schema 1 parsing and validation, release declarations | `mods::domain` | fixture manifests in `src-tauri/fixtures/mods/` |
| File classification (plugin, nested library, data, installer, protected name, shader, game archive) | `mods::domain::classify` | classification test |
| x64 PE32+ DLL header inspection (read only) | `mods::domain::inspect_pe` | synthetic headers, 32-bit and non-DLL rejection |
| Package scan: no links or special files, depth/count/size limits, per-file SHA-256, case collisions, `storage::tree_digest` identity | `mods::domain::scan_package` | temp-dir packages |
| Conflict, dependency, incompatibility, consent, structural and load-order analysis | `src-tauri/src/mods/plan.rs` | 9 tests incl. `profile-conflicts.json` |
| Mocked Mods page (not in navigation, no IPC) | `src/components/mods-prototype.tsx` | `mods-prototype.test.tsx` |

The module is declared in `main.rs` with `allow(dead_code)` outside tests;
nothing else in the application references it. Not implemented, by design:
library storage, profile persistence, deployment, IPC, navigation, launch
integration.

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
