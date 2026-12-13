# Troubleshooting

## The launcher starts but no runtimes are found

- Open **Settings → Runtime folders** and confirm the folder that contains your
  runtime is listed. Existing installations can be imported in place from
  **Runtimes → Import a runtime folder**.
- A built-in runtime is only offered when its expected layout and integrity pins
  match. A modified or newer build can still be imported as a user runtime, but
  the launcher treats it as unverified until you accept its wrapper digest.
- Check that the folder is readable by your user. Do not move or edit a runtime
  while the launcher is scanning.

## Launcher data could not be migrated

- The launcher validates preferences, session history, the runtime registry,
  archived-recording IDs, managed-version pointers and `host.json` before it
  reads them. A malformed file or one written by a newer VI Launcher stops
  startup and is left unchanged.
- Read the error: it names the file and says whether it was not changed or was
  restored from a backup.
- Migration backups and a recovery journal live under
  `${XDG_DATA_HOME:-~/.local/share}/vi-launcher/migrations/`. Do not delete them
  while troubleshooting. Copy the required document from the most recent
  `from-*-to-*` backup back into place only after confirming the file.
- A newer schema error means this build is too old. Update VI Launcher instead
  of editing `data-version.json` by hand. Downgrading is not supported in place;
  restore the pre-migration files from `migrations/from-1-to-2-*/` while the
  older launcher is closed.
- Do not delete `preferences.json`, `sessions.json` or `registry.json` to
  "start clean"; that discards settings, history or accepted-build decisions.
  Move them aside only after making a copy.

## First-run folders

- **"That folder does not exist yet."** Use **Create folder**, or the single
  **Create folders and save** button on the Save step. The launcher creates only
  what you confirm, never overwrites an existing folder and refuses paths that
  are several levels away from an existing folder (usually a typo).
- **"Not allowed to read that folder."** The folder or a parent is not readable by
  your user. Choose a folder you own, or fix the permissions in your file
  manager. Nothing is changed for you.
- **"Read-only for your user."** Runtimes can be imported from a read-only folder,
  but game data and saves cannot be written there.
- **"supports 64-bit Intel/AMD (x86_64) Linux only."** The launcher runs on other
  systems for inspection but supported runtimes are not expected to launch.
- **No runtime was detected.** In the setup wizard use **Add an installed
  runtime**, or **Rescan** after you installed one. Import never executes the
  folder.

## A host configuration (`host.json`) error at startup

The message names the file. The launcher never edits it for you. Fix the setting
named in the message, or rename the file (for example to `host.json.bak`) to
return to automatic detection. Runtime folders, game files and saves are not
touched, and you can choose folders again in Settings.

## Launcher update checks

- Automatic checks are **off by default**. Turn them on, or check manually, on
  **Updates → VI Launcher**. Nothing is downloaded or installed; the page links
  to the official release page.
- *Cannot reach api.github.com*: check the connection, VPN or proxy. A manual
  check can be repeated at any time.
- *Limiting requests (HTTP 403/429)*: GitHub limits anonymous requests per hour
  per address. Wait up to an hour. Automatic checks back off by themselves.
- *Needs curl*: install `curl`, or set `"tools": {"curl": "/absolute/path"}` in
  `host.json`.
- Delete `launcher-update.json` from the data directory to reset the update
  choices. It contains no user data.

## Import fails

- Choose an absolute path to an existing folder. Supported reviewed layouts are
  recognised when the selected folder or one of its parent folders contains the
  descriptor's wrapper and executable. The launcher registers that installation
  root and still checks the reviewed hashes.
- If no supported layout is recognised, add a `vi-runtime.json` descriptor to
  the folder. It must name a wrapper or executable that exists below that
  folder.
- A descriptor with `..`, absolute paths or a reserved environment variable
  (for example `LD_PRELOAD`, `PATH` or `HOME`) is rejected. This is intentional:
  runtime descriptors are data, not a way to change the launcher's environment.
- If a different descriptor with the same runtime id already exists, remove the
  old one from the configuration directory after confirming it is obsolete.
  Re-importing the *same* descriptor is supported and adds a second
  installation without duplicating settings.
- A failed import is rolled back: no descriptor, runtime root or host setting
  change is left behind.
- If the launcher was killed in the middle of an import, the next start restores
  the previous configuration from a transaction journal and says so. Import the
  runtime again. If startup reports that it could not restore the journal, fix
  the named file's permissions and restart; do not delete the journal while it
  still names a problem.
- The import journal also restores `installations.json`, so a crash after the
  launcher recorded the new installation leaves no stray record behind.

## An interrupted operation could not be recovered

Managed installs, repairs and removals, and mod deployments, write a journal
in `~/.local/share/vi-launcher/transactions/` before they move any file. On the
next start the launcher finishes or rolls back each one. If a journal cannot be
read, is from a newer launcher, or its rollback fails, the launcher keeps it,
says so at startup and **blocks** what may depend on it:

- every new managed install, repair, removal or mod deployment;
- launching or activating the managed installation the journal names, or
  every managed installation when the journal cannot say which.

Installations you imported from your own folders are never written by these
operations, so their normal play stays available.

Restart the launcher first: recovery is retried on every start. If it keeps
failing, fix the permissions or free space of the folder the message names.
Do not delete a journal while the launcher still reports it unless you have a
backup of that folder, because its saved originals are the only copy needed
to roll the operation back.

## Native file dialogs do not open

The dialog plugin is built with the XDG desktop portal backend. Install
`xdg-desktop-portal` and the implementation for your desktop
(`xdg-desktop-portal-kde` on Plasma, `xdg-desktop-portal-gtk` on GTK desktops),
then sign out and back in. As a fallback you can type the path directly into the
folder field.

## The window is blank or WebKit fails to start

- Verify WebKitGTK 4.1 and GTK 3 are installed. The AppImage bundles its own
  copies; a distribution package uses the system libraries.
- Try `WEBKIT_DISABLE_COMPOSITING_MODE=1` if your driver has trouble with the
  WebKit compositor. This is a diagnostic workaround, not a supported default.
- Check that your session is Wayland or X11 and that the graphics driver is
  loaded. The launcher does not need a game running to open.

## Play does not start

- Resolve the preflight warnings first. Missing game files, an unavailable
  runtime wrapper, a held coordination lock or a failed integrity check stop the
  launch.
- If sandboxing is enabled, Bubblewrap must be installed and permitted. A
  requested sandbox failure is reported; the launcher never retries unsandboxed
  automatically.
- If the systemd scope backend is enabled, a user systemd session is required.
  Standard execution does not require systemd, Bubblewrap or Wayland.
- Close terminal gameplay or benchmark commands that hold the launcher's shared
  runtime coordination lock (under `XDG_RUNTIME_DIR`, usually
  `/run/user/<uid>/vi-runtime.lock`).
- If "A guarded runtime operation is active" appears with no session running,
  a coordination lock is held or its directory is unusable. The launcher locks
  `$XDG_RUNTIME_DIR/vi-runtime.lock`, `/run/user/<uid>/vi-runtime.lock` (when
  present), `$TMPDIR/vi-launcher-<uid>/vi-runtime.lock` and
  `$XDG_DATA_HOME/vi-launcher/coordination/vi-runtime.lock`. Each directory must
  be a real directory owned by you and not writable by others. If the
  predictable `$TMPDIR/vi-launcher-<uid>` directory was created by someone else
  or has unsafe permissions, the launcher ignores it (it prints one notice to
  stderr) and relies on the other locks, so it no longer blocks launching.
  You can remove that directory when it is not a legitimate lock. Without a
  logind session directory the launcher uses `$XDG_DATA_HOME/vi-launcher/run`
  instead of a path in `$TMPDIR`. An unsafe
  session or logind directory still fails closed. Otherwise close any terminal
  gameplay or benchmark command that holds the lock.
- "Cannot acquire the launcher instance lock" means another VI Launcher process
  is still running (its lock lives at
  `$XDG_DATA_HOME/vi-launcher/instance.lock`). Close it and retry. Do not delete
  the lock file while a launcher is running.

## Stop leaves a process

Use **Stop** once and wait for the graceful timeout before taking other action.
A stop request gives a systemd scope the grace period (8 seconds, 10 for CNF)
before escalating to SIGKILL; this no longer depends on the memory watchdog
being enabled. A runtime that leaves children behind in the session's process
group keeps the lease until they exit; after 3 seconds the launcher terminates
that group, never an unrelated process.

Do not kill the launcher while a session is running unless you have no
alternative. A launcher crash releases its locks immediately; a native managed
runtime can survive as an orphan, while an audited wrapper normally stops with
its sandbox. Reopen the launcher before launching again. The launcher will not
start a second session while the legacy runtime lock or a matching process is
still active. Report a reproducible orphan with the session log and the output of
`ps -ef` for the runtime process.

## Session warnings and automatic stops

- **"Host available RAM is below 4 GiB"**, **"Runtime memory pressure is high"**,
  **"GPU memory is nearing its device limit"** and **"GPU shared memory is
  nearing its device limit"** are warnings. They do not stop the session by
  themselves. Close other applications, lower the graphics preset, or stop the
  session.
- **"Launcher watchdog requested a graceful stop after two critical memory
  samples."** The launcher's own watchdog, for runtimes that support it, saw two
  critical readings at least five seconds apart. It requests the same graceful
  stop as the Stop button and escalates after the grace period. Turn it off under
  **Settings → Launcher memory watchdog** if the runtime wrapper should own all
  stop decisions; the setting applies from the next session.
- **"The operating system killed a process in the session after it ran out of
  memory."** Free memory or reduce the runtime's memory use before retrying.
- **"Keep-awake" or performance-profile warnings** mean the optional desktop
  hold could not be acquired. The session still starts; the screen may sleep or
  the power profile may not change.
- **"Cannot persist session telemetry/history"** means the session ran, but the
  launcher could not write its trace or history under the data directory. Check
  free space and permissions. The runtime files and saves are not affected.

## Saves

- Backups are created before a session and before a restore when the runtime's
  save profile is configured. Each new backup is bound to the installation it
  came from, so restoring it into a different installation with the same profile
  name is refused.
- Restore is refused while a session is active and rejects cross-profile or
  tampered backups. A backup without an integrity digest (from a much older
  launcher) cannot be verified and is refused instead of replacing live saves.
- Never test restore or delete on the only copy of your progress. Use a
  disposable profile.
- If a restore is interrupted or the live profile changes while it is prepared,
  the launcher applies the selected backup but keeps the exact previous live
  folder and names it in the error. Copy anything you need from that `.vi-restore-*`
  folder, then remove it. The automatic pre-restore backup is also named.
- Leftover backup staging (`.stage-*`), restore staging (`.vi-restore-*`) and
  crashed launcher temporary files are removed at the next start. No save file
  is touched by that cleanup.

## Diagnostics and privacy

Diagnostic previews and exports are generated only on request. A report contains
the session summary plus safe host context (launcher version, distribution,
kernel, architecture, session type, desktop name, GPU name/driver and capability
availability). It omits logs, environment variables and save contents by
default. Your home folder, configured runtime roots, username, hostname and UID
are redacted. Absolute paths outside those roots, such as a second games drive,
are **not** rewritten; review the preview before sharing.

Reports are saved as `reports/session-<id>.json` under
`${XDG_DATA_HOME:-~/.local/share}/vi-launcher`. Use **Copy report** in the
preview to attach the redacted text to an issue. Do not attach raw logs or
unredacted reports to a public issue.

## Upstream releases show Import-only

That is expected unless the runtime declares a verified native install contract.
The UI shows the upstream release for reference and disables automatic install;
use an existing imported build instead. A checksum published upstream proves
transport integrity, not that the runtime is safe.

## Source build controls are missing

Downloading source revisions, the offline build, candidate validation and the
development benchmark/recording inventory are developer tooling. They are
hidden in release builds. Upstream release and commit information remains
visible. Set `VI_LAUNCHER_DEV=1` before starting the launcher only if you are
working on descriptor development; imported runtimes are still launched with
their reviewed pins.

## The tray icon is missing, or the launcher exits at start

Install `libayatana-appindicator`. On the Arch package the launcher currently
exits at start without it, with "Failed to load ayatana-appindicator3" in the
terminal ([#16](https://github.com/Benflex1/VI-Launcher/issues/16)). The tray
itself is optional; the launcher also has window controls and can be reopened
from the application menu.

## Where to find logs

Use **Diagnostics → Sessions → Log** for a completed session's runtime log, and
**Export report** for the redacted report preview. Saved reports are written to
`${XDG_DATA_HOME:-~/.local/share}/vi-launcher/reports/session-<id>.json`. The
launcher does not send telemetry. Application data lives under
`${XDG_DATA_HOME:-~/.local/share}/vi-launcher`; configuration lives under
`${XDG_CONFIG_HOME:-~/.config}/vi-launcher`.
