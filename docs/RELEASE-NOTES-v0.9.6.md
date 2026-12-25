# VI Launcher v0.9.6

**Release:** 2026-12-25, a fix on top of [v0.9.5](RELEASE-NOTES-v0.9.5.md).
Tagged `v0.9.6` on `master`.

## Highlights

- **Playing with mods on LarpCity works more than once.** Since v0.9.0, a mod
  with a folder of its own could be played one time. After that, Play with mods
  ended before the game started, with "Permission denied" in the session log,
  until all mods were switched off.

The full list is in the [changelog](../CHANGELOG.md#096---2026-12-25).

## Upgrading

Install the new version and start it once: it repairs an installed LarpCity by
itself. You do not have to install LarpCity or the mods again. No data
migration: v0.9.5 data (dataset 5) is used as is.

## Acceptance

The automated suite (`npm run check`) passes in CI. It covers a second start
with a mod that has a folder, which failed before the fix. No session of the
real game was played for this release.

## Known limitations

- Settings that a mod saves in its own folder on LarpCity are lost at the next
  start with mods.
- A real source build of LarpCity (roadmap F03) has not been run end to end.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Linux x86_64 only.
