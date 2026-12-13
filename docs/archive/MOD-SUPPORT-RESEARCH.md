# Mod support research (M01)

Status: research checkpoint for the v0.8 Mod Management milestone, 12 December
2026. This document records what the supported runtimes actually do with mods,
how that was verified, and what it means for the launcher. It does not claim
that mod management is implemented or that any mod works.

Every statement is tagged:

- **Verified**: read from upstream source at a named tag or commit, or from a
  reviewed wrapper whose SHA-256 the launcher pins.
- **Assumption**: plausible but not demonstrated; it needs evidence before the
  launcher relies on it.
- **Unsupported**: no mechanism exists, or one exists that the launcher must
  not use.

## Scope and method

The launcher supports two runtime families through reviewed adapters in
`src-tauri/adapters/`:

| Family | Reviewed adapters | Upstream |
| --- | --- | --- |
| CNF | `cnf-v116`, `cnf-v117-amd`, `cnf-v118-stream`, `cnf-v123-amd`, `cnf-v124-amd` (`cnf-481` is historical) | `larpcity/larp` (earlier: `gamingwithhomie/larp`) |
| VIctory | `victory-base`, `victory-stage`, `victory-final`, `victory-hwrt` | `lobomfz/VIctory-xmem` |

Method:

1. Read the runtime source that each reviewed build was made from and compare
   it with the public upstream at the matching tag.
2. Read the reviewed launch wrappers that the adapters pin by SHA-256, because
   the wrapper and its Bubblewrap mounts decide what the runtime can see.
3. Cross-check with the upstream GitHub API (file blob SHAs, commit history,
   tags) so a reviewer can reproduce each finding without a local checkout.

Nothing was executed. No mod, game file or runtime binary was downloaded or
added to this repository. Absence findings ("no mechanism found") are the
result of a source search, not a proof; they are labelled as such.

## Finding 1: CNF has a native code-plugin loader (Verified)

`apps/larp/src/mods.rs` in `larpcity/larp` implements a loader for native
Windows plugins. Introduced in upstream commit `dfb445b015` (2026-12-05, "Add
nv-profile, MFGUnlocker, native mods loader, …").

Reproduce:

```bash
gh api "repos/larpcity/larp/contents/apps/larp/src/mods.rs?ref=v1.2.4-linux" --jq .sha
# 8e3f4e127246ba9c2450bcb17ee2eab914eed916 (identical at v1.2.3-linux.1)
gh api "repos/larpcity/larp/commits?path=apps/larp/src/mods.rs&per_page=100" \
  --jq '.[-1] | .sha[0:10] + " " + .commit.author.date'
```

The file the reviewed v1.2.4-amd build was compiled from has the same blob SHA
(`git hash-object` = `8e3f4e12…`), so the local delta does not touch the loader.

Behaviour of `load_mods()` (Verified, v1.2.3-linux.1 through v1.3.1 and `main`
at `8334b936a2a7`):

| Aspect | Behaviour |
| --- | --- |
| Formats | Regular files with extension `.dll` or `.asi` (case-insensitive). Nothing else is loaded. |
| Mechanism | `LoadLibraryW(full path)` inside the `larp.exe` process, i.e. arbitrary native x64 Windows code running under Wine/Proton with the runtime's privileges. |
| Search folders, in order | `<exe-dir>\..\mods` ("larp root"), `<exe-dir>\mods`, `%LOCALAPPDATA%\larp\mods`. |
| Recursion | None. Only the top level of each folder is read. Subfolders are ignored by the loader (plugins may read their own data from them). |
| Order within a folder | Sorted by path (byte order of the file name). |
| Duplicates | Deduplicated by lower-cased file name across all folders; the first folder wins and later copies are silently skipped. |
| Failure | A plugin that fails to load is logged (`mod failed to load`, Windows error code) and the session continues. |
| Disable switch | `LARP_NO_MODS=1` returns before any folder is read. |
| Timing | Called from `main.rs` (`mods::load_all`) before `run::run` starts the title, after the MFG Unlocker and `winmm.dll` proxy handling. |
| Metadata | None. There is no manifest, version, dependency, conflict or load-order declaration. |

Changes by version (Verified via the API at each tag):

| Upstream tag | Loader | ASI host handling |
| --- | --- | --- |
| v1.1.7 freeze (`gamingwithhomie/larp`, `edc9319`) | Absent from the frozen source tree | — |
| v1.1.8-stream base | Present (same `load_mods` as v1.2.4) | No |
| v1.2.3-linux.1, v1.2.4-linux, v1.2.6-linux-rc.1 | Present | No |
| v1.3.0-linux-rc.1, v1.3.0, v1.3.1 and `main` | Present | Yes: `.asi` files in the same folder as `ViceHook.dll` are left to ViceHook once it loads; if it fails, larp loads them itself (commit `95974ea7e1`, 2026-12-08, upstream #2741) |

`LARP_HOST_NAME=<file name>` (Verified, `apps/larp/src/host_name.rs`) makes the
main module report a different file name while plugins load, for plugins that
only activate in a host they recognise.

## Finding 2: every reviewed CNF wrapper disables the loader (Verified)

All 29 `launch-cnf*.sh` wrappers in the maintainer's reviewed runtime tree,
including every Play and Record wrapper pinned by a registered adapter, export
`LARP_NO_MODS=1` unconditionally, after the launcher's environment is applied.
Because the adapters pin the wrapper SHA-256, this holds for every installation
the launcher will start. For the pinned
v1.2.4 Play wrapper (`a592fc27…`) this is line 264; for v1.2.3 (`ca3bb0b5…`)
line 263; for v1.1.7 (`abe19e8d…`) line 258. The launcher cannot override it,
and must not try: the wrapper bytes are pinned and changing them invalidates
review.

The wrapper's Bubblewrap layout also matters for any future enablement
(Verified from the same wrappers):

- `larp.exe` is bind-mounted read-only at `/app-cnf/larp.exe`, inside a
  directory the wrapper creates (`--dir /app-cnf`). So `<exe-dir>\mods` is
  `/app-cnf/mods` and the "larp root" folder is `/mods`; neither exists today.
- `%LOCALAPPDATA%` lives in the Wine prefix under `state/prefix-cachyos`, which
  is a **writable, persistent** bind (`--bind "$base/state" /home/cnf/state`).
- The game is mounted read-only at `/game`; replacement shaders read-only at
  `/app-cnf/shader-replace`; network is loopback-only (sandbox probe in
  [RUNTIME-INTEGRATION.md](RUNTIME-INTEGRATION.md)).
- Saves are the writable `state/data-v124` (older profiles are masked by
  `--tmpfs`).

**Consequence:** with today's reviewed wrappers no supported runtime loads a
mod. Mod support for CNF requires a newly reviewed wrapper (or reviewed wrapper
mode) owned by the runtime lifecycle work. See the design document for the
exact contract.

## Finding 3: VIctory-xmem has no mod mechanism (no mechanism found)

A search of `lobomfz/VIctory-xmem` (local clone at `37bb30f`, upstream tree at
`main` `fb940ae57d36`, 2026-12-11) found no plugin loader, mods folder, asset
override or `.asi` handling. `LoadLibrary*` appears only as the HLE
implementation of the title's own DLL loads (`crates/victory-hle/src/modules/kernel.rs`)
and as a Windows-only timing helper. Directory variables are limited to cache,
data, game, FidelityFX and GPUVM folders.

**Status:** Unsupported. The Mods page must show "Mods unavailable for this
runtime" for VIctory adapters.

## Finding 4: other "mod-like" mechanisms in CNF

| Mechanism | Evidence | Classification |
| --- | --- | --- |
| Replacement shaders (`LARP_SHADER_REPLACE`, `<hash>.<stage>.dxil` plus `.views`/`.interface`) | `crates/larp-gpu/src/shader_replace.rs` | **Protected.** The reviewed adapters pin the whole directory (`shaderSet.digest`, 247 files); a single changed file blocks launch. Not a user mod surface. |
| MFG Unlocker (`winmm.dll`, `MFGUnlocker.dll`, `mfg\` folders, `LARP_MFG_UNLOCKER*`) | `mods.rs` `load_mfg` | **Unsupported.** NVIDIA-specific, beside-executable proxy loading; the reviewed AMD wrappers do not provide those folders. |
| `winmm.dll` proxy beside `larp.exe` | `mods.rs` `load_winmm` | **Unsupported / protected.** `/app-cnf` is wrapper-owned; placing a proxy there would change reviewed runtime files. |
| Streamline / DLSS / FSR / DittoSR folders (`LARP_STREAMLINE_DIR`, `LARP_DLSS_PATH`, …) | env-variable search in `apps/` and `crates/` | **Unsupported.** Runtime dependencies, pinned or wrapper-provided, not mods. |
| Controls (`LARP_CONTROLS_INI`) and input scripts (`LARP_INPUT_SCRIPT`) | env-variable search | **Out of scope for M01–M07.** Configuration, not a mod; a later settings feature. |
| Trainer integration (`LARP_TRAINER=1`, Z-ROX shared page) | `docs/controls-and-input.md` §4 at v1.2.4 | **Unsupported.** Third-party trainers are native plugins with extra runtime hooks; nothing is reviewed. |
| Game archive / loose-asset overrides (e.g. replacing `.rpf` contents) | No redirect or override path found; `.rpf` appears only in DirectStorage tests | **Unsupported (no mechanism found).** `/game` is read-only and pinned files (`requiredFiles`) are checked. |

## Finding 5: the pinned v1.3.1 release (Verified, 2026-12-12)

PR #3 recorded reviewed pin evidence for the immutable `larpcity/larp` v1.3.1
release (tag commit `01a5913403c7`, Linux/Proton FULL archive
`f290cb84…`; see [RUNTIME-LIFECYCLE-DESIGN.md](RUNTIME-LIFECYCLE-DESIGN.md)).
What that release means for a mod contract:

```bash
gh api "repos/larpcity/larp/contents/apps/larp/src/mods.rs?ref=v1.3.1" --jq .sha
# 81bdd9461f08e53c1b0256bb6bfe59f400ef502c
unzip -l larp-v1.3.1-linux-linux-FULL.zip   # the archive PR #3 verified
```

- **Loader:** the same three folders, the same `LARP_NO_MODS=1` switch, the
  same per-folder byte-order sort and lower-cased name deduplication. The
  loop moved into `load_folders`, which adds the ViceHook rule of Finding 1:
  `.asi` files in a folder with `ViceHook.dll` wait for it and are left to it
  once it loads (it loads them from a copy in `%TEMP%`).
- **Archive layout:** `Larp/bin/larp.exe`, so the loader's folders are
  `Larp/mods`, `Larp/bin/mods` and the prefix's `%LOCALAPPDATA%\larp\mods`.
  The archive ships none of them, and no `ViceHook.dll`, `winmm.dll`,
  OptiScaler or MFG Unlocker file.
- **No disable by default:** upstream's `Larp/linux/run.sh` starts
  `larp.exe` through Proton (`umu-run`) with its own prefix and does not set
  `LARP_NO_MODS`. A reviewed vanilla wrapper for this release must set it
  itself, as every reviewed CNF wrapper does today (Finding 2).
- **Native code found without a mods folder** (`apps/larp/src/fgtools.rs`):
  from v1.3.x, MFG Unlocker is picked up when nobody asked for it, from
  `<bin>\mfg`, `<root>\mfg` or as `winmm.dll` beside `larp.exe`; and
  OptiScaler is picked up under any of nine proxy names beside `larp.exe`
  (`dxgi.dll`, `winmm.dll`, `version.dll`, `dbghelp.dll`, `d3d12.dll`,
  `wininet.dll`, `winhttp.dll`, `OptiScaler.dll`, `OptiScaler.asi`). These
  look only in the runtime tree, never in `%LOCALAPPDATA%`, so a deployment
  bound at a `mods` folder cannot place one. They apply to vanilla sessions
  too, so they are a runtime review item, not a mod one: the reviewed
  wrapper keeps the folder of `larp.exe` and its parent read-only, and
  whether an extra file placed there is detected depends on the
  descriptor's installation check (PR #3).

**Contract candidates.** A `ModContract` is accepted only for a reviewed
descriptor with a pinned wrapper (A10), so:

| Runtime | Reviewed descriptor | What the first contract still needs |
| --- | --- | --- |
| CNF v1.2.4-amd (`cnf-v124-amd`) | Yes, wrapper `a592fc27…` pinned | The S3 modded wrapper only. Loader blob identical to upstream; no ViceHook rule. |
| CNF v1.3.1 (pinned archive) | No: the owner's copy runs as an imported user descriptor, which can never carry a contract | A reviewed descriptor and vanilla wrapper first (PR #3, managed installation evaluation), then S3; the contract lists `asiHosts: ["vicehook.dll"]`, and the mount may need a new `SandboxMount` variant if the wrapper keeps the `Larp/bin` layout instead of `/app-cnf`. |

Either way the S3 wrapper reads the installation from `VI_INSTALLATION_ROOT`,
binds the deployment read-only at the larp-root `mods` folder, masks the
other two folders, runs with an isolated prefix from the modded state slots,
and keeps every vanilla mount, mask and network restriction.

## Compatibility summary

| Runtime | Mod format | Loader in source | Loader reachable under reviewed wrapper | Verdict |
| --- | --- | --- | --- | --- |
| CNF v1.1.6 / v1.1.7-amd | — | No | — | Unsupported |
| CNF v1.1.8-stream | `.dll` / `.asi` | Yes | No (`LARP_NO_MODS=1`) | Possible after wrapper review |
| CNF v1.2.3-amd / v1.2.4-amd | `.dll` / `.asi` | Yes | No (`LARP_NO_MODS=1`) | Possible after wrapper review — **recommended first contract** |
| CNF v1.3.x (no reviewed adapter yet) | `.dll` / `.asi` + ViceHook-hosted `.asi` | Yes | No adapter; upstream `run.sh` loads mods (Finding 5) | Possible after a reviewed descriptor and wrapper for the v1.3.1 pin |
| VIctory-xmem (all) | — | No mechanism found | — | Unsupported |

Mod-level compatibility (whether a given plugin works with a given build) is
**unknown** in every case: the loader has no metadata, and nothing upstream
records plugin/runtime compatibility. The launcher can only detect structural
incompatibility (not an x64 PE DLL; it cannot load into the x64 `larp.exe`).

## Directory layout and protected files

Launcher-side layout (proposed, see the design): mods are stored and staged in
launcher-owned data, never inside a runtime installation or the game directory.

Protected (never written, replaced or shadowed by a mod; Verified from the
adapters and wrappers):

- Everything under the configured game directory, in particular each adapter's
  `requiredFiles` (`GTA6-Build/game_scarlett_master.exe`, `shaders.rpf`).
- Each adapter's `wrapper`, `binary`, `shaderSet.path`, `recording.wrapper`,
  `recording.requiredFiles`, `cacheRoot` and `savePath`.
- Wrapper-provided runtime DLLs bound into `/app-cnf`: `d3d12.dll`,
  `d3d12core.dll`, `dxgi.dll`, `d3dcompiler_47.dll`, the FidelityFX SDK DLLs.
- File names that would collide with those DLLs or with loader-special names
  (`winmm.dll`, `MFGUnlocker.dll`, `sl.*.dll`) even inside the mods folder
  (Assumption: loading a second module with such a name by full path is at best
  undefined in Wine; rejecting it costs nothing).

## Non-destructive overlays and staging

- **Possible (Assumption, strong):** the loader reads plain folders by path, and
  the wrapper already composes the sandbox from bind mounts. A reviewed wrapper
  mode can bind a launcher-staged directory read-only at `/app-cnf/mods` and
  mask the two other search folders (`/mods` does not exist; mount an empty
  `--tmpfs` over `%LOCALAPPDATA%\larp\mods` in the prefix). The runtime tree,
  game directory and pinned files stay untouched, so "disable all mods" and
  rollback are pointer changes rather than file restores.
- **Needed proof (M07):** a real session showing the bound folder is the only
  one the loader reads, using a lawful test plugin (see below).
- **Rejected alternative:** copying plugins into the runtime installation or
  the Wine prefix. It mutates user-owned trees, survives into vanilla sessions
  and lets a writable persistent folder (`%LOCALAPPDATA%\larp\mods`) become an
  unreviewed injection path.

## Load order and dependencies

- **Load order (Verified):** fixed by the runtime: folder precedence, then file
  name order inside a folder, first file name wins. There is no user-settable
  order. Renaming a plugin to change order is unsafe (plugins commonly look for
  their own file name or companion files). The launcher therefore **displays**
  the effective order and does not offer reordering (M04: "only where the
  runtime supports them").
- **Dependencies (Verified absent upstream):** the runtime knows none. Any
  dependency, conflict or compatibility statement comes from an optional
  launcher-side manifest written by the mod author or the user, and is shown as
  a declaration, never as verified compatibility. Unknown stays "Unknown".
- **ASI host (Verified, v1.3.0+ only):** relevant only once a v1.3.x adapter is
  reviewed. For v1.2.x the launcher must warn that a bundled `ViceHook.dll`
  does not change how `.asi` files are loaded.

## Vanilla and modded coexistence

- **Verified:** today's wrapper always launches vanilla (`LARP_NO_MODS=1`).
- **Design consequence:** the vanilla path stays exactly the current reviewed
  wrapper. A modded session uses a separate reviewed wrapper mode. Choosing
  vanilla never depends on undoing a deployment, so vanilla and modded sessions
  coexist by construction.
- **Saves (Assumption → requirement):** a plugin runs with write access to the
  active save profile. Modded sessions should use a separate save profile
  (e.g. `data-v124-modded`, masked like the older profiles), or at minimum a
  mandatory, labelled pre-session snapshot. The separate profile needs wrapper
  support; it is listed as a required shared interface.

## Security, integrity and save safety

- A mod is **arbitrary native code**. It runs inside the same Bubblewrap
  sandbox as the game: loopback-only network, read-only game and runtime
  mounts, writable runtime state (Wine prefix, caches, active save profile).
  Wine is not a security boundary; Bubblewrap is. A mod can corrupt saves and
  caches, read anything mounted into the sandbox, and crash the session.
- Requirements derived from this:
  1. Explicit, per-mod-version execution consent bound to the file digests
     (roadmap M06). Changing a byte revokes consent.
  2. Modded sessions only with the sandboxed execution path the wrapper
     provides; never weaken or bypass Bubblewrap, pins or masks to load a mod.
  3. Never auto-run installers (`.exe`, `.msi`, `.bat`, `.cmd`, `.ps1`, `.sh`,
     `.vbs`, …); reject them on import.
  4. Archive import must reject traversal, links, special files and oversized
     content (the existing `lifecycle::safe_extract_generic` already does).
  5. The launcher reads plugin bytes only to hash them and inspect the PE
     header; it never loads or executes them.
  6. Integrity: the staged mod folder is built from content-addressed,
     read-only library copies and its digest is checked immediately before
     launch, like `ShaderSet::verify`.
- Shader caches: plugins can change rendering; caches are keyed by the runtime
  and may be polluted by a modded session. Assumption: low risk because
  replacement shaders are pinned and the translation cache is keyed by program
  hash; a separate modded cache slot is still recommended and listed as an
  interface request.

## Lawful test fixtures

- Repository fixtures are synthetic: JSON manifests and file listings, plus
  generated placeholder bytes with a hand-built minimal PE header in tests. No
  third-party plugin is committed.
- For M07 real acceptance, the proposed fixture is a **self-built test plugin**:
  a minimal x64 DLL compiled from source in this repository's test tooling
  (or the runtime agent's), whose `DllMain` only writes a marker line to the
  log. It is MPL-2.0, contains no game code and proves the loader path end to
  end without depending on third-party trainers. Building it needs a Windows
  x64 cross toolchain (the builder already uses cargo-xwin); this is deferred
  until the wrapper contract exists.

## Open questions for the runtime lifecycle owner

1. Will a reviewed "modded" wrapper mode for CNF v1.2.4-amd be produced, and
   with which mount contract (see design §Shared interfaces)?
2. Can the modded mode use its own save profile and cache slot?
3. Should the adapter descriptor gain a `mods` capability block, or should
   capability live in a separate reviewed compatibility catalogue (C01)?
4. Will `lifecycle::safe_extract_generic` and the staging/transaction helpers
   remain the shared extraction and transaction primitives after C02?
