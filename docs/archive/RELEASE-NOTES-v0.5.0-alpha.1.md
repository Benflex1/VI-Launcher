# VI Launcher v0.5.0-alpha.1

**Released:** 2026-12-09 as a **pre-release** Linux alpha.

VI Launcher is an independent desktop launcher and runtime manager for Xbox
Series compatibility runtimes. It does not bundle or redistribute runtimes,
game files or shaders. This first v0.5 alpha focuses on importing existing
Linux runtime installations, keeping their settings and saves isolated, and
supervising play safely.

## Download

| Artifact | Link |
| --- | --- |
| Portable AppImage | [vi-launcher-0.5.0-alpha.1-x86_64.AppImage](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.1/vi-launcher-0.5.0-alpha.1-x86_64.AppImage) |
| Arch package | [vi-launcher-0.5.0_alpha.1-1-x86_64.pkg.tar.zst](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.1/vi-launcher-0.5.0_alpha.1-1-x86_64.pkg.tar.zst) |
| Source tarball | [vi-launcher-0.5.0_alpha.1.tar.gz](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.1/vi-launcher-0.5.0_alpha.1.tar.gz) |
| Checksums | [SHA256SUMS](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.1/SHA256SUMS) |

Verify downloads with `sha256sum -c SHA256SUMS --ignore-missing` before running
them. The artifacts are unsigned; SHA-256 verification is the supported
integrity check for this alpha.

## Highlights

- **Import-first runtime support** — import an existing runtime in place,
  without moving or executing its files during import. Multiple installations
  per runtime keep independent settings and save profiles.
- **Reviewed built-in descriptors** for matching CNF and VIctory-xmem layouts,
  with integrity checks before launch.
- **Per-runtime graphics** with presets, advanced options and hardware-aware
  recommendations.
- **Supervised play** with live FPS/frame-time/memory/GPU telemetry, graceful
  Stop, optional memory watchdog and optional screen-awake/performance holds.
- **Save safety** with pre-session backups, atomic restore and a pre-restore
  copy, additive save migration, pruning and disk-usage reporting.
- **Diagnostics and benchmarks** with standalone telemetry import and
  privacy-safe report export.
- **Upstream release browsing** from the runtime's original project, with
  explicit downloads, checksum verification when published, and managed
  versioned installs only for verified native contracts.
- **Portable packaging** as an AppImage, an Arch package and a deterministic
  source tarball.

## Supported workflow in this alpha

1. Install or obtain a compatible runtime from its own project.
2. Import the runtime folder in VI Launcher, or select a matching built-in
   descriptor.
3. Configure graphics and saves for that runtime.
4. Start a supervised session and stop it from the launcher.

Upstream release pages are shown for reference. Automatic native installation
is disabled for runtimes without a verified native launch contract; those
releases remain **Import-only**. No runtime currently declares that contract in
this alpha.

## Requirements

- Linux x86_64 with Wayland or X11
- WebKitGTK 4.1 and GTK 3
- `librsvg`, OpenSSL and a runtime you install/import yourself
- Optional: `libayatana-appindicator`, `xdg-desktop-portal` plus a desktop
  implementation, `bubblewrap`, `systemd`, `power-profiles-daemon`,
  `kde-inhibit`, `curl`, `libarchive`

The AppImage is built on Ubuntu 22.04 (glibc 2.35) and bundles GTK/WebKit, but
still uses the host graphics/audio stack and desktop portal. It is not a
self-contained runtime environment.

## Known limitations

- Linux x86_64 only. Windows support is planned, not shipped.
- Imported runtimes are user-supplied code; importing does not sandbox them.
  Sandboxing is optional and never silently downgraded.
- No runtime currently declares a verified native install contract, so upstream
  releases are Import-only.
- VIctory Flatpak layouts are import-only.
- Delta updates, launcher self-update, a remote runtime catalogue and Windows
  execution are out of scope for this alpha.
- The AppImage is checksummed but not bit-for-bit reproducible. The source
  tarball is deterministic.
- Artifacts are unsigned. Verify SHA-256 checksums.

## Verification

The release was checked with the frontend production build, version
consistency, rustfmt, Clippy with warnings denied, 127 Rust tests, save
integrity/restore tests, transactional import tests, diagnostic redaction and a
synthetic runtime smoke test. The AppImage passed `--mock-smoke` on Debian 12;
the Arch package installed and passed the same smoke test in a clean
`archlinux:latest` container. The responsive header was verified in WebKitGTK
at 740–1920 CSS pixels, at breakpoint boundaries and through a continuous resize
sweep. The owner approved the final UI and functional QA for this alpha.

## Installation

See [INSTALL.md](https://github.com/Benflex1/VI-Launcher/blob/master/docs/INSTALL.md)
for AppImage, Arch and source instructions, first-run steps and dependency
details. Verify `SHA256SUMS` before running any artifact.

## License and independence

VI Launcher is an independent project, not affiliated with or endorsed by
Rockstar Games, Take-Two Interactive, Microsoft, or any runtime project. Game
and console names are descriptive compatibility references only.

MPL-2.0. Project artwork and icons are AI-generated for this project by the
owner and released under the same license. See `LICENSE`,
`THIRD-PARTY-NOTICES.md` and `docs/ASSETS.md`.
