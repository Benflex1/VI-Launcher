# Runtime list from the repository (R05) — implementation plan

**Goal:** adding, moving or removing an installable runtime is a merged change
to one JSON file and needs no launcher release.

**Architecture:** `catalog/runtimes.json` is embedded in the build and fetched
from `master`. A new module, `runtime_list.rs`, owns the file format, its
checks, the stored copy and the fetch. `runtime_install.rs` keeps downloading,
verifying and placing packages, and takes an entry from that module.

**Spec:** R05 in [ROADMAP.md](../../../ROADMAP.md) and the design the maintainer
approved on 25 December 2026: data only; no new code, hosts or skipped checks;
trust is asked again before an update when an entry's project changed; loaded
when the runtime list is opened, at most hourly; sends nothing about the user;
unsigned until 0.12 brings the self-update key.

## Decisions

- **Address:** `https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/catalog/runtimes.json`,
  a constant. HTTPS only, at most 256 KiB, through the existing `curl()`.
- **Which copy wins:** the higher `revision`, of the embedded and the stored
  one. A stale cache or mirror can therefore not bring an ended project back,
  and a new launcher does not lose to an old download. CI refuses a changed file
  without a higher `revision`.
- **`kind` instead of separate wrapper, build and extra-file fields.** What a
  package needs to start belongs to its layout, so an entry names one `kind`
  the launcher knows (`larp-linux`, `vodka`, `victory-bogdy`).
- **Two failure levels.** An entry with an unknown `kind` or `source` is
  skipped, so the list can name runtimes only newer launchers can install. Any
  other mistake makes the whole list invalid, and the last valid one is used.
- **An installed copy never depends on the list.** `vi-install.json` keeps the
  entry it was installed from. That entry writes its launch files, and a copy
  whose entry was removed stays listed, playable and deletable.
- **Consent is checked by the back end.** Install and build name the project
  address the user saw. A different address in the list, or a project that was
  never confirmed for this copy, is refused.
- **`needs`** carries `gpu` (any of `amd`, `nvidia`, `intel`) and `cpu`
  (features such as `avx2`). The card says what this computer lacks; N03 will
  recommend from it.

## Review focus

1. Text that ends up in the generated shell script (`name`): only letters,
   digits, space and `._+-`.
2. A copy installed by 0.9.x has no recorded entry: its project is read from
   its descriptor's `upstream`.
3. The list changes between looking at it and pressing Install.
4. No network, or an answer that is not the list (a login page): the known list
   stays, without an error.
5. An entry that takes the ID of a reviewed runtime or of another entry.

## Tasks

- [x] **1. The format.** `catalog/runtimes.json` with today's three entries,
  `src-tauri/src/runtime_list.rs` with `Entry`, `Asset`, `Kind`, `Source`,
  `Needs`, `List { revision, entries }`, `parse(&[u8]) -> Result<List, String>`,
  `built_in() -> &'static List`. Tests: today's entries come out as they were;
  the file holds no key the launcher does not read; each mistake in the review
  focus is refused; unknown kinds are skipped.
- [x] **2. Install from entries that are data.** `runtime_install.rs`,
  `runtime_build.rs`, `engine.rs` and `commands/runtimes.rs` take the new
  `Entry`; `CATALOG` goes. `Installed.entry` is recorded.
  `installed_entry(data, id)`, `project(data, id)`,
  `consent(data, &entry, project, trusted)`, `catalog(data, &list, gpu)`.
  Tests: unlisted copies stay, a moved project needs consent, launch files keep
  the recorded project.
- [x] **3. Stored copy and fetch.** `current(data) -> List`,
  `store(data, bytes, now) -> Result<bool, String>`, `due(data, now) -> bool`,
  `refresh(tools, data) -> bool`, command `refresh_runtime_catalog`. Tests: the
  higher revision wins, an invalid or older answer changes nothing, hourly.
- [x] **4. The page.** `InstallRuntimes` shows the known list at once, refreshes
  it in the background, asks for trust again when a project moved, shows what
  the computer lacks, and names no runtime ID in its own text.
- [x] **5. The revision check** (`scripts/check-runtime-list.mjs`, in CI), and the
  documents: `docs/RUNTIME-LIST.md`, README privacy text, architecture, data,
  security, limitations, changelog, roadmap.
- [x] **6.** `npm run check`, a real fetch and install in a disposable home, the
  speed script, review of the branch, pull request.
