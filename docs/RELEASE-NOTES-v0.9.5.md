# VI Launcher v0.9.5

**Release:** 2026-12-25, a small Linux release on top of
[v0.9.4](RELEASE-NOTES-v0.9.4.md). Tagged `v0.9.5` on `master`.

v0.9.5 stops offering VODKA. GitHub blocked its repository on 22 December 2026
and its developer ended the project two days later, so every install, update
and source build of it failed.

## Highlights

- **VODKA is no longer offered.** LarpCity and VIctory Bogdy can still be
  installed in one click.
- **Your VODKA keeps working.** If you have it installed, the Runtimes page
  marks it **No longer available**. It plays as before, without updates, and
  you can delete it there.
- **Corrected documentation.** The guides no longer name runtimes that cannot
  be installed.

The full list is in the [changelog](../CHANGELOG.md#095---2026-12-25).

## Upgrading

No data migration: v0.9.4 data (dataset 5) is used as is. Nothing is removed
from an installed VODKA.

To move on from VODKA, install another runtime and choose **Add latest saves**
on its profile on the Saves page. Do this before you delete VODKA, because
deleting it also deletes its saves; backups on the Saves page stay.

Be careful with downloads that use the VODKA name. The launcher does not offer
any successor.

## Acceptance

The automated suite (`npm run check`: 120 Vitest and 451 Rust tests, Clippy,
formatting and the synthetic smoke test) passes in CI. New tests cover that
VODKA is not listed unless it is installed, that installing, updating and
building it is refused, and that its card keeps **Delete**. No game session was
played for this release, and the end-to-end session of the testing guide was
not run.

## Known limitations

- A real source build of LarpCity (roadmap F03) has not been run end to end.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Linux x86_64 only.
