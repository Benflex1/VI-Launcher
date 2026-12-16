# Build community runtimes from source

Status: implemented on `feat/source-builds`; approved by the owner 2026-12-16; revised the same day after reading the v1.3.1 and v0.7.6 sources (see "Findings")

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

## Findings that revise this design (2026-12-16)

- **LarpCity's Linux package is not built from the release tag.** `v1.3.1`
  is the NVIDIA Windows line and has no `linux/` folder. The release notes
  say: "Built from … `release/linux-v1.3.1` @ `616b4395f154`". That branch
  exists on git.larpcity.xyz and its head is that commit. A LarpCity build
  therefore reads the `release/linux-<tag>` branch and the commit prefix
  from the chosen release's notes, and stops if the branch head doesn't
  start with it. VODKA builds its release tag.
- **git.larpcity.xyz refuses archive downloads (HTTP 403)**, but `git
  clone` works. Both runtimes are fetched with a shallow `git clone` of the
  ref into a persistent checkout. The record holds the commit hash instead
  of an archive SHA-256.
- **Both `build.sh` scripts write to the checkout's own `target/`** and
  ignore `CARGO_TARGET_DIR`. The checkout stays in `runtimes/<id>/build/src`.
  An update fetches the new ref into it and keeps the ignored `target/`, so
  builds stay incremental.
- **Third-party files needed: only DLSS and FSR for LarpCity**, each checked
  byte for byte against its publisher:
  - `bin/dlss/nvngx_dlss.dll` `d00b5b0a…123e`, `nvngx_dlssd.dll`
    `b49435ae…6cee`, `nvngx_dlssg.dll` `8d59d49b…50c7`, from
    `https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/lib/Windows_x86_64/rel/`;
  - `bin/fsr/amd_fidelityfx_loader_dx12.dll` `e2191d3c…1ecb`,
    `amd_fidelityfx_upscaler_dx12.dll` `aad4fccc…cace`,
    `amd_fidelityfx_framegeneration_dx12.dll` `e6843252…7bb6`, from
    `https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX/signedbin/`.
    LarpCity's own `setup.sh` pins the same three.
- **Not needed:**
  - The Agility SDK, because `agility.rs` says vkd3d-proton reads neither
    of its exports. The version check against `agility.rs` is dropped.
  - The MSVC runtime: VODKA's `vodka.exe` imports the same `MSVCP140` and
    `VCRUNTIME140` DLLs and ships none, so Proton's own are enough.
  - VODKA's `d3dcompiler_47.dll`, which its `setup.sh` fetches from
    Microsoft with a pinned SHA-256.
- **The package files a build needs:**
  - LarpCity: `bin/larp.exe`, `bin/shader-replace/`, `linux/`, `LICENSE`,
    `README.md`, `docs/linux.md` and the six pins. Its Windows helpers
    (`*.cmd`, `*.ps1`, `options.ini`) come from an unpublished packaging
    script, and nothing on Linux uses them.
  - VODKA: the list in its `linux/package.py` (`REQUIRED` plus
    `shader-replace/`).
- "Remove build files" sits on the Runtimes page next to Delete, where the
  install's other actions are, not in Settings.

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
