# VI Launcher v0.3 screenshots

The Arch package was extracted and run in an isolated mock session. The desktop captures are 1440 × 960 pixels. The compact view is 755 × 740 pixels.

| Screen | Capture |
| --- | --- |
| Play | [New original artwork and active runtime details](01-play.png) |
| Graphics | [Display, timing, rendering and effective resolution](02-graphics.png) |
| Runtimes | [Discovered forks and the reviewed adapter registry](03-runtimes.png) |
| Updates | [Guided source selection](04-updates.png) |
| Shaders | [Synthetic shader preparation in progress](05-shader-progress.png) |
| Diagnostics | [Live frame time, memory, PSI and FPS](06-live-diagnostics.png) |
| History | [Stopped synthetic sessions](07-session-history.png) |
| Benchmark imports | [Victory and CNF result sources](08-benchmark-imports.png) |
| Benchmark comparison | [Matched synthetic workloads](09-benchmark-comparison.png) |
| Benchmark execution | [Progress and cancellation](10-benchmark-progress.png) |
| Recordings | [Recording library and controls](11-recordings.png) |
| Saves | [Automatic pre-session save snapshot](12-saves.png) |
| Compact | [Collapsed navigation](13-compact.png) |
| Update validation | [Validated synthetic candidate](14-validated-update.png) |
| Update approval | [Explicit activation confirmation](15-activation-approval.png) |

## Verification

The frontend production build, Rust formatting, Clippy, and 21 Rust tests passed. The Arch package and desktop entry validated. The packaged smoke test covered synthetic play, automatic backup, lock conflicts, frame telemetry, benchmark and shader progress, cancellation and persistent history.

The native mock flow verified benchmark comparisons, task cancellation, automatic save backup, and the window hiding into an isolated StatusNotifier tray session. A second native mock flow built, validated, approved, activated and rolled back the synthetic update. All real runtime installations were left untouched.

## Resource measurement

Single six-second observation per mode on this workstation. The app ran in Xvfb with software-rendered WebKit and an isolated session bus. The measurements sum proportional set size (PSS) across the launcher and its browser children, excluding Xvfb and the synthetic workload subprocess. CPU is expressed as a percentage of one logical core. Hardware-accelerated real-session measurements remain on the integration checklist.

| Mode | CPU of one core | Mean PSS |
| --- | ---: | ---: |
| Idle, Play visible | 0.17% | 213.5 MiB |
| Minimized to tray | 0.00% sampled | 205.7 MiB |
| Monitoring a mock session | 3.48% | 217.3 MiB |

[Machine-readable measurements](resource-measurements.json) · [Real-runtime checklist](../../RUNTIME-INTEGRATION.md)
