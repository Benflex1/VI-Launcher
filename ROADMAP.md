# Roadmap

Current release: **v0.5.0-alpha.1** (2026-12-09, pre-release).

This is a direction document, not a promise of dates or features. Priorities can
change as tester reports and runtime projects evolve.

## Now: alpha validation

- Gather reports from more Linux distributions, desktop sessions and GPU
  setups, especially Wayland and X11 differences.
- Improve import diagnostics and documentation for unusual runtime layouts.
- Validate save backup/restore on disposable real profiles.
- Refine packaging and installation instructions based on tester feedback.

## Next: verified native install contracts

- Validate real upstream archive layouts against the declarative install
  contract.
- Enable automatic native installation only for runtimes whose layout,
  integrity data and launch path have been verified.
- Strengthen version activation/rollback and upgrade messaging.
- Expand reviewed runtime descriptors only after an audit, never by guessing
  checksums or compatibility.

## Platform work

- **Windows:** planned in the architecture, not shipped and not scheduled for
  this alpha.
- **Flatpak:** VIctory Flatpak layouts are import-only; no Flatpak package is
  published.

## Later / out of scope for this alpha

- Launcher self-update and delta updates.
- A remote runtime catalogue.
- Windows execution.
- Changes to runtime binaries or compatibility-layer internals. VI Launcher
  manages runtimes; it does not modify them.

## How to help

- Test on your distribution and desktop session.
- Report runtime layouts through the **Runtime support** issue template.
- Improve documentation and troubleshooting notes.
- Contribute code or review through [CONTRIBUTING.md](CONTRIBUTING.md) and
  [Discussions](https://github.com/Benflex1/VI-Launcher/discussions).

Feature requests are welcome, but alpha scope stays focused on reliable
import-first runtime management.
