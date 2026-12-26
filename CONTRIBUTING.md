# Contributing to Pierhead

Thanks for helping improve Pierhead. This is an independent, import-first
Linux launcher; contributions of code, documentation, testing and runtime
reports are all useful.

## Ways to help

- **Test the launcher** on your distribution, desktop session and GPU. Report
  reproducible problems with the bug template.
- **Report a runtime layout** with the runtime support template. Do not attach
  runtime binaries, game files, shaders or unredacted logs.
- **Improve docs** for installation, troubleshooting, accessibility or unusual
  desktop setups.
- **Translate the launcher** into your language. It is one file and needs no code:
  [docs/TRANSLATING.md](docs/TRANSLATING.md).
- **Contribute code** for focused fixes and features that fit the current
  [roadmap](ROADMAP.md).
- **Review** import, save, packaging and privacy changes. Independent review is
  valuable even if you do not write code.

Questions and early ideas are welcome in
[GitHub Discussions](https://github.com/Benflex1/VI-Launcher/discussions).

## Ground rules

- Pierhead is an independent launcher. Do not commit runtime binaries,
  game files, shader caches or anything that redistributes another project's
  content.
- Runtime descriptors are metadata only: launch recipes, option schemas,
  telemetry parser IDs, save layouts and integrity pins for files a user
  already installed.
- Do not claim compatibility, performance or support that has not been
  verified. Keep “Import-only” gating honest.
- Never add an asset without recording its origin and license in
  [`docs/ASSETS.md`](docs/ASSETS.md).
- Keep the standard execution path usable without Bubblewrap, systemd, Wayland
  or a particular GPU vendor.
- Be respectful. Do not request or share game files, keys, SDK files or
  pirated content.

Security issues should be reported privately as described in
[SECURITY.md](SECURITY.md), not in a public issue.

## Development setup

Prerequisites:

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

Clone and run in mock mode:

```bash
git clone https://github.com/Benflex1/VI-Launcher.git
cd VI-Launcher
npm ci
VI_LAUNCHER_MOCK=1 npm run tauri dev
```

Mock mode uses `${XDG_DATA_HOME:-~/.local/share}/vi-launcher-mock` and does not
touch a real runtime installation.

## Commit messages

Commits are attributed to the people who wrote them and carry no AI co-author
trailer: no `Co-authored-by: CommandCodeBot <noreply@commandcode.ai>` and no
equivalent credit for another assistant. DCO-style trailers such as
`Signed-off-by` remain fine.

Enable the local guard in your clone:

```bash
git config core.hooksPath .githooks
```

CI runs `scripts/check-commit-messages.sh` over the full history and fails on
the unwanted trailer. `npm run check` does not cover it, so run the script
directly after rewriting local commits.

## Checks

Run everything CI runs with:

```bash
npm run check
```

That covers version consistency, the collected texts, the frontend build and Vitest suite,
`cargo fmt --check`, Clippy with warnings denied, the Rust test suite and the
synthetic runtime smoke test. Individual commands:

```bash
npm run build
npm run test
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo run --locked --manifest-path src-tauri/Cargo.toml -- --mock-smoke
npm run test:layout
npm run test:layout -- --made-up    # in a language with longer words
npm run texts                       # after you changed a text
npm audit --audit-level=high
cargo audit --file src-tauri/Cargo.lock
```

Frontend tests mock the Tauri IPC boundary. See
[docs/FRONTEND-TESTING.md](docs/FRONTEND-TESTING.md) for what is covered and
what still requires a packaged GUI run. Release provenance, action pinning and
dependency scanning are described in
[docs/RELEASE-SECURITY.md](docs/RELEASE-SECURITY.md).

Tests marked `#[ignore]` require real runtime installations, a desktop session
or Bubblewrap. Before a release, run the short end-to-end session in
[docs/TESTING-GUIDE.md](docs/TESTING-GUIDE.md), and measure the speed targets of
the [product spec](docs/V1-PRODUCT-SPEC.md#7-speed) with the release build:

```bash
npm run speed -- --check path/to/pierhead   # needs Xvfb, dbus-daemon, PyGObject
```

It takes about a minute, opens no window and does not touch your launcher data.
Run it on an otherwise idle computer.

## Good first contributions

- Reproduce an issue on a different distribution or desktop session.
- Improve one troubleshooting entry with a confirmed fix.
- Add a runtime support report with a reproducible layout description.
- Fix a small documentation inconsistency or broken link.
- Add a focused regression test for a confirmed launcher bug.

If you are unsure where to start, browse
[good first issues](https://github.com/Benflex1/VI-Launcher/labels/good%20first%20issue),
open a discussion, or comment on an issue with the setup you can test.

## Runtime descriptors

Read the [runtime integration checklist](docs/RUNTIME-INTEGRATION.md) before
proposing a new or updated descriptor. A descriptor must describe a runtime the
user installs themselves; it must not include or fetch restricted files.
Integrity pins and compatibility statements need evidence from a reviewed
layout.

## Pull requests

- Keep changes focused. Avoid unrelated refactors, redesigns or compatibility
  experiments in a bug-fix PR.
- Explain the user-facing problem and the verification you performed.
- Add or update tests for behavior changes. Include the exact commands you ran.
- UI changes should include screenshots at relevant window sizes and must keep
  every navigation item visible and clickable.
- Update documentation when behavior, installation or limitations change.
- Do not tag or publish releases; releases are owner-managed.
- Prefer deleting complexity to adding another abstraction. Defaults and
  automatic behaviour beat new settings and confirmations; keep real
  protections (save safety, code consent, archive safety, sandbox isolation).
- Contributions are accepted under the Mozilla Public License 2.0. By
  submitting a change you agree that it may be distributed under that license.

## License

Pierhead is licensed under the [Mozilla Public License 2.0](LICENSE). Project
artwork and icons are released under the same license; see
[`docs/ASSETS.md`](docs/ASSETS.md) and
[`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).
