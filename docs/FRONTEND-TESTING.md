# Frontend regression testing

## Stack

- **Vitest** with the jsdom environment.
- **React Testing Library** and `@testing-library/user-event`.
- Tauri IPC is mocked at the `@tauri-apps/api/core` boundary for contract tests
  and by replacing `api` methods for page-level tests.
- No snapshot tests. Assertions target roles, labels, visible text, disabled
  state and the arguments passed to the mocked backend.

Run:

```bash
npm run test
npm run test:watch
npm run check        # includes the frontend tests
```

## Coverage map

| Area | Test file |
| --- | --- |
| Tauri command names, payloads, error propagation | `src/lib/api.test.ts` |
| App shell, setup failure, onboarding, navigation, Play/Stop, dev-only UI | `src/app.test.tsx` |
| First run: the search, the suggested runtime, choosing by hand, legacy import | `src/components/onboarding.test.tsx` |
| Runtimes: import, selection, install, update, delete, what is missing | `src/components/runtimes.test.tsx` |
| What the graphics controls offer, what a change leads to, what presets say | `src/lib/graphics.test.ts` |
| Graphics page: presets, changes, Reset | `src/components/graphics.test.tsx` |
| Undo on both pages, Play waiting for a change | `src/app.test.tsx` |
| Play/Diagnostic Play, Stop, unsupported runtimes and missing capabilities | `src/components/play.test.tsx` |
| Saves: restore, delete, adding and importing saves | `src/components/saves.test.tsx` |
| Settings | `src/components/settings.test.tsx` |
| Translated texts, forms by number, understanding what the back end says | `src/lib/language.test.ts` |
| Collecting the texts and checking translations | `scripts/languages.test.mjs` |
| Updates of runtimes, mods and Pierhead, one by one and all, and the daily check | `src/components/updates.test.tsx` |
| A controller: where a direction leads, pages, dialogs and menus, pressing Play twice | `src/lib/controller.test.tsx` |
| The launcher's own menus: keyboard, typing, Escape in a dialog | `src/components/ui/menu.test.tsx` (`src/test/menus.ts` opens them in other tests) |
| Every page, the first run and the dialogs at 640–1920 px and on a handheld's screen, with the built CSS and font; every control within reach of Tab and of a controller | `qa/layout-check.mjs` (`npm run test:layout`, CI) |

### Layout check

`npm run test:layout` needs a Chromium or Chrome binary
(`CHROMIUM=/path/to/chrome`, default `/usr/bin/chromium`). It builds the real
pages with example answers instead of the back end (`qa/demo/`), opens each
state of `qa/demo/cases.ts` at seven window sizes, and fails on

- text that is cut off, and anything wider than the window,
- controls that overlap,
- text whose contrast with the picture or surface behind it is below WCAG AA,
  measured on the pixels that are really there,
- controls that the Tab key does not reach or that show no focus,
- controls that the four directions of a controller do not lead to,
- text that a screen reader would not get. WebKitGTK leaves out the text of a
  `<span>` that is laid out as a block, so use a `<p>` or `<div>` there.

With `--made-up`, the pages are in a language that nobody speaks, whose words are
longer than in English. That run also fails on a text of the launcher that is still
English, because nobody could translate it.

`node qa/layout-check.mjs --pictures <folder>` also saves a picture of every
state. `npm run demo` serves the same states for a browser. A page or state
that is new needs a line in `cases.ts`; a new headline or button does not.

The migration failure path is covered twice: the app test renders the
actionable error returned by setup IPC, and the Rust startup text test verifies
the native dialog/stderr guidance including the backup location and downgrade
limitation.

## Packaged GUI smoke testing

The existing synthetic runtime smoke is a real Rust process test
(`pierhead --mock-smoke`). It exercises supervision, leases, telemetry,
backups, cancellation and history without a display.

Automating the packaged GUI would need a real WebKitGTK window plus a driver
that can click the React UI inside the Tauri webview (for example WebDriver via
`tauri-driver`) under Xvfb or a nested compositor. That is not part of this
repository's CI today:

- Tauri's Linux WebDriver support requires a built debug or AppImage artifact,
  a matching driver version and a WebKitGTK-capable display.
- Dialog and portal behavior depends on the host desktop session.
- The release AppImage is intentionally built on an older glibc baseline and is
  not a practical target for the current Ubuntu 24.04 CI runner without a full
  Xvfb/WebKit stack.

The reliable alternatives are kept:

1. `cargo run -- --mock-smoke` in CI for real backend supervision.
2. These Vitest component tests for UI states and IPC payloads.
3. `qa/run-fresh-user.sh` and the manual packaged first-run checks for real
   WebKitGTK behavior.

## Limitations

- jsdom does not implement native file dialogs, portal dialogs or Tauri IPC;
  those boundaries are mocked.
- `<dialog>.showModal()` and `HTMLElement.scrollTo` are polyfilled in
  `src/test/setup.ts`.
- Frontend tests do not prove the real backend enforces the same error text;
  Rust tests cover startup data errors and backend contracts.
- No coverage percentage is enforced. Add a focused regression test when
  changing user-visible behavior rather than chasing a number.
