# Build community runtimes from source

Status: design, awaiting owner approval (2026-12-16)

## Intent

The owner wants to install a community runtime without downloading the
project's prebuilt release package. Those packages are only checked against a
digest published by the same server that hosts them, so they cannot be
verified independently. A source build runs code you can read, built on your
own machine.

## Goals

- A **Build from source** choice next to **Install** on the Runtimes page for
  VODKA and LarpCity.
- Nothing comes from the release package. The program and its shaders are
  built from the project's source. Third-party runtime files come from their
  original publishers, checked against SHA-256 digests written into the
  launcher.
- After the build, the install works exactly like a downloaded one: the same
  `vi-launch.sh`, descriptor, Graphics settings, saves, mods and startup
  refresh.
- **Update** on a source install builds the newest release again.

## Non-goals

- VIctory Bogdy. It only has a Windows PowerShell build script, so it stays
  download-only.
- Building a branch or an arbitrary commit. A build uses the tag of the
  newest release, the same one **Install** would download.
- Installing the toolchain. The launcher checks for it and names what is
  missing.
- Sandboxing the build. It needs the network (crates, and `cargo-xwin`'s
  Microsoft SDK download) and runs the project's own scripts.

## Anti-goals

- A build that silently falls back to the release package.
- A third-party file taken from anywhere other than its publisher, or one
  that doesn't match the pinned digest.

## Approaches considered

1. **Build from source; get third-party files from their publishers
   (chosen).** This is the only approach where nothing comes from the
   release package. The cost is that the pins need a launcher update when a
   project moves to a newer DLSS, FSR or Agility SDK.
2. Build only the program and take the rest from the release package.
   Dropped: it still downloads the release.
3. Build, then compare against the published `larp.exe` digest. Dropped:
   Rust builds are rarely byte-identical on another machine.

## What each runtime needs (checked against the v1.3.1 and v0.7.6 packages)

**VODKA** (`skuza-oss/vodka`, GitHub):
- `linux/build.sh` cross-compiles `vodka.exe` and compiles `shader-replace/`.
- The package's other files (`linux/`, `scripts/`, `bindings.ini`,
  `licenses/`) are in the source tree.
- Its `setup.sh` fetches Microsoft's shader compiler with a pinned SHA-256.
- `vodka-launcher.exe` (its Tauri launcher) is not needed.

**LarpCity** (`larpcity/larp`, git.larpcity.xyz):
- `linux/build.sh` builds `larp.exe` and `shader-replace/`.
- The `Larp/` scripts and docs are in the source tree.
- Third-party files in the v1.3.1 package, and their publishers:

| Files | Version | Publisher source |
| --- | --- | --- |
| `bin/D3D12/D3D12Core.dll`, `d3d12SDKLayers.dll` | Agility SDK 1.620.2 | NuGet `Microsoft.Direct3D.D3D12` 1.620.2 (`build/native/bin/x64/`); `apps/larp/src/agility.rs` names the version |
| `bin/dlss/nvngx_dlss*.dll` (3 files) | 310.9.16 | GitHub `NVIDIA/DLSS` tag `v310.9.16`, `lib/Windows_x86_64/rel/` (sizes match) |
| `bin/fsr/amd_fidelityfx_*_dx12.dll` (3 files) | loader 2.3.0, upscaler 4.1.2, FG 4.0.2 (build 4555) | GitHub `GPUOpen-LibrariesAndSDKs/FidelityFX-SDK` tag `v2.4.0`, `Kits/FidelityFX/signedbin/` (sizes match) |
| `bin/msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll` | 14.50.35719 | Microsoft Visual C++ redistributable, from a versioned download URL |

## Design

**Flow.**
1. On the Runtimes page, VODKA and LarpCity get a second button,
   **Build from source**.
2. The confirmation says what will happen:
   - the project's build scripts run on this computer before the first Play;
   - `cargo-xwin` accepts Microsoft's SDK license and downloads the SDK;
   - the build takes a while and uses several GB.
3. The launcher runs `linux/build.sh --check-deps` first. If tools are
   missing, it lists them with the Arch command (`pacman -S rustup clang lld
   llvm cargo-xwin directx-shader-compiler`) and the rustup line the script
   prints, and stops.

**Source.**
- The tag comes from the same release lookup as **Install**.
- The launcher downloads the forge's source archive for that tag: Gitea
  `/archive/<tag>.tar.gz`, GitHub `/archive/refs/tags/<tag>.tar.gz`.
- It unpacks the archive with the existing safe extraction into
  `runtimes/<id>/build/src`.
- It records the tag, the commit the forge names for it, and the archive's
  SHA-256.

**Build.**
- Runs `bash linux/build.sh` from the source tree, with the user's own rustup
  and cargo caches and `CARGO_TARGET_DIR=runtimes/<id>/build/target`.
- The output streams to the install progress and the session log, and the
  build can be cancelled.
- No `--install-toolchain`.

**Assembly.**
- The launcher stages `app/` in the same layout as the release package, from:
  - the build outputs;
  - the source-tree files listed per runtime in the catalogue;
  - the pinned third-party files, each downloaded from its publisher and
    checked against its digest before use.
- The existing `stage` and `place` then install it, so `state/` is kept and
  the wrapper and descriptor are generated as now.
- A file the layout expects but the build did not produce stops the install
  and changes nothing.

**Pins.**
- Per catalogue entry there is a list of `{ path in app, url, sha256,
  extract-from }`.
- Before building LarpCity, the launcher reads the Agility SDK version
  from `agility.rs`. If it differs from the pin, the build stops with "this
  release needs a newer VI Launcher" instead of shipping a mismatched DLL.

**Record and trust.**
- `vi-install.json` gains `"built": { "tag", "commit", "sourceSha256" }`.
- Provenance reads "Built by VI Launcher from `<forge>/<repo>` at `<tag>`
  (`<commit>`)".
- Trust records the built executable and wrapper digests, as for a
  download.
- **Update** uses the mode the install was made with.

**Disk.**
- `build/` stays after the build so the next update compiles incrementally.
- Settings get a "Remove build files" action.

## Left to the builder

- The exact source-tree file lists per runtime, read from VODKA's
  `linux/package.py` and LarpCity's package layout.
- How to extract the MSVC runtime DLLs from the redistributable. If they
  can't be pinned reliably, fall back to `winetricks vcrun2022` in the prefix
  at first Play and say so.
- Progress parsing (cargo's "Compiling" lines) and cancellation through the
  existing process handling.
- Tests:
  - pins refuse a wrong digest;
  - assembly from a fake build output yields the package layout;
  - a stub `build.sh` that fails or omits a file installs nothing;
  - missing tools are reported;
  - the provenance and install record are written;
  - Update rebuilds.
