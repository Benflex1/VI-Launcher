# Runtime ↔ mod management contract

Status: **agreed at the architecture coordination checkpoint, 2026-12-12.**
Owned jointly by v0.7 runtime lifecycle (C01–C05, PR #3) and v0.8 mod
management (M01–M07, PR #4). The shared foundation lives on
`feat/runtime-shared-foundation`; mod management consumes that branch and
never PR #3's unfinished lifecycle or catalogue work.

Research behind the mod side: PR #4 `docs/archive/MOD-SUPPORT-RESEARCH.md` and
`docs/MOD-MANAGEMENT-DESIGN.md`. Lifecycle rationale:
[RUNTIME-LIFECYCLE-DESIGN.md](archive/RUNTIME-LIFECYCLE-DESIGN.md).

Each item is marked **Foundation** (implemented on the shared-foundation
branch), **C02a/C03** (implemented on PR #3 after the foundation) or
**M0x** (mod management builds it on top).

## 0. Agreed decisions

| # | Decision | Owner |
| --- | --- | --- |
| A1 | Stable installation IDs are **persisted** in C03; existing derived IDs (`<runtime-id>.<hex16>`) are the initial identifiers. | C03 |
| A2 | Relocation is an explicit, verified user action. The launcher never writes identity markers into external runtime folders. | C03 |
| A3 | Runtime and mod profiles are **separate versioned documents**, both keyed by `InstallationId`. | C03 / M03 |
| A4 | C02/C03 own **dataset v3**. **v4 is reserved for M03** (`mod-profiles.json`). | C03 / M03 |
| A5 | The registry is the **single source of truth** for active installations. | C02a |
| A6 | Both milestones use `Engine::exclusive()` for every mutation. No second lock. | both |
| A7 | Runtime lifecycle owns the shared archive extraction and transaction primitives (`archive`, `staging`, `transaction`, `cancel`). | Foundation |
| A8 | Mod capability is a **typed, reviewed, compiled-in** contract with a restricted launch contribution. Mod support stays unavailable until independently verified. | Foundation |
| A9 | Modded sessions use **separate mutable state** (save profile and cache) from vanilla sessions. | Foundation / M05 |
| A10 | Runtime trust is never granted because of an imported descriptor or a managed-store location. | Foundation |

## 1. Installation identity

**Foundation (C01).** `contract::InstallationId` (`src-tauri/src/contract.rs`):

```rust
pub struct InstallationId(String);           // "<runtime-id>.<16 lowercase hex>"
impl InstallationId {
    pub fn derive(runtime_id: &str, origin: Origin, root: &Path) -> Self;
    pub fn parse(value: &str) -> Result<Self, String>;
    pub fn as_str(&self) -> &str;
    pub fn runtime_id(&self) -> &str;
}
```

Serialised as a plain string; deserialisation validates the format.

**C03.** `installations.json` persists one record per installation, keyed by
the identifier. On the dataset-3 migration every known installation is
seeded with its derived identifier, so a mod document written with a derived
identifier before C03 maps 1:1. After C03 the persisted record, not the
derivation, is authoritative: relocation keeps the identifier and changes the
stored root.

**Implemented (C03, `src-tauri/src/installations.rs`, `registry.rs`).**

```rust
pub struct Installations {                        // installations.json, schema 1
    pub version: u32,
    pub records: BTreeMap<InstallationId, InstallationRecord>,
    pub unassigned: Unassigned,                   // legacy data tied to no single installation
}
pub struct InstallationRecord {
    pub runtime_id: String, pub origin: Origin, pub root: PathBuf, pub created: u64,
    pub settings: Option<Settings>, pub accepted: Option<Accepted>,
    pub backups: BTreeSet<String>, pub relocations: Vec<Relocation>,
}
impl Registry {
    pub fn record(&self, id: &InstallationId) -> Option<&InstallationRecord>;
    pub fn detached(&self) -> Vec<DetachedView>;  // also Setup.detached
    pub fn relocate(&mut self, detached: &InstallationId, current: &InstallationId)
        -> Result<Relocation, String>;            // acceptance_kept, executable_identical
}
```

- Discovery gives every installation a record; `Runtime::installation_id()`
  returns the persisted identifier.
- A copy of a relocated installation that appears at its old root gets a
  distinct identifier; it never shares data.
- Managed installations are identified by `runtimes/<runtime>/<release>`,
  which repairs keep, so a repaired generation keeps its identifier.
- Installation changes are reported through `InstallationEvents` (see
  "Installation-change events" below). Relocation keeps the identifier, so mod
  documents need no change.

Rules for mod management:

1. Key every mod profile, deployment record and consent by `InstallationId`.
2. An identifier without a current installation is **detached**: keep its
   data, show it, never delete it automatically.
3. Do not implement relocation; react to `InstallationEvents::after_change`
   with `InstallationChange::Relocate { executable_identical }`.

### Installation-change events

`Engine::installation_events()` returns the subscribers. Until M06 registers
the mod handler, the list is empty; registering it is the only change needed
in `engine.rs`. Every call happens under the operation lease and the
running-session check:

| Operation | `before_change` | `after_change(old, new, …)` |
| --- | --- | --- |
| Select an installation, managed activation, rollback | `(new, Activate)` when the selection changes | `(previous active, new, Activate)` after the registry is saved |
| Runtime import that changes the selection | none (no identity before discovery) | `(previous active or new, new, Activate)` |
| Managed repair | `(id, Repair)` | `(id, id, Repair)` after the new generation is committed |
| Relocation | none | `(detached, detached, Relocate { executable_identical })` |
| Forget a missing installation | `(id, Forget)` | `(id, id, Forget)`; the record is gone, its backups stay without an owner |
| Remove or delete a runtime | `(id, Remove)`, before its folder is touched | `(id, id, Remove)`; the record is gone, its backups stay without an owner |

- A `before_change` refusal stops the operation before anything is written.
- The launcher's own checks (session running, active version, missing
  version) run first, so subscribers are only asked about a change that would
  otherwise go ahead.
- `executable_identical` is true only when the new executable matches a
  digest recorded for that installation: its acceptance, or the reviewed pin
  when it has none. Unknown is `false`. Do not infer it from
  `accepted == None`, which also describes an installation that never needed
  acceptance. The value is stored in the record's `relocations[]` entry.
- The temporary identifier discovery gave the new folder is removed by the
  relocation and never reported.

## 2. Mod capability (typed, reviewed)

Since v0.9 a runtime the user trusted (user-supplied or imported) may also
declare that its own wrapper loads mods (`"mods"` in its descriptor; see
[RUNTIME-DESCRIPTORS.md](RUNTIME-DESCRIPTORS.md#mods-the-runtime-loads-itself)).
`ModContract::declared` turns that into a contract with
`ModMechanism::RuntimeDeclared`, `SandboxMount::RuntimeDefined` and three
launcher-owned state slots (saves, Wine prefix, settings). Its modded session
runs the runtime's own accepted wrapper under the runtime's trust, with no
sandbox or pins; consent, deployment verification, separate save backups and
the rest of this section apply unchanged. A reviewed runtime never gets
support this way, and a reviewed contract for the same ID always decides.

**Foundation.** `src-tauri/src/mod_contract.rs`:

```rust
pub enum ModMechanism { CnfNativePlugins }
pub enum SandboxMount { CnfAppMods }               // "/app-cnf/mods", read-only
pub enum LoadOrder   { FileNameBytes }             // displayed, never edited
pub enum StateKind   { Saves, Cache, ShaderCache, WinePrefix, Config, Logs, Other }
pub enum StateAnchor { Installation, Home }
pub struct StateSlot { kind: StateKind, anchor: StateAnchor, path: String }
pub enum WinePrefix  { NotUsed, Isolated }        // must be stated either way
pub struct ModdedState { slots: Vec<StateSlot>, wine_prefix: WinePrefix, profile }   // A9
impl ModdedState {
    pub fn validate(&self, adapter: &Adapter) -> Result<(), String>;
    pub fn bindings(&self, state_root: &Path) -> Vec<StateBinding>;   // <root>/<NN>-<kind>
    pub fn backup_profile(&self, mod_profile: &str) -> Result<String, String>;
}
pub struct ModdedLaunch { wrapper, wrapper_hash, mount: SandboxMount, state: ModdedState }
pub struct ModContract {
    adapter_id, family, release, binary_hash, reviewed_wrapper_hash, revision,
    mechanism, formats, architecture, load_order, asi_hosts, modded: ModdedLaunch,
    protected_inputs: Vec<ProtectedInput>, requires_consent, review,
}
pub enum InputKind { File, Tree }
pub struct ProtectedInput { kind: InputKind, path, files, digest }  // relative to the installation
impl ProtectedInput { pub fn verify(&self, root: &Path) -> Result<(), String>; }
pub fn protected_inputs_digest(inputs: &[ProtectedInput]) -> String;
impl ModContract {
    pub fn key(&self) -> String;  // "<adapter>@<revision>"
    pub fn validate(&self, adapter: &Adapter) -> Result<(), String>;
}

/// Exact record of a successful real-runtime acceptance of one revision.
pub struct ContractVerification {
    adapter_id, release, binary_hash, wrapper_hash, modded_wrapper_hash,
    protected_inputs /* protected_inputs_digest */, revision, acceptance,
}
pub fn verified_contracts() -> Vec<ContractVerification>;  // exactly cnf-v124-amd@3
pub fn reviewed_contracts() -> Vec<ModContract>;           // cnf-v124-amd@3
pub fn candidate_contracts() -> Vec<ModContract>;          // empty
pub fn registered_contracts() -> Vec<ModContract>;         // reviewed + candidates

pub struct ModPolicy { pub verified: Vec<ContractVerification>, pub candidate: Option<String> }
impl ModPolicy {
    pub fn production() -> Self;          // verified_contracts(), no candidate
    pub fn current() -> &'static Self;    // read once; see "Candidate gate"
}

pub enum Verification { Verified, Candidate }
pub enum ModSupport {
    Undeclared,
    Unavailable { why: ModUnavailable, reason: &'static str },
    Available { contract: Box<ModContract>, verification: Verification },
}
impl ModSupport {
    pub fn derive(source: ContractSource, adapter: &Adapter,
                  policy: &ModPolicy, contracts: &[ModContract]) -> Self;
    pub fn contract(&self) -> Option<&ModContract>;
}
pub enum ModUnavailable { WrapperMismatch, ExecutableMismatch, NotReviewed, NotVerified, Invalid }
```

- Contracts are compiled-in reviewed metadata, **not** a descriptor field. No
  user, imported or managed descriptor can declare one (A10).
- `derive` returns `Available` only for `ContractSource::Reviewed`, a contract
  whose `reviewed_wrapper_hash` and `binary_hash` equal the adapter's pins, a
  contract that passes `validate` (revision ≥ 1, SHA-256 executable digest),
  and either an exact `ContractVerification` (`Verified`) or the candidate
  opt-in (`Candidate`). Exactly one contract is verified: `cnf-v124-amd@3`,
  owner-approved on 2026-12-13 with its acceptance records
  (`docs/archive/v0.8.0-dev.4-m07-acceptance.md`,
  `docs/archive/v0.8.0-dev.5-m07-regression.md`). In every build, without any
  environment variable, `cnf-v124-amd` is `Available { Verified }` while its
  executable, wrappers and protected inputs match. Every other runtime is
  `Undeclared`. No candidate is registered, so the candidate gate below
  enables nothing. Tests enforce both points.
- **Candidate gate.** `ModPolicy::current()` reads the launcher's own process
  environment once. A candidate is enabled only when the compiled-in
  `CARGO_PKG_VERSION` contains `-dev`, `VI_LAUNCHER_DEV` is `1` or `true`, and
  `VI_LAUNCHER_MOD_CANDIDATE` names the exact `<adapter>@<revision>` of a
  candidate contract. Descriptors and the webview cannot set either
  variable. An active candidate is logged at start-up and named in
  diagnostic reports (`launcher.modCandidate`). The UI never shows it as
  verified or trusted.
- `AuthorizedModLaunch.binary_hash`: right before spawning, a modded session
  requires the executable to hash to the contract's digest. The vanilla
  fallback to a user-accepted executable does not apply.
- **Protected runtime inputs** (revision 3 of `cnf-v124-amd`). The contract
  also pins every other runtime-local file its modded wrapper binds into the
  sandbox. Each one is either a file, pinned by its SHA-256, or a tree, pinned
  by `adapters::shader_digest` (the same digest the descriptor's `shaderSet`
  uses: file count, every relative path, size and byte). Links and special
  files are refused, and so is a link anywhere on the path below the
  installation root. Right before a modded spawn, after the executable check,
  the session builder verifies each input
  (`AuthorizedModLaunch.protected_inputs`). An input that is missing, linked,
  changed, or a tree with a file added or removed, refuses the session before
  the wrapper runs. Vanilla sessions do not use the list.
  `ContractVerification.protected_inputs` binds `protected_inputs_digest` of
  the list in order, so a verification record covers exactly the reviewed
  inputs. `qa/mod-acceptance/protected-inputs.py` reproduces the values from
  an installation.

  For `cnf-v124-amd@3` the list holds:
  - the shader-replace tree (equal to the descriptor's `shaderSet`);
  - the VIctory `d3d12`, `d3d12core`, `dxgi` and `d3dcompiler_47` DLLs;
  - the `dxc` tree;
  - the `mesa-inst` tree (RADV and its ICD and drirc files);
  - the three FidelityFX DLLs (the wrapper also checks these itself).

  The check closes the window up to the start of the wrapper. A process that
  can write the installation while the session starts could still swap a file
  between the check and the bind. That is the same boundary as for the
  executable, and it is outside this contract's threat model: changed or
  missing files.
- **System trust dependencies.** Not pinned by the contract, and trusted as
  part of the host system:
  - Proton CachyOS SLR at
    `/usr/share/steam/compatibilitytools.d/proton-cachyos-slr`, bound
    read-only;
  - the host's `/usr`, bound read-only. This covers glibc, the Vulkan loader,
    the Wayland and PulseAudio client libraries, `bash` and `udevadm`;
  - `/etc/ld.so.cache`, `nsswitch.conf`, `fonts` and `os-release`;
  - bubblewrap and `systemd-run` on the host.

  They come from the distribution's package manager, which verifies them
  (`pacman -Qkk`). Acceptance records the tested versions; see the current
  acceptance record. A different version is not refused, so a regression
  after a system update is a compatibility issue, not an integrity one.

### Modded mutable state

A modded session must not write any state a vanilla session writes. The saves
and caches are not the only such state: a Wine prefix, configuration, logs,
shader caches and telemetry are written too. The reviewed `ModdedState`
therefore lists every writable location as a `StateSlot`, anchored at the
installation root or at the session's home directory.

`validate` refuses a declaration that:
- leaves any vanilla state path of the adapter (`PathPolicy::state`)
  unshadowed;
- declares a protected path;
- nests two slots;
- uses an unsafe path;
- has other than exactly one `Saves` slot;
- does not state the Wine prefix: `Isolated` with exactly one `WinePrefix`
  slot, or `NotUsed` with none;
- reuses the vanilla save profile.

The launcher owns the modded state below
`<data>/mod-state/<installation-id>/<mod-profile>/`, with one directory per
slot (`NN-<kind>`, stable across sessions). The reviewed modded wrapper binds
each directory at its slot inside the sandbox. The vanilla locations are never
mounted into a modded session. Modded saves are backed up under the profile
`<contract profile>-<mod profile>`, which the Saves page lists and restores
like any other profile (v0.9).
- `validate` enforces: adapter ID, family and release match; formats only `dll`/`asi`; consent required; a review
  record; a pinned, runtime-relative modded wrapper different from the vanilla
  wrapper; modded save/cache paths that are safe, overlap no vanilla state
  path and no protected path; a modded save profile name distinct from the
  vanilla profile.
- Exposed to the frontend as `runtimes[].contract.capabilities.mods`
  (`{ "state": "undeclared" | "unavailable" | "available", … }`).

## 3. Protected paths and destinations

**Foundation (C01).** `contract::PathPolicy::of(adapter)` and
`PathPolicy::classify(relative) -> Result<PathClass, String>` with
`PathClass::{Protected, State, Unclaimed}`.

**Foundation.** `archive::resolve_below(root: &Path, relative: &str) ->
Result<PathBuf, String>` resolves a destination component by component,
refusing links and files in the middle. Use it for every path the launcher
will write; never trust `canonicalize`.

Rules: classify every destination before staging and reject `Protected`;
game files are always protected; mod deployment never writes inside a runtime
installation (M01 design stages under `<data>/mods/deploy/`), so in practice
mod management only ever needs `resolve_below` against its own data root.

## 4. Per-installation documents

| Document | Owner | Dataset | Keyed by |
| --- | --- | --- | --- |
| `installations.json` (identity, root, origin, settings, acceptance, backups owner, relocation history) | C03 | 3 | `InstallationId` |
| `registry.json` (active installation per runtime, rollback history) | C02a | 3 | runtime ID → `InstallationId` |
| `mod-profiles.json` (profiles, enabled mods, resolutions, consent) | M03 | **4** | `InstallationId` |

`active-versions.json` is folded into `registry.json` by the dataset-3
migration and kept as a read-only backup (A5). A "vanilla" selection is always
representable and leaves no mod files in effect.

## 5. Locking

`Engine::exclusive(&self) -> Result<OperationLease, String>` (`engine.rs`):
refuses while a session is active, takes the coordination locks
(`session::idle_locks`: kernel `flock`, legacy family locks, process scan) and
raises the operation flag that blocks window close. Hold the returned lease
for the whole mutation, including the transaction commit. Launch reads the
active mod profile under the engine mutex at spawn time.

## 6. Extraction, staging, transactions, cancellation

**Foundation.** All four modules are shared; mod management must not copy
them (A7).

### `cancel.rs`

```rust
pub struct CancelToken;                 // Clone; clones share one flag
impl CancelToken { pub fn new() -> Self; pub fn cancel(&self);
                   pub fn is_cancelled(&self) -> bool;
                   pub fn check(&self) -> Result<(), String>; }
pub const CANCELLED: &str;
```

### `archive.rs`

```rust
pub struct Limits { max_entries, max_file_bytes, max_total_bytes, max_depth, max_path_bytes }
impl Limits { pub const RUNTIME: Self; pub const MOD: Self; }   // MOD: 16,384 / 1 GiB / 2 GiB / 8 / 1024
pub enum Collisions { Exact, CaseInsensitive }
pub struct Policy { pub limits: Limits, pub collisions: Collisions }
impl Policy { pub const RUNTIME: Self; pub const MOD: Self; }   // MOD is case-insensitive
pub enum Format { Zip, TarGz }
impl Format { pub fn from_name(name: &str) -> Option<Self>; }
pub fn extract(archive: &Path, format: Format, dest: &Path,
               policy: Policy, cancel: &CancelToken) -> Result<Report, ArchiveError>;
pub struct Report { pub files: Vec<ExtractedFile>, pub directories: Vec<String>, pub total_bytes: u64 }
pub struct ExtractedFile { pub path: String, pub size: u64, pub sha256: String }
pub enum ArchiveError { Io, Unsupported, Malformed, Unsafe, Collision, Limit, Cancelled }
pub fn entry_path(raw: &str, limits: &Limits) -> Result<Option<String>, ArchiveError>;
pub fn resolve_below(root: &Path, relative: &str) -> Result<PathBuf, String>;
```

Rejects: links, hard links, devices, FIFOs, unknown entry types; non-UTF-8,
absolute, `..`, backslash and control-character names; duplicate entries; a
file that shadows a folder or vice versa; case-only collisions under
`Collisions::CaseInsensitive`; too many entries, too deep, too long, too large
per file or in total (measured from bytes written, so lying sizes fail); a
non-empty destination. Files are created `O_EXCL | O_NOFOLLOW`, mode `0600`,
and hashed while written. `lifecycle::safe_extract_generic` and
`safe_extract_targz` now delegate here.

### `staging.rs`

```rust
pub struct StagingArea;
impl StagingArea {
    pub fn new(root: &Path) -> io::Result<Self>;          // private dir
    pub fn create(&self, label: &str) -> io::Result<StagingDir>;   // unique, 0700
    pub fn sweep(&self) -> usize;                          // dead owners only
}
pub struct StagingDir;                                     // removed on drop
impl StagingDir {
    pub fn path(&self) -> &Path;
    pub fn commit(self, relative: Option<&str>, target: &Path) -> io::Result<()>;
}
pub fn free_space(path: &Path) -> io::Result<u64>;
pub fn ensure_free_space(path: &Path, required: u64) -> Result<(), String>; // + 256 MiB reserve
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()>;       // AlreadyExists on conflict
pub fn move_noreplace(from: &Path, to: &Path) -> io::Result<()>;         // also moves sealed 0500 dirs
pub fn remove_tree(path: &Path) -> io::Result<()>;                       // unseals, never follows links
pub fn fsync_dir(path: &Path) -> io::Result<()>;
```

### `transaction.rs`

```rust
pub struct TransactionStore;
impl TransactionStore {
    pub fn new(root: &Path) -> io::Result<Self>;
    pub fn begin(&self, kind: &str, installation: Option<&InstallationId>) -> io::Result<Transaction>;
    pub fn recover(&self) -> Vec<Recovered>;   // startup, under the lease
}
pub struct Transaction;                         // rolled back on drop
impl Transaction {
    pub fn dir(&self) -> &Path;                 // same filesystem as the store
    pub fn journal(&self) -> &Journal;
    pub fn place(&mut self, source: &Path, target: &Path) -> io::Result<()>;   // never replaces
    pub fn replace(&mut self, source: &Path, target: &Path) -> io::Result<()>; // original preserved
    pub fn remove(&mut self, target: &Path) -> io::Result<()>;                 // original preserved
    pub fn commit(self) -> io::Result<()>;
    pub fn rollback(self) -> io::Result<()>;
}
pub enum Recovered { RolledBack { kind, steps }, Finished { kind }, Unreadable { path, reason } }
```

Each step is journaled before it runs and records the device/inode of the
object it moves, so recovery removes only objects the transaction itself
moved. Unfinished transactions roll **back**; committed ones are only cleaned
up; unreadable journals are left untouched and reported. Sealed (0500/0400)
trees are moved with `move_noreplace` and deleted with `remove_tree`, so
read-only mod generations roll back and commit normally. Transactions of
another live launcher process are skipped. Fault injection covers a crash
after the intent record, after the rename and before commit.

Recommended layout: `<data>/transactions/` for the store,
`<data>/staging/` for extraction staging; M05 deploys generations with
`StagingArea` + `Transaction::place` into `<data>/mods/deploy/<installation>/…`.

## 7. Launch contribution and lifecycle events

**Foundation.** `mod_contract.rs`:

```rust
pub enum ModLaunch {
    Vanilla,
    Modded { installation: InstallationId, profile: String, deployment: PathBuf,
             digest: String, consented: bool },
}
pub trait LaunchContribution {
    fn for_launch(&self, installation: &InstallationId) -> Result<ModLaunch, String>;
}
impl ModLaunch {
    pub fn authorize(&self, installation: &InstallationId, support: &ModSupport,
                     deploy_root: &Path, state_base: &Path)    // <data>/mod-state
        -> Result<Option<AuthorizedModLaunch>, String>;
}
pub struct AuthorizedModLaunch {
    source, mount: SandboxMount, wrapper, wrapper_hash, state: ModdedState,
    state_root: PathBuf,              // <state_base>/<installation>/<profile>, no links
    bindings: Vec<StateBinding>,      // one launcher-owned directory per slot
    backup_profile: String,
}

pub enum InstallationChange { Activate, Repair, Relocate { executable_identical: bool }, Remove }
pub trait InstallationEvents {
    fn before_change(&self, installation: &InstallationId, change: InstallationChange) -> Result<(), String>;
    fn after_change(&self, old: &InstallationId, new: &InstallationId, change: InstallationChange);
}
```

`authorize` returns `Ok(None)` for vanilla. A modded launch needs `Available`
support, the same installation, consent, a deployment that resolves below
`deploy_root` without links, and a `storage::tree_digest` equal to the
recorded digest. The mod profile must be a safe identifier, and any existing
part of its state root must be a real directory below `state_base`. Only an
`AuthorizedModLaunch` may reach the session builder;
it carries a fixed mount and the contract's modded wrapper and state, never
free-form environment or arguments.

**S7, session wiring (PR #3).** The `launch` command takes an optional
`session: "vanilla" | "modded"`, which defaults to vanilla. A modded launch:

1. is only Play or Diagnostic Play;
2. is refused with `MODDED_LAUNCH_UNAVAILABLE` unless the runtime contract
   reports `Available` support, before mod management is asked;
3. asks the registered `LaunchContribution` (`Engine::launch_contribution()`,
   empty until mod management registers its deployments) for the
   installation's `ModLaunch`. `ModLaunch::authorize` then checks it against
   `<data>/mods/deploy` and `<data>/mod-state`, and a `Vanilla` answer is
   refused;
4. runs the contract's modded wrapper only with its **reviewed hash**. User
   acceptance of the vanilla wrapper never applies, and a prepared native entry
   point is never used;
5. creates each slot directory below the state root, refuses links, and
   re-hashes the deployment against the authorized `digest` right before
   spawning;
6. backs up the modded `Saves` slot under `backup_profile`. The vanilla save
   profile is neither backed up nor mounted.

The wrapper receives this fixed environment
(`AuthorizedModLaunch::environment`) on top of the vanilla launch
environment. The vanilla environment includes `VI_INSTALLATION_ROOT`, the
folder of the installation the launcher verified. The launcher sets it
after every other variable. A modded wrapper follows the fixed
`"environment"` launch-root contract: its S3 review, bound to its pinned
digest, must confirm that it starts the installation in
`VI_INSTALLATION_ROOT` and resolves the `installation` anchor against it,
never against `$HOME` or another fixed folder. The launcher does not inspect
the wrapper text; the descriptor's own `launchRoot` does not apply to it. Nothing else from mod management reaches it:

| Variable | Value |
| --- | --- |
| `VI_SESSION` | `modded` |
| `VI_MOD_DEPLOYMENT` | Verified deployment; bind it read-only at `VI_MOD_MOUNT` |
| `VI_MOD_MOUNT` | `/app-cnf/mods` (`SandboxMount`) |
| `VI_MOD_WINE_PREFIX` | `isolated` or `not-used` |
| `VI_MOD_STATE_COUNT` | Number of slots |
| `VI_MOD_STATE_<i>_KIND` / `_ANCHOR` / `_PATH` / `_SOURCE` | Slot kind, `installation` or `home`, path relative to the anchor, and the launcher-owned directory to bind there |

**S3, the reviewed modded wrapper, must** bind every slot's `_SOURCE` at
`<anchor>/<path>`, bind the deployment read-only at the mount, mask the
other loader folders, and never mount a vanilla state location. Its hash
goes into the compiled-in contract. The engine test
`a_modded_session_runs_only_the_reviewed_modded_wrapper_with_its_own_state`
covers this protocol with a synthetic contract. It checks the exact
environment, the separate save backup, the untouched vanilla saves, that a
changed modded wrapper is refused, and that a deployment changed after it
was prepared is refused.

Lifecycle rules both sides accept: a version change never carries deployed
mods to another installation; removal of an installation with deployed mods
asks `before_change` first; repair compares only the reviewed file manifest,
and mod files never live inside the installation.

## 8. Status and open items

- Foundation: `feat/runtime-shared-foundation` at `56bdaff` (adds the
  case-variant folder collision fix to `1e7f6a8`).
- Dataset 3 (C02a/C03): PR #3 at `bf5d2fc`. Dataset 4 (M03) is stacked on
  it in PR #4. Neither side changes `DATA_VERSION` without telling the other.

- **S3** reviewed modded wrapper for CNF v1.2.4-amd (lifecycle/runtime review),
  implementing the S7 environment above. It is written into the owner's
  runtime tree, so it needs the owner.
- **S7** session wiring: done. The session builder is on PR #3; both
  follow-ups are on PR #4 (`95c1633`, rebased onto PR #3 after
  v0.5.0-alpha.4):
  - `ModService` is the `LaunchContribution` returned by
    `Engine::launch_contribution()`. It answers with the selected profile's
    live deployment: `Vanilla` when no profile is selected, an error for an
    unreadable document, a missing profile or no deployment;
  - the Play **Session** field calls `api.launch(kind)` for vanilla and
    `api.launch(kind, 'modded')` for modded. Modded stays disabled unless
    `runtimes[].contract.capabilities.mods.state` is `available` and the
    selected profile is deployable and deployed.
- Next is joint work: the S3 wrapper and a registered `ModContract`, then M07
  real acceptance with a harmless test plugin.
- v0.9 made preparation automatic. `LaunchContribution::prepare` runs under
  the operation lease before `for_launch` and deploys the active profile when
  its plan changed; any failure stops the modded launch. The active profile
  is the selected one, else **Default**, else the first. The Play field is
  now **Mods** (*On*/*Off*, `playWithMods`); a modded Play is never turned
  into a vanilla one.
- A `ContractVerification` is added to `verified_contracts()` only after M07
  real acceptance of that exact revision, with its acceptance record and the
  owner's approval. `cnf-v124-amd@3` is the only one.
