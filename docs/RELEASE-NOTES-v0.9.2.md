# VI Launcher v0.9.2

**Release:** 2026-12-17, a regular Linux release on top of
[v0.9.1](RELEASE-NOTES-v0.9.1.md). Tagged `v0.9.2` on `master`
(`f378776`). The published artifacts are the exact bytes built, attested and
retained by release workflow run
[`49927190026`](https://github.com/Benflex1/VI-Launcher/actions/runs/49927190026).

v0.9.2 keeps the game offline, makes FSR work in VODKA and says when a
runtime package cannot be traced to its published source.

## Highlights

- **Installed runtimes play without network.** The game has its own crash
  reporter, which uploads memory dumps (with a console ID) after a crash.
  The game itself now starts in a private network namespace (bubblewrap),
  so nothing leaves the computer. The one-time setup on first Play keeps the
  network. **Network access** on the Graphics page allows it again for a
  runtime. Without bubblewrap, or where it cannot make a namespace, the
  game keeps the network and the session log says why.
- **FSR in VODKA.** VODKA's package ships no AMD FidelityFX, so FSR
  upscaling and frame generation fell back to the game's blurrier upscaler
  without frame generation. Installs, updates and builds now add AMD
  FidelityFX SDK 2.4.0 from AMD, checked against the pinned SHA-256 digests
  VODKA's own downloader uses. **An installed VODKA gets them when you choose
  Update.**
- **Untraceable packages are flagged.** VIctory Bogdy's package names the
  commit it was built from. The install compares it with the release tag's
  commit, and the Runtimes card says when they differ. The current v2.4.0
  package names commit `d188cf0a`, while its tag is commit `c04aca80`.

The full list is in the [changelog](../CHANGELOG.md#092---2026-12-17).

## Upgrading

No data migration. At the next start, installed runtimes get the new
wrapper and the **Network access** option (blocked); choose Update on
VODKA to add FSR. Install `bubblewrap` if it is missing: the Arch package
lists it as an optional dependency.

## Acceptance

The automated suite (`npm run check`: 112 Vitest and 421 Rust tests,
Clippy, formatting and the synthetic smoke test) passes. On CachyOS,
`umu-run` with GE-Proton started Wine inside the network namespace with no
network, and the nested bubblewrap check passed. No game session was played
for this release.

## Release checks

- `sha256sum --check --strict SHA256SUMS` and `gh attestation verify` passed for
  all three artifacts (tag `v0.9.2`, commit `f378776`, `release.yml`). The
  source tarball matches the pinned Arch checksum.
- The AppImage passed `--mock-smoke` from a clean HOME.
- The published assets, downloaded again, match `SHA256SUMS`.

## Known limitations

**Arch package: install `libayatana-appindicator`.** The launcher exits at
start without it ([#16](https://github.com/Benflex1/VI-Launcher/issues/16)).

- Blocking the network needs bubblewrap with unprivileged user namespaces.
  A first Play before umu-launcher has its runtime keeps the network.
- A package's build info is only compared with its tag; a mismatch is
  reported but does not stop the install.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Linux x86_64 only.
