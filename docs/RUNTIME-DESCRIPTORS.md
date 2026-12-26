# Runtime descriptors and the validator

A runtime descriptor (`vi-runtime.json`) tells Pierhead how to launch a
runtime installation you already have. This page covers the fields the launcher
reads, the rules it enforces, how to check a descriptor before importing it, and
what a descriptor can never do.

## Check a descriptor

```bash
pierhead --validate-descriptor path/to/vi-runtime.json          # readable report
pierhead --validate-descriptor path/to/vi-runtime.json --json   # machine-readable
```

From a source checkout, run:

```bash
cargo run --manifest-path src-tauri/Cargo.toml -- --validate-descriptor <file>
```

The validator:

- reads only the file you name;
- does not touch launcher data, runtime folders or the network;
- applies exactly the rules used by import and discovery. A test keeps the two
  in agreement over every fixture.

The exit status is 0 for a valid descriptor and 1 otherwise. Findings come in
three levels:

| Level | Meaning |
| --- | --- |
| `error` | The launcher refuses the descriptor. |
| `warning` | Accepted, but probably not what you want. |
| `note` | How the launcher will treat it. |

Synthetic examples of every outcome are in
[`src-tauri/fixtures/descriptors/`](../src-tauri/fixtures/descriptors/README.md).

## Trust: what a descriptor cannot do

The launcher decides where a descriptor came from. A descriptor cannot declare
it. A descriptor you import is **user-supplied**, and one carried over from an
earlier setup is **imported**. Neither can:

- become **reviewed**. Only descriptors bundled with the launcher are reviewed.
  Copying a reviewed descriptor's ID gives a warning and no trust.
- declare **reviewed** mod support. Reviewed mod contracts are compiled in
  (see [RUNTIME-MOD-CONTRACT.md](RUNTIME-MOD-CONTRACT.md)). A descriptor may
  instead say that its own wrapper loads mods (`"mods"`, below); you trust
  that together with the runtime.
- skip **integrity checks**. Without a pinned `wrapperHash` or `binaryHash`,
  the executable and wrapper digests are trusted when you confirm the safety
  warning of the import; otherwise Play asks before the first launch.
  Acceptance belongs to that one installation. It is not shared with other
  installations of the same runtime, and it does not survive a changed
  executable.

## Required fields

| Field | Meaning |
| --- | --- |
| `version` | Manifest schema. `2` is current. `1` is accepted and filled with schema-2 defaults. |
| `id` | Lowercase letters, digits, `.`, `-`, `_`. It must start with a letter or digit. |
| `family` | `Cnf` or `Victory`. Selects the launch profile and telemetry defaults. |
| `name`, `revision`, `provenance` | Shown in the UI. `provenance` should say where the build came from. |
| `wrapper`, `wrapperHash` | Launch script, relative to the installation, and an optional SHA-256 pin (empty string for none). |
| `binary`, `binaryHash` | Runtime executable and an optional SHA-256 pin. |
| `cacheRoot`, `cacheCompatibility` | Shader cache folder and the key that decides whether caches can be shared. An empty `cacheRoot` says that the runtime keeps its cache somewhere else by itself: the launcher then neither measures it nor asks for a warm-up. |
| `profile`, `savePath` | Save profile name and its folder, relative to the installation. |
| `modes`, `presets`, `options` | Graphics modes, named presets and launch options. A `Recommended` or `Balanced` preset is required. |
| `marker`, `rayTracing`, `shaderSet`, `recording`, `benchmark`, `shaderPreparation`, `updateReview` | Optional feature blocks. Use `null` when absent. |

Unknown fields are an error, so a typo is not silently ignored. Optional fields
include:

- `upstream`, a project URL shown to the user and never fetched automatically;
- `fixedEnv`;
- `requiredFiles`;
- `requires`;
- `conflictProcesses`;
- `telemetry`, which says how to read the runtime's output (see
  [Numbers](#numbers)), and `detailedTiming`, which offers **Diagnostic Play**;
- `wrapperScript`, the launch script itself, for a runtime whose folder must
  stay as it is. No file is read at `wrapper` then. The script starts with
  `#!` and has at most 128 KiB; its digest is trusted and checked like that of
  a wrapper file;
- `nativeInstall`.

## Rules

- **Paths** stay inside the installation. That covers every path field,
  including `nativeInstall` paths. Each must be relative and contain only
  normal components: no leading `/` and no `..`.
- **Environment.** `fixedEnv` and option variables cannot set launcher- or
  loader-affecting variables:
  - `PATH`, `HOME`, `SHELL`, `BASH_ENV`, `ENV`;
  - display and session variables;
  - `XDG_*` directories;
  - `SSL_CERT_*`;
  - anything starting with `LD_`, `DYLD_`, `BASH_FUNC_`, `PYTHON`, `NODE_`,
    `GIO_` or `VI_` (the launcher's own namespace).
- **Your own variables.** The Graphics page sets environment variables for
  the selected runtime (at most 32, names of letters, digits and `_`, values
  without control characters). The same reserved names are refused, and so
  are the descriptor's `fixedEnv` names and option variables. They are
  applied before the launcher's and the descriptor's values, which always
  win.
- **Launch root.** The launcher runs the wrapper as a copy in its own data
  folder, with that folder as the working directory, and sets
  `VI_INSTALLATION_ROOT` to the installation it verified. `launchRoot` states
  which installation the launch, recording and task wrappers start:
  - `"launchRoot": "environment"`: the wrapper starts the installation in
    `VI_INSTALLATION_ROOT`, so every installation of the runtime can launch.
  - `"launchRoot": {"home": "Games"}`: the wrapper always starts the
    installation in that folder below the home directory. The value must be a
    plain relative path. Selecting any other installation refuses the launch
    before the wrapper runs.

  The launcher compares folders; it does not interpret the wrapper. For a
  bundled reviewed runtime, `launchRoot` is reviewed together with the pinned
  `wrapperHash`, so the declaration describes those exact bytes, and a
  reviewed descriptor without `launchRoot` never launches, and its card says
  so before Play. Each bundled declaration was checked against the pinned
  wrapper bytes; see `docs/archive/LAUNCH-ROOT-REVIEW.md`.

  A user or legacy descriptor without `launchRoot` gets a configuration check
  instead: the launch is refused unless the wrapper's text mentions
  `VI_INSTALLATION_ROOT` or spells out the selected folder (absolute, or below
  `$HOME`, `${HOME}` or `~`). This catches a wrapper written for another
  folder. It is not a security boundary: text matching cannot prove what a
  script does, and you accepted that wrapper's digest yourself. Declare
  `launchRoot` instead of relying on it.
- **Size.** At most 2 MiB.
- **`nativeInstall`** is ignored with a note: a descriptor cannot make the
  launcher install anything. Only an entry of the
  [runtime list](RUNTIME-LIST.md) can.

## Numbers

FPS and frame times come from what the runtime prints. The launcher puts nothing
into the game. `telemetry` names the format:

| ID | Reads |
| --- | --- |
| `cnf-v1` | The output of CNF runtimes. |
| `pengvin-v1` | The output of PengVIn 0.3.0 and later: shader progress, FPS, and how the session ended. |

The wrapper has to pass the runtime's output through. A wrapper that sends it to
a file or to `/dev/null` leaves the launcher without numbers.

With `"detailedTiming": true`, Play also offers **Diagnostic Play**, which asks
the runtime for the time of every frame. The launcher then sets
`CNF_PRESENT_TIMING=1` for a CNF launch profile and `VI_DIAGNOSTIC_TIMING=1` for
every other wrapper. A wrapper for PengVIn answers it with
`--set run.performance_history=true`, and the launcher reads the capture PengVIn
names at the end of the session.

## Showing what a start prepares

A wrapper that prepares something before the game, such as shaders, says how far
it is on standard output or standard error:

```bash
echo "VI_PROGRESS 0 0 Looking for shaders in the game"   # total not known yet
echo "VI_PROGRESS 6400 25985 Preparing shaders"
echo "VI_PROGRESS 1 1 Preparing shaders"                 # over, the game is next
```

The numbers are what is done and the total (at most 1,000,000), then the text
for Play (at most 80 bytes). Until a line has two equal numbers, Play says that
the game is being prepared and offers **Cancel**, even when the runtime's program
is running already. So always end with such a line, also after a failure.

## Saying why a start failed

A wrapper that cannot start its runtime prints one line and exits with an error:

```bash
echo "VI_FAILURE Another copy is already running. Close it first." >&2
```

Play shows the sentence (at most 400 characters) as the reason, with **Retry**.
Without it, Play names the exit code and points to the session log.

## Where descriptors live

- `~/.config/vi-launcher/runtimes/*.json` holds user-supplied descriptors.
- `runtimes/legacy/*.json` holds imported ones.
- Importing a folder copies its `vi-runtime.json` there. A different descriptor
  with the same ID is refused.
- A user-supplied descriptor applies only to the folders it was imported
  from. Import the descriptor from another folder to add a second
  installation. While one of its installations is missing, the launcher also
  looks for the runtime in every runtime folder, so a moved copy can be
  relocated. Reviewed descriptors are found in every runtime folder.
- Invalid files in these folders are skipped at startup. One bad file never
  blocks the launcher.

### Removing a runtime

**Remove from Pierhead** in the menu of a runtime you added deletes its
installation record, with its settings and trust, and its mod profiles. **Delete**
also moves its folder to the trash. Neither deletes a file for good.

- With the last installation of a runtime, its descriptor moves to
  `runtimes/removed/<id>.json`, which is not read. So a build with a changed
  descriptor can be imported under the same ID, and one you wrote there is not
  lost. Forgetting the last missing installation does the same.
- A runtime with a bundled descriptor would be found again in a folder that is
  searched. `state.json` therefore lists it under `removed`, until it is imported
  or added again.
- The folder can go to the trash only if it is not a link and holds none of
  these: the game, your home folder, Pierhead's own files, the chosen Proton,
  another folder that is searched, or the program, wrapper or saves of another
  runtime, links followed.
- Saves of sessions with mods stay in `mod-state/<installation>`. They belong to
  the runtime again when the same folder is imported again.

## Mods the runtime loads itself

A descriptor may declare that its wrapper loads native mods:

```json
"mods": { "formats": ["dll", "asi"], "asiHosts": ["vicehook.dll"] }
```

`formats` lists `dll` and/or `asi`; `asiHosts` names plugin hosts (lower-case
`.dll` file names) that load the `.asi` files beside them. The Mods page then
treats the runtime like one with mod support: it prepares the active profile's
mods, asks before code runs, and Play with mods starts a modded session. That
session runs the same wrapper you trusted, with:

- `VI_SESSION=modded`;
- `VI_MOD_DEPLOYMENT`: the prepared mods, read-only and verified right before the
  start;
- `VI_MOD_FOLDER`: the same mods in a folder of the mod profile that stays and that
  the session may write in. What mods and the player change there is kept (see
  below). Native Linux runtimes get none; they have `stateDir`;
- `VI_MOD_STATE_COUNT=3` and, for each `i`, `VI_MOD_STATE_<i>_KIND`
  (`saves`, `wine-prefix`, `config`) and `VI_MOD_STATE_<i>_SOURCE`, the
  launcher-owned folder below `mod-state/<installation>/<mod profile>/`.

The wrapper must keep this mod profile's saves, Wine prefix and settings in
those folders and load the mods from `VI_MOD_FOLDER`, or from `VI_MOD_DEPLOYMENT`
when it wants them unchanged at every start. The launcher backs
up the `saves` folder before every modded session under the save profile
`<profile>-modded-<mod profile>`, and the vanilla saves are not part of it.
Unlike a reviewed contract, nothing is sandboxed or pinned beyond the trust
the runtime already has: the launcher relies on the wrapper to keep vanilla
and modded state apart. A reviewed runtime never gets mod support this way.

Before every modded session the launcher brings `VI_MOD_FOLDER`
(`mod-state/<installation>/<mod profile>/mods/`) in line with the prepared mods:

- Programs (`.dll`, `.asi` and so on) are always the prepared ones. One that belongs
  to no mod of the profile does not stay there: it is moved to `mods-not-loaded/`
  beside the folder. Install mods on the Mods page instead.
- Files that mods or the player changed or made stay. When a new version of a mod
  brings a changed file again, settings stay as they are and other files are
  replaced. Settings are the files the signed list names for the mod, and every
  `.ini`, `.toml`, `.cfg`, `.conf`, `.json`, `.yaml`, `.yml` and `.xml`.
- The files of a mod that was turned off or removed go, except the ones that were
  changed. They are there again when the mod comes back.

### Native Linux runtimes

A runtime whose game is a Linux binary sets `"platform": "native-linux"`
(the default is `windows`). The launcher then needs no Proton: such a
descriptor may not list `proton` in `requires`, and the wrapper starts the
binary itself. Its mods are Linux shared libraries:

```json
"platform": "native-linux",
"mods": { "formats": ["so"], "stateDir": ".pengvin" }
```

- `formats` must be `["so"]`, and `asiHosts` is not allowed. Each mod is a
  package: the launcher deploys it as one folder named after the mod
  (`<deployment>/<mod id>/…`), so a loader that reads one package per
  folder finds it. A mod containing a Windows `.dll` or `.asi` is blocked,
  and so is a `.so` that is not an x86-64 ELF shared object.
- `stateDir` (optional) names a writable folder the loader keeps inside the
  mods folder, such as `.pengvin` for its `state.toml`. It must be a single
  hidden name (starting with `.`). The deployment is sealed read-only, so
  the launcher leaves an empty folder of that name in it as a mount point,
  and no mod may ship a file there.
- The modded session gets `VI_MOD_WINE_PREFIX=not-used` and three state
  folders: `saves`, `config` and `mod-data`. `mod-data` has
  `VI_MOD_STATE_<i>_ANCHOR=mods` and `VI_MOD_STATE_<i>_PATH=<stateDir>`: the
  wrapper binds it over that mount point, so the loader's own state lives
  per mod profile and survives the next deployment. Without `stateDir` the
  session gets only `saves` and `config`.

Like every wrapper, a native one may start the game in a transient
`systemd-run --scope`, named or not (`run-*.scope`, `cnf-*.scope`), either by
`exec`ing into it or by starting it as a child and waiting. The launcher
finds the scope either way, samples its memory, warns 3 GiB below its
`MemoryMax`, and stops the session by killing the scope.

### PengVIn's own installation

When PengVIn's installer has put PengVIn on this computer, the Runtimes page and
the first-run setup offer **Use PengVIn**. The launcher writes a descriptor to
`~/.config/vi-launcher/runtimes/pengvin.json` and nothing else: PengVIn's folder
stays as it is, and PengVIn's own launcher and updates keep working.

| Descriptor field | Value |
| --- | --- |
| Installation folder | `$XDG_DATA_HOME/PengVIn` (normally `~/.local/share/PengVIn`) |
| `binary` | `current/pengvin`, which always leads to the newest build |
| `savePath` | The save folder of the settings profile picked in PengVIn, in PengVIn's `config.toml` |
| `profile` | `pengvin`, or `pengvin-<name>` for another settings profile, so their backups stay apart |
| `wrapperScript` | Written by the launcher |

- The wrapper passes the settings profile and the save folder to `pengvin run`,
  so the game always plays the saves the launcher backs up.
- The Graphics page and Play's quick settings offer the PengVIn settings that
  every version since 0.3.0 has. At **Set in PengVIn**, their default, nothing is
  passed. Any other choice goes to `pengvin run` as `--set <key>=<value>`, which
  counts for that start and wins over PengVIn's `config.toml`; the file is not
  written.
- Picking another profile in PengVIn changes the descriptor the next time the
  launcher starts, or with **Rescan**.
- When PengVIn updates itself, the executable is another one and Play asks once
  whether you trust it.
- With mods off, no mods are loaded, also not the ones in PengVIn's own mods
  folder. With mods on, the session has the mods, saves and settings of the
  launcher's mod profile. Those settings start as a copy of PengVIn's.
- The wrapper starts the game in a scope of its own and hides the desktop's
  session bus from it. PengVIn would otherwise ask systemd for another scope,
  where Stop and the memory warning do not reach the game.
- A `pengvin.json` you wrote yourself is never replaced.

**Install** builds PengVIn when it is not there yet, and **Update** builds its
newest release. Neither needs a Radicle client, identity or node:

1. The launcher downloads the source over HTTPS and checks the maintainer's
   signature ([how](RUNTIME-LIST.md#radicle)).
2. It names missing disk space before it builds. A missing C compiler,
   `glslangValidator`, Git or bubblewrap is installed as a package of your
   system. Without rustup, the launcher installs Rust in `tools/rust` in its data
   folder, where nothing else uses it.
3. It runs PengVIn's own `scripts/install-release.sh` in
   `~/.local/share/PengVIn/staging`, under PengVIn's `update.lock`. PengVIn puts
   the program, its menu entries and the previous version where its own
   installer does.
4. A version that does not start is taken back, and the previous one stays.

*All versions* on its page lists the commits of the signed history from 0.3.1
on, each with its own notes. A chosen one has to be in the history that the
maintainer signed. PengVIn keeps the build before the present one in `versions/`;
**Go back** points its `current` link there.

PengVIn 0.3.2 took 4.5 minutes with 8 jobs on a processor with 16 threads, and
5.5 GB. The output is in `pengvin-build.log` in the launcher's data folder. A
version from PengVIn's unstable channel, or your own build, is not replaced;
update it in PengVIn. **Remove build files** empties `staging`, and the next
update builds from scratch. **Delete** removes the program, the build files and
the menu entries; saves, settings, mods and photos stay.

## Installed runtimes

The Runtimes page installs the newest release of LarpCity from its own forge
(`git.larpcity.xyz`) and of VIctory Bogdy from its own
(`git.victorybogdy.com`) into `~/.local/share/vi-launcher/runtimes/<id>`. These Gitea
forges record no SHA-256, so the launcher reads the `SHA256SUMS.txt` the project
publishes in the same release, joins the numbered parts (`.zip.001`,
`.zip.002`, …) and checks the joined package against it. Only runtime releases
(tags such as `v2.4.0`) are considered, never the
project's own launcher releases. Install and Update take the newest final
release; somebody who uses a newer pre-release keeps it.

*All versions* on the page of an installed runtime lists what its project
publishes with a package for Linux and a checksum, pre-releases included. The
list is asked for when you open it. Every version goes through the checks of an
update.

The version that an update replaces is kept in `previous/`. **Go back**
exchanges the two without a download. The saves, the settings, the Proton prefix
and the caches belong to all versions and are not touched. It is trusted without
a question only when its program is still the file you trusted; otherwise Play
asks. After you go back, or choose another version than the newest, **Stay on**
is switched on: no update is offered until you switch it off. While the present
version has never run for a minute and ended normally, a failed start on Play
offers the one before it as well.

larp-amd, MiniXS and VIctory-xmem are no longer offered because their
projects are no longer available from their publishers. VODKA, which its
developer ended on 24 December 2026, is listed only where it is installed, so
it can be deleted.

**Delete** on the Runtimes page removes `runtimes/<id>` (package, saves,
settings, Proton prefix and caches), the descriptor an install wrote, the
runtime's trust, its mod profiles and its installation records. Save backups stay on the Saves
page, and a descriptor with the same ID that you imported yourself is left
alone.

| Path | Content |
| --- | --- |
| `app/` | The release package. |
| `previous/` | The package that the last change of version replaced, with its `vi-install.json`. While a package is exchanged it is called `previous.new/`; when that is still there at the next start, the exchange did not finish and the old version is put back. **Delete the version before** removes it. |
| `state/` | Wine prefix, `data/` (saves and settings, backed up by the Saves page) and `cache/`. Kept across updates. |
| `vi-launch.sh` | Wrapper written by the launcher. It finds the game executable in the game folder from Settings and starts the runtime's own Linux script. |
| `vi-runtime.json` | A user-supplied descriptor with `"launchRoot": "environment"`, no pins, a Console profile option and the save layout `7952987A/saves` with numbered versions. |
| `vi-install.json` | The installed tag, file name and SHA-256. A built install also records `built`: the source ref and commit it was built from. `sourceWarning` says why a package cannot be traced to its tag, when its `build-info.json` names another commit than the tag's, uncommitted changes or another program. |
| `pins/` | Files a package lacks, fetched from their publishers and checked against pinned SHA-256 digests: AMD FSR 2.4.0 for VODKA, copied into `app/fsr/`, where its `linux/run.sh` finds them. |
| `build/` | Only for **Build from source**: `src/` (the git checkout and its `target/`), `sdk/` (Microsoft's Windows SDK), `pins/` (verified DLSS and FSR downloads), `git.log` and `build.log`. Removed by **Remove build files**; the next build starts over. |

The descriptor is imported like any other. Confirming the safety warning
before the first install, and choosing Update later, records the installed
executable and wrapper as trusted, so Play starts it without asking. The
trusted digest covers the executable and wrapper; the package's scripts are
covered by the download check. Every install replaces the earlier trust with
the package now in place. A later install replaces only a
descriptor whose `provenance` says an earlier install wrote it. Update
rewrites `vi-launch.sh` and `vi-runtime.json` even when the newest release
is already installed, so wrapper fixes in a newer launcher reach the install
without a download.

At start the launcher also rewrites generated files that an older launcher
wrote, from the release recorded in `vi-install.json`, so new settings and
fixes reach an install whose project can no longer be downloaded. It does so
only while the executable and wrapper are still the ones you trusted; a
changed executable or wrapper is left alone and Play asks about it as usual.

**Build from source** (VODKA and LarpCity) fetches the release's source with
git: VODKA's tag, or for LarpCity the `release/linux-<tag>` branch at the
commit its release notes name. Missing tools come first: Git, a C compiler,
clang, lld and llvm as packages of your system, and Rust, cargo-xwin and the
DirectX Shader Compiler in `tools` in the launcher's data folder. It then runs
the project's `linux/build.sh --check-deps --install-toolchain`, which also gets
the Rust version the source asks for, and `linux/build.sh`, copies the outputs a release package
contains into `app/` (for LarpCity with DLSS and FSR from NVIDIA and AMD,
checked against pinned SHA-256 digests) and installs that like a download.
Its `provenance` reads `Built by VI Launcher from <repository> at <tag>
(<ref> @ <commit>)`, with the name before Pierhead so that every version of the
launcher recognises it, and Update on a built install builds again.

Every generated descriptor offers **Network access** (`RUNTIME_NETWORK`,
`blocked` by default). The wrapper runs the one-time setup with network and
then starts the runtime's own script in `bwrap --dev-bind / / --unshare-net`,
which keeps the files, devices and user but leaves only a loopback network.
It keeps the network when the option says `allowed`, when umu-launcher has
no runtime in `~/.local/share/umu` yet, or when bubblewrap is missing or
cannot make a namespace; the session log then says why.

Because every installed runtime's descriptor declares versioned saves,
**Add latest saves** on the Saves page can copy your newest saves from
another profile into the runtime's `state/data`, for example to try a
runtime without starting over.

LarpCity's `run.sh` sets the upscaler, its mode and the frame rate through
the environment, which locks them in the game's settings menu (F10). Its
descriptor offers them on the Graphics page (Upscaler, Upscaler mode, Frame
rate), and the wrapper passes the choice as `LARP_UPSCALER`,
`LARP_UPSCALER_SCALE` and `LARP_FRAME_RATE`. Automatic leaves the upscaler to
`run.sh`.

VODKA reads its game settings from the same kind of variables. Its
descriptor offers Output resolution, Window mode, Frame rate, Upscaler,
Upscaler mode, Upscaler sharpening, Frame generation, Frame generator and
NVIDIA Reflex. Each option lists only the values VODKA's own settings table
accepts. Every option starts at **Set in the
game (F10)**: the wrapper then sets no variable and the setting stays in the
game's menu. Any other choice is passed as `LARP_RESOLUTION`,
`LARP_DISPLAY_MODE`, `LARP_FRAME_RATE`, `LARP_UPSCALER`,
`LARP_UPSCALER_SCALE` (as the render scale, such as `0.58` for Balanced),
`LARP_SHARPENING`, `LARP_FRAME_GENERATION`, `LARP_FRAME_GENERATOR` or
`LARP_REFLEX`, which fixes it for the session and locks it in F10.

VIctory Bogdy offers Output resolution, Window mode, V-Sync, Frame rate,
Upscaler, Upscaler mode, Upscaler sharpening, FSR version, Frame generation,
Ray tracing, AMD Anti-Lag 2 and NVIDIA Reflex, again starting at **Set in the
game (F10)**. The wrapper hands them over the way the project's own launcher
does: menu rows as start values in `VICTORY_F10_START` (still changeable in
F10), and the output resolution and frame generation as
`VICTORY_LAUNCHER_SWITCHES`. It points `linux/play.sh` at the install's
`state/` through `VICTORY_LINUX_DATA`, `VICTORY_LINUX_PREFIX`,
`VICTORY_LINUX_CACHE` and `VICTORY_LINUX_LOGS`, and runs
`linux/setup.sh --install-compiler` first, which fetches Microsoft's shader
compiler once.

Before the game it runs `linux/play.sh --prepare`, once for each
`victory-amd.exe` and graphics driver, unless **Shaders** on the Graphics page
says **Leave to the game**. `state/cache/.vi-shaders` records what was prepared;
delete it to prepare again. A preparation that is stopped goes on with the next
Play. After one that fails the game starts anyway and makes the rest itself.

LarpCity and VODKA load mods themselves, so their descriptors declare
`"mods"`. With mods on Play, the wrapper uses the launcher's folders: the
modded Wine prefix (with its own one-time setup), `LARP_DATA_DIR` or
`LARP_LINUX_DATA` for the modded saves, and the settings folder. LarpCity
loads the mods from the modded prefix's `AppData\Local\larp\mods`, which is a link
to `VI_MOD_FOLDER`; VODKA gets that folder through `LARP_MODS_DIR`. The
shader cache and the downloaded upscaler files are shared. With mods off the
wrapper sets `LARP_NO_MODS=1`, so vanilla Play loads no mods at all.

LarpCity's `setup.sh` installs Microsoft's shader compiler with winetricks.
The wrapper puts a `winetricks` shim from `state/bin` first on `PATH` for
that step; it runs `umu-run winetricks`, so Proton's Wine sets up the Proton
prefix. The system Wine would update the prefix to its own version and ask to
install Wine Mono. A Proton without its own winetricks falls back to the
system one.

The wrappers use the first of these:

1. the Proton path in `state/proton-path`, when that file exists;
2. `VI_PROTON`, which the launcher sets to the Proton chosen in Settings, or to
   its own GE-Proton (`tools` in its data folder) when no other on this
   computer suits the runtime;
3. the runtime's own choice. LarpCity's and VODKA's scripts skip builds known to
   crash the game.

`umu-run`, `cabextract` and Python come from your system when it has them. A
missing `umu-run` is downloaded into `tools`, and `cabextract` is taken from a
GE-Proton. An install, an update and **Set up** on Play get what is missing.

