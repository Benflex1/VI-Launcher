# Known limitations — v0.11

The list below is what the build deliberately does not do, and which known
risks remain. It is the list referenced by the
[testing guide](TESTING-GUIDE.md). Items marked **beta** are compatibility and
reliability requirements carried into the v1.0 acceptance (E01–E03). Fixed
items are recorded in the [changelog](../CHANGELOG.md).

## Product scope

- **Runtime installs: three projects.** The Runtimes
  page installs LarpCity, VIctory Bogdy or PengVIn in one
  click, or imports a runtime folder you already have. Accepted limitations:
  - one previous version is kept to go back to. An older one is downloaded or
    built again, and only while its project still publishes it with a package for
    Linux and a checksum. Of LarpCity that is `v1.3.1` and later, of PengVIn
    0.3.1 and later;
  - all versions of a runtime share its saves, settings and Proton prefix. A
    save that a newer version wrote may not load in an older one;
  - VODKA is no longer offered: GitHub blocked its repository on 22 December
    2026 and its developer ended the project two days later. An installed copy
    keeps working without updates and can be deleted on the Runtimes page;
  - which projects are offered comes from the
    [runtime list](RUNTIME-LIST.md) of this repository, which is not signed
    yet. Without network the launcher uses the last list it knows;
  - nobody reviews these projects. LarpCity comes from its own
    forge (`git.larpcity.xyz`) and VIctory Bogdy from its own
    (`git.victorybogdy.com`). Neither records digests: each package is checked against the `SHA256SUMS.txt`
    the project publishes beside it, which proves the parts arrived intact
    and match what the project announced, not that it is safe. The launcher
    asks you to make sure first;
  - VIctory Bogdy runs on AMD Radeon RX 6000 and newer only since its version
    2.8. Its project says that nobody there has tried it on Linux;
  - an installed runtime is user-supplied: the safety warning is the only
    confirmation, and mods are organize-only on it;
  - **Delete** on the Runtimes page removes an install with its saves, settings,
    mod profiles, Proton prefix and caches; backups of its saves stay on the Saves page;
  - what the launcher downloads for a runtime (umu-launcher, GE-Proton, Rust's
    installer) is one fixed version of each. A newer one comes with a launcher
    release;
  - packages can be installed on Arch, Debian, Ubuntu, Fedora, openSUSE and
    systems based on them. Elsewhere, and on systems that take no additional
    packages such as SteamOS and Bazzite, the launcher only says what is
    missing. Its command is not a system update: on an outdated Arch it can
    fail, and the message then says to update first;
  - VIctory Bogdy needs a processor with AVX2; its Linux support is
    experimental upstream;
  - the game plays without network unless **Network access** on the Graphics
    page allows it. Blocking it needs bubblewrap with unprivileged user
    namespaces around umu-launcher's container, which Ubuntu since 23.10 does
    not allow. Where that is missing, the game keeps
    network access, and Play and the session log say so. The game has its own
    crash reporter, which uploads memory dumps when it can reach the network. A
    first Play before umu-launcher has its runtime also keeps the network;
  - a package's `build-info.json` is only compared with its tag. A mismatch
    is reported on the Runtimes card but does not stop the install, and a
    package without one is not checked;
  - a new upstream package layout can break an install until the launcher
    is updated. The install then stops with a message and changes nothing;
  - the Graphics page offers the game settings of LarpCity, VODKA and
    VIctory Bogdy.
- **Build from source (LarpCity).** Accepted limitations:
  - with your own rustup, the Rust version LarpCity asks for and its Windows
    target are added to it and stay there;
  - cargo-xwin accepts Microsoft's SDK license and downloads it;
  - the downloaded shader compiler needs glibc 2.38 (Ubuntu 24.04, Debian 13 or
    newer);
  - the build runs the project's own scripts as you, without a sandbox, so it
    needs the same trust as a download;
  - LarpCity is built from the Linux branch and commit its release notes name
    (`release/linux-<tag>`), not from the tag, because the tag has no Linux
    files. If the branch has moved past that commit, the build stops;
  - NVIDIA DLSS and AMD FSR are pinned to one version each. When LarpCity
    moves to another version, building it needs a launcher update;
  - a build takes minutes, and its files under `build/` use 2 GB or more
    until you choose **Remove build files**.
- **Mods: one verified runtime, plus runtimes that load mods themselves.**
  The Mods page keeps a mod library, profiles, conflicts, load order and code
  consent per installation. Reviewed modded Play is available only on CNF
  v1.2.4-amd, through the verified contract `cnf-v124-amd@3`, and only while
  the installation has the exact reviewed executable, wrappers and protected
  runtime files. A runtime you trusted can declare that it loads mods itself;
  installed LarpCity and VODKA do. Their modded Play gets separate saves, Wine
  prefix and settings, but no sandbox and no review: the separation relies on
  the runtime's wrapper. Every other runtime is organize-only.
  **Browse** lists the mods of aVIary's signed list that go into the mods
  folder of the selected runtime. Mods that put files next to the game's
  program are left out. For native Linux runtimes it lists the mods of PengVIn's
  community, [which nobody signs or reviews](MOD-CATALOGUE.md#mods-for-native-linux-runtimes).
  Most of them are built on your computer, which needs compilers and Rust; a few
  also need headers of system libraries, and say so only when the build fails.
  Options that such a mod reads from a file next to its library cannot be set,
  [because that folder is read-only](MOD-CATALOGUE.md#settings-and-files-of-these-mods).
  Accepted limitations of modded sessions:
  - in the reviewed CNF sandbox mods cannot write in their folder, so they start
    with the settings they came with;
  - programs you put into a profile's mods folder yourself are moved out of it
    before the next Play; install them on the Mods page;
  - no live telemetry in the launcher (#10);
  - the first modded session compiles its own pipeline caches (#13).
- A mod file with a data name (`.txt`, `.bin`, …) that starts like a Windows
  program is refused at import.
- Shaders are prepared before the game only where the runtime has a command for
  it: VIctory Bogdy and PengVIn. LarpCity has none, so the game makes them. The
  preparation keeps the processor busy for minutes, and the driver's own cache can
  grow to 10 GB.
- The launcher updates itself only as the published AppImage or package. A
  copy you built shows a command instead, and so does a package on a system that
  takes none while it runs (Silverblue, Bazzite). Going back to the version before needs
  the kept AppImage by hand, and only works while its data format is the same.
- Linux x86_64 only. Windows, macOS and ARM are out of scope.
- Runtime and game stability is outside the launcher's control. A launcher
  crash report does not imply the runtime is supported.
- Save migration is additive only: it adds a newer committed save beside the
  target's existing saves, backs the target up first and never deletes or
  rewrites existing files. A target that already holds newer saves, such as a
  new game started there, keeps them unless you tick **Use these saves
  anyway**. That adds your saves above the target's numbers so the game loads
  them; the game may then delete the target's own saves, and only the backup
  taken first brings them back. Saves can be added to every profile with
  versioned saves, the stable CNF profile and imported runtimes included, but
  not to modded saves or to VIctory hwrt, whose saves have no version numbers.
  Modded saves can be a source; saves made with mods may not load without
  them.
- **Import saves** reads a folder or a save file from anywhere. A save is
  placed by its folder name or, for a loose save folder, by the slot name in
  its manifest, below the target's own player folder. A target that was never
  played and holds no saves cannot take a loose save; play it once first. A
  save without a `v<N>` folder name is ordered against the target's by write
  time only.
- **Steam entries** start the launcher and the game without the Steam overlay.
  Steam has to be closed while one is added or removed, and its Flatpak and Snap
  packages are not supported. The file format is what current Steam clients
  write; Pierhead refuses a file it does not understand completely.
- **Controllers** use the launcher's own pages. The windows of the system that
  choose a folder or a file, ask for a password or show a web page need a mouse, a
  touchscreen or a keyboard. For typing, on a Steam Deck press the Steam button and
  X. Joysticks and steering wheels do not move through the pages. Steam's gaming
  mode was tried in gamescope with a simulated controller, not on a handheld yet.

## Security and trust

- Since `v0.9.6` the checksum list of a release (`SHA256SUMS`) is signed with the
  project's release key, which is not on GitHub. The launcher and `install.sh`
  install nothing without that signature. If the key were lost, users would have
  to install one release by hand.
- Older releases rely on GitHub OIDC build attestations and published SHA-256
  checksums alone. `v0.5.0-alpha.1` and `v0.5.0-alpha.2`
  artifacts have their own published checksums; the published
  `v0.5.0-alpha.3` artifacts are attested by the tagged release workflow, and
  the published `v0.5.0-alpha.4` artifacts are the exact bytes attested by the
  release-candidate workflow run for the tagged commit. The published
  `v0.5.0-alpha.5`, `v0.7.0` and `v0.8.0` artifacts are likewise the exact
  attested bytes of their release workflow runs.
- Commits and tags are not signed.
- The DEB and RPM packages have no signature of their own and come from no package
  repository, so `apt upgrade` and the like do not update Pierhead; the launcher
  does. Its signed `SHA256SUMS` covers them.
- The AppImage is not bit-reproducible. The source tarball is deterministic
  (`git archive` with normalized metadata), so its checksum can be reproduced
  from the tag.
- A user-supplied `vi-runtime.json` is untrusted input. Descriptors are rejected
  for unsafe paths, reserved environment variables and missing presets, and
  recognition never grants launch trust. A descriptor is still configuration,
  not a security boundary.
- Launch wrappers run as a copy in the launcher's data folder and start the
  installation their descriptor declares in `launchRoot`:
  `"environment"` (the folder in `VI_INSTALLATION_ROOT`) or
  `{"home": "<folder>"}` (always that folder below the home directory). The
  bundled CNF and Victory runtimes declare `{"home": "Games"}`, so a reviewed
  layout imported from any other folder is recognised but cannot be played.
  For a user descriptor without `launchRoot`, the launcher only checks that
  the wrapper text mentions `VI_INSTALLATION_ROOT` or the selected folder; this
  catches configuration mistakes but does not prove what the wrapper does.
- The launcher reads telemetry from the descriptor-declared `telemetryRoot`
  only. Values shown are runtime-reported, not authenticated.
- After a session with mods failed, Play compares its mods with the last
  session of the same mod profile that ran for at least a minute and was closed
  or stopped. It does not know which mod caused the crash, and it does not see
  changed settings of a mod. A mod from a file on disk is turned off instead of
  taken back, because no earlier version is remembered for it.
- Diagnostic reports omit runtime log lines and environment variables by
  default, and redaction covers the home directory and configured runtime roots
  only. Review absolute paths outside those roots before sharing a report.
- **beta:** two launchers contend through the session directory and through
  the private data directory, even when their `XDG_RUNTIME_DIR` values differ.
  Two installations with different `XDG_DATA_HOME` values are separate data
  sets and do not share the private lock. Since v0.9 the launcher no longer
  also locks the predictable `$TMPDIR` path. Every release locks the session
  directory, so a normal desktop session still excludes older releases;
  without a logind session, an older release may resolve a different
  directory. The runtime's own wrapper lock remains the last line of
  defence. Recovery instructions are in [TROUBLESHOOTING.md](TROUBLESHOOTING.md).
- **0.7:** legacy executable acceptance that cannot be tied to exactly one
  installation stays unassigned after the dataset-3 upgrade, so a runtime with
  several installations asks for acceptance again. Save backups made by
  launchers that did not record their source folder are shown as shared, not
  owned by one installation.
- **0.7:** a moved external installation is not re-attached automatically. Use
  **Runtimes → Missing installations → Relocate**.
- **0.7:** a reviewed runtime declares the folder its pinned wrapper starts
  (`launchRoot`). A second installation of it in another folder, for example
  a library root on another drive, cannot start. Its card and Play say so and
  name the folder that does.
- **beta:** a restore request requires an integrity digest in the backup
  metadata. Backups written by very old launchers that never recorded one cannot
  be verified and are refused rather than replacing live saves.
- A launcher that closes or crashes during a session finds the session again
  when it starts (`active-session.json`): Play shows it running with Stop and
  cannot start a second one. Live numbers, the session log and the memory
  watchdog of that session do not come back, and its history entry has no
  frame-time data. A session that ended while the launcher was closed is
  recorded as **Ended**, because its exit status is unknown.
- The game's output goes to the launcher through pipes. When the launcher
  closes or crashes, the next line a wrapper writes ends it with SIGPIPE, so
  most sessions end soon after a launcher crash rather than running on. Making
  a session outlive the launcher needs its output to go somewhere else first.
- **beta:** a wrapper that exits before its systemd scope becomes discoverable
  can leave that scope running after an immediate Stop. This needs a real-runtime
  acceptance run and a wrapper that changes process group or session.
- **beta:** PengVIn reports its FPS every 500 frames, so the first number
  appears after about ten seconds of play and updates every five to twenty
  seconds. The 1% lows and hitches need **Diagnostic Play** and cover the last
  minute of the session.
- **beta:** a native Linux runtime you imported yourself shows no FPS unless its
  descriptor names a [`telemetry` format](RUNTIME-DESCRIPTORS.md#numbers) and
  its wrapper passes the runtime's output through. Memory is always shown.
- **beta:** setup refreshes hash a native runtime's game binary each time;
  for a 690 MB binary that is about half a second.
- **beta:** PengVIn cannot write its `.last-load` record at the top of the
  sealed mods folder and logs a warning each modded start. That record only
  feeds PengVIn's own launcher; mod state, data and logs go to the writable
  `.pengvin` folder and are kept per mod profile.
- **beta:** a PengVIn whose saves were moved outside its own folder cannot be
  used, because save backups never leave the runtime's folder. Neither can one
  that runs in a Distrobox, as PengVIn's installer sets it up on SteamOS and
  similar systems. The Runtimes page says so in both cases.
- **beta:** PengVIn is built on your computer, because the project publishes no
  ready-made builds. That needs about 6 GB and minutes to an hour. Systems that take no additional packages, such as
  SteamOS, are not supported yet. Only its stable channel is installed. A
  server could hold back a newer release from a first install without the
  launcher noticing.
- **beta:** PengVIn started from Pierhead does not reach the desktop's
  session bus, so what it does over that bus does not work there.
- **beta:** a PengVIn setting chosen in Pierhead cannot be changed in the
  game's own menu while that game runs, and the launcher does not show what a
  setting left at **Set in PengVIn** is. Only the settings that every PengVIn
  since 0.3.0 has are offered. An upscaler PengVIn has not used before is
  downloaded by PengVIn before the game starts, which needs **Network access**
  for that start. Whether the graphics card can run it is not checked.

## Packaging

- Without `libayatana-appindicator` (or `libappindicator3`) there is no tray
  icon, and minimizing does not hide the launcher to the tray.

## Release pipeline

- The AppImage job runs on `ubuntu-24.04` inside a digest-pinned `ubuntu:22.04`
  container, so the glibc 2.35 baseline no longer depends on the retiring
  `ubuntu-22.04` runner image. The container digest must be refreshed
  deliberately (security updates arrive via `apt` at build time).
- The Arch package builds in `archlinux:latest` with `pacman -Syu`, so package
  contents are not bit-reproducible.
- Action pins are full SHAs at current Node 24-era major versions; review them each release.
- The release workflow retains artifacts for 90 days. Publishing the retained
  attested bytes is a manual, owner-approved step; rebuilding locally produces
  unattested files that must not be published in their place.

## Platform observations

- GPU enumeration, cgroup, ntsync, Bubblewrap, systemd and Proton detection are
  read-only probes. A missing optional tool is reported as unavailable and does
  not block Play unless `host.json` sets an `"execution"` mode that needs it.
- Proton builds are found in `compatibilitytools.d` and `steamapps/common` of
  Steam (also the Flatpak and its libraries on other disks) and in
  `/usr/share/steam/compatibilitytools.d`. Settings lists only those; for one
  elsewhere, set `"proton"` in `host.json` to its folder.
- The capture-session path exists in the backend but no bundled descriptor
  declares `captureDriver`/`captureOutput`, so capture sessions are currently
  unavailable for shipped runtimes.
- Disk-usage labels derived from wrapper scripts cover configured roots below
  `$HOME`; installations under `/opt` or `/mnt` show no per-folder labels.
- `host.json` rejects unknown fields, so a future schema addition from a newer
  build fails deserialization rather than reporting "update Pierhead". The
  data-version documents do produce the update message.
- Benchmarks are developer tooling: the Benchmarks tab and benchmark launches
  are hidden unless `VI_LAUNCHER_DEV=1` (or mock mode). Standalone telemetry
  import remains available in release builds.

## Data migration

- Supported upgrade path: `v0.5.0-alpha.1` to `v0.5.0-alpha.5`, `v0.7.0` and
  `v0.8.0` data → v0.9. Dataset 4 is upgraded to dataset 5, which keeps the
  launcher state in one `state.json`; see
  [DATA-MIGRATION.md](DATA-MIGRATION.md). The migration takes a byte-for-byte
  backup, writes a journal, rewrites known documents, and writes the dataset
  marker last.
- Supported downgrade path: none automatic. Restore the pre-migration backup;
  older builds refuse newer data without changing it.
- Malformed and newer-schema documents stop startup, name the file and are left
  byte-for-byte unchanged. The dialog explains how to restore from the
  migration backup.
- Mock mode uses a separate data directory (`vi-launcher-mock`) and never reads
  or writes the standard one.
