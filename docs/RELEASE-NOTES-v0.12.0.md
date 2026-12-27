# Pierhead v0.12.0

**Release:** 2026-12-27, a feature release on top of
[v0.11.1](RELEASE-NOTES-v0.11.1.md). Tagged `v0.12.0` on `master`.

Everything stays current from one page, every runtime can go back to the version
before, and you can use Pierhead from the sofa: with a controller, in full screen,
and started from Steam.

## Get it

**You have 0.10 or 0.11:** Settings → Updates → Update and restart.

**Anything older, or a new installation:** one command. It takes the pacman package
on Arch and its relatives and the AppImage everywhere else. Add `-s -- --package` at
the end for the new DEB or RPM package.

```bash
curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh
```

## Highlights

- **One page for all updates.** Pierhead, your runtimes and your mods, with what is
  new in each. **Update all** does them one after the other.
- **Choose the version of a runtime, and go back.** The version before an update
  stays on your computer, and *Go back* returns to it without a download. When a new
  version crashes, Play offers that by itself. Your saves and settings stay.
- **With a controller.** Every page works without a mouse or a keyboard. The corner
  shows what the buttons do, with the names they have on yours.
- **On a handheld or a TV.** Full screen with larger text, by itself in Steam's
  gaming mode and otherwise under *Settings*.
- **From Steam or the desktop menu.** Add a runtime there, and it starts with the same
  checks as Play.
- **How the last session went.** Play shows how long you played, how it ended and the
  average FPS, with the full report one click away.
- **Name a backup** of your saves, and it is never removed for you.
- **Packages for Debian, Ubuntu, Fedora and openSUSE,** a tenth of the size of the
  AppImage, that update in one click too.
- **The right graphics card counts.** With a second graphics chip in the processor,
  Pierhead could look at that one and suggest a runtime your card cannot run.
- **Ready to be translated.** [Here is how to add your
  language](TRANSLATING.md).

The full list is in the [changelog](../CHANGELOG.md#0120---2026-12-27).

## Upgrading

Your runtimes, saves, settings and mods stay where they are; there is nothing to
move and no data migration.

- *Updates* is a page of its own now. Settings opens it, and so does the lower left
  corner when there is something new.
- The daily check stays as you set it. It can also look for runtimes and mods if you
  choose that.

## Acceptance

The automated suite (`npm run check`: 314 Vitest and 844 Rust tests, Clippy,
formatting and the synthetic smoke test) passes in CI. The layout check passes for
74 states of the pages at seven window sizes, also in a made-up language with longer
words, and with Tab and a controller every control can be reached.

A release build was used through its window, in home folders of its own:

- **Versions of a real runtime.** LarpCity 1.3.1 was installed, changed to 1.4-rc.4
  and taken back. An older version was installed, *Check for updates* found 1.3.1,
  and *Update* installed it.
- **The real game.** CNF stable-4.2-rc1 was started three times, on copies, and ran
  for 30, 10 and 10 seconds. After Stop, *Ready to play* was back within 0.8 seconds.
- **A controller.** A simulated one went through pages, lists and settings, also in
  gamescope at the size of a Steam Deck's screen.
- **Packages.** The files of a trial run of the release workflow were installed,
  updated and removed again on seven distributions.

Nobody has *played* a longer session with this version yet.

## Release checks

- Release workflow run `52028939098` (tag `v0.12.0`, commit `26e3a44`,
  `release.yml`) passed `npm run check`, the dependency audits and the tag check,
  built the AppImage, the DEB, RPM and Arch packages and the source tarball,
  installed, updated and removed them on seven distributions, and attested them.
- Before publishing, `scripts/publish-release.sh` checked the list, the attestation
  of every file (this workflow, this tag, this commit) and the pinned Arch checksum.
- `SHA256SUMS` was signed with the project's release key. The published assets were
  downloaded again and are the same files.
- The published 0.11.1 AppImage updated itself to this version with one click and
  restarted.
- The command at the top installed this version in fresh containers of Ubuntu 24.04
  (AppImage), Debian 13 (DEB) and Fedora 45 (RPM), and updated the 0.11.1 package in
  one of Arch.
- `qa/speed.py --check` on the published program: started in 0.70 s, slowest page
  change 0.17 s, Play pressed to runtime start 0.09 s. Every target is met. The pages
  themselves are there within 0.04 s; on Play, the GPU memory that other programs
  hold is read again a moment later, and that number changed during the measurement.

## Known limitations

- A real handheld, NVIDIA and Intel cards were not at hand. The full screen was tried
  in gamescope with a simulated controller, the cards as simulated computers.
- Windows of the system, such as the one that chooses a folder, cannot be used with a
  controller.
- A session with mods shows no live numbers in the launcher, and the first one
  compiles its own shaders.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Linux x86_64 only.
