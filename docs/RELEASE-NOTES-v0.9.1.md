# VI Launcher v0.9.1

**Release:** 2026-12-16, a regular Linux release on top of
[v0.9.0](RELEASE-NOTES-v0.9.0.md). Tagged `v0.9.1` on `master`
(`0146ee0`). The published artifacts are the exact bytes built, attested and
retained by release workflow run
[`49900918278`](https://github.com/Benflex1/VI-Launcher/actions/runs/49900918278).

v0.9.1 follows the community runtimes as they move: projects that are no
longer available are dropped, LarpCity comes from its own forge, VIctory
Bogdy joins, and VODKA and LarpCity can be built from source on your own
computer instead of downloaded.

## Highlights

- **Build from source (VODKA and LarpCity).** The launcher fetches the
  source of the newest release, runs the project's own build script and
  installs the result, so nothing comes from the release package.
  LarpCity's NVIDIA DLSS and AMD FSR libraries come from NVIDIA and AMD,
  checked against pinned SHA-256 digests. A build can be cancelled, Update
  builds again, and **Remove build files** frees the checkout. It needs
  Rust (rustup), clang, lld, llvm, cargo-xwin and directx-shader-compiler.
- **VIctory Bogdy** for AMD Radeon cards, installed from GTAHub and checked
  against the SHA-256 the project publishes, with its graphics settings. It
  no longer crashes seconds after start on AMD cards.
- **LarpCity from git.larpcity.xyz.** larp-amd, MiniXS and VIctory-xmem are
  no longer offered: their projects are no longer available.
- **Bring your saves along.** **Add latest saves** works for installed
  runtimes, and **Use these saves anyway** loads your saves even when the
  runtime already has newer ones of its own (after a warning; a backup is
  taken first).
- **Delete** removes an installed runtime with its saves, settings, Proton
  prefix and caches. Backups of its saves stay on the Saves page.
- **Graphics settings for VODKA.**

The full list is in the [changelog](../CHANGELOG.md#091---2026-12-16).

## Upgrading

No data migration: v0.9.0 data (dataset 5) is used as is. At start, the
generated launch files of installed runtimes are brought up to date when
their executable and wrapper are still the ones you trusted. Installs of
larp-amd, MiniXS or VIctory-xmem keep working but get no updates; **Delete**
removes them.

## Acceptance

The automated suite (`npm run check`: 111 Vitest and 416 Rust tests,
Clippy, formatting and the synthetic smoke test) passes. The features were
used by the owner during development on CachyOS with an AMD Radeon RX 7900
XTX. No separate end-to-end session was run for this release, and a real
source build has not yet been run: the build path is covered by tests with
stand-in projects.

## Release checks

- `sha256sum --check --strict SHA256SUMS` and `gh attestation verify` passed for
  all three artifacts (tag `v0.9.1`, commit `0146ee0`, `release.yml`). The
  source tarball matches the pinned Arch checksum.
- The AppImage passed `--mock-smoke` from a clean HOME.
- The published assets, downloaded again, match `SHA256SUMS`.

## Known limitations

**Arch package: install `libayatana-appindicator`.** The launcher exits at
start without it ([#16](https://github.com/Benflex1/VI-Launcher/issues/16)).

- Building from source does not install its toolchain and runs the
  project's scripts without a sandbox. LarpCity is built from the Linux
  branch its release notes name; DLSS and FSR are pinned to one version
  each, so a new version upstream needs a launcher update.
- Installed runtimes need `umu-run` and a Proton install. A new upstream
  package layout can break an install until the launcher is updated.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Linux x86_64 only.
