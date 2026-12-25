# VI Launcher v0.10.0

**Release:** 2026-12-25, a feature release on top of
[v0.9.6](RELEASE-NOTES-v0.9.6.md). Tagged `v0.10.0` on `master`
(`992ee7f`). The published artifacts are the exact bytes built, attested and
retained by release workflow run
[`51823443818`](https://github.com/Benflex1/VI-Launcher/actions/runs/51823443818).

The setup now does the work. Choose the game, confirm one runtime, press Play:
what is missing comes along by itself, and where your graphics card allows it,
the game runs natively, without Wine or Proton. It is also the last version you
have to install by hand.

## Get it

One command installs it or updates what you have. It takes the pacman package on
Arch and its relatives and the AppImage everywhere else:

```bash
curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh
```

Do you keep the AppImage in a folder of your own? Add its path:

```bash
curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh -s -- ~/Applications/VI-Launcher.AppImage
```

## Highlights

- **Updates take one click.** From now on, **Settings → Updates → Update and
  restart** downloads the next version, checks its signature, puts it in place and
  starts it. An AppImage can also keep itself current, if you choose that.
- **Native play with PengVIn.** One click builds PengVIn on your computer from
  the source its maintainer signed. If you already have it, the launcher uses it
  with its saves and settings.
- **The launcher picks the runtime.** It looks for your game, names one runtime
  for your graphics card, driver and processor, and says why. The first run went
  from seven steps to one question and Play.
- **Nothing to install first.** `umu-run`, a GE-Proton and build tools are
  downloaded into the launcher's own folder and checked. For packages of your
  distribution it shows the command and runs it behind your password prompt.
- **Your saves come along.** Change the runtime, and Play offers to continue with
  your latest saves, from Proton to native and back.
- **Play shows one state and one button,** says what a start is doing, and can
  cancel it. After a crash you get the reason, the log and **Retry**.
- **Quick settings on Play:** preset, upscaler, frame generation and network
  access, with **Undo** and **Reset**.
- **Shaders before the game** for VIctory Bogdy, with progress, instead of a long
  black start.
- **The list of runtimes stays current without a launcher update.** VIctory Bogdy
  comes from its new home, `git.victorybogdy.com`.

The full list is in the [changelog](../CHANGELOG.md#0100---2026-12-25).

## Upgrading

No data migration: v0.9.6 data (dataset 5) is used as is. An installed VIctory
Bogdy asks you to trust its new page before its next update, because the project
moved. New versions of it need an AMD Radeon RX 6000 or newer.

## Acceptance

The automated suite (`npm run check`: 181 Vitest and 546 Rust tests, Clippy,
formatting and the synthetic smoke test) passes in CI.

- **Real start.** A release build was run on a copy of a real 0.9 installation,
  with a native PengVIn build and the real game files: ready, Play, the game's
  process, session active, Stop, and the offer to continue with the latest saves.
  It was stopped while PengVIn prepared its shaders, so nobody has *played* a
  session with this version yet.
- **One-click update.** Tried in the real window with a locally signed release, by
  click and automatically, and refused for a forged list, a changed file and a
  version that does not start.
- **`install.sh`** installed the published 0.9.6 in fresh containers of Ubuntu
  24.04, Fedora 45 and Arch.
- **Builds.** PengVIn and LarpCity were built and installed from nothing.

Not tried with the real game: preparing VIctory Bogdy's shaders, taking saves from
Proton to native and back, and the live numbers of a native session.

## Release checks

- Release workflow run `51823443818` (tag `v0.10.0`, commit `992ee7f`,
  `release.yml`) passed `npm run check`, the dependency audits and the tag
  check, built the AppImage, Arch package and source tarball, and verified
  `SHA256SUMS` and `gh attestation verify` for all three downloaded
  artifacts. The source tarball matches the pinned Arch checksum.
- Before publishing, `sha256sum --check --strict SHA256SUMS` and
  `gh attestation verify` passed again on the downloaded artifacts, and the
  AppImage passed `--mock-smoke` with an empty home folder.
- `SHA256SUMS` was signed with the project's release key. The published assets
  were downloaded again and are the same files.
- With the published files, the command at the top installed 0.10.0 in fresh
  containers of Ubuntu 24.04 and Arch, and this version's code, built as 0.9.99,
  updated itself to the published AppImage with one click and started it.

## Known limitations

- The launcher updates itself only as the published AppImage or Arch package. A
  copy you built shows the command instead.
- PengVIn's build needs about 6 GB of disk space and several minutes.
- Shaders are prepared before the game only for VIctory Bogdy and PengVIn.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Linux x86_64 only.
