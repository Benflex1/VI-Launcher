# VI Launcher alpha testing guide

**Pinned to:** `v0.8.0`. Test the exact artifacts named
below; results from other builds belong in a separate report.

**Status:** regular release. The launcher is import-first. It does not
download, install or update runtimes for you. Mods load only on CNF
v1.2.4-amd with the verified contract `cnf-v124-amd@3`; every other runtime
is organize-only.

Thank you for testing. Every report is read; a report that says "this failed"
with an environment description is more useful than a report that says "works
fine".

## 1. What this alpha is for

The 0.5.x milestone exists to remove assumptions from the original development
machine and to make the first external testing round useful. Your job is to
prove or disprove four things:

1. **Portability** — the launcher works on your distribution, desktop session
   and GPU without machine-specific tweaks.
2. **Import** — a supported runtime folder you already have is recognised and
   imported without executing anything, and an unsupported folder fails with a
   clear message instead of corrupting state.
3. **Data safety** — your existing launcher data upgrades in place, is backed
   up first, and a malformed or newer file stops startup without being
   overwritten.
4. **Supervised play** — Play, Stop and relaunch behave, telemetry appears, and
   nothing unrelated on your machine is touched.

## 2. Obtain and verify the artifacts

| Artifact | File |
| --- | --- |
| Portable AppImage | `vi-launcher-0.8.0-x86_64.AppImage` |
| Arch package | `vi-launcher-0.8.0-1-x86_64.pkg.tar.zst` |
| Source tarball | `vi-launcher-0.8.0.tar.gz` |
| Checksums | `SHA256SUMS` |

```bash
sha256sum -c SHA256SUMS --ignore-missing
chmod +x vi-launcher-0.8.0-x86_64.AppImage
```

`v0.8.0` artifacts are built by the release workflow and carry GitHub
build-provenance attestations. If `gh` is available:

```bash
gh attestation verify vi-launcher-0.8.0-x86_64.AppImage --repo Benflex1/VI-Launcher
```

If a checksum or attestation does not match, stop and report it. Do not run the
file.

Requirements are listed in [INSTALL.md](INSTALL.md). The AppImage is built on
Ubuntu 22.04 (glibc 2.35) and still uses your host graphics, audio and portal
stack.

## 3. Test with disposable state

**Never test against data you cannot afford to lose.**

- Copy your launcher data before an upgrade test:

  ```bash
  cp -a ~/.config/vi-launcher  /tmp/vl-backup-config
  cp -a ~/.local/share/vi-launcher /tmp/vl-backup-data
  ```

- Run an isolated instance by pointing the standard XDG variables at a scratch
  directory. `qa/run-fresh-user.sh` in the repository shows the exact shape:

  ```bash
  export HOME=/tmp/vl-test-home
  export XDG_CONFIG_HOME=$HOME/.config
  export XDG_DATA_HOME=$HOME/.local/share
  export XDG_CACHE_HOME=$HOME/.cache
  export XDG_STATE_HOME=$HOME/.local/state
  export XDG_RUNTIME_DIR=/tmp/vl-test-runtime
  mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
  ```

- **Do not copy game saves into a report and do not upload them.** Save
  behaviour is tested by the launcher's own backup/restore flow, not by sharing
  save files.
- Imported runtimes and game folders are opened read-only during import. If you
  believe the launcher wrote into a runtime or game folder, that is a blocker:
  say so and attach the path pattern (redacted).

## 4. The test sequence

Work through these in order and record pass/fail for each. "Skipped" is a valid
answer; say why.

| # | Step | Expected |
| --- | --- | --- |
| 1 | Install (AppImage or Arch package) | No terminal configuration beyond the documented dependencies |
| 2 | First launch, folder setup | Hardware/dependency detection shown; missing tools are labelled unavailable, not fatal |
| 3 | Import an existing supported runtime folder | Recognised from the nearest installation root; no `vi-runtime.json` required for a bundled layout; nothing executed |
| 4 | Import an unsupported folder | Clear, actionable failure; no state left behind |
| 5 | Configure graphics and saves | Draft/save works; unknown hardware facts are labelled unknown |
| 6 | Play | Session starts, telemetry appears, desktop notifications behave |
| 7 | Stop | Only the launcher's own processes stop; nothing unrelated is killed |
| 8 | Relaunch | Selected runtime, graphics and history persist |
| 9 | Diagnostics | Preview is redacted and copyable; the saved report is written under `reports/` in the launcher data directory |
| 10 | Upgrade from `v0.5.0-alpha.1` | Migration backup and dataset marker appear; second start is clean |

### Upgrade test (highest value)

If you have `v0.5.0-alpha.1` data, this is the single most valuable report:

1. Copy `~/.config/vi-launcher` and `~/.local/share/vi-launcher` aside.
2. Install `v0.8.0` over the old version.
3. Start once. Confirm a `migrations/` backup directory and a dataset marker
   appear in `~/.local/share/vi-launcher`.
4. Start a second time. It must start normally with no further migration.
5. Confirm your runtime selection, graphics settings and session history are
   intact.
6. Do **not** downgrade in place afterwards. Downgrading requires restoring the
   pre-migration backup; see [DATA-MIGRATION.md](DATA-MIGRATION.md).

### Rejection test

Copy your data aside, then corrupt one document (for example truncate
`preferences.json`) or copy a document from a newer build. Start the launcher.
It must refuse to start, name the affected file, leave it byte-for-byte
unchanged and explain how to restore it. Restore the copy afterwards.

## 5. Privacy-safe reports

The launcher's own diagnostic report is redacted before it is shown: the home
path, configured runtime roots, username, hostname and UID are replaced, and
values behind sensitive keys (`token`, `password`, `secret`, `env`, …) are
removed. The report includes safe host context (launcher version, distribution,
kernel, architecture, session type, desktop name, GPU name/driver and capability
availability) but no logs, environment variables or save contents. Absolute paths
outside your home and configured roots are not rewritten. Redaction is a
convenience, not a guarantee.

Before you attach anything, remove or replace:

- absolute paths containing your username, and any custom runtime root;
- hostnames, machine names and IP addresses;
- save contents, shader caches, screenshots of game UI with personal data;
- runtime binaries, game files, keys and upstream archives;
- anything you would not post publicly.

Useful and safe to include: distribution and version, kernel, desktop session
(Wayland/X11), desktop environment, CPU/GPU model and driver, RAM/VRAM, runtime
family and version, relative folder layout (`run.sh`, `game.exe`, `cache/`,
`saves/`), and redacted launcher output.

## 6. How to report

1. Open a **Compatibility report** issue from the repository's issue templates.
2. Fill in every required field; use "Not tested" rather than leaving a gap.
3. Attach only redacted text. Do not attach binaries or saves.
4. Set the severity you actually observed:
   - **Blocker** — data loss, a launcher that will not start, a crash, or a
     launch/stop failure on a supported configuration.
   - **Major** — a documented step fails but there is a workaround.
   - **Minor** — confusing message, cosmetic or cosmetic-adjacent problem.

Security issues must not be filed publicly; use
[the private advisory form](https://github.com/Benflex1/VI-Launcher/security/advisories/new).

## 7. What is deliberately out of scope

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). In short: managed runtime
downloads, mod management, launcher self-update, Windows, and any claim about
runtime or game stability. The launcher's stability does not imply the runtime's
stability.
