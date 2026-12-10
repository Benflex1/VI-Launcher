# Persistent data and migration contract

VI Launcher keeps launcher state in two XDG directories:

- `${XDG_CONFIG_HOME:-~/.config}/vi-launcher`
- `${XDG_DATA_HOME:-~/.local/share}/vi-launcher`

Runtime installations, game files and save profiles are never migrated or
modified by this contract. Migrations run before the engine reads state and are
serialized with a dedicated lock.

## Inventory

| Document | Location | Schema in v0.5.0-alpha.1 | Current | Mutability |
| --- | --- | --- | --- | --- |
| `data-version.json` | data | absent | 2 (dataset marker) | Migration-owned |
| `preferences.json` | data | 1 (`version`) | 2 | Read/write |
| `sessions.json` | data | bare array (unversioned) | 2 (`{version, sessions}`) | Read/write |
| `registry.json` | data | 1 (`version`) | 2 | Read/write |
| `recordings.json` | data | bare string array | Dataset version 2, unversioned document | Read/write (dev UI) |
| `active-versions.json` | data | unversioned | 2 (`version`, legacy defaults to 1) | Read/write (lifecycle) |
| `host.json` | config | unversioned | 2 (`version`, legacy defaults to 1) | Read/write |
| `runtimes/*.json` | config | manifest 1 or 2 | 2 | User descriptors, never rewritten |
| `imports/legacy-v1.json` | data | unversioned marker | Same | Importer-owned |
| `backups/*/metadata.json` | data | unversioned | 1 (`version`, defaults to 1) | Immutable snapshots |
| `backups/*/data/**` | data | Save tree | Same | Immutable snapshots |
| `trace-*.json` | data | Unversioned session trace | Same | Session-scoped |
| `reports/session-*.json` | data | `{version: 1, session}` export | Same | User-exported |
| `updates/**` | data | `Staged` metadata | Same | Developer tooling |
| `downloads/**` | data | Archives | Same | Developer tooling |

`preferences.json` version 0 means the oldest unversioned format. It receives
the legacy CNF default-settings reconciliation. Version 1 was the v0.5.0-alpha.1
format and keeps its settings unchanged during the upgrade.

## Version rules

1. Every mutable document has an explicit schema number, or is covered by the
   dataset marker.
2. New code reads older documents and upgrades them. It does not downgrade write
   formats.
3. A document newer than this launcher supports is rejected with an error. It is
   never rewritten, truncated or replaced by defaults.
4. Malformed JSON, wrong document shapes and unsafe file types abort before any
   write. The file is left byte-for-byte intact.
5. Unknown top-level fields are preserved for `preferences.json`,
   `registry.json`, `sessions.json` (including per-session fields, nested
   metrics and the envelope), `active-versions.json` and `data-version.json`.
6. `host.json`, runtime descriptors and `Settings` objects are strict: unknown
   fields are rejected instead of being silently dropped.
7. Runtime descriptor schemas newer than manifest 2 are skipped at discovery and
   rejected on explicit import.
8. Save-backup metadata newer than schema 1 is not listed or restored, and is
   never deleted or rewritten. Other snapshots remain unaffected.
9. Session traces and exported reports are read-only from the launcher's point
   of view. A malformed trace is reported to the UI; it is never reset.

## Migration algorithm

The runner lives in `src-tauri/src/data_migration.rs`.

1. Create the data and config directories with private permissions.
2. Take `migrations.lock` so two launchers cannot migrate concurrently.
3. If `migrations/pending.json` exists, restore the documents listed there from
   the recorded backup, remove documents that did not exist before the
   interrupted run, then delete the journal.
4. Validate every existing document completely. Any unsupported newer schema or
   malformed document aborts with no writes.
5. If everything is current, only ensure the dataset marker exists and return.
6. Otherwise create `migrations/from-<old>-to-<new>-<timestamp>/` and copy the
   original bytes of every document that exists.
7. Write `migrations/pending.json` atomically.
8. Rewrite each outdated document with an atomic temp-file rename, then write
   `data-version.json` last.
9. Verify the resulting dataset, then remove the journal. The backup directory is
   kept for inspection and manual recovery.

A real failure attempts recovery immediately. An interrupted process is recovered
on the next start from the journal and backup. The backup directory is never
deleted automatically.

## Recovery and rollback

- Startup errors name the affected file and state that it was not changed. A
  native dialog and stderr both include the backup location and recovery steps.
- If automatic recovery also fails, the error names the backup directory. Do not
  delete `migrations/` or its journal.
- To recover manually, copy the backed-up document bytes back into place and
  remove `migrations/pending.json` only after verifying the files.
- **Downgrading is not supported in place.** Once upgraded, session history and
  host configuration use schema 2, which v0.5.0-alpha.1 does not read. To return
  to an older release, restore the pre-migration documents from
  `migrations/from-1-to-2-*/` while the older launcher is closed. Keep the
  backup until the older build starts successfully.
- Migrations never delete save backups, session traces, reports, recordings,
  runtime descriptors or runtime installations.

## Documents outside the migration contract

`launcher-update.json` (update-notification choices and the last check result) is
a disposable, best-effort document. It carries its own version, is never required
at startup and is not part of the dataset marker or migration backups. If it is
missing, malformed or written by a newer launcher, the defaults apply (automatic
update checks off) and the file is rewritten on the next change. Deleting it
loses no user data.

## Future extensibility

New features add a new versioned document rather than overloading an existing
one. A mod profile store, for example, would add a `mod-profiles.json` document
with its own schema number, a `DOCUMENTS` entry, a backup and journal entry, and
a migration step with a v0.5.0-alpha.1 or later fixture. Runtime lifecycle data
already uses `active-versions.json` with an explicit version. Unsupported future
documents are rejected without touching the rest of the dataset.

## Fixtures

Static previous-release fixtures are in
`src-tauri/fixtures/v0.5.0-alpha.1/`. They are synthetic, contain no personal
data and exercise the released document shapes in isolated temporary XDG roots.
