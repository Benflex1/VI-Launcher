# Pierhead testing guide

Thank you for testing. A report that says "this failed" with a short
environment description is more useful than one that says "works fine".

Test a published release, or a build from a pull request, and say which one.
Verify a downloaded release before running it; see
[INSTALL.md](INSTALL.md#verification) for checksums and attestations.
If a checksum or attestation does not match, stop and report it.

The Runtimes tab installs three community runtimes in the version you choose, or
imports a runtime folder you already have, or uses a PengVIn that its own
installer put on the computer. Mods load on CNF v1.2.4-amd with the verified
contract `cnf-v124-amd@3` and on LarpCity, VODKA and PengVIn, which load mods
themselves; every other runtime is organize-only.

## Use disposable state

**Never test against data you cannot afford to lose.**

- Copy your launcher data before an upgrade test:

  ```bash
  cp -a ~/.config/vi-launcher  /tmp/vl-backup-config
  cp -a ~/.local/share/vi-launcher /tmp/vl-backup-data
  ```

- For a fresh first run, point the XDG variables at a scratch directory.
  `qa/run-fresh-user.sh` in the repository shows the exact shape.
- Do not copy game saves into a report. Save behaviour is tested through the
  launcher's own backup and restore.
- Runtime and game folders are opened read-only. If the launcher wrote into
  one, that is a blocker: report it with the (redacted) path.

## The end-to-end session

One short session as a normal user covers the release. Record pass, fail or
skipped (with the reason) for each line.

| # | Step | Expected |
| --- | --- | --- |
| 1 | Start with no launcher data | One screen; the game is found, and a runtime beside it or the one for this computer is offered; nothing is executed before you trust it. Count the decisions until the game runs: three at most |
| 2 | Play, then Stop | The session starts with telemetry; Stop ends only the launcher's own processes |
| 3 | Runtimes: install a runtime (LarpCity, for example), then Play it | A warning asks you to make sure it is safe; the download shows progress and the runtime is selected; Play starts it without asking again |
| 4 | Play: change a quick setting, then Undo; Graphics: change the preset | The change is named and saved at once, Undo takes it back, and the next Play uses the new preset |
| 5 | Mods → Browse: install a mod that needs ViceHook; then add a mod archive, allowing its code | Both appear under Installed and are on; ViceHook came along. When the page offers updates, *Update all* makes them, and a mod's page can go back to the version before |
| 6 | Play with Mods on | The mod loads; vanilla saves are untouched. With Mods off, Play starts without it. If a session with mods crashes, Play names the mods that changed since one that went well |
| 7 | Saves: restore the backup taken before the modded session | The modded saves are restored, and a "Before restore" backup appears |
| 8 | Diagnostics: preview a report | Paths and user names are redacted |
| 9 | Settings → Open updates → Check for updates, with an older version of a runtime installed (*All versions* on its page) | The runtime is listed with what is new; *Update* installs it with its saves; its page offers *Go back* |
| 10 | Restart the launcher | Runtime, graphics, mods switch and history are kept |
| 11 | With a controller: go to every page, change a setting, install or remove a mod | The button names appear in the corner; the focus is always visible; nothing needs the mouse except choosing a folder |
| 12 | Upgrade: start the new build on a copy of older launcher data | A `migrations/` backup appears; the second start is clean; nothing is lost |

Optional rejection check: on a copy of your data, truncate `state.json` and
start the launcher. It must refuse to start, name the file, leave it unchanged
and explain how to restore it.

Before a release, two scripts check what no single computer shows:

- `qa/install-check.py --files <folder>` installs the version before in fresh
  containers of the five distribution families, updates it to the files in the
  folder, presses Play with both and removes the launcher. The user's data has to
  stay. With `--package` it does that with the DEB and RPM packages. Without
  `--files` it checks the published release. The release workflow runs it with
  the files it built.
- `qa/speed.py --check <program>` measures the
  [speed targets](V1-PRODUCT-SPEC.md#7-speed).

## Privacy-safe reports

The launcher's diagnostic report replaces the home path, configured runtime
roots, user name, host name and UID, and removes values behind sensitive keys.
It contains no logs, environment variables or save contents. Paths outside
your home and the runtime roots are not rewritten, so read the report before
sharing it.

Never attach save contents, runtime binaries, game files, keys or anything you
would not post publicly. Useful and safe: distribution, kernel, desktop
session, CPU/GPU and driver, RAM/VRAM, runtime family and version, relative
folder layout and redacted launcher output.

## How to report

1. Open a **Compatibility report** issue from the repository's templates.
2. Fill in every field; use "Not tested" rather than leaving a gap.
3. Set the severity you observed: **Blocker** (data loss, no start, crash,
   launch or stop failure), **Major** (a step fails with a workaround) or
   **Minor** (confusing message, cosmetic).

Security issues must not be filed publicly; use
[the private advisory form](https://github.com/Benflex1/VI-Launcher/security/advisories/new).

What the launcher deliberately does not do is listed in
[KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md).
