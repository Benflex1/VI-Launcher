# Build Community Runtimes from Source: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A **Build from source** choice for VODKA and LarpCity. It clones the
release's source, runs the project's own `linux/build.sh`, adds the pinned
DLSS and FSR files from their publishers, and installs the result exactly
like a downloaded package.

**Architecture:** A new module `src-tauri/src/runtime_build.rs` owns the
recipes, the git checkout, the build process, the pins and the assembly into
a `Staged` package. Everything after staging reuses `runtime_install::place`
and `Engine::install_runtime`, which already generate the wrapper and
descriptor, keep `state/` and record trust. `Release` and `Installed` gain an
optional `built` record that changes the provenance and makes Update rebuild.

**Tech Stack:** Rust (Tauri 2 commands, `std::process`, `libc` for process
groups), React + TypeScript + Vitest, the system `git`, and the project's
`bash linux/build.sh`.

**Spec:** `docs/superpowers/specs/2026-12-16-source-builds-design.md`. Its
"Findings" section overrides the earlier "Design" where they differ.

## Global Constraints

- Nothing is taken from the release package. A build that fails never falls
  back to downloading it.
- Third-party files come only from the pin URLs below. Each must match its
  SHA-256 before use.
- No `--install-toolchain`. The launcher reports missing tools and stops.
- Source refs:
  - VODKA (GitHub `skuza-oss/vodka`): `refs/tags/<tag>`.
  - LarpCity (`git.larpcity.xyz`, `larpcity/larp`): `refs/heads/release/linux-<tag>`.
    The release notes must name `` `release/linux-<tag>` @ `<7–40 hex>` ``,
    and the fetched commit must start with that hex.
- Git runs with `-c core.hooksPath=/dev/null`, `GIT_TERMINAL_PROMPT=0` and
  a shallow fetch (`--depth 1 --no-tags`).
- Paths below `runtimes/<id>/`:
  - `build/src` is the checkout, kept across builds;
  - `build/pins` caches the verified pins;
  - `build/build.log` is the last build's output.
- The build inherits the user's environment (rustup, cargo caches) and adds
  `XWIN_ACCEPT_LICENSE=1`, `CARGO_TERM_COLOR=never` and
  `CARGO_TERM_PROGRESS_WHEN=never`.
- Provenance prefix for builds: `Built by VI Launcher from `. Anything that
  checks `Installed by VI Launcher from ` to decide "an install wrote this"
  must accept both prefixes.
- Commits: imperative subject, a body with the change and the verification,
  no AI trailers. Run `npm run check` before each commit.
- Pins (LarpCity only). The URL is `<base><file>`:

| app path | base | sha256 | size |
| --- | --- | --- | --- |
| `bin/dlss/nvngx_dlss.dll` | `https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/lib/Windows_x86_64/rel/` | `d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e` | 58956912 |
| `bin/dlss/nvngx_dlssd.dll` | same | `b49435ae346f227feafe7bbe937d88277ea0ee7323975ec06488f377fdb46cee` | 48343664 |
| `bin/dlss/nvngx_dlssg.dll` | same | `8d59d49b36410dd6b62fef2503a5871d347415bd85d943fa0848563a95dd50c7` | 7506544 |
| `bin/fsr/amd_fidelityfx_loader_dx12.dll` | `https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX/signedbin/` | `e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb` | 39184 |
| `bin/fsr/amd_fidelityfx_upscaler_dx12.dll` | same | `aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace` | 57664272 |
| `bin/fsr/amd_fidelityfx_framegeneration_dx12.dll` | same | `e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6` | 29679376 |

- Recipes. Each line is "from (relative to the checkout) → to (relative to `app/`)":
  - **VODKA:**
    - `target/x86_64-pc-windows-msvc/release/vodka.exe` → `vodka.exe`
    - `target/shader-replace` → `shader-replace` (directory)
    - `LICENSE`, `README.md`, `CHANGELOG.md`, `licenses/D3D12MA-LICENSE.txt`,
      `licenses/D3D12MA-NOTICES.txt`, `licenses/VI-Ultrawide-CREDITS.txt`,
      `linux/common.sh`, `linux/run.sh`, `linux/setup.sh` and
      `linux/README.md`, each to the same path.
  - **LarpCity:**
    - `target/x86_64-pc-windows-msvc/release/larp.exe` → `bin/larp.exe`
    - `target/shader-replace` → `bin/shader-replace` (directory)
    - `linux` → `linux` (directory)
    - `LICENSE`, `README.md` and `docs/linux.md`, each to the same path.
    - The six pins.

## Review Focus

1. **The notes don't name the Linux branch.** This covers notes edited later,
   a new format or a prerelease. The build stops with "The LarpCity
   `<tag>` release notes do not name its Linux source. Nothing was
   installed." Covered in Task 2.
2. **The branch moved after the release.** The head no longer starts with the
   commit the notes name. The build stops and names both commits, and `app/`
   is untouched. Covered in Task 3.
3. **Cancelling mid-build.** Cargo's child processes (rustc, clang-cl) must
   die too, and the slot must be freed so another install can start. Kill
   the process group. Covered in Task 3.
4. **The build exits 0 without its output.** The exe or `target/shader-replace`
   is missing, so assembly stops and nothing is placed. Covered in Task 4.
5. **Update on a built install whose commit is unchanged.** No rebuild. The
   result is "unchanged", and only the launch files are rewritten, as for
   downloads. Covered in Task 5.

---

### Task 1: Build record, provenance and recipes

**Files:**
- Create: `src-tauri/src/runtime_build.rs` (recipes and pins only in this task)
- Modify:
  - `src-tauri/src/main.rs`: add `mod runtime_build;`.
  - `src-tauri/src/runtime_install.rs`: `Release`, `Installed`,
    `CatalogView`, `Entry`, `descriptor()`, `current()`, `place()` and every
    `Release { … }` literal.
  - `src-tauri/src/engine.rs:459,516` and `src-tauri/src/adapters.rs:709`:
    use `ours()`.
  - `src/components/runtimes.tsx:12,83`: accept both prefixes.

**Interfaces (produced):**
- `runtime_install::Built { pub git_ref: String, pub commit: String }`:
  - derives Clone, Debug, PartialEq, Eq, Serialize and Deserialize;
  - uses `#[serde(rename_all = "camelCase")]`;
  - `git_ref` is the short name, e.g. `v0.7.6` or `release/linux-v1.3.1`;
  - `commit` is 40 lowercase hex characters.
- New fields:
  - `Release.built: Option<Built>`;
  - `Installed.built: Option<Built>` with
    `#[serde(default, skip_serializing_if = "Option::is_none")]`;
  - `Installed::release()` copies `built`;
  - `place()` writes `built` into `vi-install.json`.
- `pub const BUILT: &str = "Built by VI Launcher from ";` and
  `pub fn ours(provenance: &str) -> bool` (accepts `PROVENANCE` or `BUILT`).
- `Entry.build: Option<&'static runtime_build::Recipe>`:
  - VODKA gets `Some(&runtime_build::VODKA)`;
  - LarpCity gets `Some(&runtime_build::LARPCITY)`;
  - Bogdy gets `None`.
- `CatalogView.buildable: bool`, set to `entry.build.is_some()`.
- `runtime_build::Recipe` has these fields:
  - `branch: bool`: true for the `release/linux-<tag>` branch;
  - `exe: (&'static str, &'static str)`;
  - `copies: &'static [(&'static str, &'static str)]`;
  - `dirs: &'static [(&'static str, &'static str)]`;
  - `pins: &'static [Pin]`.
- `runtime_build::Pin { path: &'static str, url: &'static str, sha256: &'static str, size: u64 }`.
- `current(installed, release)`:
  - when `release.built` is `Some`, it is true only if
    `installed.built.commit == release.built.commit`;
  - otherwise it keeps today's rule.

- [ ] **Step 1: Write failing tests in `runtime_install.rs` tests**

```rust
#[test]
fn a_built_release_names_its_source_and_commit_and_is_ours() {
    let mut release = sample("larp-v1.3.1-linux-linux-FULL.zip", b"x");
    release.tag = "v1.3.1".into();
    release.built = Some(Built { git_ref: "release/linux-v1.3.1".into(), commit: "616b4395f154fcd0c8fc456225a0d1020d921add".into() });
    let larpcity = entry("larpcity").unwrap();
    let provenance = descriptor(larpcity, &release)["provenance"].as_str().unwrap().to_owned();
    assert_eq!(provenance, "Built by VI Launcher from https://git.larpcity.xyz/larpcity/larp at v1.3.1 (release/linux-v1.3.1 @ 616b4395f154)");
    assert!(ours(&provenance) && ours("Installed by VI Launcher from x") && !ours("My own build"));
    let installed = Installed { tag: "v1.3.1".into(), built: release.built.clone(), ..Default::default() };
    assert!(current(Some(&installed), &release));
    let mut moved = release.clone();
    moved.built.as_mut().unwrap().commit = "0".repeat(40);
    assert!(!current(Some(&installed), &moved));
    assert!(!current(Some(&Installed { tag: "v1.3.1".into(), ..Default::default() }), &release), "a download is not the build");
}

#[test]
fn only_vodka_and_larpcity_can_be_built_and_pins_are_well_formed() {
    let data = tempfile::tempdir().unwrap();
    let buildable: Vec<_> = catalog(data.path()).into_iter().filter(|item| item.buildable).map(|item| item.id).collect();
    assert_eq!(buildable, ["vodka", "larpcity"]);
    for pin in runtime_build::LARPCITY.pins {
        assert!(pin.url.starts_with("https://raw.githubusercontent.com/") && pin.url.ends_with(pin.path.rsplit('/').next().unwrap()));
        assert_eq!(pin.sha256.len(), 64);
    }
    assert_eq!(runtime_build::LARPCITY.pins.len(), 6);
    assert!(runtime_build::VODKA.pins.is_empty());
}
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml built_release only_vodka_and_larpcity`.
Expected: compile errors (`Built`, `ours` and `buildable` don't exist).

- [ ] **Step 3: Implement the interfaces above**

The provenance for a built release is
`format!("{BUILT}{} at {} ({} @ {})", entry.web(), tag, built.git_ref, &built.commit[..12])`.
Fill the recipes and pins from Global Constraints. `Installed` gains
`Default`. Replace every `starts_with(runtime_install::PROVENANCE)` with
`runtime_install::ours(..)`. In `runtimes.tsx`, test either prefix.

- [ ] **Step 4: Run the tests and see them pass**

Run: `npm run check`. Expected: all pass.

- [ ] **Step 5: Commit** "Record how a runtime was built and accept built installs as the launcher's own".

### Task 2: Which source to build

**Files:**
- Modify:
  - `src-tauri/src/runtime_build.rs`
  - `src-tauri/src/runtime_install.rs`: make `fetch_text`, `curl`,
    `sha256_file`, `report` and `api_url` `pub(crate)`.

**Interfaces:**
- Consumes `Entry.build` and `Recipe.branch` from Task 1.
- Produces:
  - `pub fn git_url(entry: &Entry) -> String`, which is
    `format!("{}.git", entry.web())`, e.g. `https://github.com/skuza-oss/vodka.git`;
  - `pub fn source_ref(entry: &Entry, tag: &str, notes: &str) -> Result<(String, Option<String>), String>`,
    returning the full ref and the expected commit prefix;
  - `pub fn release_notes(tools: &Tools, entry: &Entry, tag: &str) -> Result<String, String>`.
    For `Source::LarpCity` it GETs `/api/v1/repos/{repo}/releases/tags/{tag}`
    and returns `body`. For GitHub it returns an empty string without a
    request.

- [ ] **Step 1: Write failing tests**

```rust
#[test]
fn vodka_builds_its_tag_and_larpcity_the_linux_branch_its_notes_name() {
    let vodka = runtime_install::entry("vodka").unwrap();
    assert_eq!(source_ref(vodka, "v0.7.6", "").unwrap(), ("refs/tags/v0.7.6".into(), None));
    let larpcity = runtime_install::entry("larpcity").unwrap();
    let notes = "Built from `release/v1.3.1` @ `01a5913403c7`, `release/amd-v1.3.1` @ `87f901788e88` and `release/linux-v1.3.1` @ `616b4395f154` (each = its `rc.4`).";
    assert_eq!(source_ref(larpcity, "v1.3.1", notes).unwrap(),
        ("refs/heads/release/linux-v1.3.1".into(), Some("616b4395f154".into())));
    let error = source_ref(larpcity, "v1.3.1", "Built from `release/v1.3.1` @ `01a5913403c7`.").unwrap_err();
    assert!(error.contains("do not name its Linux source") && error.contains("Nothing was installed"), "{error}");
    assert!(source_ref(larpcity, "v1.3.1", "`release/linux-v1.3.1` @ `zz`").is_err());
    assert!(source_ref(runtime_install::entry("victory-bogdy").unwrap(), "v2.4.0", "").is_err());
    assert_eq!(git_url(larpcity), "https://git.larpcity.xyz/larpcity/larp.git");
}
```

- [ ] **Step 2: Run it and see it fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml vodka_builds_its_tag`.
Expected: compile error.

- [ ] **Step 3: Implement `source_ref`, `git_url` and `release_notes`**

Match `` `release/linux-<tag>` @ `<hex>` `` with plain string search, not a
new dependency. The hex must be 7–40 characters in `[0-9a-f]`.

- [ ] **Step 4: Run it and see it pass**

- [ ] **Step 5: Commit** "Find the source a runtime release was built from".

### Task 3: Checkout and build, with progress and cancel

**Files:**
- Modify:
  - `src-tauri/src/runtime_build.rs`
  - `src-tauri/src/cancel.rs`: `cancel()` is no longer `#[cfg(test)]`;
    update its doc line.
  - `src-tauri/src/runtime_install.rs`: `Slot::claim` stores a fresh
    `CancelToken` in a `static CANCEL: Mutex<Option<CancelToken>>`, and
    `Drop` clears it. Add `pub fn cancel_install()` and
    `pub fn install_token() -> CancelToken`.

**Interfaces (produced):**
- `pub fn checkout(tools: &Tools, url: &str, dir: &Path, git_ref: &str, expect: Option<&str>, cancel: &CancelToken) -> Result<String, String>`
  returns the 40-hex commit. The algorithm:
  1. Without `dir/.git`: run `git init -q dir`, then
     `git -C dir remote add origin <url>`. Otherwise:
     `git -C dir remote set-url origin <url>`.
  2. `git -C dir fetch -q --depth 1 --no-tags origin <git_ref>`.
  3. `git -C dir checkout -q --force --detach FETCH_HEAD`.
  4. `git -C dir clean -q -ffd`. Without `-x`, the ignored `target/` stays.
  5. `git -C dir rev-parse HEAD`.
  6. If `expect` doesn't prefix the commit, return
     `"The {ref} branch is now at {commit12}, not {expect} as the release notes say. Nothing was installed."`.
     The checkout is left as it is; the next build resets it.
- `pub fn check_tools(tools: &Tools, src: &Path) -> Result<(), String>`:
  - runs `bash linux/build.sh --check-deps` in `src`;
  - on failure, returns the script's stderr, then
    `"On Arch Linux: sudo pacman -S rustup clang lld llvm cargo-xwin directx-shader-compiler"`;
  - a missing `git` or `bash` is reported through `tools.command`.
- `pub fn build(tools: &Tools, entry: &Entry, src: &Path, log: &Path, cancel: &CancelToken) -> Result<(), String>`:
  - runs `bash linux/build.sh` with the environment from Global Constraints;
  - writes stdout and stderr to `log`;
  - for each line starting with `Compiling `, calls
    `report(entry.id, &format!("Building · {line}"), n, 0)`;
  - on failure, returns
    `"The {name} build failed. The last lines of {log}:\n{last 20 lines}"`;
  - on cancel, returns `cancel::CANCELLED`.
- The private helper `fn run(command: Command, log: &Path, cancel: &CancelToken, on_line: impl FnMut(&str)) -> Result<ExitStatus, String>` is shared by the steps above:
  - it spawns with `process_group(0)` and polls `try_wait` every 200 ms;
  - on cancel, it sends `libc::kill(-pid, SIGTERM)`, then `SIGKILL` after 5 s.

- [ ] **Step 1: Write failing tests**

They use a local bare repo made with `git init`, `commit` and `tag`, and a
stub `linux/build.sh`:

```rust
#[test]
fn a_checkout_follows_the_ref_and_keeps_the_build_output() {
    // upstream repo with linux/build.sh, tag v1 → commit A, then tag v2 → commit B
    let commit_a = checkout(&tools, upstream_url, &src, "refs/tags/v1", None, &token).unwrap();
    fs::create_dir_all(src.join("target")).unwrap(); fs::write(src.join("target/keep"), b"x").unwrap();
    fs::write(src.join("stray.txt"), b"x").unwrap();
    let commit_b = checkout(&tools, upstream_url, &src, "refs/tags/v2", None, &token).unwrap();
    assert_ne!(commit_a, commit_b);
    assert!(src.join("target/keep").exists(), "ignored target/ survives");
    assert!(!src.join("stray.txt").exists(), "untracked files are cleaned");
    let error = checkout(&tools, upstream_url, &src, "refs/tags/v2", Some("0000000"), &token).unwrap_err();
    assert!(error.contains("not 0000000") && error.contains("Nothing was installed"));
}

#[test]
fn a_failing_or_cancelled_build_reports_and_stops_its_children() {
    // stub build.sh: `echo "   Compiling larp-gpu v0.1.0"; exit 3`
    let error = build(&tools, vodka, &src, &log, &CancelToken::new()).unwrap_err();
    assert!(error.contains("The VODKA build failed") && error.contains("Compiling larp-gpu"));
    // stub build.sh: `sleep 300 & echo $! > child.pid; wait`
    let token = CancelToken::new();
    let canceller = token.clone();
    std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(500)); canceller.cancel(); });
    assert_eq!(build(&tools, vodka, &src, &log, &token).unwrap_err(), crate::cancel::CANCELLED);
    let child: i32 = fs::read_to_string(src.join("child.pid")).unwrap().trim().parse().unwrap();
    assert_ne!(unsafe { libc::kill(child, 0) }, 0, "the build's own children are gone");
}

#[test]
fn missing_build_tools_are_named_with_the_arch_command() {
    // stub build.sh: `[[ $1 == --check-deps ]] && { echo "Missing cargo-xwin." >&2; exit 1; }`
    let error = check_tools(&tools, &src).unwrap_err();
    assert!(error.contains("Missing cargo-xwin.") && error.contains("pacman -S rustup clang lld llvm cargo-xwin directx-shader-compiler"));
}
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml runtime_build`.
Expected: compile error.

- [ ] **Step 3: Implement `checkout`, `check_tools`, `build`, `run` and the cancel slot**

- [ ] **Step 4: Run them and see them pass**

Run: `npm run check`. Expected: all pass, and no test leaves a `sleep`
process behind.

- [ ] **Step 5: Commit** "Check out and build a runtime's source, with progress and cancel".

### Task 4: Pins and assembly into a staged package

**Files:**
- Modify:
  - `src-tauri/src/runtime_build.rs`
  - `src-tauri/src/runtime_install.rs`: add
    `pub(crate) fn staging(data: &Path, id: &str) -> Result<StagingDir, String>`,
    taken out of `stage()`, and
    `pub(crate) fn staged(dir: StagingDir, package: String) -> Staged`.
    Export `binary()` and `linux_script()` as `pub(crate)`.

**Interfaces (produced):**
- `pub fn fetch_pins(tools: &Tools, recipe: &Recipe, cache: &Path, cancel: &CancelToken, fetch: impl Fn(&Pin, &Path) -> Result<(), String>) -> Result<(), String>`:
  - a cached file whose SHA-256 matches is kept;
  - otherwise `fetch` downloads to `<file>.part`, with `--max-filesize size`;
  - a mismatch removes the part and returns
    `"{file} from {url} does not match its pinned SHA-256. Nothing was installed."`.
  - Production passes a closure that runs `curl` into the path.
- `pub fn assemble(data: &Path, entry: &Entry, recipe: &Recipe, src: &Path, pins: &Path) -> Result<Staged, String>`:
  - copies `exe`, `copies` and `dirs` from `src`, and the pins from `pins`,
    into `<staging>/app`;
  - copies regular files and directories only;
  - a symlink anywhere is refused: "`{path}` is a link. Nothing was installed.";
  - a missing source returns
    `"The {name} build did not produce {from}. Nothing was installed."`;
  - after copying, it checks that `binary(entry)` and `linux_script(entry)`
    exist, the same check as `stage()`;
  - `.sh` files get mode 0o755, everything else 0o644.

- [ ] **Step 1: Write failing tests**

```rust
#[test]
fn a_build_output_is_assembled_in_the_package_layout() {
    // fake LarpCity checkout: target/x86_64-pc-windows-msvc/release/larp.exe, target/shader-replace/a.compute.dxil,
    // linux/{run.sh,setup.sh,tests/x.sh}, LICENSE, README.md, docs/linux.md; pins dir with the six names
    let staged = assemble(data, larpcity, &LARPCITY, &src, &pins).unwrap();
    let root = runtime_install::place(data, larpcity, &built_release, staged).unwrap();
    for path in ["app/bin/larp.exe", "app/bin/shader-replace/a.compute.dxil", "app/linux/run.sh", "app/linux/tests/x.sh",
                 "app/docs/linux.md", "app/bin/dlss/nvngx_dlss.dll", "app/bin/fsr/amd_fidelityfx_loader_dx12.dll"] {
        assert!(root.join(path).is_file(), "{path}");
    }
    assert_eq!(fs::metadata(root.join("app/linux/run.sh")).unwrap().permissions().mode() & 0o777, 0o755);
    let record: Installed = storage::json(&root.join("vi-install.json")).unwrap();
    assert_eq!(record.built, built_release.built);
}

#[test]
fn a_missing_output_a_link_or_a_wrong_pin_installs_nothing() {
    // no larp.exe → "did not produce target/x86_64-pc-windows-msvc/release/larp.exe"
    // linux/run.sh is a symlink → "is a link"
    // fetch closure writes wrong bytes → "does not match its pinned SHA-256", no file left in cache
    // in every case: runtime_install::root(data, "larpcity") does not exist
}
```

- [ ] **Step 2: Run them and see them fail**

- [ ] **Step 3: Implement `fetch_pins`, `assemble` and the helpers in `runtime_install`**

- [ ] **Step 4: Run them and see them pass**

Run: `npm run check`. Expected: all pass.

- [ ] **Step 5: Commit** "Assemble a built runtime with pinned DLSS and FSR from their publishers".

### Task 5: Commands: build, update, cancel, remove build files

**Files:**
- Modify:
  - `src-tauri/src/runtime_build.rs`: `build_and_stage`, `remove_build_files`.
  - `src-tauri/src/commands/runtimes.rs`: commands.
  - `src-tauri/src/main.rs`: register them.
  - `src-tauri/src/tests.rs`: engine test.

**Interfaces (produced):**
- `pub fn build_and_stage(tools: &Tools, data: &Path, entry: &Entry, release: Release, installed: Option<&Installed>, cancel: &CancelToken) -> Result<(Release, Option<Staged>), String>`:
  - phases, reported through `report`: "Getting the source", "Checking
    build tools", "Building · …", "Fetching DLSS and FSR", "Assembling";
  - order: `release_notes` → `source_ref` → `checkout` → set
    `release.built`;
  - if `current(installed, &release)` and the descriptor exists, return
    `(release, None)` without building;
  - otherwise `check_tools` → `build` → `fetch_pins` → `assemble`.
- `pub fn remove_build_files(data: &Path, id: &str) -> Result<u64, String>`:
  - deletes `runtimes/<id>/build` with `staging::remove_tree` and returns
    the bytes freed;
  - a missing folder returns 0.
- Commands, all returning `Result`:
  - `build_runtime(id) -> InstallOutcome`. It mirrors `install_runtime`:
    mock refused, no active session, `Slot::claim`, the build in
    `spawn_blocking`, then `engine.install_runtime(entry, &release, staged)`.
  - `cancel_runtime_install() -> ()`.
  - `remove_build_files(id) -> u64`. It is refused while that runtime's
    slot is held.
- `install_runtime(id)`: when `installed(data, id).built.is_some()`, it
  delegates to the same code path as `build_runtime`, so Update keeps the
  mode.

- [ ] **Step 1: Write a failing engine test in `tests.rs`**

```rust
#[test]
fn a_built_runtime_installs_like_a_download_and_names_its_source() {
    // stage via runtime_build::assemble from a fake VODKA checkout, release.built = Some(..)
    let id = state.install_runtime(vodka, &release, Some(staged)).unwrap();
    let runtime = state.adapter(&id).unwrap();
    assert!(runtime.provenance.starts_with("Built by VI Launcher from https://github.com/skuza-oss/vodka at v0.7.6 ("));
    assert!(state.registry.accepted(runtime).is_some(), "trusted at once, as a download is");
    // Rebuilding the same commit stages nothing; the launch files are rewritten.
    state.install_runtime(vodka, &release, None).unwrap();
    assert!(runtime_build::remove_build_files(&data, "vodka").unwrap() > 0);
    assert!(!root.join("build").exists() && root.join("app/vodka.exe").exists());
}
```

- [ ] **Step 2: Run it and see it fail**

- [ ] **Step 3: Implement `build_and_stage`, `remove_build_files` and the three commands; register them**

- [ ] **Step 4: Run it and see it pass**

Run: `npm run check`. Expected: all pass.

- [ ] **Step 5: Commit** "Add Build from source, cancel and Remove build files to the backend".

### Task 6: Runtimes page

**Files:**
- Modify:
  - `src/lib/api.ts`:
    - `CatalogRuntime.buildable: boolean`;
    - `installed.built?: { gitRef: string; commit: string } | null`;
    - `buildRuntime(id)`, `cancelRuntimeInstall()` and
      `removeBuildFiles(id) => Promise<number>`.
  - `src/components/runtime-install.tsx`
  - `src/components/runtimes.test.tsx`

**Behaviour:**
- **Build from source** (outline, `Hammer` icon) appears when `buildable`.
  It opens an `alertdialog` labelled `Build {name} from source?` with this
  text:

  > VI Launcher downloads {name}'s source for its newest release and runs the
  > project's own build script on this computer. Nothing is taken from the
  > release package. The build needs Rust (rustup), clang, lld, llvm,
  > cargo-xwin and directx-shader-compiler; cargo-xwin accepts Microsoft's
  > SDK license and downloads it. It takes a while and uses several GB.

  {LarpCity only:}

  > NVIDIA DLSS and AMD FSR are downloaded from NVIDIA and AMD and checked
  > against pinned SHA-256 digests.

  Buttons: **Build {name}** and **Cancel**.
- A first build also shows the `TrustWarning` (the build runs the project's
  code), the same as a first install.
- When `installed.built` is set:
  - the tag chip reads `{tag} · built`;
  - **Update** calls `buildRuntime`;
  - **Remove build files** (ghost) calls `removeBuildFiles` and shows
    "Removed {size} of build files from {name}." The next update builds
    from scratch.
- While installing or building, the progress row shows a **Cancel** button
  that calls `cancelRuntimeInstall`.

- [ ] **Step 1: Write failing Vitest tests**

```tsx
it('builds from source after the build warning and the trust warning', async () => {
  // catalog [vodka (buildable)], buildRuntime resolves { id: 'vodka', tag: 'v0.7.6', unchanged: false }
  // click 'Build VODKA from source' → alertdialog 'Build VODKA from source?' contains 'cargo-xwin'
  // click 'Build VODKA' → TrustWarning → 'I trust it, install' → buildRuntime called with 'vodka', installRuntime not called
})
it('updates a built install by building and offers to remove its build files', async () => {
  // installed.built set → chip 'v0.7.6 · built'; 'Update VODKA' → buildRuntime; 'Remove build files' → removeBuildFiles('vodka'), message with formatBytes
})
it('cancels a running build', async () => {
  // buildRuntime pending; 'Cancel' in progress row → cancelRuntimeInstall called
})
```

- [ ] **Step 2: Run them and see them fail**

Run: `npx vitest run src/components/runtimes.test.tsx`.

- [ ] **Step 3: Implement the UI in `runtime-install.tsx`**

- [ ] **Step 4: Run them and see them pass**

Run: `npm run check`. Expected: all pass.

- [ ] **Step 5: Commit** "Offer Build from source on the Runtimes page".

### Task 7: Docs and one real build

**Files:**
- Modify:
  - `CHANGELOG.md`: Unreleased → Added.
  - `README.md`: the runtime table row for VODKA and LarpCity.
  - `docs/KNOWN-LIMITATIONS.md`: the toolchain is needed and not installed;
    no sandbox; LarpCity uses its notes' Linux branch; pins need a launcher
    update when a project moves DLSS or FSR.
  - `docs/RUNTIME-DESCRIPTORS.md`: the `build/` folder and the
    `built` record.
  - `docs/TROUBLESHOOTING.md`: "A build fails" (`build/build.log`, the
    `--check-deps` output, Remove build files).
  - The spec: Status → implemented.

- [ ] **Step 1: Write the docs**

- [ ] **Step 2: Do one real VODKA build through the app, as a normal user**
  (docs/TESTING-GUIDE.md). Steps:
  1. Run `npm run tauri dev`.
  2. Go to Runtimes, choose **Build VODKA from source**, and wait for it
     to finish.
  3. Press Play.
  4. Check that `app/vodka.exe` matches `build/src/target/.../vodka.exe`,
     and that the session log starts the game.

  Report the result; don't claim it if it wasn't run. If the toolchain is
  missing, report the exact message the app showed instead.

- [ ] **Step 3: Run `npm run check`.** Expected: all pass.

- [ ] **Step 4: Commit** "Document building runtimes from source", push `feat/source-builds`, and open its PR against `feat/community-saves-and-graphics`.
