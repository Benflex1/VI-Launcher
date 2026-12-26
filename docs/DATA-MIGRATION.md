# Persistent data and migration contract

Pierhead keeps launcher state in two XDG directories:

- `${XDG_CONFIG_HOME:-~/.config}/vi-launcher`
- `${XDG_DATA_HOME:-~/.local/share}/vi-launcher`

They keep the name the launcher had up to 0.10, and so does the application ID
(`dev.vilauncher.desktop`).

Runtime installations, game files and save profiles are never migrated or
modified by this contract. Migrations run before the engine reads state and are
serialized with a dedicated lock.

## Inventory

| Document | Location | Schema in v0.5.0-alpha.1 | Current | Mutability |
| --- | --- | --- | --- | --- |
| `data-version.json` | data | absent | 5 (dataset marker) | Migration-owned |
| `state.json` | data | absent (added in dataset 5) | 1: preferences, the active `InstallationId` per runtime and one record per installation | Read/write, one atomic write per change |
| `preferences.json`, `registry.json`, `installations.json` | data | 1, 1, absent | Folded into `state.json` by dataset 5 and removed; the bytes stay in the migration backup | Read by the migration only |
| `sessions.json` | data | bare array (unversioned) | 2 (`{version, sessions}`) | Read/write |
| `recordings.json` | data | bare string array | Covered by the dataset marker, unversioned document | Read/write (dev UI) |
| `active-versions.json` | data | unversioned | Pointers of the removed managed installations; backed up and removed by dataset 5 | Read by the migration only |
| `host.json` | config | unversioned | 2 (`version`, legacy defaults to 1) | Read/write |
| `mod-profiles.json` | data | absent (added in dataset 4) | 1 (`version`, strict) | Read/write (mod management) |
| `known-digests.json` | data | absent | Unversioned: file → what the file system says about it and its digest | Read/write; may be deleted at any time |
| `runtimes/*.json` | config | manifest 1 or 2 | 2 | User descriptors, never rewritten |
| `imports/legacy-v1.json` | data | unversioned marker | Same | Importer-owned |
| `backups/*/metadata.json` | data | unversioned | 1 (`version`, defaults to 1) | Written once; only `name` changes when the user names the backup. Launchers before 0.12 ignore the name and may remove such a backup as an old automatic one |
| `backups/*/data/**` | data | Save tree | Same | Immutable snapshots |
| `trace-*.json` | data | Unversioned session trace | Same | Session-scoped |
| `active-session.json` | data | absent | 1 (`version`): the running session's leader, its start time, boot and scope | Written at Play, removed when the session ends; a record that does not match a running process is moved to the history as **Ended** |
| `reports/session-*.json` | data | `{version: 1, session}` export | Same | User-exported |
| `staging/`, `transactions/` | data | absent | Transaction journal 1 | Working areas for mod deployments; recovered or swept at startup |

Earlier development builds could also leave `updates/`, `downloads/`,
`managed-records/` and `runtime-state/` from the removed developer build
pipeline and managed installation. They are no longer read and are never
deleted automatically.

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
5. Unknown top-level fields are preserved for `state.json` (the document, its
   preferences and each installation record), `sessions.json` (including
   per-session fields, nested metrics and the envelope) and
   `data-version.json`.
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

## Dataset 5: one state document

Dataset 5 folds `preferences.json`, `registry.json` and `installations.json`
into `state.json` and removes them. Their original bytes are in the migration
backup, like every migrated document. Older datasets are read directly into
the new document; the intermediate documents of datasets 3 and 4 are not
written any more.

- Preferences keep every field, including unknown ones. The retired
  `version` and `approved` fields are dropped.
- Graphics settings move into the record of the installation they belong
  to. Settings of a runtime without any record are kept under `unassigned`
  until its first installation is found.
- The active installation per runtime is kept. The rollback history of
  registry schema 3 is dropped.
- Records of launcher-managed installations are removed together with any
  selection of them, like a forgotten installation: their save backups are
  kept without an owner. The `origin` field of the other records is dropped;
  installation identifiers do not change.
- `active-versions.json` is backed up and removed without being read.
- If `state.json` already exists, the folded documents can only have been
  copied next to it by the legacy data import. They fill gaps and never
  replace anything the state already holds.
- Runtime imports in earlier releases changed several documents and kept
  `import-journal.json` to undo an unfinished import. An import is now one
  write of `state.json`. A journal left behind is moved into `migrations/`
  and the launcher says once that an import was interrupted; whatever that
  import completed stays visible in the runtime list.

The upgrade is tested from the alpha.1, alpha.3 (dataset 2) and dataset-3
release fixtures, and datasets 2 and 3 end in the same state.

## Dataset 3: installation records

Dataset 3 (C02a/C03) gave each installation a persisted identity. Dataset 5
still applies these rules when it reads a registry schema 1 or 2 directly.

- Each `registry.json` schema 1 or 2 active root becomes an
  `installations.json` record, keyed by its derived `InstallationId`. The
  record takes that runtime's settings from `preferences.json` and its
  executable acceptance.
- Acceptance for a runtime without an active root cannot be tied to one
  installation. It is kept under `unassigned` in the installation records.
  Discovery attaches it later only if exactly one installation of that runtime
  is found and its executable has the accepted digest. It is never copied to
  several installations.
- Save backups are attributed at discovery. A backup belongs to the one
  installation whose root contains its recorded source. Backups without a
  recorded source, or under several roots, stay unassigned. Ownership is never
  duplicated.
- Every document of an earlier dataset stays part of the backup and journal
  set. A journal written by an earlier release, which does not list the
  documents added since, is still recovered.
- The source dataset in the report and the backup folder name is taken from
  the marker. Document schema numbers are per document and are used only for
  data that predates the marker.

Fixtures for this step are in `src-tauri/fixtures/v0.5.0-alpha.3/`.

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
  `migrations/from-<old>-to-<new>-*/` while the older launcher is closed. Keep
  the backup until the older build starts successfully. Releases before
  dataset 5 do not read `state.json`; restore the `from-<n>-to-5-*` backup to
  return to one.
- Migrations never delete save backups, session traces, reports, recordings,
  runtime descriptors or runtime installations.

## Documents outside the migration contract

`launcher-update.json` (update-notification choices and the last check result) is
a disposable, best-effort document. It carries its own version, is never required
at startup and is not part of the dataset marker or migration backups. If it is
missing, malformed or written by a newer launcher, the defaults apply (automatic
update checks off) and the file is rewritten on the next change. Deleting it
loses no user data.

`runtime-list.json` (the last fetched [runtime list](RUNTIME-LIST.md) and when it
was fetched) is disposable in the same way: without it, the list embedded in the
build applies until the next one is fetched. So is `runtime-sources.json`, which
remembers the projects their host has blocked or no longer has, and the folder
`mod-catalogue` with the last signed [list of mods](MOD-CATALOGUE.md) and copies
of its pictures.

The record of a mod installed from that list has the extra field `source.asset`.
An older launcher does not read such a record and shows the mod as missing; it
changes nothing, and the mod is back with the newer launcher.

## Future extensibility

New features add a new versioned document rather than overloading an existing
one, with its own schema number, a `DOCUMENTS` entry (and an `ADDED_DOCUMENTS`
entry, so journals written by older launchers still recover), a backup and
journal entry, and a migration step with a previous-release fixture.

Dataset 4 adds `mod-profiles.json` this way. It is keyed by `InstallationId`
(see [RUNTIME-MOD-CONTRACT.md](RUNTIME-MOD-CONTRACT.md)). No earlier release
wrote it, so the step does not convert or validate it: an existing document is
backed up, journaled and kept byte for byte, and a newer or malformed one never
blocks migration or startup. Mod management reads it strictly on its own; an
unreadable document disables only mod-profile edits and is reported on the
Mods page, while vanilla play and the rest of the dataset are unaffected.

Dataset 5 adds `state.json` the same way and folds three documents into it.

## Fixtures

Static previous-release fixtures are in
`src-tauri/fixtures/v0.5.0-alpha.1/`, `src-tauri/fixtures/v0.5.0-alpha.3/` and
`src-tauri/fixtures/dataset-3/`. They are synthetic, contain no personal
data and exercise the released document shapes in isolated temporary XDG roots.
