# VI Launcher v0.9.0

**Release:** 2026-12-13, a regular Linux release. Tagged `v0.9.0` on
`master`. The published artifacts are the exact bytes built, attested and
retained by release workflow run
[`49118158054`](https://github.com/Benflex1/VI-Launcher/actions/runs/49118158054).

v0.9.0 is the Simplicity & Usability update on top of
[v0.8.0](RELEASE-NOTES-v0.8.0.md). It brings fewer pages, fewer steps and
less code, with the same visual identity and the same save, consent and
sandbox protections. A non-technical user gets from a fresh install to a
running game, and from a mod archive to a modded session, without reading
documentation.

## Highlights

- **One-screen first run.** Choose the game folder. The launcher finds a
  supported runtime in or around it, imports and selects it, and starts its
  graphics from the hardware recommendation.
- **One-click runtime installs.** The Runtimes page installs the newest
  release of VODKA, LarpCity, larp-amd, MiniXS and VIctory-xmem (through its
  Xmemlauncher). You confirm a safety warning once, the download is checked
  against the SHA-256 that GitHub records, and saves and the Wine prefix are
  kept across updates. Importing a runtime folder you already have stays
  available, with the same warning.
- **Trust once.** The warning of an install or import is the only trust
  step. Play asks again (*Accept & Play*) only when a trusted runtime's
  executable or wrapper has changed.
- **Mods in three steps.** Choose an archive or folder, allow its code in
  the preview, and Play. A Default profile is created automatically. Play
  prepares the mods itself and never falls back to vanilla silently; the
  Mods switch on Play turns them off.
- **Seven pages.** Play, Graphics, Runtimes, Mods, Saves, Diagnostics and
  Settings. Every change is saved immediately, and a failed action offers a
  button to the page that fixes it.
- **Graphics.** Installed runtimes show their own options (LarpCity:
  upscaler, upscaler mode and frame rate). Your own environment variables
  for a runtime are passed on every Play; reserved names and variables a
  descriptor or option sets are refused.
- **Mod profiles.** Profiles have their own panel. A profile can be
  transferred to another runtime: its mods, their enabled state and conflict
  choices are copied, and code mods ask again there.
- **Modded save backups.** They appear on the Saves page tagged **Mods** and
  can be restored into their mod profile (#11).

The full list is in the [changelog](../CHANGELOG.md#090---2026-12-13).

## Mod support

| Runtime | Mods |
| --- | --- |
| **CNF v1.2.4-amd** with the exact reviewed executable, wrappers and protected runtime files | **Supported, reviewed.** Verified contract `cnf-v124-amd@3`: mods run in a sandbox with their own saves, caches, Wine prefix and logs. |
| **LarpCity and VODKA** installed from the Runtimes page, or any trusted runtime whose descriptor declares `"mods"` | **Supported, declared by the runtime.** The runtime's own wrapper loads the mods, with separate launcher-owned saves, Wine prefix and settings for each mod profile. There is no sandbox and no review: you trust the runtime with this when you install it. With mods off they start with their loader switched off. |
| Every other runtime | **Organize-only.** The library and profiles work; Play starts without mods. |

Mod code always needs consent bound to the exact mod version and
installation, and the modded saves are backed up before every modded
session. See [RUNTIME-DESCRIPTORS.md](RUNTIME-DESCRIPTORS.md#mods-the-runtime-loads-itself)
and [RUNTIME-MOD-CONTRACT.md](RUNTIME-MOD-CONTRACT.md).

## Removed

- Managed runtime installation from v0.7 (download, repair, activation and
  rollback) and the developer source build pipeline. The one-click installs
  above replace them.
- Runtime selection rollback, the import journal, five unregistered
  historical runtime descriptors and the mod candidate-contract opt-in.
- The *Accept this build* and *Stop trusting* buttons.

## Upgrading

Launcher data from `v0.8.0` (dataset 4), and older data back to
`v0.5.0-alpha.1`, is upgraded to dataset 5 in one start. Preferences, the
active installation per runtime and the installation records move into one
`state.json`, and graphics settings move to each installation record. A
byte-for-byte backup is written to `migrations/` in the launcher data folder
first. `host.json` is no longer edited by imports. Older builds refuse the
newer dataset without changing it; to go back, restore that backup. See
[DATA-MIGRATION.md](DATA-MIGRATION.md).

## Acceptance

The automated suite (`npm run check`: 102 Vitest and 393 Rust tests, Clippy,
formatting and the synthetic smoke test) passes. The end-to-end session of
[TESTING-GUIDE.md](TESTING-GUIDE.md) passed all ten steps on CachyOS with an
AMD Radeon RX 7900 XTX, on disposable launcher state:

- first run from the game folder; Play and Stop;
- one-click installs of VODKA and LarpCity, played without a further
  question; LarpCity's shader compiler setup with Proton's own winetricks;
- graphics changes saved and used by the next Play;
- a test plugin installed with code consent and loaded in modded sessions on
  CNF v1.2.4-amd and on LarpCity, each in its own modded Wine prefix, with
  vanilla saves untouched; a modded backup restored with a "Before restore"
  backup;
- a redacted diagnostics preview; settings kept across a restart;
- an upgrade of a copy of real dataset 2 data: byte-identical backup in
  `migrations/`, all settings carried over, and a second start that changed
  nothing.

The maintainer's real launcher data and every real save profile stayed
byte-identical throughout.

## Download

| Artifact | Link |
| --- | --- |
| Portable AppImage | [vi-launcher-0.9.0-x86_64.AppImage](https://github.com/Benflex1/VI-Launcher/releases/download/v0.9.0/vi-launcher-0.9.0-x86_64.AppImage) |
| Arch package | [vi-launcher-0.9.0-1-x86_64.pkg.tar.zst](https://github.com/Benflex1/VI-Launcher/releases/download/v0.9.0/vi-launcher-0.9.0-1-x86_64.pkg.tar.zst) |
| Source tarball | [vi-launcher-0.9.0.tar.gz](https://github.com/Benflex1/VI-Launcher/releases/download/v0.9.0/vi-launcher-0.9.0.tar.gz) |
| Checksums | [SHA256SUMS](https://github.com/Benflex1/VI-Launcher/releases/download/v0.9.0/SHA256SUMS) |

The artifacts are unsigned. Use the GitHub build-provenance attestations and
SHA-256 to check them:

```bash
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify vi-launcher-0.9.0-x86_64.AppImage --repo Benflex1/VI-Launcher
```

## Release checks

- `sha256sum --check --strict SHA256SUMS` and `gh attestation verify` passed for
  all three artifacts (tag `v0.9.0`, commit `4c2d0ab`, `release.yml`). The
  source tarball matches the pinned Arch checksum.
- The AppImage passed `--mock-smoke` from a clean HOME.
- The published assets, downloaded again, match `SHA256SUMS`.

## Known limitations

**Arch package: install `libayatana-appindicator`.** It is listed as an
optional dependency, but the launcher exits at start without it
([#16](https://github.com/Benflex1/VI-Launcher/issues/16)). Run
`sudo pacman -S libayatana-appindicator`.

- Modded sessions show no live telemetry (#10), and the first modded session
  compiles its own pipeline caches (#13).
- Installed runtimes need `umu-run` (and Flatpak for VIctory-xmem). A new
  upstream package layout can break an install until the launcher is
  updated; the install then stops and changes nothing.
- Runtimes that declare their own mod loading keep modded and vanilla state
  apart through their wrapper only.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Launcher self-update is not
included. Linux x86_64 only.
