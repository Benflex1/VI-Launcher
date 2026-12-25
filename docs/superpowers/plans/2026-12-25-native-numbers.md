# Numbers for Native Sessions (N05) Implementation Plan

**Goal:** A PengVIn session shows FPS, frame times and how it ended, like a session of any other runtime.

**Architecture:** A telemetry parser, `pengvin-v1`, reads what PengVIn prints anyway. A new module (`pengvin_log.rs`) knows the lines and the two files PengVIn names at the end: its run record and, when asked for, its performance capture. `session.rs` uses it the way it uses the CNF parser. Nothing is injected into the game.

**Tech stack:** Rust; `flate2` is already used.

**Spec:** `ROADMAP.md` N05, and what X06 will show after play.

## What PengVIn says (0.3.0, 0.3.1 and two later builds)

| Line or file | Gives |
| --- | --- |
| `shaders: 2299/16150 (14%), …` | progress before the game starts |
| `… d3d12x PresentX frame=500 … draws=498 …`, every 500 real frames, with the time | the first picture, real FPS, draws per frame |
| `… last 5 s of paced presents … presents=570 generated=285 …` with frame generation | real and generated FPS every 5 seconds |
| `run record: <file>.json` | `outcome` (`exited`, `failed`, `killed`, `interrupted`, `device_lost`), `cause`, `exit_code` |
| `Performance capture: <file>.pvlight`, with `run.performance_history` | every real frame of the last 60 seconds |

## Rules

- The session's FPS is all real frames over all time, from reports with at least 500 draws a frame. Menus and loading screens draw a few dozen. The CNF meter has the same limit.
- 1 % lows and hitches need single frames. PengVIn keeps those only with *Keep performance history*, which is off by default. **Diagnostic Play** turns it on for that session, as it turns on present timing for CNF. The user's settings are not changed.
- The run record decides how the session ended, except that Stop is still *Stopped* and a process killed for memory is still named first.
- While shaders are compiled, Play says so with the percentage. A first start can take minutes, and the program's name alone does not mean the game runs.
- A line or file that looks different gives no number, never a wrong one.

## Tasks

- [x] `pengvin_log.rs` with tests on real lines (paths and names replaced).
- [x] `session.rs`: reports, averages, progress, `playing`, how it ended; `telemetry::parser("pengvin-v1")`.
- [x] `VI_DIAGNOSTIC_TIMING` for descriptors with the generic launch profile and `detailedTiming`; PengVIn's descriptor and wrapper.
- [x] A session with a synthetic PengVIn that prints these lines, from start to end.
- [x] Docs, changelog, checks.

## Review focus

- Midnight between two reports; a report after a long pause.
- A crash of PengVIn itself: no record, the reason as before.
- An old record or capture: only paths this session printed are read.
- A file that is not one: a link, a pipe, a huge or damaged capture.
