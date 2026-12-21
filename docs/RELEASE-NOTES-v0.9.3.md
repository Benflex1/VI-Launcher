# VI Launcher v0.9.3

**Release:** 2026-12-19, a regular Linux release on top of
[v0.9.2](RELEASE-NOTES-v0.9.2.md). Tagged `v0.9.3` on `master`
(`456c600`). The published artifacts are the exact bytes built, attested and
retained by release workflow run
[`50449877358`](https://github.com/Benflex1/VI-Launcher/actions/runs/50449877358).

v0.9.3 lets you bring your saves to any runtime: **Add latest saves** works on
every profile, and **Import saves** brings in saves from anywhere on your
computer.

## Highlights

- **Add latest saves on every profile.** Imported runtimes and the stable CNF
  profile can receive saves now, not only experimental candidates and
  runtimes the launcher installed. As before, saves are only added beside the
  existing ones, and the profile is backed up first.
- **Saves made with mods as a source.** Mod profiles appear in **Copy from**,
  with a warning that their saves may not load, or may behave differently,
  without the same mods. The suggested source stays the newest saves made
  without mods.
- **Import saves.** Choose a folder or a save file: a runtime, profile or
  saves folder from another computer or an old install, one save folder, or a
  file inside one. The launcher previews what it adds and uses the same rules
  as **Add latest saves**, including **Use these saves anyway**. A save is
  placed below the profile's own player folder; a loose save folder is
  matched to its slot through the name in its manifest.

The full list is in the [changelog](../CHANGELOG.md#093---2026-12-19).

## Upgrading

No data migration: v0.9.2 data (dataset 5) is used as is.

## Acceptance

The automated suite (`npm run check`: 114 Vitest and 426 Rust tests,
Clippy, formatting and the synthetic smoke test) passes. On CachyOS, an
import was run on reflink copies of real profiles: the whole state folder of
an imported CNF build, imported into a VODKA profile, added the three newer
save slots and kept the two where VODKA's were newer; a single file picked
inside a save found its slot. No game session was played for this release.

## Release checks

- `sha256sum --check --strict SHA256SUMS` and `gh attestation verify` passed for
  all three artifacts (tag `v0.9.3`, commit `456c600`, `release.yml`). The
  source tarball matches the pinned Arch checksum.
- The AppImage passed `--mock-smoke` from a clean HOME.
- The published assets, downloaded again, match `SHA256SUMS`.

## Known limitations

**Arch package: install `libayatana-appindicator`.** The launcher exits at
start without it ([#16](https://github.com/Benflex1/VI-Launcher/issues/16)).

- A profile that was never played has no save folder yet, so a loose save
  cannot be placed there. Play the runtime once, then import.
- A loose save without a `v<N>` folder name is compared with the profile's
  own save by write time only.
- VIctory hwrt saves have no version numbers and cannot receive saves.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Linux x86_64 only.
