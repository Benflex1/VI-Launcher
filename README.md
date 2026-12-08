# VI Launcher

VI Launcher is an independent, Linux-native desktop launcher and runtime
manager for game-compatibility runtimes. It never bundles, hosts or
redistributes runtime binaries: it manages runtimes you already have, that you
import, or that you download from their own upstream projects.

**Status:** pre-release. The current line is v0.5.0-alpha; the latest packaged
version is v0.4.3. Linux is the only supported platform today. Windows support
is planned in the architecture but not released.

## What it does

- Discovers or imports installed runtimes and keeps each one's files,
  settings and save profile separate.
- Per-runtime graphics settings with presets, advanced options and a
  recommendation based on the detected hardware.
- Supervises game sessions: live FPS, frame time, memory and GPU telemetry,
  graceful stop, optional memory watchdog and optional desktop holds
  (screen awake, performance power profile).
- Backs up saves before a session, restores atomically, migrates saves
  additively between isolated profiles and manages backup retention.
- Reads standalone telemetry sidecars and benchmark reports, and exports
  privacy-safe session reports.
- Guides runtime updates: check upstream, download, prepare, validate,
  approve and roll back.

Runtimes are provided by their own projects. VI Launcher does not include
LarpCity, VIctory-xmem, Proton, Wine, game files or shaders.

## Requirements

- Linux x86_64 with a Wayland or X11 session
- WebKitGTK 4.1 and GTK 3
- `librsvg` and OpenSSL
- A runtime that you install yourself

Optional, depending on the features you enable:

- `libayatana-appindicator` for the system tray
- `bubblewrap` for sandboxing
- `systemd` (user session) for scope-based supervision and notifications
- `power-profiles-daemon` or `kde-inhibit` for gameplay holds
- `curl` and `libarchive` for upstream downloads and source builds

## Build and install

Build requirements: Rust 1.98.1 (pinned), Node.js 22.12+ and npm, `pkg-config`,
plus the WebKitGTK 4.1/GTK 3 development packages.

```bash
npm ci
npm run tauri build
```

On Arch, the package in `packaging/arch` builds the launcher from this
repository:

```bash
cd packaging/arch
BUILDDIR="$HOME/.cache/vi-launcher-build" makepkg -si
```

On other distributions, install the Tauri prerequisites for your distribution
and use the build command above. Tauri writes packages below
`src-tauri/target/release/bundle/`.

To build only the portable AppImage:

```bash
npm run tauri build -- --bundles appimage
```

The AppImage bundles the launcher and its GTK libraries; it still uses the
host's graphics drivers, audio stack and WebKit runtime. It is not a
self-contained runtime environment.

## Development

```bash
npm ci
VI_LAUNCHER_MOCK=1 npm run tauri dev
```

Mock mode uses `${XDG_DATA_HOME:-~/.local/share}/vi-launcher-mock`, synthetic
frame and memory readings, a private fixture save tree and a synthetic
upstream. It rejects linked fixture entries and a data root that resolves into
the real runtime or launcher data.

## Checks

```bash
npm run check
```

This runs version consistency, the frontend build, `cargo fmt --check`, Clippy
with warnings denied, the Rust tests and the synthetic runtime smoke test. See
[CONTRIBUTING.md](CONTRIBUTING.md) for individual commands.

## Runtime content policy

- Runtime binaries, wrappers, shaders and game data are never committed or
  packaged.
- Existing installations can be imported in place.
- Releases may be downloaded from their original upstream project, on explicit
  user action and within that project's terms.
- Runtime manifests are metadata: launch recipes, options, telemetry parser
  IDs, save layouts and integrity pins for files a user installed.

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

- [Architecture](docs/ARCHITECTURE.md)
- [Runtime integration checklist](docs/RUNTIME-INTEGRATION.md)
- [v0.5 public-release audit and roadmap](docs/v0.5.0-release-audit.md)
- [Asset provenance](docs/ASSETS.md)
- [Third-party notices](THIRD-PARTY-NOTICES.md)

## License

VI Launcher is licensed under the Mozilla Public License 2.0. See
[LICENSE](LICENSE). The license choice is pending the owner's approval before
publication.
