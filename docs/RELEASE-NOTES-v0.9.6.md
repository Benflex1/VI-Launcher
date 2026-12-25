# VI Launcher v0.9.6

**Release:** 2026-12-25, a fix on top of [v0.9.5](RELEASE-NOTES-v0.9.5.md).
Tagged `v0.9.6` on `master`
(`8b25f99`). The published artifacts are the exact bytes built, attested and
retained by release workflow run
[`51818808787`](https://github.com/Benflex1/VI-Launcher/actions/runs/51818808787).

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

## Release checks

- Release workflow run `51818808787` (tag `v0.9.6`, commit `8b25f99`,
  `release.yml`) passed `npm run check`, the dependency audits and the tag
  check, built the AppImage, Arch package and source tarball, and verified
  `SHA256SUMS` and `gh attestation verify` for all three downloaded
  artifacts. The source tarball matches the pinned Arch checksum.
- Before publishing, `sha256sum --check --strict SHA256SUMS` and
  `gh attestation verify` passed again on the downloaded artifacts, and the
  AppImage passed `--mock-smoke` with an empty home folder.
- `SHA256SUMS` was signed with the project's release key. The published assets
  were downloaded again and are the same files.

## Known limitations

- Settings that a mod saves in its own folder on LarpCity are lost at the next
  start with mods.
- A real source build of LarpCity (roadmap F03) has not been run end to end.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Linux x86_64 only.
