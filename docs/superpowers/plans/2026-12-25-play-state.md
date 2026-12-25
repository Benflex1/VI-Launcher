# One State on Play (X01) Implementation Plan

**Goal:** Play always shows one state and one main action, and the back end decides which.

**Architecture:** A new module (`play_state.rs`) turns what the launcher knows into one `PlayState`. `session_status`, which the page already polls, carries it. A start and an install run while the state is locked or outside of it, so both leave a small global record that the status reads without the lock. The page draws the state and no longer combines five sources itself.

**Tech stack:** Rust, React.

**Spec:** `ROADMAP.md` X01, `docs/V1-PRODUCT-SPEC.md` section 5 (*Daily play*).

## The states

| State | When, first match wins | Main action |
| --- | --- | --- |
| `stopping` | the session was asked to end | none |
| `preparing` | a start is under way, the session has not started the game yet, shaders are being prepared, or the selected runtime is being set up | Cancel |
| `running` | a session runs | Stop |
| `blocked` | nothing can start: no runtime, another launcher's session, files are missing, a required program is missing, or the runtime changed since it was trusted | the button that fixes it |
| `setupMissing` | the runtime lacks programs that the launcher can get | Set up |
| `failed` | the last start or session of this runtime, since the launcher opened, failed | Retry |
| `ready` | otherwise | Play |

## Constraints

- One main action. Diagnostic Play and the links to other pages stay secondary.
- A second Play cannot start a second session, and is refused at once instead of waiting for the first.
- Cancel works during the whole preparation: before the session exists it stops the start, after that it stops the session.
- A failure from an earlier day is history, not the state.
- Idle on Play costs no more than before: the checks behind `blocked` and `setupMissing` are read at most every 15 seconds.
- Back to Play stays under 0.3 seconds (`npm run speed`; it was 0.32).

## Tasks

- [x] `play_state.rs`: `PlayState`, `Fix`, the order above as a pure function with a test per row.
- [x] Engine: checks with their age, the last failure, whether the game has started; `Starting` with a cancel token; `launch` refuses a second one.
- [x] `session_status` answers during a start; `cancel_play` ends whatever prepares.
- [x] Page: draws the state; the checks it did itself go.
- [x] Measure back to Play; find what makes it slow.
- [x] Layout check, docs, changelog.

## Review focus

- A click on Play while the page still shows the old status: no "Ready to play" in between.
- Leaving Play during Set up and coming back: the progress is still there.
- A runtime without a systemd scope or a process name: it must not stay in `preparing` for ever.
- Choosing another runtime after a failure: its state, not the failure of the first.
- The launcher finds a session again after a crash: `running`, with Stop.
