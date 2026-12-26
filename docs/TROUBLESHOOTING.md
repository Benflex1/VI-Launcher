# Troubleshooting

## The launcher starts but no runtimes are found

- Open **Settings → Folders** and confirm the folder that contains your
  runtime is listed. Existing installations can be imported in place from
  **Runtimes → Use a runtime you already have**.
- A built-in runtime is only offered when its expected layout and integrity pins
  match. A modified or newer build can still be imported as a user runtime, but
  Play asks once (**Accept & Play**) before it runs a build it has not trusted.
- Check that the folder is readable by your user. Do not move or edit a runtime
  while the launcher is scanning.

## Launcher data could not be migrated

- The launcher validates preferences, session history, the runtime registry,
  archived-recording IDs, managed-version pointers and `host.json` before it
  reads them. A malformed file or one written by a newer Pierhead stops
  startup and is left unchanged.
- Read the error: it names the file and says whether it was not changed or was
  restored from a backup.
- Migration backups and a recovery journal live under
  `${XDG_DATA_HOME:-~/.local/share}/vi-launcher/migrations/`. Do not delete them
  while troubleshooting. Copy the required document from the most recent
  `from-*-to-*` backup back into place only after confirming the file.
- A newer schema error means this build is too old. Update Pierhead instead
  of editing `data-version.json` by hand. Downgrading is not supported in place;
  restore the pre-migration files from `migrations/from-1-to-2-*/` while the
  older launcher is closed.
- Do not delete `state.json` or `sessions.json` to "start clean"; that
  discards settings, installations, accepted builds or history. Move them
  aside only after making a copy.

## First-run folders

Folders are chosen with the file picker, so they always exist.

- **"Not allowed to read that folder."** The folder or a parent is not readable by
  your user. Choose a folder you own, or fix the permissions in your file
  manager. Nothing is changed for you.
- **"Read-only for your user."** Runtimes can be imported from a read-only folder,
  but game data and saves cannot be written there.
- **"supports 64-bit Intel/AMD (x86_64) Linux only."** The launcher runs on other
  systems for inspection but supported runtimes are not expected to launch.
- **The game was not found.** The search looks for `game_scarlett_master.exe` and
  `shaders.rpf` in the same folder, up to five folders below your home folder or
  a local disk. It leaves out hidden folders, links and network drives, and ends
  after six seconds. Choose the folder yourself if the game is somewhere else.
- **No runtime was detected.** On the first-run screen open **I already have a
  runtime** and choose its folder, or use the **Runtimes** tab later. Import
  never executes the folder.

## A host configuration (`host.json`) error at startup

The message names the file. The launcher never edits it for you. Fix the setting
named in the message, or rename the file (for example to `host.json.bak`) to
return to automatic detection. Runtime folders, game files and saves are not
touched, and you can choose folders again in Settings.

## Updates

- Automatic checks are **off by default**. Turn them on, or check manually, on
  **Settings → Open updates**.
- *A runtime or mod is missing in the list*: only a check finds new versions, and
  the daily one looks for runtimes and mods only with *For everything*. A runtime
  that you keep on its version, one whose project ended, a mod that is off and your
  own copy of a mod have no updates. New pre-releases are not offered; choose them
  under *All versions* on the Runtimes page.
- *A project did not answer*: its server is down or does not let you through. The
  others are checked all the same, and a daily check asks again after six hours.
- *Cannot write to …*: the AppImage is in a folder that belongs to the system.
  Move it to a folder of your own, for example `~/Applications`.
- *Did not show a password prompt*: your session has no polkit agent. Copy the
  command from the menu beside **Update and restart**.
- *Not signed with Pierhead's key*: the files are not the ones the project
  published. Do not install them by hand either, and please open an issue.
- An update that does not start on your computer is not installed; the running
  version stays. The AppImage that the last update replaced is
  `launcher-update/previous.AppImage` in the data directory.
- *Cannot reach api.github.com*: check the connection, VPN or proxy. A manual
  check can be repeated at any time.
- *Limiting requests (HTTP 403/429)*: GitHub limits anonymous requests per hour
  per address. Wait up to an hour. Automatic checks back off by themselves.
- *Needs curl*: install `curl`, or set `"tools": {"curl": "/absolute/path"}` in
  `host.json`.
- Delete `launcher-update.json` from the data directory to reset the update
  choices, and `runtime-versions.json` to forget which runtimes stay on their
  version. They contain no other user data.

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
- If a runtime with the same ID and a different descriptor is already there,
  choose **Remove from Pierhead** in its menu on the Runtimes page first. A
  descriptor without any runtime is named in the message; move it away yourself.
  Re-importing the *same* descriptor is supported and adds a second
  installation without duplicating settings.
- An import is saved in one write of the launcher state. A failed or
  interrupted import leaves nothing behind except, at most, the descriptor
  copy in the configuration directory, which the next import of the same
  folder reuses. Importing never changes the configured runtime folders.

## A removed runtime should come back

- After **Remove from Pierhead** its folder is where it was. Choose *Use one from
  a folder* on the Runtimes page: a build that Pierhead knows is listed there with
  **Add again**, any other is imported from its folder as before. If you imported
  it with a descriptor from another place, that is in
  `${XDG_CONFIG_HOME:-~/.config}/vi-launcher/runtimes/removed/`.
- After **Delete** its folder is in the trash. Restore it in your file manager,
  then import it. Disk space is freed when you empty the trash.
- If a folder cannot be moved to the trash, its disk has none that your desktop
  can use, or the folder is not yours. Nothing is changed then. Remove the runtime
  from Pierhead, and delete the folder yourself.

## An interrupted operation could not be recovered

Mod deployments write a journal
in `~/.local/share/vi-launcher/transactions/` before they move any file. On the
next start the launcher finishes or rolls back each one. If a journal cannot be
read, is from a newer launcher, or its rollback fails, the launcher keeps it and
blocks new mod deployments until it is resolved. Runtime folders are never
written by these operations, so vanilla play stays available.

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
- A failed launch names where it is fixed; the message offers a button to
  that page (Mods, Runtimes or Settings).
- If `host.json` sets `"execution": "sandboxed"`, Bubblewrap must be installed
  and permitted. A requested sandbox failure is reported; the launcher never
  retries unsandboxed automatically.
- If `host.json` sets `"execution": "managed"`, a user systemd session is
  required. The default (standard) execution does not require systemd,
  Bubblewrap or Wayland.
- Close terminal gameplay or benchmark commands that hold the launcher's shared
  runtime coordination lock (under `XDG_RUNTIME_DIR`, usually
  `/run/user/<uid>/vi-runtime.lock`).
- If "A guarded runtime operation is active" appears with no session running,
  a coordination lock is held or its directory is unusable. The launcher locks
  `$XDG_RUNTIME_DIR/vi-runtime.lock` (without a logind session directory,
  `$XDG_DATA_HOME/vi-launcher/run/vi-runtime.lock`) and
  `$XDG_DATA_HOME/vi-launcher/coordination/vi-runtime.lock`. Each directory must
  be a real directory owned by you and not writable by others; an unsafe
  directory fails closed. Otherwise close any terminal gameplay or benchmark
  command that holds the lock.
- "Cannot acquire the launcher instance lock" means another Pierhead process
  is still running (its lock lives at
  `$XDG_DATA_HOME/vi-launcher/instance.lock`). Close it and retry. Do not delete
  the lock file while a launcher is running.

## An installed runtime does not start

- **Not set up yet** on Play means that a program the runtime needs is missing.
  **Set up** gets it. If your system has no password prompt for the launcher
  (`pkexec`), Play says **Not ready yet** and shows a command instead. Run it in
  a terminal, then choose **Check again**.
- **Could not start** and **Ended with an error** on Play come with the reason
  and, after a session, with its log. **Retry** starts the game again.
- Otherwise read the session log (Diagnostics). The launcher-written wrapper says
  what is missing, for example the game executable in the game folder chosen in
  Settings.
- `bwrap: setting up uid map: Permission denied` in the log: your system lets only
  programs with an AppArmor profile make containers (Ubuntu since 23.10).
  Choose **Set up** on Play, or run
  `sudo apt install bubblewrap apparmor-profiles`, then
  `sudo apparmor_parser -r /usr/share/apparmor/extra-profiles/bwrap-userns-restrict`
  and
  `sudo ln -s /usr/share/apparmor/extra-profiles/bwrap-userns-restrict /etc/apparmor.d/`.
  This is Ubuntu's own profile, and Ubuntu 25.04 and newer turn it on by
  themselves. To undo it, delete the link and restart.
- The runtime chooses its Proton. LarpCity on an AMD card skips GE-Proton
  before 11-16 and proton-cachyos 11.0 builds before 20261120, which end the
  game before its first frame, and asks for GE-Proton 11-16 or newer, or
  Proton Experimental, when nothing else is installed.
- To use a specific Proton, choose it in Settings under Advanced. For one
  runtime only, write its folder to
  `~/.local/share/vi-launcher/runtimes/<id>/state/proton-path`.
- The first Play runs the runtime's one-time setup (for LarpCity the
  Microsoft shader compiler, for VIctory Bogdy the same). It needs the
  network; a failed step is retried on the next Play.
- LarpCity starts in a window: choose borderless in its settings menu (F10)
  or press Alt+Enter; the game remembers the choice. Settings the menu marks
  as fixed by the environment (upscaler, upscaler mode, frame rate) are on the
  Graphics page.
- **Shader cache: Not built yet** means the runtime has not compiled shaders
  in its cache folder yet. The first start of a new or updated runtime is slow
  while it builds them.
- **Preparing shaders** takes minutes on the first Play of VIctory Bogdy, and after
  an update of it or of the graphics driver: about five on a Ryzen 7 7800X3D with
  a Radeon RX 7900 XTX, longer on a slower processor. **Cancel** keeps what is done.
  If it never ends or the computer does not cope with it, choose **Leave to the
  game** for **Shaders** on the Graphics page. When it stops early, the session log
  says so, and the game starts and makes the rest itself.
- An install that stopped with "Its layout changed" found a package the
  launcher cannot start yet. Nothing was changed; import the runtime folder
  with your own descriptor instead.
- "GitHub refused the request because of its rate limit": GitHub allows 60
  unauthenticated API requests an hour. Try again later.

## The game has no network, or a first Play cannot download

- Installed runtimes play without network by default; the session log says
  `the game runs without network access`. To allow it for one runtime, set
  **Network access** to **Allowed** on the Graphics page.
- If Play stops because umu-launcher or the runtime cannot download a Proton
  build, allow the network for one Play, then block it again.
- `bubblewrap cannot make a network namespace for the game` means
  unprivileged user namespaces are off or restricted (Ubuntu since 23.10 allows
  no container inside a container); the line quotes bubblewrap's own message.
  The game then plays with network.
- Inside the namespace only the loopback network exists: an X server reached
  over TCP (`DISPLAY=localhost:10.0`, for example through `ssh -X`) cannot be
  reached. Allow the network for that runtime.

## A build fails

- **The build tools are not ready** shows what the project's
  `linux/build.sh --check-deps` said. The launcher gets every tool it names, so
  the usual reason is a Rust version that could not be downloaded. Try again.
- **The build failed** shows the last lines of
  `~/.local/share/vi-launcher/runtimes/<id>/build/build.log`; the git steps
  are in `build/git.log`. Nothing was installed and the earlier install, if
  any, still plays.
- **The branch is now at …** means LarpCity's Linux branch moved past the
  commit its release notes name. The installed build keeps working; build
  again once the project publishes its next release.
- **Does not match its pinned SHA-256** means a DLSS or FSR file from NVIDIA
  or AMD changed. Nothing was installed; report it.
- If a build keeps failing on a stale checkout, choose **Remove build files**
  (shown on a built install) or Delete, then build again.

## Play shows a session after the launcher was closed

If Pierhead closed or crashed while a game ran, it looks for that session
when it starts. A session that still runs is shown on Play with **Stop**; stop
it there before playing again. Its live numbers and log are not available. A
session that ended in the meantime appears in **Diagnostics → Sessions** as
**Ended**. The launcher only takes over a process that it started itself in
this boot, matched by process ID and start time, so it never stops an
unrelated program.

## VODKA says "No longer available"

Its developer ended the project on 24 December 2026, so the launcher cannot
install, update or build it. Your copy keeps playing, without updates and
without a new try at AMD FSR files that could not be downloaded. Delete it on
the Runtimes page once you no longer need it; that also deletes its saves, so
copy them to another runtime with **Add latest saves** first.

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
  **Settings → Advanced → Launcher memory watchdog** if the runtime wrapper should own all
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
- To try another runtime without starting over, choose it on Play. If your
  latest saves are in another runtime, Play offers **Continue with your latest
  saves**. Only story saves count for this, not the player profile and settings
  that the game writes at every start. The offer does not appear after **Not
  now** (until there are newer saves), while Play starts with mods, which has
  its own saves, or for saves that were made with mods.
- The same is always available on the Saves page: **Add latest saves** on the
  runtime's profile. It is offered on every profile with versioned saves (all CNF
  profiles, imported runtimes and installed LarpCity, VODKA and VIctory
  Bogdy), not on VIctory hwrt. An install from an older launcher gets it at
  the next start, unless its executable or wrapper changed since you trusted
  it; choose Update on the Runtimes page then.
- To bring in saves from elsewhere (another computer, an old install, a
  shared save), use **Import saves** on the profile and choose a folder or a
  save file. A single save file needs a profile that already has saves, to
  know the player folder it belongs in; if the launcher says so, play that
  runtime once and import again.
- If **Add latest saves** says it has nothing to add and lists the saves as
  kept, the runtime has progress of its own, usually because you started a new
  game in it. Tick **Use these saves anyway** to load your saves there
  instead. The runtime's own progress stops loading; restore the backup taken
  first ("Before save migration") to get it back.
- Modded saves are listed separately, tagged **Mods**. A modded backup is
  restored into its mod profile's saves, never into vanilla saves. Modded
  saves can be a source for **Add latest saves**; saves made with mods may
  not load, or may behave differently, without the same mods.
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

## Mods do not load

- Mods load on a runtime with a verified mod contract (today CNF v1.2.4-amd,
  `cnf-v124-amd@3`, while its executable, wrappers and protected files are
  the reviewed ones) and on runtimes that load mods themselves (installed
  LarpCity and VODKA). Elsewhere Play says the runtime cannot load mods and
  starts without them.
- The first modded Play of LarpCity or VODKA sets up a separate Wine prefix
  (the shader compiler again), so it takes longer. Modded saves are separate
  from vanilla saves and appear on the Saves page tagged **Mods**.
- With **Mods** set to On, Play prepares the active profile first. If a mod
  needs attention (missing consent, a conflict, a missing dependency), Play
  stops with a message that opens the Mods page. It never starts vanilla
  instead. Fix the problem, or set **Mods** to Off on Play.
- "No mods are enabled" means the active profile has nothing to load. Enable a
  mod on the Mods page, or switch Mods off.

## Research tools are missing

Research benchmarks and the development recording inventory are developer
tooling, hidden in release builds. Set `VI_LAUNCHER_DEV=1` before starting the
launcher only if you are working on runtime development; imported runtimes are
still launched with their reviewed pins.

## The tray icon is missing, or the launcher exits at start

Install `libayatana-appindicator` (`libayatana-appindicator3-1` on Debian and
Ubuntu). Without it the launcher starts without a tray icon, prints "no system
tray" in the terminal, and **Diagnostics** lists the system tray as missing;
minimizing then minimizes the window instead of hiding it. Releases up to
`v0.9.3` exit at start instead, with "Failed to load ayatana-appindicator3" in
the terminal ([#16](https://github.com/Benflex1/VI-Launcher/issues/16)). The
tray itself is optional; the launcher also has window controls and can be
reopened from the application menu.

## Where to find logs

Use **Diagnostics → Sessions → Log** for a completed session's runtime log, and
**Export report** for the redacted report preview. Saved reports are written to
`${XDG_DATA_HOME:-~/.local/share}/vi-launcher/reports/session-<id>.json`. The
launcher does not send telemetry. Application data lives under
`${XDG_DATA_HOME:-~/.local/share}/vi-launcher`; configuration lives under
`${XDG_CONFIG_HOME:-~/.config}/vi-launcher`.
