# Pierhead v0.11.0

**Release:** 2026-12-26, a feature release on top of
[v0.10.0](RELEASE-NOTES-v0.10.0.md). Tagged `v0.11.0` on `master`.

VI Launcher is now called Pierhead and has a new look. Mods come from inside the
launcher: find one, press Install, play.

## Get it

**You have 0.10:** Settings → Updates → Update and restart.

**Anything older, or a new installation:** one command. It takes the pacman package
on Arch and its relatives and the AppImage everywhere else.

```bash
curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh
```

## Highlights

- **Browse mods and install them in one click.** With search, kinds and pictures,
  and only what works with your runtime. What a mod needs comes along, every file
  is checked, and the page says beforehand what will happen.
- **Native Linux runtimes have mods too.** With PengVIn you get the mods of its
  community, 73 of them. Most are built on your computer, in a container without
  your files. Nobody signs or reviews these mods, so look at the code that each
  page links before you install one.
- **Update all.** Mods from the list are updated in one click, your settings stay,
  and you can go back to the version before.
- **Share your mods as one line of text,** or take them to another runtime.
- **After a crash with mods,** Play names the ones that changed since the last good
  session, takes them back and starts again in one click.
- **A new look.** Every runtime has its own place in a beach city at sunset, and Play
  has one large button with everything else below it.
- **It fits your screen,** also on a Steam Deck, on a small laptop and with large
  text, and screen readers get everything on the pages.
- **Mods keep their settings** on LarpCity and other runtimes that load mods
  themselves. They were lost at every start before.

The full list is in the [changelog](../CHANGELOG.md#0110---2026-12-26).

## Upgrading

Your runtimes, saves, settings and mods stay where they are; there is nothing to
move and no data migration.

- **Arch package:** `pierhead` replaces `vi-launcher`. The one-click update does that
  by itself. If you install the package by hand, pacman asks whether to remove
  `vi-launcher`; say yes.
- **AppImage:** your file keeps its place and name.
- The command `vi-launcher` and icons you pinned keep working.

## Acceptance

The automated suite (`npm run check`: 234 Vitest and 607 Rust tests, Clippy,
formatting and the synthetic smoke test) passes in CI, and the layout check passes
for 58 states of the pages at six window widths.

A release build was used through its window, on copies of real launcher data and
with the real game files:

- **LarpCity.** Installed in one click, then a mod with the mod it needs (Radio
  Wheel with ViceHook). The game started with them, ViceHook's log names all three
  plugins as loaded, and Stop ended everything. The files the mods wrote were still
  there after the second start. It also started without mods, and took the latest
  saves from a CNF build after a backup.
- **PengVIn.** VISE and Merge Da Bags were built from source and loaded in a
  session of 65 seconds.
- **The lists.** All 73 mods of the community's list, and 160 of the 209 in aVIary's,
  were installed by the launcher's own code; one of those was refused, because
  nothing would load it.

Nobody has *played* a longer session with this version yet. Only these four mods were
loaded in the real game; whether a mod works is up to its author.

## Release checks

- Release workflow run `51912899370` (tag `v0.11.0`, commit `5d394c8`,
  `release.yml`) passed `npm run check`, the dependency audits and the tag
  check, built the AppImage, Arch package and source tarball, and attested them.
- Before publishing, `sha256sum --check --strict SHA256SUMS` and
  `gh attestation verify` passed on the downloaded artifacts, the source tarball
  matched the pinned Arch checksum, and the AppImage passed `--mock-smoke` with an
  empty home folder.
- `SHA256SUMS` was signed with the project's release key. The published assets
  were downloaded again and are the same files.
- The published 0.10.0 AppImage updated itself to this version with one click,
  restarted and said that it is up to date. In a fresh Arch container the package
  replaced the published 0.10.0 one, and the command `vi-launcher` still starts it.
- The command at the top installed this version in fresh containers of Ubuntu
  24.04, Fedora 45 and Arch.

## Known limitations

- Mods that put files next to the game's program are not listed for runtimes that
  load Windows mods. Nearly all of them need VISE.
- Eight of the community's 81 mods for native runtimes cannot be installed;
  [the reasons](MOD-CATALOGUE.md#mods-for-native-linux-runtimes).
- A session with mods shows no live numbers in the launcher, and the first one
  compiles its own shaders.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Linux x86_64 only.
