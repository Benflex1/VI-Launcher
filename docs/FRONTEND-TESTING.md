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
| Runtime import and selection, discovered forks, update workflow visibility | `src/components/library.test.tsx` |
| What the graphics controls offer, what a change leads to, what presets say | `src/lib/graphics.test.ts` |
| Graphics page: presets, changes, Reset | `src/components/graphics.test.tsx` |
| Undo on both pages, Play waiting for a change | `src/app.test.tsx` |
| Play/Diagnostic Play, Stop, unsupported runtimes and missing capabilities | `src/components/play.test.tsx` |
| Delete/restore confirmation dialogs | `src/components/library.test.tsx` |
| Header and Play hero layout at 740–1920 px, with the built CSS and fonts | `qa/layout-check.mjs` (`npm run test:layout`, CI) |

### Responsive layout check

`npm run test:layout` needs a prior `npm run build` and a Chromium or Chrome
binary (`CHROMIUM=/path/to/chrome`, default `/usr/bin/chromium`). It serves
`dist/` and `qa/layout-fixture.template.html` from a loopback HTTP server, so
the real display fonts load; it refuses to measure if they do not. At each
width it fails on horizontal overflow, page content wider than the window,
header overlap or clipping, and any Play headline wider than its box. The
headline is painted with `background-clip: text`, so overflowing glyphs are
not drawn at all rather than spilling visibly. The headline list in the script
must follow `src/components/play.tsx`, and the fixture's nav must follow the
real header.

The migration failure path is covered twice: the app test renders the
actionable error returned by setup IPC, and the Rust startup text test verifies
the native dialog/stderr guidance including the backup location and downgrade
limitation.

## Packaged GUI smoke testing

The existing synthetic runtime smoke is a real Rust process test
(`vi-launcher --mock-smoke`). It exercises supervision, leases, telemetry,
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
