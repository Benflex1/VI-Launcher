# VI Launcher v0.5.0-alpha.4

**Status:** security maintenance **release candidate**. It is not tagged or
published. Publication, the tag and the merge need owner approval. Candidate
artifacts are built, attested and retained by the release-candidate workflow.
The owner acceptance checklist below is still open.

This is a small maintenance release on top of `v0.5.0-alpha.3`. It closes
backend gaps found in the v0.7 runtime lifecycle audit and fixes one launch bug
found while regression-testing them. It has no new features, no data migration
and no descriptor or UI changes. The launcher is still **import-first**:
managed runtime installation, mod management and launcher self-update are not
included.

## Download

The candidate artifacts are retained by the release-candidate workflow run
recorded in the pull request. After publication they will be on the
[v0.5.0-alpha.4 pre-release](https://github.com/Benflex1/VI-Launcher/releases/tag/v0.5.0-alpha.4):

| Artifact | File |
| --- | --- |
| Portable AppImage | `vi-launcher-0.5.0-alpha.4-x86_64.AppImage` |
| Arch package | `vi-launcher-0.5.0_alpha.4-1-x86_64.pkg.tar.zst` |
| Source tarball | `vi-launcher-0.5.0_alpha.4.tar.gz` |
| Checksums | `SHA256SUMS` |

The artifacts are unsigned. Use the GitHub build-provenance attestations and
SHA-256 to check them:

```bash
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify vi-launcher-0.5.0-alpha.4-x86_64.AppImage --repo Benflex1/VI-Launcher
```

Publish the exact attested bytes from the approved workflow run. Do not publish
locally rebuilt files in their place.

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

## Owner acceptance (open)

- [ ] Real imported runtime Play/Stop on the candidate AppImage.
- [ ] A previously accepted build launches without being accepted again.
- [ ] alpha.3 launcher data opens unchanged on a disposable copy.
- [ ] `gh attestation verify` on the downloaded candidate artifacts.

## Upgrade notes

- alpha.3 data opens unchanged. The dataset is the same and no migration runs.
- Downgrading to alpha.3 is supported for the same reason.
- Managed runtime installation, mod management and launcher self-update remain
  unavailable.
