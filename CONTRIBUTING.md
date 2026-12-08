# Contributing

Thanks for helping improve VI Launcher.

## Ground rules

- VI Launcher is an independent launcher. Do not commit runtime binaries,
  game files, shader caches or anything else that would redistribute another
  project's content.
- Runtime descriptors are metadata only: launch recipes, option schemas,
  telemetry parser IDs, save layouts and integrity pins for files a user
  already installed.
- Never add an asset without recording its origin and license in
  [`docs/ASSETS.md`](docs/ASSETS.md).
- Keep the standard execution path usable without Bubblewrap, systemd,
  Wayland or a particular GPU vendor.

## Prerequisites

- Linux x86_64 (Windows is architecturally planned but not supported yet)
- Rust 1.98.1 (pinned by `rust-toolchain.toml`)
- Node.js 22.12 or newer and npm
- Tauri system dependencies: WebKitGTK 4.1 and GTK 3 development packages,
  `libayatana-appindicator3`, `librsvg`, OpenSSL and `pkg-config`

On Debian/Ubuntu:

```bash
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev \
  libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev
```

On Arch:

```bash
sudo pacman -S --needed base-devel webkit2gtk-4.1 gtk3 \
  libayatana-appindicator librsvg openssl
```

## Development

```bash
npm ci
VI_LAUNCHER_MOCK=1 npm run tauri dev
```

Mock mode uses `${XDG_DATA_HOME:-~/.local/share}/vi-launcher-mock` and never
touches a real runtime installation.

## Checks

Run everything CI runs with:

```bash
npm run check
```

That covers version consistency, the frontend build, `cargo fmt --check`,
Clippy with warnings denied, the Rust test suite and the synthetic runtime
smoke test. Individual commands:

```bash
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo run --locked --manifest-path src-tauri/Cargo.toml -- --mock-smoke
```

Tests marked `#[ignore]` require real runtime installations, a desktop session
or Bubblewrap and are run manually in a reserved test window.

## Versions and releases

`package.json` is the single source of version truth. Do not edit versions by
hand:

```bash
npm run version:check
npm run version:set -- 0.5.0-alpha.1
```

The script updates `package-lock.json`, `Cargo.toml`, `Cargo.lock`,
`tauri.conf.json`, `PKGBUILD` and `.SRCINFO`. Arch package versions cannot
contain a hyphen, so `0.5.0-alpha.1` is stored there as `0.5.0_alpha.1`.

Release notes live in [`CHANGELOG.md`](CHANGELOG.md). Nothing is published
without the owner's approval.

## License

Contributions are accepted under the Mozilla Public License 2.0. By submitting a
change you agree that it may be distributed under that license. The license
choice is pending owner approval before publication.
