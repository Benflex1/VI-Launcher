# Runtime ↔ mod management contract

Status: **coordination draft, 2026-12-12.** Owned jointly by v0.7 runtime
lifecycle (C01–C05) and v0.8 mod management (M01–M07). The runtime side of
items marked *Implemented (C01)* exists on `feat/runtime-lifecycle`; everything
marked *Proposed* is open for the mod-management design to amend before either
milestone builds on it.

The purpose is to keep mod management from inventing its own notion of an
installation, its own file-safety rules or its own locking, and to keep runtime
lifecycle from closing off what mods will need. Nothing here implements mod
management.

Design rationale and the audit are in
[RUNTIME-LIFECYCLE-DESIGN.md](RUNTIME-LIFECYCLE-DESIGN.md).

## 1. Installation identity

**Existing (alpha.3).** An installation is *(runtime ID, root path)* in
`registry::Registry`; settings are keyed by runtime ID, save backups by profile
name.

**Implemented (C01).** `contract::InstallationId`:

```text
<runtime-id>.<hex16>
hex16 = first 16 lowercase hex of
        SHA-256("vi-launcher/installation-id/v1\0" ‖ runtime-id ‖ "\0" ‖
                ("external" | "managed") ‖ "\0" ‖ root-path-bytes)
```

- Derived on every start; not persisted; golden-tested.
- `InstallationId::parse` validates any identifier received from the webview
  or a document; `runtime_id()` recovers the runtime.
- Exposed as `Setup.runtimes[].contract.installationId` and
  `Setup.installations[].installationId`.

**Rules for mod management.**

1. Key every mod profile, deployment record and enabled-mod set by
   `InstallationId`, never by runtime ID or profile name alone.
2. Treat an identifier that no longer matches a discovered installation as an
   orphan: keep its data, show it as detached, never delete it automatically.
3. **Proposed (C03):** a persisted re-association record for moved roots. Mod
   data follows the re-association; mods must not implement their own.

## 2. Runtime versions and capabilities

**Existing.** `Runtime.version` (release or revision for external installs, the
directory name for managed ones). Host capabilities in `capabilities.rs`;
descriptor `requires`.

**Implemented (C01).** `contract::RuntimeCapabilities` (declared, host-independent):

```jsonc
{
  "launch": { "play": true, "diagnosticTiming": false, "record": true,
              "capture": false, "benchmark": false, "shaderPreparation": false },
  "telemetry": false,
  "saves": { "profile": "cnf", "savePath": "…/state/data", "sharedRisk": false },
  "nativeInstall": false,
  "mods": "undeclared"
}
```

**Proposed (M01 to define, C01 reserves the field).** Extend
`ModSupport` from the single `Undeclared` variant to the mechanisms M01 proves,
for example a reviewed `modContract` in the descriptor naming:

- the loading mechanism (overlay directory, load-order file, launch argument…),
- runtime-relative **mod roots** where deployment may write (each must classify
  as `Unclaimed` today and becomes an explicit allowlist),
- supported runtime versions or executable digests,
- whether load order is meaningful,
- whether modded launch needs any extra execution consent.

Rules: only `ContractSource::Reviewed` descriptors may declare mod support that
the UI presents as supported. `Undeclared` and unknown compatibility are shown
as unavailable/unknown, never as compatible (M04, M06).

## 3. Installation roots and protected paths

**Existing.** All descriptor paths are relative and validated with
`adapters::safe_relative`; directory access uses `storage::checked_dir` and
files `storage::regular_file` (no symlink following).

**Implemented (C01).** `contract::PathPolicy` for each installation:

| Class | Members | Who may write |
| --- | --- | --- |
| `Protected` | wrapper, executable, recording wrapper/binary/SDK files, task wrappers, reviewed shader set, capture driver, native entry point and required files — plus any directory that contains one | Nobody. Never written, replaced, renamed or deleted by the launcher, lifecycle repair or mod deployment. |
| `State` | save path, cache root, telemetry root, capture output, native persistent directories | The runtime; the launcher only through backup/restore/migration. Mod deployment must not write here unless a reviewed mod contract names a state sub-path (for example a config overlay) — **proposed, M01**. |
| `Unclaimed` | everything else | Nobody by default. A reviewed mod contract's mod roots are the only planned exception. |

`PathPolicy::classify(relative)` returns the class or an error for unsafe
paths. `PathPolicy.conflicts` lists state/protected overlaps (none in reviewed
descriptors, tested).

**Rules for mod management.**

1. Classify every planned destination before staging. Reject `Protected`
   outright (M02 "protected destinations").
2. Resolve destinations with `checked_dir`-style component walking from the
   installation root; never `canonicalize` and trust the result.
3. Game files under the configured game directory (`requiredFiles`) are
   outside the installation root and are always protected.
4. Integrity checks (`launch_issue`, pins, shader digest) run after mod
   deployment exactly as before; mods never earn an exemption.

## 4. Per-installation profiles

**Existing.** One graphics `Settings` per runtime ID in `preferences.json`;
save profiles per descriptor `profile`; no mod data.

**Proposed (C03).** `installations.json` (versioned, in the migration
`DOCUMENTS` list):

```jsonc
{
  "version": 1,
  "installations": {
    "<installation-id>": {
      "runtimeId": "…", "root": "…", "origin": "external|managed",
      "label": null, "settings": { /* Settings */ },
      "accepted": { "sha256": "…", "wrapperSha256": null, "at": 0 },
      "lastUsed": 0
    }
  }
}
```

**Proposed (M03, for the mod design to confirm).** A separate
`mod-profiles.json`, also keyed by installation ID:

```jsonc
{
  "version": 1,
  "installations": {
    "<installation-id>": {
      "active": "vanilla",            // "vanilla" is reserved and always exists
      "profiles": { "<profile-id>": { "mods": ["<mod-id>"], "order": [] } }
    }
  }
}
```

Keep runtime lifecycle state and mod state in separate documents so each
milestone can evolve and migrate independently. A "vanilla" selection must
always be representable and must leave no mod files in effect.

## 5. Operation locking and session exclusion

**Existing.** `Engine::exclusive()` returns an `OperationLease`: it refuses
while a session is active, takes the coordination locks (`session::idle_locks`,
kernel `flock` in the runtime directory plus legacy family locks and a process
scan) and raises the `operation` flag that blocks window close. Save backup,
restore, migration and deletion, and candidate activation use it. Runtime import
only checks that no session is active (it writes launcher documents, not runtime
files); C02a should move it under the lease as well.

**Implemented (C01).** `lifecycle_download` (held across the blocking
install), `lifecycle_activate`, `lifecycle_rollback` and `lifecycle_remove`
now hold the same lease.

**Rules for mod management.**

1. Every mod mutation (import into the library, enable/disable, profile switch,
   deploy, update, uninstall, recovery) holds `Engine::exclusive()` for its
   whole duration (M03 "prevent changes during an active session").
2. Do not add a second lock file. If finer-grained locking is ever needed it is
   added inside `exclusive()` so lifecycle and mods keep one ordering.
3. Launch reads the active mod profile under the engine mutex at spawn time and
   records it in the session summary (vanilla/modded, M06).

## 6. Safe filesystem staging, transactions and recovery

**Existing building blocks to reuse.**

| Need | Existing code |
| --- | --- |
| Archive validation | `lifecycle::validate_entry_path`, `safe_extract_generic` (zip, tar.gz; links/special files/traversal/size bombs rejected) |
| Atomic document writes | `storage::write_json` (temp file + fsync + rename + dir fsync) |
| Atomic directory exchange | `storage::restore` (`renameat2(RENAME_EXCHANGE)`) |
| No-replace commit | save migration commit (`RENAME_NOREPLACE`) |
| Trash-then-delete | `storage::remove_tree`, `sweep_trash` |
| Write-ahead journal with fault injection | `import_journal.rs`, `data_migration.rs` |

**Proposed shared transaction contract (C02a, for M05 to reuse).** A small
`transaction` module rather than two diverging copies:

- `Transaction::begin(data, kind, installation_id)` → unique
  `<data>/transactions/<op-id>/` staging directory and journal
  (`pending.json`: version, kind, installation, steps, created).
- Steps are idempotent and recorded before they run: `stage`, `verify`,
  `backup-original(path, digest)`, `commit(path)`, `record`.
- Startup recovery (after `data_migration::run`, before the registry loads)
  rolls every unfinished transaction **back** to the last committed state,
  restoring originals from the journal; it never rolls forward an unverified
  stage.
- Commit uses no-replace renames; every overwritten file is first preserved in
  the transaction directory with its digest and owner (M05 "preserve originals
  and record ownership").

## 7. Persistent schema evolution

**Existing.** `data_migration.rs`: dataset marker (`DATA_VERSION = 2`),
`DOCUMENTS` inventory, byte-for-byte backups, journal, newer-schema refusal,
unknown-field preservation. See [DATA-MIGRATION.md](DATA-MIGRATION.md).

**Implemented (C01).** Nothing persisted; no schema change.

**Proposed.**

1. Each new document has its own `version`, joins `DOCUMENTS`, gets an
   alpha.3 fixture and a "newer is refused byte-for-byte" test.
2. The dataset marker moves once per release, not once per document. If C03
   and M03 land in different releases, C03 takes dataset 3 and M03 dataset 4;
   if in the same release, one migration step adds both documents. **Open
   question for the checkpoint.**
3. `active-versions.json` is folded into `registry.json` in the C02a migration
   and kept as a read-only backup.

## 8. Future mod compatibility and activation hooks

**Proposed (interfaces only; not implemented).**

```rust
/// Implemented by the lifecycle; consumed by mod management.
trait InstallationEvents {
    /// Before a version switch, repair or removal of `installation`.
    /// Mod management may refuse (for example, deployed files present).
    fn before_change(&self, installation: &InstallationId, change: Change) -> Result<(), String>;
    /// After the change committed; `new` is the newly active installation.
    fn after_change(&self, old: &InstallationId, new: &InstallationId);
}

/// Implemented by mod management; consumed by launch.
trait LaunchContribution {
    /// Called under the engine mutex at spawn. Returns the reviewed,
    /// contract-declared launch adjustments for the active mod profile, or
    /// `Vanilla`. Never returns free-form environment or executables.
    fn for_launch(&self, installation: &InstallationId) -> Result<ModLaunch, String>;
}
```

Constraints both sides accept:

- A runtime version change never silently carries deployed mods to the new
  version. Mod compatibility is re-evaluated against the new installation's
  contract and shown as unknown until proven (M04).
- Removal of an installation with deployed mods first requires mod
  undeployment or explicit confirmation; mod library files outside the
  installation are never deleted by runtime removal.
- Repair compares against the reviewed file manifest; mod-deployed files are
  recorded by mod management, so repair can tell them apart instead of
  reverting them as corruption.
- `ModLaunch` contributes only values validated against the reviewed mod
  contract (`dangerous_env` and `safe_relative` still apply). Any user-supplied
  executable code requires explicit execution consent (M06) and never weakens
  the wrapper sandbox.

## 9. Checklist for the coordination checkpoint

- [ ] Installation ID derivation and orphan handling accepted by M01.
- [ ] `PathPolicy` classes sufficient for M01's real loading mechanisms; decide
      whether a reviewed mod contract may name `State` sub-paths.
- [ ] `ModSupport` / `modContract` descriptor extension shape.
- [ ] Single `Engine::exclusive()` lease for both milestones.
- [ ] Shared `transaction` module owned by C02a; M05 consumes it.
- [ ] Dataset version sequencing for `installations.json` and
      `mod-profiles.json`.
- [ ] `InstallationEvents` / `LaunchContribution` hook shape.
