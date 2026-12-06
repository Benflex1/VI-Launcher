# VI Launcher

A Linux desktop launcher for the audited CNF and VIctory-xmem wrappers installed under `~/Games`. Built with Tauri 2, Rust, React, TypeScript, Tailwind CSS, shadcn/ui and Lucide.

## Install

Install Node.js 22.12 or newer, npm, Rustup and the native Tauri build dependencies. For Arch Linux, install `base-devel`, `webkit2gtk-4.1`, `gtk3`, `libayatana-appindicator`, `librsvg` and `openssl`. For Debian or Ubuntu, install `build-essential`, `pkg-config`, `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev` and `libssl-dev`. Use a distribution release that provides WebKitGTK 4.1. Rustup reads the pinned Rust toolchain from the repository.

```bash
cd ~/Projects/Coding/VI-Launcher
npm ci
npm run tauri build
```

The build produces Debian and RPM bundles in `src-tauri/target/release/bundle/`. On Arch or another unlisted distribution, use `npm run tauri build -- --no-bundle` and run `src-tauri/target/release/vi-launcher`.

Real Play also needs the existing audited runtime layout, game installation, Proton build, Wayland and PulseAudio-compatible sockets, systemd user services, Bubblewrap, the render node and ntsync device expected by the wrappers. The launcher reports its read-only preflight findings in Play and Runtimes. Upstream checks also need `curl`.

## Development

Exact development launch command on this workstation, using only the synthetic runtime:

```bash
cd ~/Projects/Coding/VI-Launcher && VI_LAUNCHER_MOCK=1 npm run tauri dev
```

Run `npm ci` once first. Mock mode uses an isolated app-data directory, a fixture save profile and a synthetic child process. The Play and Stop buttons, settings, log stream, counters and backup workflow use the same Rust commands and storage code as the real launcher.

```bash
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo clippy --locked --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo run --locked --manifest-path src-tauri/Cargo.toml -- --mock-smoke
```

The smoke test drives process startup, rejects duplicate launches, checks live output and frame samples, stops the worker and reopens its persisted history. It runs without a display and uses a temporary app directory.

## Current integration

| Area | Available |
| --- | --- |
| Play and graphics | Verified launcher selection, validated graphics presets and advanced settings, Play/Stop, cache presence, session history and host checks |
| Runtimes | Multiple pinned CNF and VIctory-xmem builds, actual and expected executable hashes, provenance and cache compatibility |
| Updates | GitHub commit/release metadata, source-only download by commit into private storage, archive hash, private build workspaces, static candidate inspection and selection rollback. Compilation and approval remain manual. |
| Saves | Profile inventory, private backups, profile-bound restore with explicit confirmation and a pre-restore snapshot |
| Diagnostics | Live log filtering, published present metrics when available, cgroup memory, device VRAM/GTT, session comparison and sanitized reports for failed or completed sessions |
| Benchmarks and recordings | Read-only import and comparison of existing Victory Bench results, a supported CNF recording workflow, recording/capture inventories and the dedicated VIctory SQTT trigger |

Stage is discovered but disabled because its existing wrapper shares Final saves. Real-game integration was reviewed statically. Development verification uses synthetic gameplay. Benchmark execution, automated upstream compilation and attaching raw runtime crash dumps remain outside the launcher.

See [Architecture](docs/ARCHITECTURE.md) for adapter onboarding, state locations and the runtime trust boundary. The original hero artwork was generated for this project.
