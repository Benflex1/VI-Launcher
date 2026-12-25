# VI Launcher screenshots

`play.webp`, `runtimes.webp`, `mods.webp` and `mod.webp` show the interface as it is now and
are used in the README. They come from the layout check, with example data:

```bash
node qa/layout-check.mjs --pictures <folder>
```

## Earlier versions

Captured from the packaged Linux application in mock mode. The full window is 1440 × 960 pixels. The compact view is 755 × 740 pixels.

| Screen | Screenshot |
| --- | --- |
| Play | [Runtime, preset and session controls](01-play.png) |
| Graphics | [Runtime graphics and presets](02-graphics.png) |
| Runtimes | [Activated synthetic candidate and rollback control](03-runtimes.png) |
| Updates | [Staged source and validated synthetic executable](04-updates.png) |
| Activation | [Explicit approval dialog](05-approval.png) |
| Saves | [Save profile and backup](06-saves.png) |
| Live diagnostics | [Separate real and generated FPS, frame time, VRAM and GTT](07-live-diagnostics.png) |
| Session history | [Completed synthetic Stop](08-session-history.png) |
| Benchmarks | [Synthetic imported benchmark results](09-benchmarks.png) |
| Recordings | [Recording library and runtime hotkeys](10-recordings-and-hotkeys.png) |
| Compact | [Collapsed navigation and Play layout](11-compact.png) |

Verification included the TypeScript/Vite production build, Rust formatting and Clippy, 15 automated Rust tests, Arch package assembly and desktop-entry validation, and the packaged binary’s synthetic smoke test. The native GUI flow exercised synthetic source download, build, validation, approval, activation and rollback, backup creation, live memory and frame telemetry, graceful Stop, and recording archiving. No game, shader warmup, GPU benchmark or real cross-build ran.


## v0.5.0-alpha.1 presentation screenshots

Captured offscreen from the packaged application using the built-in synthetic
demo runtime. These were used in the public README and are part of the social preview.

| Screen | Screenshot |
| --- | --- |
| Play | `v0.5.0-alpha.1-play.png` |
| Graphics | `v0.5.0-alpha.1-graphics.png` |
| Runtimes | `v0.5.0-alpha.1-runtimes.png` |
