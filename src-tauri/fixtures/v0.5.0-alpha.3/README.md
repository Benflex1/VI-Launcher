# v0.5.0-alpha.3 migration fixtures

Static copies of the dataset-2 document shapes written by the public
v0.5.0-alpha.3 release, used by the dataset-3 migration tests. They contain no
game files, runtime binaries, personal paths or real user data. Tests copy them
into isolated temporary directories.

| File | Shape in v0.5.0-alpha.3 |
| --- | --- |
| `data-version.json` | Dataset marker 2 |
| `preferences.json` | Schema 2; settings are added by the test from bundled defaults |
| `registry.json` | Schema 2: active root and acceptance per runtime ID, plus an unknown field |
| `active-versions.json` | Schema 2 managed pointers with a previous version |
| `sessions.json` | Schema 2 |
| `host.json` | Schema 2 |

What the fixture exercises:

- `cnf-v117-amd` has an active external root and an acceptance: both move to
  that installation's record.
- `cnf-v124-amd` is active only through `active-versions.json`: it becomes a
  managed installation record, with the previous version as rollback history.
- `custom-runtime` has an acceptance but no active root: it cannot be tied to
  one installation, so it stays unassigned until discovery finds exactly one
  installation with the accepted executable.

`/srv/games/example-cnf` is a placeholder absolute path. Migration does not
require it to exist.
