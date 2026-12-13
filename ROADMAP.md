# VI Launcher — Roadmap to v1.0

Baseline: v0.5.0-alpha.5 (security maintenance, published 12 December 2026; alpha.4 was 12 December 2026; alpha.3 was 12 December 2026; alpha.2 was 10 December 2026; alpha.1 was 9 December 2026). Roadmap updated 13 December 2026.

## Product goal

Make VI Launcher the easiest reliable Linux desktop launcher for supported, independently obtained compatibility runtimes. Users should be able to configure a game directory, select a runtime, apply sensible settings, manage optional mods and launch a supervised vanilla or modded session without needing to understand the underlying implementation.

The launcher manages runtimes and optional user-supplied mods, not runtime internals. Mod management is a core v1.0 requirement, not a public-beta blocker. No game files, proprietary assets or unauthorized runtime artifacts are distributed. Preserve the existing visual identity, privacy-first architecture, save isolation and fail-closed security controls. Linux x86_64 is the v1.0 scope; Windows is a separate post-v1.0 workstream.

## Priorities and tracking

- P0: release blocker for its milestone; P1: planned improvement; P2: optional or deferred.
- A task is complete only with implementation, appropriate tests and recorded acceptance evidence. An existing feature without real-world evidence is not automatically complete.
- Each issue should identify its milestone, acceptance criteria, dependencies and test evidence. Version numbers are targets, not dates or promises.
- The gates below are cumulative. An unsupported runtime or platform must fail clearly and safely; launcher stability does not imply game/runtime stability.

## 0.5.x — Portability and alpha hardening

Goal: eliminate assumptions from the original development environment and make the first external testing round useful.

Status: A02–A07 are implemented with regression tests on branch
`v0.5.x-portability`; the alpha.2 maintainer acceptance run on 2026-12-10
exercised discovery/import, descriptor-declared telemetry, the packaged GUI,
developer-mode visibility, a real alpha.1 data upgrade and malformed/newer
rejection on disposable state. See
[docs/v0.5.x-portability-audit.md](docs/v0.5.x-portability-audit.md),
[docs/DATA-MIGRATION.md](docs/DATA-MIGRATION.md),
[docs/TESTING-GUIDE.md](docs/TESTING-GUIDE.md),
[docs/FRONTEND-TESTING.md](docs/FRONTEND-TESTING.md) and
[docs/RELEASE-SECURITY.md](docs/RELEASE-SECURITY.md) for contracts and remaining
evidence. A01 and A07 are complete: the `v0.5.0-alpha.2` tag ran the release
workflow end to end and the release was published as a pre-release (see the
table). External tester evidence is still pending for A02–A04.

| ID | Priority | Deliverable | Acceptance criteria | Status (2026-12-10) |
| --- | --- | --- | --- | --- |
| A01 | P0 | Correct release metadata | Existing alpha marked as a GitHub pre-release; future alpha/beta/RC tags automatically publish as pre-releases. | **Complete (2026-12-10).** `v0.5.0-alpha.1` was corrected to a pre-release. The `v0.5.0-alpha.2` tag push ran the Release candidate workflow (run 48483383450, all five jobs succeeded) and the release was published as a pre-release with `SHA256SUMS` and the three attested artifacts; the Release metadata workflow ran on `published` (run 48485153354) and confirmed `prerelease=true` without needing to correct it. Publication itself stays a manual, owner-approved step: the workflows validate and classify but never create a release. |
| A02 | P0 | Audit and isolate developer-specific layouts | Inventory hardcoded paths in adapters, sidecar, research, builder and session code; generic paths come from settings/descriptors or discovery. Exact reviewed legacy adapter paths may remain scoped to those layouts; internal workflows are hidden or isolated. No unrelated machine-specific defaults are needed for a fresh installation. | Implemented with tests: process, capture, telemetry and research paths are descriptor-driven or development-only. Maintainer evidence: packaged alpha.2 found a CNF installation under a different parent chain, parsed a telemetry sidecar from the descriptor-declared `telemetryRoot`, and kept upstream browsing while hiding the developer workflow. Independent evidence pending. |
| A03 | P0 | Fresh-runtime import contract | Reproduce import and launch eligibility with a supported clean upstream layout and no pre-existing local descriptor. Provide safe guided descriptor creation or a maintained verified descriptor when appropriate. Unknown layouts remain untrusted; importing never executes code or upgrades trust. | Implemented with tests: supported layouts are recognised from the nearest root; unknown layouts still need a descriptor and stay untrusted. Maintainer evidence: packaged alpha.2 discovered a CNF v1.2.3-amd install in place from a copied layout, verified wrapper/executable hashes, and rejected an unsupported folder with an actionable message and no state change. Independent import evidence pending. |
| A04 | P0 | Safe data migration | Inventory manifest v2, registry, preferences, backups, history and host configuration schemas. Define supported versions, migrations and rollback behavior; test previous-release fixtures, interrupted migration and rejection of unsupported versions without data loss. | Implemented with tests: versioned dataset/document contracts, atomic backups and journal recovery, v0.5.0-alpha.1 fixtures, malformed/newer rejection and idempotence. Maintainer evidence on disposable copies: real alpha.1 data upgraded to dataset 2 with `migrations/from-1-to-2-*` backups and `data-version.json`, the second start changed nothing, malformed and newer documents were refused byte-for-byte unchanged, recovery after restore worked, and all six ignored live-host tests passed. Independent upgrade evidence pending. |
| A05 | P0 | External test infrastructure | Publish a pinned testing guide and report template, privacy-safe diagnostics, test matrix and known limitations. Begin collecting evidence immediately. | Published: [testing guide](docs/TESTING-GUIDE.md), compatibility report issue template, [compatibility matrix](docs/COMPATIBILITY-MATRIX.md), [known limitations](docs/KNOWN-LIMITATIONS.md) and the [tester announcement](docs/ALPHA-TESTING-ANNOUNCEMENT.md), pinned to `v0.5.0-alpha.3`. The maintainer row is recorded in the matrix; independent reports are now the open work. |
| A06 | P1 | Frontend regression tests | Test IPC contract/error handling, onboarding, import and Play/Stop UI states with mocks; add a packaged synthetic GUI smoke test where practical. | Implemented: Vitest + React Testing Library suite for IPC, onboarding, import/selection, graphics, Play/Stop, capabilities, migration errors, dev-only UI and destructive confirmations; integrated into `npm run check` and CI. Packaged GUI automation documented as impractical. |
| A07 | P1 | CI and release security | Add scheduled Rust and npm dependency scans, review action permissions, and authenticate release artifacts with provenance attestations or signatures. | **Complete (2026-12-10).** Scheduled and PR dependency audits, SHA-pinned least-privilege actions, release guard, source-artifact rejection, provenance attestations, pre-release metadata workflow and verification docs. The tagged `v0.5.0-alpha.2` run produced attested artifacts and its final job re-verified `SHA256SUMS` and `gh attestation verify`. Independent re-verification on 2026-12-10: the published `SHA256SUMS` matched all three downloaded files and `gh attestation verify --repo Benflex1/VI-Launcher` passed for each, with the source tarball's certificate naming `refs/tags/v0.5.0-alpha.2` at commit `581037e`. |
| A08 | P1 | Maintainability | Split large command/session modules incrementally where it enables isolated tests. Separate historical internal implementation logs from public docs without breaking links. | Partial: developer research and build workflows are isolated behind development mode. No module split. |

Gate to 0.6 beta: A01–A05 complete; core frontend regression and security checks in place; beta acceptance in the next section passed. No feature additions unrelated to these outcomes.

## 0.6 — Public beta (import-first)

Goal: independent users can complete the supported core workflow reliably. Do not make managed downloads a beta dependency; managed runtime installation belongs to 0.7 (C02) and stays labelled unavailable until verified. A simple optional launcher update notification is sufficient for beta.

| ID | Priority | Deliverable | Acceptance criteria | Status (2026-12-12) |
| --- | --- | --- | --- | --- |
| B01 | P0 | First-run and preflight | Clean HOME/XDG install works from AppImage and Arch package; folder selection, permissions, missing dependencies and unsupported configurations give actionable feedback. No extra terminal configuration for supported already-installed runtimes. | Implemented and packaged acceptance passed on the published `v0.5.0-alpha.3`: clean-HOME/XDG AppImage first run, missing-folder validation and creation, import of an external runtime under a path with spaces, onboarding completion and reopen; Arch package installed and started from a clean HOME in an isolated container. Independent evidence is still required. See [docs/v0.6.0-beta-hardening.md](docs/v0.6.0-beta-hardening.md). |
| B02 | P0 | Real session acceptance | Test Play, normal Stop, startup cancellation, crash, launcher restart, remaining descendants, contention, watchdog dry-run and recovery using isolated test state. The launcher never stops unrelated processes or silently bypasses requested isolation. | Owner acceptance passed: real Play reached `Running`, Stop ended `Stopped`, no runtime descendants remained, coordination locks were released, and an unrelated sentinel survived. Synthetic crash/descendant/watchdog coverage and all 7 applicable live-host tests also passed. **Real runtime crash, launcher-crash recovery, remaining-descendant and watchdog auto-stop acceptance remain beta requirements.** |
| B03 | P0 | Real save safety | Verify backup, restore, migration, tamper rejection, interrupted operations and disk-full behavior on disposable real profiles. Original saves remain recoverable. | Owner acceptance passed on a disposable profile: manual backup, changed save, restore to baseline, all backups verified, and a corrupted backup refused with the live save preserved. Synthetic coverage plus a real `ENOSPC` tmpfs test passed; real profiles migrated additively on copies with unchanged live fingerprints. **Real interrupted restore and real-game disk-full acceptance remain beta requirements.** |
| B04 | P0 | External compatibility matrix | At least five independent testers, three distro families (Arch, Ubuntu-family, Fedora), AMD and NVIDIA, both Wayland and X11, KDE and GNOME represented across successful reports. Unsupported configurations documented. Intel exploratory; not a beta blocker unless advertised as supported. | Not started. Needs independent testers; no external evidence exists. |
| B05 | P0 | Beta release readiness | No open critical security, data loss or core workflow blockers. Previous-alpha upgrade test passes. Publish current installation guide, compatibility matrix, known issues and beta pre-release artifacts. | **alpha.3 published as a pre-release (2026-12-12).** The tagged workflow built and attested AppImage/Arch/source; owner Play/Stop and disposable-save acceptance passed; alpha.2 data upgraded on a disposable copy. Real-runtime crash/descendant/watchdog B02 items, B03 interruption/disk-full, independent B04 and beta readiness remain open. Open blockers are listed in [docs/v0.6.0-beta-hardening.md](docs/v0.6.0-beta-hardening.md). |
| B06 | P1 | Update notification | Opt-in or clearly disclosed version check against official release metadata; channel-aware comparison, useful changelog and no automatic execution. No usage telemetry. | Implemented on `v0.6.x-beta-hardening` with Rust and frontend tests: official-repository release metadata only, SemVer and pre-release comparison, stable and pre-release channels, opt-in daily check plus manual check, installed/available versions, release notes, official links, dismiss and remind-later, graceful offline/rate-limit/API failures, cached-result channel re-check, no telemetry and no download or execution. A live read of the real release list was verified once. Acceptance against a published beta newer than the installed build is pending because none exists yet. |
| B07 | P1 | Support experience | Improve messages using tester reports; diagnostic export remains explicit, previewable and redacted. Document common failure and recovery paths. | Implemented on `v0.6.x-beta-hardening`: reports carry safe host context, token-aware UID redaction, sensitive compound keys, a modal preview with copy and an explicit save path; session warnings, watchdog stops, save restore failures, import-journal recovery and report locations are documented. GUI click-through of the packaged preview was blocked by a desktop accessibility-provider timeout; Rust redaction/report tests and the frontend suite pass. Tester-report-driven refinement remains open. |

Beta gate: independent testers complete install -> import -> configure -> Play -> Stop -> relaunch using supported layouts. Test evidence is linked, not inferred from downloads. At least one real authorized runtime is validated; installation remains import-first until the next milestone.

## 0.7 — Runtime lifecycle

Goal: users can safely maintain supported runtime versions without sacrificing working installations. Managed installation is enabled only for lawful, authorized, reviewed upstream artifacts; if no appropriate upstream contract exists, preserve import-first mode and document the limitation rather than weakening checks.

Status (2026-12-12): v0.7 is prepared as an **import-first** release. Managed installation stays disabled (`LifecyclePolicy::CURRENT.managed_install = false`) because no evaluated distribution meets the licensing and launch-contract requirements; those requirements are not weakened to enable it. Evidence below comes from owner acceptance of the CI-built, attested `0.7.0-dev.1` candidates on isolated data, recorded in [docs/v0.7.0-dev.1-owner-acceptance.md](docs/v0.7.0-dev.1-owner-acceptance.md); design in [docs/RUNTIME-LIFECYCLE-DESIGN.md](docs/RUNTIME-LIFECYCLE-DESIGN.md) and [docs/RUNTIME-MOD-CONTRACT.md](docs/RUNTIME-MOD-CONTRACT.md). Final internal candidate: `0.7.0-dev.3`. It adds the launch-root contract, with each bundled declaration checked against its pinned wrapper bytes ([docs/LAUNCH-ROOT-REVIEW.md](docs/LAUNCH-ROOT-REVIEW.md)), and repeatable Forget/Relocate after that acceptance. It is synced with the published `v0.5.0-alpha.5`. Its owner re-check is pending.

| ID | Priority | Deliverable | Acceptance criteria | Status and evidence |
| --- | --- | --- | --- | --- |
| C01 | P0 | Declarative runtime contracts | Separate reviewed compatibility metadata from user imports; capability-aware adapters and explicit supported layouts. No changes to runtime internals. | Implemented with tests. Owner acceptance: dataset 2 upgraded to dataset 3 with persisted installation records; reviewed, imported and user-supplied sources shown separately. Descriptors declare `launchRoot`, and reviewed descriptors bind it to their pinned wrapper digests (`0.7.0-dev.2`). |
| C02 | P0 | Verified lifecycle operations | For an eligible upstream source, demonstrate acquisition, integrity validation, safe staging, activation, real launch, rollback and repair end to end. Cancellation, low disk space, malformed archives and failed validation leave the working version unchanged. No automatic execution of downloaded content. | **Not met; managed installation disabled.** Staging, verification, repair, removal and injected-failure paths are tested synthetically, and a real archive passed install/verify/repair/remove in an isolated ignored test. The Phase 3 evaluation of the CNF v1.3.1 FULL archive passed integrity but failed authorization (bundled NVIDIA DLSS DLLs the upstream documents as non-redistributable; missing Agility SDK and FidelityFX notices) and the launch contract (`setup.sh`/`run.sh` fetch from the network and use winetricks, nix and umu). See RUNTIME-LIFECYCLE-DESIGN §6. |
| C03 | P0 | Safe version coexistence | Independent version settings and saves; preserve profiles across update and removal. Explicit confirmation for destructive cleanup and clear disk usage. | Owner acceptance with two installations of one imported runtime:<br>- independent acceptance and settings (120 and 240 fps);<br>- a backup restore across installations refused; exact restore with a "Before restore" backup;<br>- relocation kept identity, acceptance, settings and 3 backups;<br>- restarts persisted; locks released;<br>- backup owners shown; Forget keeps backups;<br>- the production runtime tree was unchanged (417-file manifest).<br>The acceptance found that Play on the second installation ran the first one's tree; this was fixed and re-accepted. alpha.4 was affected; fixed in the published `v0.5.0-alpha.5` (PR #7, owner acceptance passed). Interrupted Forget/Relocate now stays repeatable. Managed-version coexistence is not exercised while managed installation is disabled. |
| C04 | P1 | Compatibility catalogue UX | Clearly distinguish reviewed, user-supplied, import-only and unsupported builds; expose source provenance and release notes without misleading trust indicators. | Implemented. The owner reviewed the catalogue, the missing-installation notice, backup owners and Forget on candidate 4 with no further findings. |
| C05 | P1 | Adapter authoring and testing | Publish descriptor documentation and fixtures; contributors can add supported layouts without editing unrelated code. | [docs/RUNTIME-DESCRIPTORS.md](docs/RUNTIME-DESCRIPTORS.md) and `vi-launcher --validate-descriptor` are published. Independent contributor evidence is pending. |

Gate: at least one authorized install contract proven end to end before managed installation is enabled; rollback and repair tested with injected failures. Additional runtime coverage is based on demand and evidence, not number of names listed. If none qualifies, a documented import-first release with the lifecycle features disabled is acceptable, but must not be marketed as automatic installation.

## 0.8 — Mod management

Goal: provide a safe, accessible integrated mod manager for supported runtime layouts. Build on the runtime contracts, version management and data migration work from earlier milestones. Support local, lawfully obtained mods first; do not bundle proprietary assets or promise compatibility with unverified mod formats.

Status (2026-12-13): the v0.8 development milestone is complete on `master`
at the internal version `0.8.0-dev.6`. It has not been released or tagged.
Design and evidence are in
[docs/MOD-MANAGEMENT-DESIGN.md](docs/MOD-MANAGEMENT-DESIGN.md) and
[docs/RUNTIME-MOD-CONTRACT.md](docs/RUNTIME-MOD-CONTRACT.md).

- M01–M06 are implemented with backend and frontend regression tests:
  - the local mod library with import and preview;
  - profiles with consent;
  - conflict detection;
  - transactional deployment generations with verify and rollback;
  - the integrated Mods page.
- **M07 real-runtime acceptance passed on disposable state** with a harmless
  test plugin:
  - cases 0–11 on `0.8.0-dev.4`
    ([record](docs/v0.8.0-dev.4-m07-acceptance.md));
  - the protected-inputs regression on `0.8.0-dev.5`
    ([record](docs/v0.8.0-dev.5-m07-regression.md));
  - production-mode acceptance on `0.8.0-dev.6`
    ([record](docs/v0.8.0-dev.6-production-acceptance.md)).

  Production data was byte-identical throughout.
- **One verified mod-loading contract:** `cnf-v124-amd@3` (CNF v1.2.4-amd),
  owner-approved on 2026-12-13.
  - It binds the executable, both wrappers, the protected runtime inputs and
    the contract revision.
  - Modded Play is available only while all of them match, and it fails
    closed otherwise.
  - Every other runtime is organize-only.
- **Still open:** independent tester evidence for M07, which E01/E02 collect.
- **Accepted limitations tracked for v0.9:** #10 (live telemetry in modded
  sessions), #11 (modded backup restore in the UI), #12 (withdrawing an
  executable acceptance) and #13 (separate modded shader-cache compilation).

| ID | Priority | Deliverable | Acceptance criteria |
| --- | --- | --- | --- |
| M01 | P0 | Mod integration contracts | Research and validate actual supported mod formats and loading mechanisms. Use declarative, capability-aware runtime adapters rather than generic hardcoded paths. Document supported versions, protected files and unsupported mechanisms. Keep reviewed runtime integrity and sandbox guarantees intact. |
| M02 | P0 | Local mod library and installation | Import local folders and supported archives using a file picker or drag-and-drop. Preview contents, target layout and compatibility before activation. Reject traversal, unsafe links, protected destinations and malformed or oversized archives; never auto-execute installer scripts. Record installed files, source and version. |
| M03 | P0 | Mod lifecycle and profiles | Enable, disable, update and uninstall individual mods. Persist isolated mod profiles per runtime installation; support vanilla and modded sessions without losing settings or saves. Version profile data and test upgrades. Prevent profile or mod changes during an active session. |
| M04 | P0 | Conflict, dependency and load-order management | Detect overlapping files and declared dependencies or incompatibilities. Show clear warnings, require explicit conflict resolution, block known unsafe combinations and allow load-order changes only where the runtime supports them. Unknown compatibility is labelled unknown. |
| M05 | P0 | Transactional deployment and recovery | Prefer non-destructive overlays or staging where supported. For any necessary supported file changes, preserve originals and record ownership; verify, restore and roll back safely. Cancellation, disk-full, interrupted updates, failed activation and uninstall leave the last working state recoverable. Never silently modify protected runtime files or weaken isolation. |
| M06 | P0 | Integrated Mods page | Match the existing visual identity and navigation; provide clear installed/enabled state, profile selection, compatibility, conflicts, dependencies, version information and recovery actions. Launch shows whether the session is vanilla or modded, with explicit execution consent for any user-supplied executable code. |
| M07 | P0 | Mod acceptance and regression tests | Validate at least one real authorized mod-loading contract end to end using lawful mods and disposable state. Test import, activation, profile switching, vanilla launch, modded launch, update, conflict detection, uninstall, rollback, protected-file rejection and failure recovery. Include frontend and backend regression tests and independent tester evidence. |

Gate: all M01–M07 complete before v1.0. At least one real supported mod-loading contract is validated; users can manage local mods and return to vanilla without damaging their working installation or saves. Unsupported runtimes clearly show unavailable mod capabilities. Do not bypass runtime integrity, sandboxing or execution-consent controls to enable a mod. Online catalogues, automated downloads, modpacks, profile sharing and automatic dependency resolution are deferred.

## 0.9 — Polish and distribution

Goal: a non-technical user can maintain the launcher and understand its state.

| ID | Priority | Deliverable | Acceptance criteria |
| --- | --- | --- | --- |
| D01 | P0 | Hardware-aware recommendations | Validate real GPU detection, VRAM/RAM thresholds and capability-specific presets on the supported matrix; unknown facts are labelled unknown, not invented. Unsupported metrics shown as unavailable. |
| D02 | P0 | Authenticated update experience | AppImage update flow verifies signed artifacts/metadata, preserves data and supports recovery. Package-manager installations defer to their package manager. Manual update path remains documented. |
| D03 | P0 | Packaging reliability | Validate AppImage on supported distro baselines, native dialogs, tray behavior, graphics dependencies and desktop integration. Arch package upgrades and clean uninstalls work without deleting user data. |
| D04 | P1 | UX refinement | Preserve visual identity; improve onboarding, error recovery, accessibility, keyboard navigation and usability at different resolutions. Hide dev-only controls by default. |
| D05 | P1 | Resource consumption | Record idle, minimized and monitoring resource baselines; diagnose leaks, excessive polling or UI jank. Set budgets from measurements. |
| D06 | P1 | Release automation | Automate deterministic source/checksum pinning, tag/version checks, package smoke tests, attestations and changelog publication. |

Gate: authenticated packages and upgrades validated on the declared platform matrix; no silent data loss or downgrade of security. Core workflows usable without consulting advanced settings.

## 1.0 RC — Release candidate

Goal: freeze feature scope and validate the release, not invent new requirements.

| ID | Priority | Deliverable | Acceptance criteria |
| --- | --- | --- | --- |
| E01 | P0 | Complete acceptance matrix | Repeat packaged first-run, upgrades, supported runtime launches (vanilla and modded), mod lifecycle and rollback, save operations, isolation and failure scenarios across declared configurations. Close or explicitly scope unsupported combinations. |
| E02 | P0 | Community validation | Aim for 20 independent testers overall, with evidence of success on supported configurations; include fresh users and upgrades. Record issues and retest blocker fixes. |
| E03 | P0 | Security and recovery review | Review executable trust, archive extraction, mod deployment and protected-file boundaries, filesystem boundaries, update authentication, diagnostics privacy, dependency advisories and destructive operations. No known unresolved critical/high-impact release blockers. |
| E04 | P0 | Documentation and support | Publish installation, compatibility, runtime import, mod management, troubleshooting, backup/recovery, privacy, security reporting and contributor guides. Distinguish launcher support from upstream runtime support. |
| E05 | P1 | Release regression | Test exact release artifacts, not just development builds. Complete a proposed two-week RC observation window without unresolved P0 issues; restart affected acceptance tests after material fixes. |

Gate to 1.0: all P0 gates complete, including the mod-management gate (M01–M07), no open critical security/data-loss/core-workflow defects, supported configurations documented and validated, rollback and recovery demonstrated, release notes and artifacts ready. Record a go/no-go decision with evidence and explicitly accepted limitations.

## 1.0 — Stable Linux release

Publish authenticated Linux artifacts and stable release notes, update public documentation and Portwatch description, and maintain a patch-release/security process. Stable refers to VI Launcher's supported workflows, not the stability or availability of external runtimes.

## Post-1.0 / not release blockers

Windows support, Flatpak distribution, localization, Steam Deck-specific polish, delta updates, remote catalogues, extra advanced diagnostics, new recording/benchmark features, online mod catalogues and automated mod downloads/updates, community mod collections and modpacks, automatic dependency resolution, and mod-profile import/export. Prioritize using actual community demand and supported upstream capabilities.

## Testing evidence template

- Launcher version and artifact; clean install or upgrade from version
- Distribution/version, desktop, Wayland/X11, kernel, CPU, GPU/driver, RAM/VRAM
- Runtime family/version and supported layout, without game files, executable uploads or private paths
- Install / onboarding / import / settings / Play / Stop / relaunch results
- Optional backup/restore test using disposable data; telemetry accuracy; isolation status
- For supported mod workflows: mod format/version, import, profile activation, conflict handling, vanilla/modded launch, update, uninstall and rollback results
- Expected vs actual behavior; redacted diagnostic report; blocker severity

## Immediate execution order

1. A01 release metadata; A05 recruit independent testers in parallel.
2. A02/A03 audit portability and reproduce a clean supported import; fix findings before expanding support. (Implementation and automated tests are in place; real-installation evidence is still required.)
3. A04 migration contract and tests before further persistent-schema changes. (Implemented; external upgrade evidence pending.)
4. A06/A07 regression coverage and release trust; A08 incremental cleanup only as needed. (A06/A07 implemented; hosted CI and approval evidence pending.)
5. B01–B05 validate beta workflows and collect independent evidence; B06/B07 improve feedback-driven usability.
6. C01–C05 establish runtime lifecycle contracts and safe version management. (v0.7 prepared import-first; C02 blocked on an authorized upstream contract.)
7. M01–M07 implement and validate core mod management before final polish and release-candidate testing.

## Sources and assumptions

Based on the public README, existing ROADMAP.md, docs/INSTALL.md, docs/v0.5.0-release-audit.md, docs/RUNTIME-INTEGRATION.md, CI workflow and release metadata, plus the supplied Claude assessment. This is a proposed plan, not a full implementation audit. The December 9 release metadata was checked and `prerelease` was false at review. Historical audit findings may have been superseded; reproduce each before changing code. Tester counts, milestone boundaries, RC observation window and supported-platform targets are proposed planning decisions, not observed results. Mod management was promoted to the stable release scope on 10 December 2026 at the project owner's request. Specific mod formats and loading mechanisms remain to be researched and validated; this roadmap does not claim that mod support is already implemented.
