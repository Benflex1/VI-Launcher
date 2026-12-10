# Help test VI Launcher v0.5.0-alpha.2

Draft announcement for a GitHub Discussion / release body.

---

**VI Launcher v0.5.0-alpha.2 is ready for independent testing.**

VI Launcher is an independent Linux launcher and runtime manager for Xbox
Series compatibility runtimes. It does not ship runtimes, game files or keys —
you bring an existing runtime installation, and the launcher imports it in
place, keeps settings and saves isolated, and supervises play.

This alpha exists to find what still depends on the maintainer's machine. The
most valuable reports are boring ones: "imported on Debian 12, played, stopped,
nothing broke" is exactly as useful as a crash.

## What changed since alpha.1

- **Upstream browsing works in release builds again.** The Updates page keeps
  the upstream commit/release list available without enabling developer tools.
- **Startup failures now show the documented recovery dialog** instead of
  hanging, and exit after you acknowledge it.
- **A bad user descriptor can no longer break every later startup.** Descriptors
  without a Recommended/Balanced preset are rejected at import.
- **Importing no longer forgets an unmounted runtime root.** Configured roots on
  a detached drive stay configured.
- **Benchmarks are consistently developer-only** (hidden unless
  `VI_LAUNCHER_DEV=1`).
- **The release pipeline retains the attested artifacts**, generates and
  re-verifies `SHA256SUMS`, and verifies build provenance of the downloaded
  files. Publication stays manual.

## What I need from you

Test one configuration, with disposable or backed-up state:

1. Install the AppImage (or the Arch package).
2. Import the runtime folder you already have.
3. Play once, stop, relaunch.
4. If you have alpha.1 data: upgrade it and confirm the migration backup and
   that the second start is clean.
5. Report pass or fail with your distribution, session, GPU and runtime.

The full checklist, privacy rules and severity definitions are in the
[testing guide](TESTING-GUIDE.md). Reports go through the **Compatibility
report** issue template. One issue per configuration.

## Priorities

1. **Upgrade from alpha.1** — the highest-value report.
2. **A supported import on a second machine** — a parent chain that is not
   `~/Games/cnf-eval`.
3. **Debian/Ubuntu/Fedora AppImage runs** — the alpha.1 AppImage had a glibc
   regression; alpha.2 is built on the 2.35 baseline and needs evidence.
4. **X11 and non-KDE Wayland sessions** — only KDE Wayland has maintainer
   evidence so far.

## What is out of scope

No runtime downloads, no mod management, no launcher self-update, no Windows.
Runtime and game stability is not the launcher's claim. See
[known limitations](KNOWN-LIMITATIONS.md).

## Safety

- Test with disposable state or a copy; never point a test build at saves you
  cannot restore.
- Never attach game files, runtime binaries, keys, shaders or unredacted saves.
- Security issues go to the private advisory form, not a public issue.

Thank you. Every report is read, and the compatibility matrix is built from
them.
