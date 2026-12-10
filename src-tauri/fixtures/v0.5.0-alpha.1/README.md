# v0.5.0-alpha.1 migration fixtures

Static copies of the persistent document shapes written by the public
v0.5.0-alpha.1 release. They contain no game files, runtime binaries, personal
paths or real user data. Tests copy them into isolated temporary data and
configuration directories.

| File | Shape in v0.5.0-alpha.1 |
| --- | --- |
| `preferences.json` | Schema 1; includes an unknown top-level field |
| `sessions.json` | Bare JSON array (unversioned) |
| `registry.json` | Schema 1; includes an unknown top-level field |
| `recordings.json` | Bare array of archived recording IDs |
| `active-versions.json` | Unversioned managed-version pointers |
| `host.json` | Unversioned host configuration |
| `backup-metadata.json` | Unversioned save-backup metadata |
| `descriptor.json` | User runtime descriptor, manifest schema 2 |

`/srv/Games` is a placeholder absolute path. Migration validates paths but does
not require them to exist.
