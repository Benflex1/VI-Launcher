# VI Launcher

VI Launcher is an independent, Linux-native desktop launcher and runtime manager
for Xbox Series compatibility runtimes. It never bundles, hosts or redistributes
runtime binaries, game files or shaders. It manages runtimes you already have,
that you import, or that you download from their own upstream projects.

**Release:** [v0.5.0-alpha.1 pre-release](https://github.com/Benflex1/VI-Launcher/releases/tag/v0.5.0-alpha.1)

**Status:** Linux-first alpha. Linux x86_64 is the supported platform today;
Windows support is planned but not shipped. Runtime support is **import-first**:
existing installations are imported in place, and upstream releases remain
reference/Import-only unless a runtime provides a verified native install
contract.

![VI Launcher Play page](docs/screenshots/v0.5.0-alpha.1-play.png)

![VI Launcher Runtimes page](docs/screenshots/v0.5.0-alpha.1-runtimes.png)

*Screenshots use the built-in synthetic demo runtime; no game or runtime binary
is included.*

## Features

- Discover or import installed runtimes, with multiple installations per
  runtime and independent settings and save profiles.
- Per-runtime graphics presets, advanced options and a hardware-aware
  recommendation.
- Supervised play with live FPS, frame time, memory and GPU telemetry, graceful
  stop, optional memory watchdog and optional desktop holds.
- Save backups before play, atomic restore with a pre-restore backup, additive
  save migration and retention controls.
- Standalone telemetry/benchmark import and privacy-safe session reports.
- Upstream release browsing, verified downloads when upstream publishes
  checksums, managed versioned installs only for verified native contracts, and
  activation/rollback.
- Arch package, portable AppImage and reproducible source tarball.

Runtimes are provided by their own projects. VI Launcher does not include
LarpCity, VIctory-xmem, Proton, Wine, game files or shaders.

## Runtime workflow: import first

1. **Import an existing runtime in place.** Nothing is moved or executed during
   import; the launcher records a descriptor and selects the installation.
2. **Use a built-in descriptor** when a reviewed CNF or VIctory-xmem layout
   matches its integrity pins.
3. **Browse upstream releases for reference.** Automatic install stays disabled
   for runtimes without a verified native launch contract; those releases are
   marked **Import-only**.
4. **Play under launcher supervision**, with optional sandbox/scope execution
   and the shared coordination lock.

An imported runtime is user-supplied code. Importing does not sandbox it; only
launch builds you trust. Sandboxing is optional, and a requested sandbox that
fails is reported rather than silently bypassed.

## Install

### AppImage

```bash
curl -fLO https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.1/vi-launcher-0.5.0-alpha.1-x86_64.AppImage
curl -fLO https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.1/SHA256SUMS
sha256sum -c SHA256SUMS --ignore-missing
chmod +x vi-launcher-0.5.0-alpha.1-x86_64.AppImage
./vi-launcher-0.5.0-alpha.1-x86_64.AppImage
```

The AppImage is built on Ubuntu 22.04 (glibc 2.35 baseline). It bundles
GTK/WebKit libraries but still needs the host's normal GTK 3, X11/Wayland,
OpenGL/EGL/GBM and graphics-stack libraries. It is not a self-contained
runtime environment.

### Arch Linux

Download the release package and its checksums, then install:

```bash
curl -fLO https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.1/vi-launcher-0.5.0_alpha.1-1-x86_64.pkg.tar.zst
curl -fLO https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.1/SHA256SUMS
sha256sum -c SHA256SUMS --ignore-missing
sudo pacman -U vi-launcher-0.5.0_alpha.1-1-x86_64.pkg.tar.zst
```

Optional dependencies include `libayatana-appindicator` (tray),
`xdg-desktop-portal` plus `xdg-desktop-portal-kde`/`gtk` (native dialogs),
`bubblewrap` (sandbox), `systemd` (scopes/notifications), `power-profiles-daemon`
and `kde-inhibit` (gameplay holds), `curl` and `libarchive`.

### Source

The release source tarball and `SHA256SUMS` are published next to the binaries.
See [docs/INSTALL.md](docs/INSTALL.md) for source builds and the pinned Rust
1.98.1 / Node.js 22 toolchain.

## Requirements

- Linux x86_64 with a Wayland or X11 session
- WebKitGTK 4.1 and GTK 3
- `librsvg` and OpenSSL
- A runtime that you install or import yourself

## Limitations

- Linux only in this alpha. The Windows execution backend is not shipped.
- No runtime currently declares a verified native install contract, so upstream
  releases are Import-only.
- VIctory Flatpak layouts are import-only.
- Delta updates, launcher self-update, a remote runtime catalogue and Windows
  execution are out of scope for this alpha.
- Artifacts are **unsigned**; verify the published SHA-256 checksums. Code
  signing is an owner decision for a later release.

## Verification

Automated checks include the frontend production build, version consistency,
rustfmt, Clippy with warnings denied, 127 Rust tests, save integrity/restore,
transactional import, diagnostics redaction and a synthetic runtime smoke test.
The released AppImage passed `--mock-smoke` on Debian 12, and the Arch package
was installed and smoke-tested in a clean `archlinux:latest` container. The
owner approved the final UI and functional QA for this alpha.

## Data, privacy and coordination

The launcher stores its own data under
`${XDG_DATA_HOME:-~/.local/share}/vi-launcher` and does not send telemetry.
Diagnostic reports are generated only on request and omit logs, local paths,
environment and save contents unless the user explicitly includes them.

Terminal gameplay, benchmarks and runtime updates coordinate with the GUI
through the shared lock:

```bash
flock -n "/run/user/$(id -u)/vi-runtime.lock" your-audited-command
```

Keep using the runtime's own wrappers so their checks and sandbox stay in
effect.

## Documentation

- [Installation and first run](docs/INSTALL.md)
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [Release notes for v0.5.0-alpha.1](docs/RELEASE-NOTES-v0.5.0-alpha.1.md)
- [Functional QA log](docs/v0.5.0-qa.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Runtime integration checklist](docs/RUNTIME-INTEGRATION.md)
- [Asset provenance](docs/ASSETS.md)
- [Third-party notices](THIRD-PARTY-NOTICES.md)

## License and independence

VI Launcher is an independent project, not affiliated with or endorsed by
Rockstar Games, Take-Two Interactive, Microsoft, or any runtime project. Game
and console names are descriptive compatibility references only.

VI Launcher is licensed under the Mozilla Public License 2.0. See
[LICENSE](LICENSE). Project artwork and icons are AI-generated for this project
by the owner and released under the same license; see
[docs/ASSETS.md](docs/ASSETS.md).
