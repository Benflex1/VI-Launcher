# Use an existing PengVIn (N01) — implementation plan

**Goal:** an installation made by PengVIn's own installer is found and used in
one click, with its saves and settings. Its files are not changed.

**Spec:** N01 in [ROADMAP.md](../../../ROADMAP.md); read against PengVIn 0.3.2
(`install.sh`, `apps/pengvin/src/{install,settings}.rs`, `run/`).

## What PengVIn's installer leaves behind

| What | Where |
| --- | --- |
| Program | `$XDG_DATA_HOME/PengVIn/current/pengvin`, a link into `versions/<build>/` |
| Settings | `$XDG_CONFIG_HOME/PengVIn/config.toml`, with `[profile.NAME]` parts |
| Profile last picked in its launcher | `profile` in `$XDG_CONFIG_HOME/PengVIn/gui.json`; `pengvin run` uses it by itself |
| Saves | `paths.saves`: `PengVIn/saves` unless set, `PengVIn/profiles/NAME/saves` for a profile with its own |

## Decisions

- **The runtime's folder is PengVIn's data folder.** Backups refuse a link
  anywhere in a save path, and that rule stays.
- **The descriptor carries the wrapper** (`wrapperScript`). The launcher runs a
  copy of a wrapper anyway, so nothing has to be written into PengVIn's folder.
  Its digest is trusted and checked like that of a wrapper file.
- **The wrapper pins what the launcher protects:** `--profile` and
  `--set paths.saves=…` name exactly the folder the launcher backs up. Another
  profile is another save profile (`pengvin-NAME`), so backups never mix.
- **Saves outside PengVIn's folder** cannot be backed up under these rules. The
  card says so and offers no button.
- **The game stays in the launcher's scope.** PengVIn puts the game into a scope
  of its own when it can reach the session bus; Stop and the memory watch would
  then miss it. The wrapper starts the scope and hides the bus with bubblewrap.
- **Mods off means no mods**, as for every other runtime: PengVIn's own mods
  folder is not loaded. With mods on, the launcher's mods and separate saves
  are used.
- **Network** is blocked by default, as for every other runtime.

## Review focus

1. A profile with its own saves was picked: the wrong folder would be backed up.
2. PengVIn updated itself: `current` points to another build. Play asks once.
3. Folder names with spaces or quotes in the generated script.
4. The user picked another profile after the launcher adopted PengVIn.
5. A `vi-launcher/runtimes/pengvin.json` the user wrote themselves.

## Tasks

- [x] **1.** `wrapperScript` in the descriptor: read, digest, validation, check.
- [x] **2.** `pengvin.rs`: `Homes`, `find(&Homes) -> Option<Found>`,
  `descriptor(&Found)`, the wrapper. Tests run the wrapper against stand-ins.
- [x] **3.** `Engine::use_pengvin`, `Engine::refresh_pengvin`, commands
  `found_runtimes` and `use_found_runtime`.
- [x] **4.** The card on the Runtimes page and in the first-run setup.
- [x] **5.** Documents, `npm run check`, a dry run with a real PengVIn, pull request.
