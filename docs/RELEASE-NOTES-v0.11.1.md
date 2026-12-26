# Pierhead v0.11.1

**Release:** 2026-12-26, an update on top of
[v0.11.0](RELEASE-NOTES-v0.11.0.md). Tagged `v0.11.1` on `master`.

Mods show their own pictures and have pages that are easy to read, every page of the
launcher is calmer, and you can remove or delete the runtimes you added yourself.

## Get it

**You have 0.10 or 0.11:** Settings → Updates → Update and restart.

**Anything older, or a new installation:** one command. It takes the pacman package
on Arch and its relatives and the AppImage everywhere else.

```bash
curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh
```

## Highlights

- **Mods show their own pictures,** also the ones for native Linux runtimes. The
  drawn pictures that stood in for missing ones are gone; a mod without a picture
  shows its symbol.
- **The page of a mod is easy to read.** Long descriptions have paragraphs, keys look
  like keys, and what to know about a mod is a list. *What is new* looks the way its
  author wrote it.
- **Remove or delete a runtime of your own.** *Remove from Pierhead* only takes it off
  the list. *Delete* moves its folder to the trash, and is not offered when the folder
  also holds the game or anything else that is in use.
- **A calmer launcher.** Each page shows first what most people need. Play has one row
  for the runtime, mods, preset and quick settings; actions you seldom use are in one
  menu per page.
- **Menus with pictures and explanations,** such as what each preset gives up. They
  work with the keyboard and with a screen reader.
- **Fixed:** names in a long list of runtimes no longer run into the next row, and
  deleting an installed runtime that had mod profiles works.

The full list is in the [changelog](../CHANGELOG.md#0111---2026-12-26).

## Upgrading

Your runtimes, saves, settings and mods stay where they are; there is nothing to
move and no data migration.

- Some actions have a new place. *Prepare shaders* and *Diagnostic Play* are in the
  menu beside the Play button. *Open folder*, *Build from source* and *Delete* are in
  the menu of a runtime.
- You come from 0.10 or older? The launcher has a new name since 0.11; its
  [notes](RELEASE-NOTES-v0.11.0.md#upgrading) say what that means for the package.

## Acceptance

The automated suite (`npm run check`: 257 Vitest and 620 Rust tests, Clippy,
formatting and the synthetic smoke test) passes in CI, and the layout check passes
for 66 states of the pages at six window widths.

A release build was used through its window, on copies of real launcher data:

- **The real game.** CNF stable-4.2-rc1 was started twice from the new Play page, ran
  for 46 and 20 seconds, and Stop ended everything. This showed that Play could keep
  the ended session on screen for four more seconds, which is fixed. In three more
  sessions with the fix, *Ready to play* came back 0.5 to 0.8 seconds after Stop.
- **Pictures of mods.** With the lists of that day, 51 of the 88 mods for native
  runtimes and 304 of the 438 for Windows runtimes have pictures of their own.
- **Runtimes of your own.** One was removed and added again, one was moved to the
  trash, and the launcher refused to delete a folder that also held the game.

Nobody has *played* a longer session with this version yet.

## Release checks

- Release workflow run `51921600766` (tag `v0.11.1`, commit `f1b0f0f`,
  `release.yml`) passed `npm run check`, the dependency audits and the tag
  check, built the AppImage, Arch package and source tarball, and attested them.
- Before publishing, `sha256sum --check --strict SHA256SUMS` and
  `gh attestation verify` passed on the downloaded artifacts, the source tarball
  matched the pinned Arch checksum, and the AppImage passed `--mock-smoke` with an
  empty home folder.
- `SHA256SUMS` was signed with the project's release key. The published assets
  were downloaded again and are the same files.
- The published 0.11.0 AppImage updated itself to this version with one click,
  restarted and said that it is up to date.
- The command at the top installed this version in fresh containers of Ubuntu
  24.04 and Fedora 45, and updated the 0.11.0 package in one of Arch.
- `qa/speed.py --check` on the published program: started in 0.84 s, slowest page
  change 0.04 s, Play pressed to runtime start 0.09 s. Every target is met.

## Known limitations

- Mods that put files next to the game's program are not listed for runtimes that
  load Windows mods. Nearly all of them need VISE.
- Some of the community's mods for native runtimes cannot be installed;
  [the reasons](MOD-CATALOGUE.md#mods-for-native-linux-runtimes).
- A session with mods shows no live numbers in the launcher, and the first one
  compiles its own shaders.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Linux x86_64 only.
