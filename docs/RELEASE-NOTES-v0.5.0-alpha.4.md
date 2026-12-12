# VI Launcher v0.5.0-alpha.4

**Release:** 2026-12-12 as a **pre-release** Linux alpha. Tagged
`v0.5.0-alpha.4` at `7028dd2`. The published artifacts are the exact bytes
built, attested and retained by release-candidate run `48920986833`. Owner
acceptance passed on those bytes before publication; see
[v0.5.0-alpha.4-owner-acceptance.md](v0.5.0-alpha.4-owner-acceptance.md).

This is a small maintenance release on top of `v0.5.0-alpha.3`. It closes
backend gaps found in the v0.7 runtime lifecycle audit and fixes one launch bug
found while regression-testing them. It has no new features, no data migration
and no descriptor or UI changes. The launcher is still **import-first**:
managed runtime installation, mod management and launcher self-update are not
included.

## Download

| Artifact | Link |
| --- | --- |
| Portable AppImage | [vi-launcher-0.5.0-alpha.4-x86_64.AppImage](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.4/vi-launcher-0.5.0-alpha.4-x86_64.AppImage) |
| Arch package | [vi-launcher-0.5.0_alpha.4-1-x86_64.pkg.tar.zst](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.4/vi-launcher-0.5.0_alpha.4-1-x86_64.pkg.tar.zst) |
| Source tarball | [vi-launcher-0.5.0_alpha.4.tar.gz](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.4/vi-launcher-0.5.0_alpha.4.tar.gz) |
| Checksums | [SHA256SUMS](https://github.com/Benflex1/VI-Launcher/releases/download/v0.5.0-alpha.4/SHA256SUMS) |

The artifacts are unsigned. Use the GitHub build-provenance attestations and
SHA-256 to check them:

```bash
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify vi-launcher-0.5.0-alpha.4-x86_64.AppImage --repo Benflex1/VI-Launcher
```

These are the exact attested bytes from the release-candidate run. Locally
rebuilt files are not equivalent and are not published.

## Security fixes

- **The backend enforces the managed-lifecycle gate.** In alpha.3 the managed
  runtime download, activation and rollback commands were hidden only by the
  user interface. A direct call from the webview still reached them. They are
  now refused by the backend while managed installation is disabled. It is
  disabled in this release.
- **A ready marker cannot bypass integrity checks.** A runtime folder that held
  an `install-ready.json` marker could launch through the native path. That
  path skipped the reviewed wrapper, the executable pin and acceptance. The
  native path is now used only when the managed lifecycle permits it, which it
  never does in this release, so every launch goes through the reviewed
  wrapper checks.
- **Managed-store manifests are validated.** Manifests in the managed runtime
  store now follow the same path and environment rules as user descriptors.
  Manifests with traversal, absolute save paths or reserved variables such as
  `LD_PRELOAD` are skipped.
- **Managed-store operations hold the operation lease.** They can no longer
  overlap a running session or another runtime operation.

## Fixed

- **Accepted builds launch again.** An accepted build passed the launch checks
  but was then refused with "Runtime executable changed during preflight".
  This applied to user-supplied runtimes and to accepted updates of reviewed
  runtimes. The final re-hash before launch now accepts the reviewed build or
  the exact accepted build. A missing or replaced executable is still refused.

## Verification performed

- `npm run check` passes:
  - version consistency and the frontend build;
  - 58 Vitest tests;
  - `cargo fmt --check` and Clippy `-D warnings`;
  - 238 Rust tests passed, 8 ignored;
  - the synthetic packaged smoke test.
- New regression tests:
  - the backend gate refuses managed download, activation and rollback;
  - a ready native install is ignored unless the lifecycle permits it;
  - managed manifests follow the user-descriptor rules.
- New end-to-end test with disposable state:
  1. A synthetic runtime is imported into a fresh launcher and a ready marker is
     planted in its folder.
  2. Before acceptance, the launch is refused.
  3. After acceptance, it launches through its wrapper and the session finishes.
  4. After the executable is replaced, the launch is refused.
- The candidate workflow builds the AppImage, Arch package and source tarball.
  It attests them, downloads them again and verifies their checksums and
  provenance.

## Owner acceptance

Passed on the CI-built AppImage with real runtimes, in an environment isolated
from production data and saves:

- [x] `gh attestation verify` and `SHA256SUMS` on all candidate artifacts.
- [x] alpha.3 launcher data opens unchanged (28 files, identical hashes).
- [x] Reviewed runtime Play/Stop (CNF v1.2.3-amd).
- [x] A build accepted under alpha.3 (CNF v1.3.1, user descriptor) launches
      without being accepted again.
- [x] A fresh import (CNF v1.3.0) is refused before acceptance and launches
      after it.
- [x] Locks are held during play and released after Stop; no processes or
      scopes remain; production data and saves are unchanged.

Known issue (predates this release): Proton discovery does not search
`<steam>/compatibilitytools.d` or `/usr/share/steam/compatibilitytools.d`.
If the launcher reports "No Proton installation found" although GE-Proton
or `proton-cachyos` is installed, set `"proton"` in `host.json`.

## Upgrade notes

- alpha.3 data opens unchanged. The dataset is the same and no migration runs.
- Downgrading to alpha.3 is supported for the same reason.
- Managed runtime installation, mod management and launcher self-update remain
  unavailable.
