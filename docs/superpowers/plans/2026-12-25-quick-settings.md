# Quick Settings (X02) Implementation Plan

**Goal:** Preset, upscaler, frame generation and network access can be changed on Play, with the same settings as on the Graphics page, and PengVIn's own settings are among them.

**Architecture:** `src/lib/graphics.ts` turns a runtime and its settings into controls: a label, the choices, and the settings each choice leads to. The Graphics page and Play draw the same controls. The mark, Undo and Reset are one component on both pages. PengVIn's settings are options of its descriptor, which its wrapper hands on as `--set` for that one start.

**Tech stack:** React, Rust, Bash; nothing new.

**Spec:** `ROADMAP.md` X02; `docs/V1-PRODUCT-SPEC.md` section 5 (Play, state Ready).

## Decisions

- **Changed from which preset?** Worked out, not stored: the named preset with the fewest differences, the first one in order on a tie. `Settings` refuses unknown fields, so a stored field would make the preferences unreadable for an older launcher.
- Settings that equal a named preset are that preset. *Custom* is a state, not a choice, and is listed only while it applies.
- **What a preset costs** comes from the modes it stands for, compared with the runtime's other presets: a smaller picture, less sharpness, a little responsiveness (generated frames), or less smooth motion (none). It cannot go out of date when a descriptor changes, and works for imported runtimes.
- **Undo** goes back one change at a time, for the selected runtime, until the launcher closes. A change that was refused is not a step.
- **Play waits** for a change that is still being saved and does not start when it was refused.
- A runtime that has only one mode and no option for a field shows no control for it on Play.
- **PengVIn:** the default of every new option is *Set in PengVIn* and passes nothing. PengVIn's files are not written. Only keys and values that 0.3.0, 0.3.1, both unstable builds and main know are offered, because PengVIn does not start with one it does not know.
- **A wrapper can say why it stopped.** A line `VI_FAILURE <sentence>` becomes the reason on Play. PengVIn needs it: a setting chosen here can need a component that PengVIn has not fetched yet, or not fit another setting.

## Tasks

- [x] `src/lib/graphics.ts` with tests: controls, presets, notes, changes.
- [x] Graphics page: controls from there, preset cards with their notes, mark, Undo, Reset.
- [x] Play: Quick settings; the launch bar keeps runtime, mods and shader cache.
- [x] `app.tsx`: one way to save, in order; Undo; Play waits.
- [x] `VI_FAILURE` in `session.rs`; PengVIn's options and wrapper. An ignored test hands every choice to a real PengVIn with `--dry-run`.
- [x] Documentation, changelog, checks, a look at the window.

## Review focus

- Two quick changes in a row, then Play at once.
- Settings saved by an earlier version: *Custom* that equals a preset, or with options missing.
- A runtime without *Recommended* (VIctory), with one preset only (installed runtimes), or with fixed modes and no options (an imported native runtime).
- PengVIn frame generation that needs an upscaler, and DLSS that is not installed.
- 740 pixels wide.
