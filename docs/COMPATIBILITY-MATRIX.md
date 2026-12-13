# Compatibility matrix

**Artifact:** `v0.8.0` (release, published 2026-12-13). This matrix
records observed results only. A row without evidence is not a claim of support.

How to add a row: open a **Compatibility report** issue from the repository's
issue templates, test with disposable state as described in the
[testing guide](TESTING-GUIDE.md), and the maintainer folds the result in here.
Use one row per distribution/session/runtime combination.

## Legend

| Status | Meaning |
| --- | --- |
| **Pass** | The documented steps were completed on this configuration. |
| **Pass with caveats** | Steps completed; the caveat is listed in the row. |
| **Fail** | A documented step failed; see the linked issue. |
| **Pending** | Testers needed; no evidence yet. |
| **Not applicable** | The configuration cannot be tested (for example no Linux build). |

## Tested configurations

| Distribution | Session / desktop | CPU / GPU / driver | Runtime | Result | Evidence |
| --- | --- | --- | --- | --- | --- |
| CachyOS (Arch-based, rolling) | Wayland / KDE Plasma 6 | AMD Ryzen; dual AMD GPU (RADV, `amdgpu`), 24 GiB + 512 MiB VRAM | CNF `v123-amd` (imported existing installation) | **Pass with caveats** — maintainer acceptance: discovery/import, upgrade from alpha.1 data, malformed/newer rejection, lock contention, packaged GUI, upstream browsing, telemetry discovery. No Play/Stop on the real game was performed for this build; the ignored live-host tests passed. | Maintainer run, 2026-12-10; see `docs/archive/v0.5.0-qa.md` and PR #1. |
| CachyOS (Arch-based, rolling), linux-cachyos 7.3 | Wayland / KDE Plasma 6.8 | AMD Ryzen; Radeon RX 7900 XTX (RADV, Mesa 26.3.2), 24 GiB VRAM | CNF `v123-amd` (reviewed layout); CNF v1.3.1 and v1.3.0 (user `vi-runtime.json`) | **Pass with caveats**: owner acceptance of the `v0.5.0-alpha.4` AppImage. Reviewed Play/Stop, Play/Stop of a build accepted under alpha.3 with no new acceptance, fresh acceptance of a new import, lock release and cleanup, alpha.3 data opened unchanged, persistence after restart. Caveat: Proton had to be set in `host.json` because discovery misses `compatibilitytools.d` (see known limitations). | Owner run, 2026-12-12; see [v0.5.0-alpha.4-owner-acceptance.md](archive/v0.5.0-alpha.4-owner-acceptance.md). |
| CachyOS (Arch-based, rolling), linux-cachyos 7.3 | Wayland / KDE Plasma 6.8 | AMD Ryzen; Radeon RX 7900 XTX (RADV, Mesa 26.3.2), 24 GiB VRAM | CNF `v123-amd` (reviewed layout); CNF v1.3.1 and v1.3.0 (user `vi-runtime.json`) | **Pass with caveats**: owner acceptance of the `v0.5.0-alpha.5` AppImage. Reviewed Play/Stop, Play of a build accepted under alpha.4, refusal of a reviewed layout outside `~/Games`, re-acceptance of a changed user wrapper, alpha.4 data opened unchanged. Caveat: Proton set in `host.json` (see known limitations). | Owner run, 2026-12-12; see [v0.5.0-alpha.5-owner-acceptance.md](archive/v0.5.0-alpha.5-owner-acceptance.md). |
| CachyOS (Arch-based, rolling), linux-cachyos 7.3 | Wayland / KDE Plasma 6.8 | AMD Ryzen; Radeon RX 7900 XTX (RADV, Mesa 26.3.2), 24 GiB VRAM | None (release smoke and upgrade only) | **Pass**: release checks of the published `v0.7.0` and `v0.8.0` AppImages. `--mock-smoke`; copies of `v0.5.0-alpha.5` data upgraded to dataset 3 (`v0.7.0`) and to dataset 4 (`v0.8.0`, directly and from `v0.7.0` data) with byte-identical backups; second starts unchanged. No Play on a real runtime; mod support on CNF v1.2.4-amd was accepted on `0.8.0-dev.6`. | Maintainer run, 2026-12-13; see the release notes of [v0.7.0](RELEASE-NOTES-v0.7.0.md#release-checks) and [v0.8.0](RELEASE-NOTES-v0.8.0.md#release-checks). |
| CachyOS (Arch-based, rolling), linux-cachyos 7.3 | Wayland / KDE Plasma 6.8 | AMD Ryzen; Radeon RX 7900 XTX (RADV, Mesa 26.3.2), 24 GiB VRAM | CNF v1.2.4-amd (reviewed), VODKA and LarpCity v1.3.1 (one-click installs) | **Pass**: the ten-step end-to-end session on `0.9.0-dev.1` builds: first run, Play/Stop, installs, graphics, mods on CNF v1.2.4-amd and LarpCity in their own modded prefixes, modded restore, diagnostics, restart, and an upgrade of a copy of real dataset 2 data to dataset 5. The published `v0.9.0` AppImage passed `--mock-smoke`. | Owner and maintainer run, 2026-12-13; see the [v0.9.0 release notes](RELEASE-NOTES-v0.9.0.md#acceptance). |
| Arch Linux | Xvfb, no desktop | Container, no GPU | None (synthetic smoke only) | **Pass with caveats**: the published `v0.7.0` package installed, upgraded in place to `v0.8.0`, both passed `--mock-smoke` and started from a clean HOME. Caveat: only with `libayatana-appindicator` installed ([#16](https://github.com/Benflex1/VI-Launcher/issues/16)). | Maintainer run, 2026-12-13, `archlinux:latest` container. |
| Debian 12 (bookworm) | Pending | Pending | Pending | **Pending** | Needs an AppImage run. |
| Ubuntu 24.04 LTS | Pending | Pending | Pending | **Pending** | Needs an AppImage run. |
| Fedora 41+ | Pending | Pending | Pending | **Pending** | Needs an AppImage run. |
| Arch Linux | Xvfb, no desktop | Container, no GPU | None (synthetic smoke only) | **Pending** — the CI-built Arch package installs and starts from a clean HOME in an isolated `archlinux:latest` container; `--mock-smoke` passes. No real runtime, GPU or game was launched. | Maintainer run, 2026-12-10; see `docs/archive/v0.6.0-beta-hardening.md`. |
| Arch Linux | Pending | Pending | Pending | **Pending** | Needs a full desktop `pacman -U` package run with a real runtime. |

## What each row must state

- Launcher version and the exact artifact (AppImage, Arch package, source).
- Distribution and version, kernel.
- Session type (Wayland or X11) and desktop environment.
- CPU, GPU model and driver; RAM/VRAM.
- Runtime family and version, and how it was recognised (bundled descriptor,
  user `vi-runtime.json`, or import failure).
- Results per step (install, first launch, import, graphics/saves, play, stop,
  relaunch, diagnostics, upgrade from alpha.1).
- Severity of any failure: blocker, major or minor.

## Known environment constraints

- Linux x86_64 only. There is no Windows, macOS or ARM build in this alpha.
- The AppImage is built in a pinned Ubuntu 22.04 container (glibc 2.35) and needs a reasonably
  current Mesa/Proton stack for the runtime itself.
- The launcher does not ship runtimes, game files or shaders; results depend on
  the imported runtime and the host graphics stack.
- GNOME, KDE, Sway/Hyprland and X11 are all in scope, but only Wayland/KDE has
  maintainer evidence so far.
