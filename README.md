# VI Launcher

VI Launcher is a Linux desktop app for the audited CNF and VIctory-xmem wrappers under `~/Games`. It includes runtime-specific graphics settings, session supervision, save recovery, recording management and a guided update workflow. The Play page uses original Miami-inspired artwork. Its Minimize action uses the system tray if a StatusNotifier watcher is available.

v0.4.3 adds **CNF v1.2.4-amd** as an opt-in candidate with its own saves and caches. v1.1.7-amd remains the stable default.

v0.4.2 registers the isolated CNF v1.2.3-amd candidate (`larpcity/larp` v1.2.3-linux.1 plus 8 audited PRs and the local AMD patches) as an opt-in build. Its pinned executable, wrapper and shader set keep their own caches and save profile (`data-v123`), and the launcher never selects it by default. v1.1.7-amd remains the stable fallback and v1.1.8-stream remains available for comparison. **Saves → Add latest saves** previews, then additively copies newer save versions from another profile into an isolated one after a backup, without replacing any existing save.

v0.4.1 fixes early session termination when the launch request's background worker exits. The launcher retains the thread that started the sandbox until session cleanup finishes.

v0.4.0 adds a **Before you play** panel on Play that checks game files, the controller, free memory, VRAM held by other applications and the shader cache, whose size and last update now appear next to its status. **Saves** limits automatic pre-session snapshots (10 per profile by default), deletes individual backups and downloaded updates, and scans disk usage, including a view-only, labelled breakdown of `~/Games`. Each session keeps its last runtime messages, available from **Log** in **Diagnostics → Sessions** and **View log** on Play. Selecting two sessions shows a side-by-side comparison. Desktop notifications report unexpected session ends and finished shader preparation, benchmarks and offline builds. During gameplay the launcher keeps the screen awake (on by default) and can hold the performance power profile (opt-in), both from outside the sandbox.

v0.3.6 redesigns the launcher with a Vice City theme, matches the app icon to the in-launcher logo and makes the launcher appear when searching for GTA.

v0.3.5 adds the opt-in **CNF v1.1.8-stream** candidate. Select it under **Runtimes** to use **Diagnostic Play** with detailed frame timing. Frozen CNF v1.1.7-amd + PR #595 remains the default and stable fallback. The streaming candidate uses its own saves and caches.

Open **Diagnostics → Sessions → Timeline** and choose a hitch to inspect nearby resource use. Under **Diagnostics → Live**, **Find sidecar sessions** opens v1.1.8-stream CSV telemetry and completed JSON reports. **Add to history** keeps a local copy of a completed report.

**Recommended** is the fresh-install default for frozen CNF v1.1.7-amd + PR #595. It selects 1440p borderless, Series X full RT, FSR 4.1.2 Quality with 2× FSR frame generation, and the dark-scene exposure fix. To apply it to an existing setup, select **Use Recommended** on Play, or choose **Reset to recommended** and **Save settings** on Graphics.

On upgrade, settings that exactly match a recognized old Balanced default move to Recommended. Other supported choices retain their effective values. An older named preset whose stored values differ from its current definition appears as Custom.

The registry also retains VIctory-xmem Hardware RT. Live candidate validation remains on the runtime integration checklist.

## Install on CachyOS or Arch

Run from the launcher repository. Makepkg installs missing declared dependencies through pacman when requested.

```bash
cd ~/Projects/Coding/VI-Launcher/packaging/arch
BUILDDIR="$HOME/.cache/vi-launcher-build" makepkg -si
VI_LAUNCHER_MOCK=1 vi-launcher
```

To install the built x86_64 package from the repository directory:

```bash
sudo pacman -U ./vi-launcher-0.4.3-1-x86_64.pkg.tar.zst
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
