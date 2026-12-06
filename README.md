# VI Launcher

VI Launcher is a Linux desktop app for the audited CNF and VIctory-xmem wrappers under `~/Games`. It includes runtime-specific graphics settings, session supervision, save recovery, recording management and a guided update workflow. The Play page uses original Miami-inspired artwork. Its Minimize action uses the system tray if a StatusNotifier watcher is available.

v0.3.4 adds persistent session telemetry, peak memory and hitch inspection. Open **Diagnostics → Sessions → Timeline** and choose a hitch to see nearby CPU preparation, memory pressure, swap activity and resource use.

**Recommended** is the fresh-install default for frozen CNF v1.1.7-amd + PR #595. It selects 1440p borderless, Series X full RT, FSR 4.1.2 Quality with 2× FSR frame generation, and the dark-scene exposure fix. To apply it to an existing setup, select **Use Recommended** on Play, or choose **Reset to recommended** and **Save settings** on Graphics.

On upgrade, settings that exactly match a recognized old Balanced default move to Recommended. Other supported choices retain their effective values. An older named preset whose stored values differ from its current definition appears as Custom.

The real runtime registry contains frozen CNF and VIctory-xmem Hardware RT. Live gameplay validation remains on the runtime integration checklist.

## Install on CachyOS or Arch

Run from the launcher repository. Makepkg installs missing declared dependencies through pacman when requested.

```bash
cd ~/Projects/Coding/VI-Launcher/packaging/arch
BUILDDIR="$HOME/.cache/vi-launcher-build" makepkg -si
VI_LAUNCHER_MOCK=1 vi-launcher
```

To install the built x86_64 package from the repository directory:

```bash
sudo pacman -U ./vi-launcher-0.3.4-1-x86_64.pkg.tar.zst
VI_LAUNCHER_MOCK=1 vi-launcher
```

The desktop menu also offers **VI Launcher** and a **Launch synthetic runtime** desktop action. Once real workloads are permitted, `vi-launcher` opens the installed-runtime view. Opening the launcher is separate from selecting Play.

For other distributions, install the WebKitGTK 4.1 and GTK 3 development packages, C/C++ build tools, `pkg-config`, Rustup, Node.js (22.12 or newer) and npm. On Debian or Ubuntu use `build-essential`, `pkg-config`, `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev` and `libssl-dev`.

```bash
npm ci
npm run tauri build
```

Tauri writes Debian and RPM bundles below `src-tauri/target/release/bundle/`. Real Play also needs the existing audited runtime layout and the Proton, graphics device, Wayland/audio and systemd contracts expected by the wrappers.

## Development and verification

```bash
cd ~/Projects/Coding/VI-Launcher
npm ci
VI_LAUNCHER_MOCK=1 npm run tauri dev
```

```bash
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo clippy --locked --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo run --locked --manifest-path src-tauri/Cargo.toml -- --mock-smoke
```

Mock mode uses `$XDG_DATA_HOME/vi-launcher-mock` (default `~/.local/share/vi-launcher-mock`), synthetic presents and memory readings, a private fixture save tree, a sample recording and a synthetic upstream. It rejects linked fixture entries and a data root that resolves into the known real runtime or launcher data. The smoke test exercises child startup, telemetry, concurrent launch rejection, conflicting save/update rejection, Stop and persistent history.

## Coordinate terminal operations

Use the launcher’s shared lock for terminal gameplay, warmup, benchmarks or runtime updates. Prefix your existing reviewed operation with the following command and keep that operation in the foreground.

```bash
flock -n "/run/user/$(id -u)/vi-runtime.lock" your-existing-audited-command its-arguments
```

Keep using the existing wrappers so their own checks and sandbox stay in effect. The GUI also honors the installed wrapper locks and scans for known legacy workloads. An external tool that ignores every lock can start after a process scan, so terminal automation must take the shared lock for a race-free guarantee.

[Architecture](docs/ARCHITECTURE.md) · [Real-runtime integration checklist](docs/RUNTIME-INTEGRATION.md)

[v0.3 screenshots, verification and resource measurements](docs/screenshots/v0.3/README.md)
