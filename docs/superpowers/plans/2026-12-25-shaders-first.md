# Shaders First (X11) Implementation Plan

**Goal:** Shaders are prepared before the first play and after an update, with progress on Play, where the runtime has a command for it.

**Architecture:** The wrapper prepares the shaders in the same session, before it starts the game, and reports with the `VI_PROGRESS` line that already exists. No second launch, no new state in the launcher. A session with unfinished progress is not *playing*, whatever program runs in it.

**Tech stack:** Rust, Bash; nothing new.

**Spec:** `ROADMAP.md` X11; `docs/V1-PRODUCT-SPEC.md` section 5 (Play, state Preparing).

## Which runtime has a command

| Runtime | Command | What it needs |
| --- | --- | --- |
| PengVIn | Its `run` prepares all shaders before the title by default, and again after an update. | Nothing: Play shows it since N05. |
| VIctory Bogdy | `linux/play.sh --prepare`, in the package since 2.4 and documented in 3.1.1. Its own launcher runs it once for each version before the game. | This plan. |
| LarpCity | None; `larp translate` only reports. | — |
| CNF and VIctory wrappers | None, and they are bound by their digest. | — |

## Decisions

- **When:** once for each `victory-amd.exe` (SHA-256) and graphics driver. A mark in the shader cache folder says what was prepared, so deleting the cache prepares again.
- **Stopped:** no mark. What was made is kept, and the next Play goes on.
- **Failed:** the game starts anyway and makes the rest itself. A preparation that got as far as the shaders is not tried again for this version, so a crash in it costs time once; one that failed earlier is.
- **A way out:** the option **Shaders** on the Graphics page leaves the work to the game, for a card on which the preparation hangs.
- **Playing:** the preparation runs the same `victory-amd.exe` as the game, so seeing that program is not enough. The time after which a silent session counts as playing starts when the preparation ends.
- `VI_PROGRESS 0 0 <what>` is a step without a known total. Equal numbers end the preparation.
- An installed copy gets this with its next install or update, because its wrapper is written then.

## Tasks

- [x] `session.rs`, `play_state.rs`: unfinished progress, unknown total, `playing`, with tests.
- [x] `runtime_install.rs`: wrapper and option for VIctory Bogdy; tests with a stand-in `play.sh` for the first start, the second, an update, a failure before and after the first shader, and the option.
- [x] Play: one line that says how often this happens and that Cancel keeps what is done.
- [x] A real VIctory Bogdy 3.1.1 prepares in a disposable home; no game is started. With GE-Proton 11-19: 25,758 of 25,985 shaders in 4 min 43 s with exit code 0; stopped after 45 s, the next one went on. With GE-Proton 11-6, which the launcher does not choose, Mesa crashes on some shaders (exit code 3) and the wrapper goes on to the game.
- [x] Documentation, changelog, checks.

## Review focus

- Cancel during the preparation, then Play again.
- The first Play of a new computer: umu-launcher downloads its runtime inside the preparation.
- The moment between the preparation and the game: Play must not say *Running*.
- A wrapper that ends its preparation without equal numbers.
