# Compatibility matrix

**Artifact:** `v0.5.0-alpha.3` (pre-release, published 2026-12-12). This matrix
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
| CachyOS (Arch-based, rolling) | Wayland / KDE Plasma 6 | AMD Ryzen; dual AMD GPU (RADV, `amdgpu`), 24 GiB + 512 MiB VRAM | CNF `v123-amd` (imported existing installation) | **Pass with caveats** — maintainer acceptance: discovery/import, upgrade from alpha.1 data, malformed/newer rejection, lock contention, packaged GUI, upstream browsing, telemetry discovery. No Play/Stop on the real game was performed for this build; the ignored live-host tests passed. | Maintainer run, 2026-12-10; see `docs/v0.5.0-qa.md` and PR #1. |
| Debian 12 (bookworm) | Pending | Pending | Pending | **Pending** | Needs an AppImage run. |
| Ubuntu 24.04 LTS | Pending | Pending | Pending | **Pending** | Needs an AppImage run. |
| Fedora 41+ | Pending | Pending | Pending | **Pending** | Needs an AppImage run. |
| Arch Linux | Xvfb, no desktop | Container, no GPU | None (synthetic smoke only) | **Pending** — the CI-built Arch package installs and starts from a clean HOME in an isolated `archlinux:latest` container; `--mock-smoke` passes. No real runtime, GPU or game was launched. | Maintainer run, 2026-12-10; see `docs/v0.6.0-beta-hardening.md`. |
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
