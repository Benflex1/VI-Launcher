# Help test VI Launcher v0.5.0-alpha.3

Draft announcement for a GitHub Discussion / release body.

---

**VI Launcher v0.5.0-alpha.3 is ready for independent testing.**

VI Launcher is an independent Linux launcher and runtime manager for Xbox
Series compatibility runtimes. It does not ship runtimes, game files or keys —
you bring an existing runtime installation, and the launcher imports it in
place, keeps settings and saves isolated, and supervises play.

This alpha exists to find what still depends on the maintainer's machine. The
most valuable reports are boring ones: "imported on Debian 12, played, stopped,
nothing broke" is exactly as useful as a crash.

## What changed since alpha.2

- **Interrupted runtime imports recover.** A write-ahead journal restores the
  previous host and registry state after a crash between import writes.
- **Stop is more reliable.** A stop request escalates after the grace period
  even with the memory watchdog off, falls back to the session process group,
  and drains descendants before releasing the runtime lease.
- **Save restore is safer.** Backups are bound to their installation, digest-less
  backups are refused, writes during a restore are preserved, and interrupted
  staging is swept at startup.
- **Diagnostics are more useful.** Reports include safe host context and a
  copyable preview; redaction no longer corrupts digests or revisions.
- **Launcher update notifications** are available with stable/pre-release
  channels, official links and no automatic download or execution.
- **First run** can create missing folders and import an installed runtime from
  the setup wizard.

## What I need from you

Test one configuration, with disposable or backed-up state:

1. Install the AppImage (or the Arch package).
2. Import the runtime folder you already have.
3. Play once, stop, relaunch.
4. If you have alpha.2 data: upgrade it and confirm the migration backup and
   that the second start is clean.
5. Report pass or fail with your distribution, session, GPU and runtime.

The full checklist, privacy rules and severity definitions are in the
[testing guide](TESTING-GUIDE.md). Reports go through the **Compatibility
report** issue template. One issue per configuration.

## Priorities

1. **Upgrade from alpha.2** — the highest-value report.
2. **A supported import on a second machine** — a parent chain that is not
   `~/Games/cnf-eval`.
3. **Debian/Ubuntu/Fedora AppImage runs** — alpha.3 is built on the glibc 2.35
   baseline and still needs independent evidence.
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
