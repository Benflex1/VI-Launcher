# Runtime lifecycle design (v0.7, C01–C05)

Status: **C01 foundation implemented on `feat/runtime-lifecycle`; C02–C05 are
proposals awaiting the architecture coordination checkpoint.** Baseline:
published `v0.5.0-alpha.3` (`a546478`). Updated 2026-12-12.

This document records the audit of the existing lifecycle code against ROADMAP
C01–C05, the architecture decisions taken for v0.7 and the proposed execution
plan. The interfaces shared with v0.8 mod management are specified separately
in [RUNTIME-MOD-CONTRACT.md](RUNTIME-MOD-CONTRACT.md).

Every section separates the **existing** behaviour (what `v0.5.0-alpha.3`
ships) from the **implemented in C01** behaviour (this branch) and the
**proposed** behaviour (not built yet).

## 1. Audit against C01–C05

Legend: ✅ reusable as-is · 🟡 reusable with changes · 🔴 missing or unsafe.

### 1.1 Runtime descriptors and compatibility contracts (C01)

| Area | State | Finding |
| --- | --- | --- |
| Descriptor schema (`adapters::Adapter`, manifest v1/v2) | ✅ | Strict (`deny_unknown_fields`), versioned, normalised v1 → v2 defaults, cannot declare its own trust. Ten reviewed JSON descriptors, five registered. |
| User descriptor validation (`validate_user_descriptor`) | ✅ | Rejects unsafe relative paths, reserved environment variables and missing presets. |
| Trust assignment (`registry::Trust`) | 🟡 | Official / Legacy / User assigned by origin. There was no single place that said "reviewed metadata" versus "user import" versus "managed", and no way for other code to ask what a descriptor *declares*. **C01 adds `ContractSource` and `RuntimeCapabilities`.** |
| Capabilities | 🟡 | `requires` lists host capabilities; recording, capture, tasks and telemetry were implied by optional fields and only visible through `RuntimeView`, which mixes declarations with host and file checks. **C01 adds declared capabilities.** |
| Protected files | 🔴 | Integrity-checked paths existed only implicitly in `paths()`, `descriptor_paths()` and the launch checks. Nothing distinguished reviewed files from mutable state. **C01 adds `PathPolicy`.** |
| Launch profiles (`runtime_profile.rs`) | ✅ | Unknown profile IDs fail closed. |
| Supported layouts (`layout.rs`) | ✅ | Filename-only detection, nearest root, never grants trust. |

### 1.2 Installation identity and version coexistence (C01/C03)

| Area | State | Finding |
| --- | --- | --- |
| Registry model | 🟡 | Several installations per runtime coexist; one is active. Identity is the tuple *(runtime ID, root path)*, compared ad hoc. **C01 derives a stable `InstallationId` from it without persisting anything.** |
| Two active-version stores | 🔴 | `registry.json` (`active: runtime → root`) and `active-versions.json` (`active/previous: runtime → version`) both describe activation. `lifecycle_activate` writes both, `lifecycle_rollback` writes the pointer file and only best-effort selects in the registry. They can disagree. C02 must make the registry the single source of truth. |
| Per-installation state | 🔴 | Graphics settings (`preferences.settings`), executable acceptance (`registry.accepted`) and save backups (`backups/<profile>`) are keyed by runtime ID or profile name, so two installations of the same runtime share them. C03 must re-key them by installation. |
| Managed discovery | 🔴→✅ | `Registry::discover` loaded `<data>/runtimes/<id>/<version>/manifest.json` **without** the user-descriptor path/environment checks. **Fixed in C01.** |

### 1.3 Discovery, import and registry management

| Area | State | Finding |
| --- | --- | --- |
| Import (`Engine::import_runtime`, `import_supported_layout`) | ✅ | Write-ahead `import_journal.rs`, rollback on failure, never executes or upgrades trust. Reuse unchanged. |
| Legacy data importer (`importer.rs`) | ✅ | One-shot, marker-guarded. |
| Forget (`Registry::forget`) | ✅ | Removes selection and acceptance only; never deletes files. |

### 1.4 Upstream metadata and asset verification (C02)

| Area | State | Finding |
| --- | --- | --- |
| Release listing (`lifecycle::fetch_releases`, `parse_github_releases`) | 🟡 | Fixed API host, bounded response, pure parser with tests. URLs come from the API response; `validate_download_source` re-checks them against the descriptor's repository. |
| Download source validation | ✅ | Exact `https://github.com/<repo>/releases/download/<tag>/<file>` shape, checksum must belong to the same release and asset. |
| Checksum parsing (`fetch_checksum`) | 🔴 | Takes the first hex token of at least 32 characters, regardless of the file name in a multi-line `SHA256SUMS`, and does not require 64 characters. A multi-asset checksum file can verify the wrong entry. |
| Launcher pin (`Provenance::LauncherPinned`) | 🔴 | `lifecycle_download` passes the adapter's **executable** hash as the expected **archive** digest. They never match, so the "pinned" class is unreachable. C02 needs a separate reviewed archive digest. |
| Authorization | 🔴 | The bundled `upstream` URLs are third-party projects. Nothing records that the launcher is authorized to download and install their artifacts. This is a product/legal precondition, not a code task (see §6). |
| Server-side gate | 🔴→✅ | `lifecycle_download` was registered and callable by the webview for any runtime with an `upstream` URL. The UI hid the button only because `nativeInstall` was never serialized. **C01 enforces the gate in Rust.** |

### 1.5 Archive extraction and staging (C02)

| Area | State | Finding |
| --- | --- | --- |
| Entry validation (`validate_entry_path`, `safe_extract_*`) | ✅ | Rejects absolute paths, traversal, links and special files; bounded entry count, per-file and total size; detects lying sizes. Reuse. |
| Duplicate entries | 🟡 | A later duplicate silently overwrites an earlier one. Should be rejected for reviewed contracts. |
| Staging directory | 🔴 | Every install starts with `remove_dir_all(<data>/runtimes/.stage)`, so two installs destroy each other's staging, and a crash leaves `.stage` until the next install. No startup sweep, no journal. |
| Disk space | 🔴 | No pre-flight free-space check against the declared extracted size. |
| Cancellation | 🔴 | Not supported. |
| Commit | 🟡 | `rename` into `<id>/<version>` after an `exists()` check (TOCTOU). Should use `renameat2(RENAME_NOREPLACE)` like the save migration commit. |
| Managed manifest | 🔴 | `install_upstream_archive` writes no `manifest.json`, and `install_archive` leaves `adapter.json`, so the registry never discovers either; `lifecycle_activate` then fails with "not registered". The managed pipeline is not functional end to end. |
| Locking | 🔴→🟡 | Lifecycle commands checked only `state.active`. **C01 makes download, activate, rollback and remove hold the operation lease** (`Engine::exclusive`). |

### 1.6 Activation, repair, rollback and removal (C02/C03)

| Area | State | Finding |
| --- | --- | --- |
| Candidate approval (`Engine::approve`) | ✅ | Requires exact executable hash, reviewed commit and report, verified launcher and cache. Developer tooling only. |
| `rollback_runtime` (selection rollback) | ✅ | Re-verifies the previous installation. |
| `ActivePointers::activate/rollback` | 🟡 | One-step history only; rollback swaps active/previous. |
| Repair | 🔴 | Not implemented. Needs a per-installation file manifest (path, size, SHA-256) to verify and re-stage. |
| Removal (`ManagedStore::remove_version`) | 🟡 | Refuses the active version and paths outside the store; deletes with `remove_dir_all` directly instead of the rename-to-trash pattern used for backups; reports disk usage. External roots are never deleted. |
| Native launch (`session::prepared_native_command`) | 🔴→✅ | A folder containing `install-ready.json` plus a descriptor with `nativeInstall` launched the declared entry point **before** `launch_issue` (hash pins, acceptance) and execution-capability checks. **C01 makes the native path require the lifecycle policy; under the current policy the reviewed-wrapper checks always apply.** |

### 1.7 Settings and save isolation (C03)

| Area | State | Finding |
| --- | --- | --- |
| Save backup/restore (`storage.rs`) | ✅ | Integrity digests, atomic `RENAME_EXCHANGE`, pre-restore snapshot, tamper rejection. Reuse. |
| Profile isolation between runtimes | ✅ | Reviewed descriptors use distinct `profile`, `savePath` and `cacheRoot` (tested). |
| Isolation between installations of one runtime | 🔴 | Backups are keyed by profile name, settings and acceptance by runtime ID. See 1.2. |
| Save migration (`migration.rs`) | ✅ | Additive only, no-replace commit. |

### 1.8 Persistent schema evolution

| Area | State | Finding |
| --- | --- | --- |
| `data_migration.rs` | ✅ | Dataset marker, journal, byte-for-byte backups, newer-schema rejection, unknown-field preservation. New lifecycle documents must join `DOCUMENTS`. |
| `active-versions.json` | 🟡 | Versioned (2) but redundant with `registry.json` (see 1.2). |
| Managed store files (`install-provenance.json`, `install-ready.json`) | 🔴 | Unversioned, written inside the installation tree, and `install-ready.json` is read back as launch input (entry point and directories), so a modified marker redirects the native entry point. C02 must move launcher records out of the runtime tree or verify them. |

### 1.9 Incomplete or disabled functionality

- `lifecycle_*` commands and `ManagedStore`: present, reachable from the
  webview, not functional end to end (1.5) and, before C01, not gated
  server-side.
- `native.rs`: asset selection and preparation are tested; no bundled
  descriptor declares `nativeInstall`.
- The frontend read `runtime.nativeInstall`, which the backend never sent.
- Developer-only research/build/approve pipeline (`research.rs`,
  `builder.rs`): gated by development mode, out of scope for v0.7 users.

## 2. Architecture decisions

**D1. Derive before persisting.** C01 adds no persisted fields and no schema
change. Installation identity, contract source, capabilities, protected paths
and lifecycle eligibility are derived from descriptors and the registry on every
start. `v0.5.0-alpha.3` data loads unchanged and is never rewritten by C01.

**D2. One stable installation identifier.** `InstallationId` =
`<runtime-id>.<first 16 hex of SHA-256(domain ‖ runtime-id ‖ origin ‖ root)>`.
Runtime IDs cannot contain `.`, so the runtime ID is always recoverable. It is
golden-tested so it cannot drift. Every new per-installation document (C03
settings, M03 mod profiles) keys by it. Moving a root changes the identifier;
C03 adds a persisted re-association record rather than changing the derivation.

**D3. Contract source is assigned, never declared.** `ContractSource` =
Reviewed (bundled) / Imported (legacy) / UserSupplied / Managed. Anything under
the managed store is `Managed`, whatever its manifest says, until C02 proves a
reviewed contract for it.

**D4. Protected by default, deny unclaimed.** `PathPolicy` classifies every
runtime-relative path as `Protected` (a verified file, inside a verified tree, or
a directory that contains one), `State` (save, cache, telemetry, capture,
native persistent directories) or `Unclaimed`. Neither lifecycle repair nor mod
deployment may write to `Protected`; writing to `Unclaimed` requires an explicit,
reviewed allowlist in a future contract. Reviewed descriptors are tested to have
no state/protected overlap; overlaps in user descriptors are reported in the
contract instead of being rejected, so existing imports keep loading.

**D5. Compiled-in lifecycle policy.** `LifecyclePolicy::CURRENT.managed_install`
is `false`. It is a compile-time constant, not a preference, so no descriptor,
setting or webview message can enable managed installation. With the policy
enabled, eligibility still requires `ContractSource::Reviewed` and a reviewed
`nativeInstall` contract. Download, activate and rollback of managed versions,
and the native launch path, all go through this single gate.

**D6. Registry is the single activation authority (proposed, C02).**
`active-versions.json` becomes a read-only legacy input folded into
`registry.json` by a data migration; rollback history moves into the registry
keyed by installation ID.

**D7. Launcher records live outside runtime trees (proposed, C02).**
Provenance, file manifests and readiness move to
`<data>/installations/<installation-id>.json`. Nothing inside a managed version
directory is trusted as launch input.

**D8. Mod management builds on, and never bypasses, these contracts.** See
[RUNTIME-MOD-CONTRACT.md](RUNTIME-MOD-CONTRACT.md).

## 3. Implemented in C01 (this branch)

| Change | Location | Tests |
| --- | --- | --- |
| `contract` module: `InstallationId`, `ContractSource`, `RuntimeCapabilities`, `ModSupport`, `PathPolicy`/`PathClass`, `LifecyclePolicy`, `ManagedInstall`, `RuntimeContract` | `src-tauri/src/contract.rs` | 11 unit tests, including a golden identifier, malformed IDs, source assignment, protected/state coverage for every reviewed descriptor, ancestor protection, overlap reporting and policy gating. |
| Registry exposes `installation_id()` and `contract_source()`; `InstallationView` carries `installationId` and `source`; `RuntimeSummary` carries `contract` | `registry.rs`, `main.rs::setup_data` | Distinct and restart-stable IDs; the alpha.1 registry fixture loads byte-for-byte unchanged. |
| Managed manifests pass `validate_user_descriptor` | `registry.rs` | Traversal, absolute save path and `LD_PRELOAD` manifests are skipped. |
| Server-side gate for `lifecycle_download`, `lifecycle_activate`, `lifecycle_rollback`; operation lease for these and `lifecycle_remove` | `main.rs` | Every mock and reviewed runtime is refused, even with a native contract added. |
| Native launch requires the lifecycle policy | `session.rs` (`LaunchContext::native_launch`) | A prepared ready marker is ignored unless permitted; the mechanism still works when permitted. |
| Reviewed descriptors also pass the untrusted-descriptor rules and declare no native contract | `adapters.rs` | Regression test over the roster. |
| Frontend reads `contract.managedInstall` (backend decision) instead of the never-sent `nativeInstall` | `src/lib/api.ts`, `src/components/library.tsx` | Import-only stays disabled and shows the backend reason; an eligible contract shows the install button. |

Compatibility: no document, schema or descriptor format changed. `Setup`
gained additive fields (`runtimes[].contract`, `installations[].installationId`,
`installations[].source`); `runtimes[].nativeInstall` was removed from the
TypeScript type because the backend never sent it.

## 4. Proposed design for C02–C05

### C02 — Verified lifecycle operations

Pipeline per operation, each step journaled in
`<data>/lifecycle/pending.json` and replayed or rolled back on start, holding
the operation lease throughout:

1. **Resolve** release and asset server-side from the reviewed descriptor
   (never from the webview), plus a reviewed `installContract` with archive
   digest(s) or a signature/attestation policy.
2. **Pre-flight**: policy gate, free space ≥ declared size × 2 on the data
   filesystem, no active session.
3. **Acquire** into `<data>/lifecycle/downloads/<op-id>.part`, size-bounded and
   cancellable (`curl` child killed on cancel), then rename.
4. **Verify** archive SHA-256 against the reviewed digest; parse checksum files
   by exact file name; refuse `LocallyRecorded` provenance for managed installs.
5. **Stage** into a unique `<data>/runtimes/.stage/<op-id>/` (never a shared
   directory), rejecting duplicate entries, then build a file manifest.
6. **Validate** layout, `PathPolicy` (no conflicts) and executable/wrapper pins
   against the reviewed contract. Execute nothing.
7. **Commit** with `renameat2(RENAME_NOREPLACE)` into
   `<data>/runtimes/<runtime-id>/<version>/`; write
   `<data>/installations/<installation-id>.json` (provenance, manifest, ready).
8. **Activate** via the registry only; previous active kept for rollback.

Repair re-verifies an installation against its manifest and re-stages from the
retained archive or a fresh verified download. Startup sweeps orphaned
`.stage/<op-id>` and `.part` files after journal recovery. Fault-injection hooks
(as in `data_migration.rs` and `import_journal.rs`) cover cancellation,
`ENOSPC` (tmpfs), malformed archives, failed validation and crash at each step.

Prerequisite outside code: an authorized, lawful upstream with stable release
assets and published digests or attestations (§6).

### C03 — Safe version coexistence

- New versioned document `installations.json` (dataset bump coordinated with
  M03, see the shared contract): per-installation records keyed by
  `InstallationId` with label, created/last-used time, acceptance digests and
  graphics settings. Migration copies today's runtime-keyed settings and
  acceptance to every existing installation of that runtime (no loss, no
  sharing afterwards).
- Backups keyed by `(profile, installationId)`; old backups remain listed for
  every installation of the profile and are never rewritten.
- Destructive cleanup (remove version, delete its saves) shows disk usage and
  requires explicit confirmation; saves are never removed with a version.

### C04 — Compatibility catalogue UX

Use `contract.source`, `contract.capabilities` and `contract.managedInstall` to
label Reviewed / Imported / User-supplied / Managed / Import-only /
Unsupported. Show provenance and release notes as data, never as trust badges.
Preserve the existing visual identity; reuse `Row`, `Notice` and the Runtimes
page layout.

### C05 — Adapter authoring and testing

Publish a descriptor reference generated from `Adapter` and `RuntimeContract`,
synthetic fixtures under `src-tauri/fixtures/descriptors/`, and a
`--validate-descriptor <file>` CLI mode that prints the derived contract
(source `UserSupplied`), path conflicts and validation errors without importing.

### Implemented: C02a, C03, C04, C05 (PR #3)

The shared primitives are `archive`, `staging`, `transaction` and `cancel`
([RUNTIME-MOD-CONTRACT.md](RUNTIME-MOD-CONTRACT.md) §6).

| Change | Location | Deviation from the proposal |
| --- | --- | --- |
| Exact checksum parsing: GNU and BSD lines, exact asset name, 64 hex, conflicting entries refused, bare digest only in `<asset>.sha256`; release-wide `SHA256SUMS[.txt]` attached by name | `lifecycle.rs` | — |
| Reviewed archive pins `nativeInstall.archives` (asset name → SHA-256), separate from the executable pin | `native.rs`, `adapters.rs` | — |
| Managed store with transactional install, repair, removal and startup recovery. An archive needs an upstream checksum or a reviewed pin. Launcher records live in `managed-records/`. | `managed.rs` | Records are per release (`managed-records/<runtime>/<release>.json`), not per installation ID. Downloads are deleted after use, and repair downloads the exact recorded asset again. |
| Persistent state of managed installs lives in `runtime-state/<installation-id>/`, outside every generation | `native.rs::prepare_staged` | Added. Without it, a repair would have replaced saves. |
| `installations.json` and registry schema 3: the registry is the only active-installation authority, with rollback history | `installations.rs`, `registry.rs` | Acceptance is **not** copied to every installation (the proposal said it would be). It goes only to the active installation, or later to the single installation whose executable matches. Otherwise it stays unassigned. Backups have at most one owner. |
| Explicit, verified relocation; detached records | `installations.rs`, `registry.rs`, `relocate_installation` | Resolves §6.3: an explicit user action. No marker file is written. |
| Dataset 3 migration with an alpha.3 fixture | `data_migration.rs` | Resolves §6.4: two consecutive datasets (3 here, 4 for mod profiles). |
| `--validate-descriptor` CLI, fixtures and [RUNTIME-DESCRIPTORS.md](RUNTIME-DESCRIPTORS.md) | `descriptor_check.rs` | Prints findings rather than the full derived contract. A test keeps it in agreement with discovery. |
| Compatibility catalogue and missing-installation panel | `src/lib/catalogue.ts`, `library.tsx` | — |

Managed installation remains disabled (`LifecyclePolicy::CURRENT`).

### Upstream distribution contracts (investigated 2026-12-12, nothing enabled)

Only public release metadata and one checksum list were read. No runtime
archive was downloaded.

| Upstream | License | Release assets | Integrity data | Fit for a managed install contract |
| --- | --- | --- | --- | --- |
| `larpcity/larp` | GPL-3.0 | `larp-<tag>-<variant>-FULL.zip` and `-UPDATE.zip` per platform/GPU variant | `SHA256SUMS.txt` per release: uppercase hex for every archive, plus per-variant `larp.exe (<variant>)` executable digests | Technically suitable. The exact list shape is covered by a parser test. The published executable digest could cross-check the extracted executable. |
| `lobomfz/VIctory-xmem` | GPL-3.0 | One rolling `xmemlauncher-latest` tag with a Flatpak bundle | Per-asset `.sha256` | Not suitable. It ships the project's own launcher as a Flatpak, not a runtime archive, and the tag is mutable. It stays import-only. |
| `gamingwithhomie/larp` | Declared by one bundled descriptor | — | — | Not examined further. The reviewed adapters pin local freeze builds. |

GPL-3.0 permits obtaining and redistributing these runtime binaries. Game
content is never involved. That does not by itself settle §6.1.

#### Integrity and authenticity evidence (re-checked 2026-12-12, metadata only)

A checksum published next to an archive, such as `SHA256SUMS.txt`, comes
through the same channel as the archive. It proves the download matches that
list. It does not prove who published either one. For `larpcity/larp`, this
evidence is available, from weakest to strongest:

| Evidence | Present | What it establishes |
| --- | --- | --- |
| Publisher `SHA256SUMS.txt` | Every release | The archive matches the list. Same channel, so it is not authenticity. |
| GitHub asset digest (`digest` in the release API) | Every release | GitHub computed it at upload. For v1.3.1 it matches `SHA256SUMS.txt` for all eight archives. |
| GitHub immutable-release attestation (in-toto `release/v0.2`, signed by GitHub, `gh release verify` / `gh release verify-asset`) | Only some releases. v1.3.1, v1.3.0, v1.2.4, v1.2.3, v1.1.12–v1.1.10 and v1.1.7 are immutable; v1.2.2–v1.2.0 and most of v1.1.x are not | The tag resolves to a fixed commit and the listed assets were published in that release and cannot be replaced. It does not say who built them or from what source. |
| Build provenance (SLSA attestation from a CI workflow) | None | Assets are uploaded by maintainer accounts (`gamingwithhomie`, and `RussianSanta12` for v1.3.1), not by a release workflow. |
| Publisher signature (GPG, Sigstore keyless or minisign) on archives, tags or commits | None | Tags are lightweight. The v1.3.1 commit is unsigned. |

What may be installed, once §6.1 is settled:

- Only stable, immutable `larpcity/larp` releases. Pre-releases, mutable
  releases, rolling tags and `lobomfz/VIctory-xmem` are excluded.
- Only the variant for the host: the Linux/Proton `-FULL.zip`. `-UPDATE.zip`
  is a delta and is never a clean install.
- Only through a bundled descriptor with reviewed pins. A reviewer downloads
  the archive once, checks it with `gh release verify-asset` against the
  release attestation, checks the listed `larp.exe` digest against the
  extracted executable, and records both digests together with the
  attestation result in `authorization.review`.
- The launcher then enforces those pins offline, and the per-contract checks
  `MANAGED_INSTALL_UNAUTHORIZED` and `MANAGED_INSTALL_UNPINNED` refuse
  anything else. It never trusts a checksum list it downloads at install time
  as the authority.

This gives independently reviewed archive pins anchored to GitHub's
immutable-release record. It is not publisher authenticity. A compromised
maintainer account could still publish a new immutable release, so a new
release always needs a new review. Release frequency is high (several
releases a day at times), so a pin-per-release contract means ongoing review
work. That cost belongs in the owner's decision.

What still needs a decision by the owner:

- Licence and distribution terms that authorize the integration, bundled
  components included. Since 2026-12-12 these replace a separate request for
  the upstream's agreement. See the managed installation evaluation below.
- Stable asset naming.
- Reviewed per-release archive pins in a bundled descriptor.
- One real end-to-end verified install and launch.

Until then `LifecyclePolicy::CURRENT.managed_install` stays `false`.

#### Reviewed pin evidence: `larpcity/larp` v1.3.1, Linux/Proton (2026-12-12)

The first pin review. One archive was downloaded into an isolated directory
and nothing from it was executed.

| Check | Result |
| --- | --- |
| Release | `v1.3.1`, stable, `immutable: true`, published 2026-12-11T20:04:54Z |
| `gh release verify v1.3.1 -R larpcity/larp` | Passes. Tag resolves to commit `01a5913403c77f5f86823079791e963f92998daf` |
| Archive `larp-v1.3.1-linux-linux-FULL.zip` (134 542 175 bytes) | `f290cb841ea9287383e3ba559795ff3d44477ae27f0ca99d64f7c9e738be999e`. The local digest, `SHA256SUMS.txt` and GitHub's asset digest agree |
| `gh release verify-asset v1.3.1 larp-v1.3.1-linux-linux-FULL.zip` | Passes: the archive is the one recorded in the immutable release |
| `gh release verify-asset v1.3.1 SHA256SUMS.txt` | Passes |
| Executable `Larp/bin/larp.exe` (20 912 640 bytes) | `d3ca942e2c0905c43d046448eab7c949ab3c6d0372744a6db6a99087bf6b7a55`, equal to the listed `larp.exe (Linux/Proton)` digest |
| Licence | `Larp/LICENSE.txt` is GPL-3.0. 279 files, no game content |

These are the values a bundled `nativeInstall.archives` entry and
`binaryHash` would carry. **They are not committed to a descriptor yet**,
because two prerequisites are still open:

1. **Upstream permission.** `authorization.review` must record the upstream's
   own answer. GPL-3.0 allows redistribution, but the decision in §6.1 asks
   for agreement, or at least no objection, to automated installation by a
   third-party launcher. Asking is the owner's call. Nothing has been sent.
2. **A reviewed launch path.** The Linux bundle starts through upstream's
   `Larp/linux/run.sh` and `setup.sh`, which select Proton and set up their
   own prefix. The launcher's security model only runs reviewed, hash-pinned
   wrappers with the bwrap sandbox. A managed installation needs a reviewed
   wrapper for this layout too. The native entry point alone is not enough,
   and `install-ready.json` never grants it.

Releases arrive several times a day, often as `-rc` pre-releases, which are
excluded. Only stable immutable releases qualify, so each new pin is a new
review like this one.

#### Managed installation evaluation: `larpcity/larp` v1.3.1 (2026-12-12)

The owner changed the authorization rule. Explicit maintainer permission is
no longer a separate requirement where the applicable licences and
distribution terms already authorize the integration. The launcher downloads
official upstream release assets only and never rehosts them. This
evaluation checks the v1.3.1 Linux/Proton archive against that rule and
against the integrity and sandbox gates. **Result: managed installation stays
disabled.** Integrity passes. Authorization and the launch contract do not.

**Integrity: passes.** The pins above were re-verified. The real archive was
run through `ManagedStore` by the ignored test
`managed::tests::real_larp_archive_installs_verifies_repairs_and_removes`
(run with `VI_REAL_ARCHIVE=<path to the zip>`). Results:

| Step | Result |
| --- | --- |
| Wrong archive pin, then wrong executable pin | Both refused. No record and no files left behind |
| Install | 13.1 s, generation 1. The single top-level `Larp/` folder is stripped, giving 279 recorded files. `bin/larp.exe` equals the executable pin |
| Second install of the same version | Refused |
| Verify after damage | Reports `missing bin/D3D12/D3D12Core.dll` and `changed README.txt` |
| Repair | Generation 2, verifies healthy |
| Remove | 249 937 920 bytes freed, no record left |

Rollback between versions and interrupted-transaction recovery are covered by
the synthetic suites (`transaction`, `managed`, `import_journal`). They do not
depend on archive contents.

**Authorization: not passed.** The archive is more than the GPL-3.0 runtime.
Each bundled component was checked against its own terms:

| Component in `Larp/bin/` | Terms | Assessment |
| --- | --- | --- |
| `larp.exe` and the project files | GPL-3.0 (`LICENSE.txt`) | Authorizes obtaining and redistributing the runtime |
| `D3D12/D3D12Core.dll`, `D3D12/d3d12SDKLayers.dll` | DirectX 12 Agility SDK licence. Both files are listed in the SDK's `distributable files.txt`. They are byte-identical to NuGet `Microsoft.Direct3D.D3D12` 1.620.2 | Distributable with an application. The conditions bind the distributor (the upstream), including protective end-user terms the archive does not carry |
| `fsr/amd_fidelityfx_*_dx12.dll` (signed) | AMD FidelityFX SDK licence (MIT-style) | Binary redistribution allowed if the notice is reproduced. The archive has no notice |
| `msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll` | Visual Studio 2022 redistributable terms | Distributable unmodified by a licensed Visual Studio user |
| `dlss/nvngx_dlss.dll`, `nvngx_dlssd.dll`, `nvngx_dlssg.dll` | NVIDIA RTX SDK licence | Distribution is allowed only inside an application, under terms at least as protective, for NVIDIA GPU systems. It must not subject the SDK to open-source licence terms (§3e). Upstream's own `docs/frame-generation.md` says larp "ships none of these third-party files, and their licences do not let us", but the FULL archive contains them |

The upstream's own statement contradicts the archive's contents, and two
notices are missing. So the terms do not clearly authorize automated
installation of this archive as published. The launcher would not be the
distributor, but it would automate acquiring files whose distribution the
upstream itself calls unlicensed. Ways forward, each the owner's call:

- The upstream publishes an archive without the NVIDIA files, or documents
  the licence basis for shipping them. Either one can be checked from the
  release itself.
- A reviewed descriptor excludes `bin/dlss/` at extraction time. Here the
  download would still contain the files, and the installed tree would no
  longer match the published archive.

**Launch contract and sandbox: not passed.** Upstream's Linux entry points do
more than start the runtime. `linux/setup.sh` downloads Windows SDK media from
`download.microsoft.com` and FidelityFX DLLs from `raw.githubusercontent.com`,
and runs `winetricks d3dcompiler_47`. `linux/run.sh` can re-exec into
`nix develop` and launches through `umu-launcher`. None of these are reviewed,
pinned or sandboxed. A managed launch needs a launcher-owned reviewed wrapper
for this layout: hash-pinned, bwrap-sandboxed, with no network fetches at
launch, and taking the installation root explicitly (see the
installation-root finding in Phase 2 acceptance). `install-ready.json` never
grants a native launch while `LifecyclePolicy::CURRENT.managed_install` is
`false`.

## 5. Recommended execution plan

1. **Coordination checkpoint (now).** Agree the shared interfaces in
   [RUNTIME-MOD-CONTRACT.md](RUNTIME-MOD-CONTRACT.md) with the M01 design:
   installation ID derivation, `PathPolicy` semantics, operation lease, the
   dataset-version sequencing and the `ModSupport` extension point.
2. **C02a — lifecycle hardening without enabling installs** (no authorization
   needed): unique staging, journal + startup sweep, no-replace commit, exact
   checksum parsing, separate archive digest, launcher records outside runtime
   trees, registry as single activation authority. All behind the disabled
   policy, fully tested with synthetic archives.
3. **C03 — per-installation state** with one coordinated data migration.
4. **C05 — descriptor validator CLI and fixtures**, which C02b and M01 both
   need for review evidence.
5. **C04 — catalogue UX** on top of the contract fields.
6. **C02b — enable managed install** for one authorized upstream only after the
   authorization question is settled, with injected-failure acceptance and one
   real end-to-end launch. Otherwise ship v0.7 import-first with lifecycle
   features disabled, as the roadmap allows.

## 6. Unresolved questions

1. **Authorization.** Since 2026-12-12 the rule is that the applicable
   licences and distribution terms, including those of bundled components,
   must authorize the integration. Explicit maintainer permission is no
   longer required separately. `larpcity/larp` v1.3.1 does not pass yet
   because of its bundled NVIDIA DLSS files and missing notices (see the
   managed installation evaluation in §4). Until it passes, C02b stays
   disabled.
2. **Integrity anchor.** Will reviewed descriptors pin archive digests per
   release (requires a launcher release per upstream release) or trust an
   upstream signature/attestation policy?
3. **Root moves.** Should a moved external installation keep its identity by an
   explicit user action ("this is the same installation") or by a marker file
   the launcher writes inside the user's runtime tree (which the import-first
   design currently avoids)?
4. **Dataset version sequencing** between C03 `installations.json` and M03
   `mod-profiles.json`: one combined migration or two consecutive ones?
5. **Retention.** Keep the verified archive for offline repair (disk cost) or
   re-download on repair?
