# Changelog

Notable changes to Pierhead, called VI Launcher up to 0.10. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
Semantic Versioning once it reaches a public release.

## [Unreleased]

## [0.13.0] - 2026-12-30

See the [release notes](docs/RELEASE-NOTES-v0.13.0.md).

### Added

- Browse and install standalone VISE Luau scripts on PengVIn, including No Honor
  and No Relationship. Pierhead includes the native host when needed and checks
  consent for each script mod ([#101](https://github.com/Benflex1/VI-Launcher/issues/101)).

### Changed

- Mod search matches catalogue IDs such as `custom-radio` and accepts game
  name prefixes such as `GTA6`.

## [0.12.0] - 2026-12-27

Tagged at `26e3a44`; the published artifacts are the attested bytes of
release workflow run `52028939098`.
See the [release notes](docs/RELEASE-NOTES-v0.12.0.md).

### Added

- **Choose the version of a runtime, and go back** (R01).
  - *All versions* on the Runtimes page lists what the project publishes, with
    its notes, pre-releases included. Any of them is installed in one click.
  - The version that an update replaces stays on your computer. **Go back**
    returns to it without a download; saves, settings and the Proton prefix stay.
  - **Stay on** a version, and no update is offered. It is switched on when you go
    back or choose an older version.
  - When a new version does not start or crashes, Play offers *Go back and retry*.
- LarpCity's pre-releases of v1.4 can be chosen. Updates still take final releases.
- **One place for all updates** (R02). *Updates* lists every newer version of your
  runtimes, your mods and Pierhead, with what is new in it.
  - **Update all** makes them one after the other and restarts Pierhead at the
    end. One that fails does not stop the others, and what asks you something
    first stays in the list with the reason.
  - The lower left corner says how many updates there are.
  - The daily check can look for everything. It stays off until you choose it; if
    you had it on, it goes on looking for Pierhead only until you change it.
  - *Runtimes* says which version is available, and the button names it.

- **What happened in your last session** (X06). *Play* says how long you played, how
  it ended, the average FPS and the 1% low, and whether they were measured or
  reported by the runtime. **Full report** opens the session in *Diagnostics*,
  which now starts with the same numbers and uses plainer names.
- **Backups with a name** (D08). Name a save backup when you make it, or later. A
  backup with a name is never removed for you.
- **Start a runtime from the desktop menu or from Steam** (D09). The menu of a
  runtime adds it to either one and removes it again. The entry does what Play
  does, with the same checks, and Pierhead closes when the game ends.
- **Packages for Debian, Ubuntu, Fedora and openSUSE** (D10). The release has a DEB
  and an RPM, each a tenth of the size of the AppImage. The install command takes
  them with `--package`, and **Update and restart** updates them like any other
  installation.
- **Use Pierhead with a controller** (D11), without a keyboard or a mouse. The cross
  or the left stick moves, A selects, B goes back, the shoulder buttons change the
  page and the right stick scrolls. The names of the buttons stand in the lower left
  corner while you use one. It works with every controller that Linux knows, and
  with the one that Steam makes of yours.
- **Full screen for handhelds and TVs** (D11), with larger text. It is on by itself
  in Steam's gaming mode, for example on a Steam Deck, and can be turned on
  anywhere under *Settings*.
- **Pierhead can be translated** (X07). All of its texts are in one file, and a language
  is another file beside it. There is none yet: [here is how to add
  yours](docs/TRANSLATING.md).
- *Back up after each session too* on the Saves page keeps what you just played. It
  is off until you turn it on.

### Changed

- A runtime whose start script always starts another folder says so on its card and
  on Play, with the folder that works. Before, you learned it when you pressed Play
  (R08).
- **Play does not wait for your mods.** They are prepared as soon as you change
  them, in the background. If you press Play sooner, it waits only for what is left.
- The launcher starts faster with a large runtime: it does not read a program or a
  mod again that did not change. What Play starts is still checked every time.
- Starting Pierhead while it is open brings its window to the front. It was an error.
- A minimised launcher does nothing at all until something happens.
- A version of a mod that no profile uses can be deleted from the library at once,
  also when it was in the last session.
- **Check for updates** asks all projects at the same time and names those that did
  not answer. What was known about them stays.
- A launcher that stays open for days still makes its daily check.
- A runtime update that is interrupted, for example by a power cut, is undone the
  next time Pierhead starts.
- A new PengVIn that does not start no longer leaves its build behind.

### Security

- The tools that make the AppImage, and the small runtime that starts it on your
  computer, have fixed versions with checksums. Before, the build took whatever was
  newest.

### Fixed

- **The right graphics card counts** (D04). In a computer with a Ryzen processor
  and an NVIDIA or Intel Arc card, Pierhead looked at the small chip in the
  processor and could suggest a runtime that the card cannot run.
- Settings shows the name of the graphics card. For AMD and Intel it was a number.
- Play no longer warns on every NVIDIA and Intel computer that the graphics memory
  cannot be read. With NVIDIA's own driver it now says how much is free.
- A preset is no longer said to fit when the driver does not tell how much memory
  the graphics card has.
- Removing Pierhead with the one command works on Arch too. It stopped at pacman's
  question when the script came through a pipe.

## [0.11.1] - 2026-12-26

Tagged at `f1b0f0f`; the published artifacts are the attested bytes of
release workflow run `51921600766`.
See the [release notes](docs/RELEASE-NOTES-v0.11.1.md).

Mods show their own pictures and have pages that are easy to read, every page is
calmer, and runtimes of your own can be removed or deleted.

### Added

- **Remove or delete a runtime of your own.** The menu of a runtime that you
  imported, or that was found in your games folder, has two new entries.
  - **Remove from Pierhead** takes it off the list. Its folder stays as it is.
  - **Delete** moves its folder to the trash of your desktop, from where you can
    bring it back. It is not offered when the folder also holds the game, another
    runtime or anything else that Pierhead uses; the menu then says which.
  - Both delete its mod profiles. Your mods and the backups of its saves stay.
  - A reviewed build that lies beside others in your games folder stays removed.
    *Use one from a folder* lists such builds and adds them again.

### Changed

- **Mods show their own pictures** (X15). The mods for native runtimes had none,
  and the browser filled in drawn ones of their kind. It now finds the pictures
  that a mod has in aVIary's list or on its own GitHub page. A mod without any
  shows its own symbol, or a plain one of its kind; the drawn pictures are gone.
- **The page of a mod is easier to read.** Long descriptions have paragraphs, keys
  look like keys, and what to know about a mod is a list. *What is new* keeps the
  headings, lists, tables and links its author wrote, also in the launcher's own
  release notes.
- **A calmer launcher** (X13). Every page shows first what most people need, and
  the rest is one press away.
  - **Play** has one row for the runtime, mods, preset and quick settings, with
    the picture of the runtime. *Prepare shaders* and *Diagnostic Play* are in the
    menu beside the Play button. A setting that a runtime does not let you change
    is only on the Graphics page.
  - **Menus are the launcher's own.** They show pictures, and what a choice means,
    such as what each preset gives up. They work with the keyboard, by typing the
    first letters, and with a screen reader.
  - **Runtimes**: *Open folder*, *Build from source*, *Remove build files* and
    *Delete* are in one menu, and the technical details are folded away.
  - **Saves**: every backup is a line with *Restore* next to it. Its files and
    *Delete* are in the menu beside that.
  - **Mods**: *Add a mod* holds the archive, the folder and the shared list. The
    list says what each mod does instead of naming its files.
  - **Diagnostics**: the four numbers that matter are large, above a wide chart of
    the frame time. *All numbers* has the rest.
  - Release notes in *Updates* are laid out instead of shown as raw text.
- In windows about 1024 pixels wide, the list and the details of Runtimes and
  Saves, and the presets, have room for their texts.

### Fixed

- In a long list of runtimes, a name that needs two lines stuck out of its row and
  into the next one.
- When the first picture of a mod is gone from its server, the next one is shown.
- After Stop, Play could show the ended session for four more seconds, or an error
  although the game had stopped.
- The name of a runtime no longer repeats its version, as in "CNF stable-4.2-rc1
  stable-4.2-rc1".
- The pictures at the top of Runtimes and Saves had a faint vertical line in them.
- Deleting an installed runtime that had mod profiles reported an error after its
  files were gone, and left it under *Missing installations*. PengVIn was not
  deleted at all then. Its mod profiles are now deleted with it, and the question
  says so.
- A runtime that you forget under *Missing installations* no longer stands in the
  way of importing a newer build with the same ID.

## [0.11.0] - 2026-12-26

Tagged at `5d394c8`; the published artifacts are the attested bytes of
release workflow run `51912899370`.
See the [release notes](docs/RELEASE-NOTES-v0.11.0.md).

VI Launcher is now Pierhead, with a new look, and mods come from inside the
launcher: find one, press Install, play.

### Added

- **Browse mods** (B01 to B04). The Mods page has a browser with search, kinds,
  sorting and pictures, filled from aVIary's signed list and narrowed to what
  works with your runtime. **Install** downloads a mod with everything it needs,
  checks every file, allows it to run and turns it on, in one click. Its page
  says beforehand what is downloaded, from whom, what is turned off and which
  keys are shared. An install goes on while you use other pages and can be
  cancelled. When you remove a mod, the launcher offers to remove what only that
  mod needed.
- **Mods for native Linux runtimes** (B08). With PengVIn and other native runtimes
  the browser lists the mods of PengVIn's community, 73 on 25 December 2026. Most
  of them exist only as source: the launcher gets it, builds the mod in a
  container that has neither your files nor, during the build, network, and turns
  it on. If compilers or Rust are missing, the page says so first and installs them
  with it. Nobody signs or reviews these mods. The browser says that, and links
  exactly the code of each one, so that you can verify it. The Mods page opens the
  folder a mod keeps its files in, for example for your own music.
- **Update mods in one click** (B05). The Mods page says which of your mods from
  the list have a newer version and what is new in it. **Update all** makes the
  updates one after the other, and your settings stay. An update that brings
  something new, such as another publisher or another mod, is left out and says
  so; you look at it first. When a new version does not go with your other mods,
  the old one stays. On a mod's page you can go back to the version before, or
  keep the mod on its version.
- **Share your mods, or take them to another runtime** (B06, B09). *Share these
  mods* on the Mods page gives you one line of text for a chat. *Add a list…*
  reads such a line, says for every mod whether it is installed, there already
  or not to be had, and installs them all in one click. *Use them on another
  runtime* does the same with your own mods. It replaces *Transfer*, which
  copied a mod profile and left you to find out what works there.
- **After a crash with mods, Play says what changed** (B07). It names the mods
  that are new or updated since the last session that went well. One click turns
  the new ones off, takes the updated ones back to the version before and starts
  again; another one plays without mods. Each session now keeps the names and
  versions of the mods it loaded, and a report about it shows them.
- **A new look** (X03). Every runtime has its own place in a beach city at sunset:
  its picture fills the window on Play and marks the runtime on every other page. The pages
  are now on the left, Play has one large button with the runtime, mods and
  quick settings below it, and one colour marks what is on or comes next.
  Runtimes and Saves show a list with the details of one entry beside it. Questions
  about a runtime open there, in place of the buttons they answer.

### Changed

- A mod may have up to 2 GB and 16,384 files, four and eight times as much as
  before. The largest mods of both lists were refused after the download.
- **VI Launcher is now Pierhead** (X12), with a new icon. Your runtimes, saves,
  settings and mods are where they were: the folders keep their names, so there
  is nothing to move. The program, the package and the menu entry are called
  `pierhead`. On Arch, pacman asks whether to remove `vi-launcher` for the new
  package; say yes. The command `vi-launcher` and icons you pinned keep working.
- The launcher finds its own releases by the number of its repository, so a new
  name of the repository does not end the update check.
- *Keep the screen awake* and the *performance power profile* moved from Play to
  **Settings → While you play**, and the checks of your computer to **Settings →
  This computer**. The left side of every page says whether something is missing
  and leads there.

### Fixed

- **The window fits the screen.** On a Steam Deck, a small laptop or a Full HD
  screen at 150 or 200 %, it opened larger than the screen, with Play or the
  window buttons out of reach. It fills such a screen now, and can be made as
  small as 640 × 440. With larger system text the pages rearrange, up to 200 %.
- **Screen readers get everything on the pages.** Messages, the state of a
  runtime, the values on Graphics and Diagnostics and the progress of an install
  were left out, and parts that fold open were read as plain text.
- **Mods keep their settings** on LarpCity and other runtimes that load mods
  themselves. The mods folder was made anew at every start and its files could not
  be written, so everything a mod or you had changed was gone with the next Play.
  Every mod profile has a mods folder of its own now that stays, also when a mod is
  updated or turned off for a while. The Mods page links to the settings files.
- A mod whose ZIP was made by a Windows program that writes `\` between folders
  can be added. It was refused because of unsafe characters.
- Two mods that bring exactly the same file no longer count as a conflict.
- Before a mod may run its code, the launcher says what it can do on your runtime.
  It used to name a sandbox everywhere, but LarpCity and other runtimes that load
  mods themselves have none: there a mod runs with your user's permissions.
- Mods that say nothing about your runtime no longer stand under *Needs attention*;
  the line under their name says so. On a runtime the launcher does not know, that
  line said they were made for other runtimes.

### Internal

- The layout check opens the real pages with example data in 55 states and six
  window widths, and measures contrast on the pixels behind each text (X03).
  Tailwind, five more packages and two fonts are gone.
- The three background pictures of 0.10 and older are deleted.

## [0.10.0] - 2026-12-25

Tagged at `992ee7f`; the published artifacts are the attested bytes of
release workflow run `51823443818`.
See the [release notes](docs/RELEASE-NOTES-v0.10.0.md).

The setup does the work: from choosing the game to playing in two clicks,
natively where the graphics card allows it. This is also the last version anybody
has to install by hand.

### Added

- **The launcher updates itself in one click** (D01). **Settings → Updates →
  Update and restart** downloads the new version, checks its signature, puts it in
  place and starts it, for the AppImage and for the Arch package. An AppImage can
  also stay current by itself, if you choose that. The AppImage it replaced is
  kept, and one that does not start on your computer is not installed. Before,
  the page only linked to the download.
- **One command installs or updates the launcher:**
  `curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh`.
  It takes the pacman package on Arch and its relatives and the AppImage with a
  menu entry everywhere else.
- **The runtime list no longer needs a launcher update.** Which runtimes you can
  install is read from this repository when you open the Runtimes page, at most
  once an hour, so a project that is added, moves or ends shows up without a new
  release (R05). The last known list works without network. Entries are data:
  they cannot add a server, a script or an unchecked download. The request
  sends nothing about you.
- **A project that was taken down is called that.** When its host has blocked it
  or no longer has it, the card says **No longer available** with the reason, and
  offers **Try again** (R09). Before, one message said so, or only that no
  release was found, and the card went on offering it. Installed copies keep
  working.
- **Use the PengVIn you already have.** An installation made by PengVIn's own
  installer shows up on the Runtimes page and in the first-run setup, and
  **Use PengVIn** selects it with its saves and settings (N01). Before, that
  took a hand-written `vi-runtime.json` and script. PengVIn's folder is not
  changed, and its own launcher and updates keep working.
- **Install PengVIn in one click.** It is built on your computer from the source
  its maintainer signed, without a Radicle client, identity or node (N02). The
  launcher says beforehand how long that takes and what is missing, shows how
  far the build is, and can cancel it. The result is the same as from PengVIn's
  own installer, and PengVIn keeps its previous version. **Update** works the
  same way; **Delete** leaves saves, settings and mods.
- **An install brings what the runtime needs.** Missing programs no longer end
  in a message that tells you to install them (X10). `umu-run`, a GE-Proton that
  runs the game and Rust for PengVIn's build are downloaded into the launcher's
  own folder, each checked against a digest in the launcher, and are deleted with
  the last runtime that needs them. For packages of your distribution, the
  question shows the exact command for Arch, Debian, Ubuntu, Fedora and openSUSE
  and runs it behind your system's password prompt. What you already have is
  used, and the question is the same one as before.
- **Set up on Play.** When something is missing for the selected runtime, Play
  says what and offers **Set up** instead of a start that fails.
- **Play shows one state with one button** (X01): Play, Cancel, Stop, Retry, Set
  up, or the button that fixes what is in the way. It says what a start is doing
  (preparing mods, backing up saves, waiting for umu-launcher) and **Cancel**
  works the whole time. After a crash or a failed start it gives the reason,
  the log and **Retry**. A set-up keeps showing how far it is when you leave the
  page and come back.
- **Your saves come along** (N04). When you choose a runtime and your latest
  saves are in another one, Play offers **Continue with your latest saves**: one
  click, from Proton to native and back. The runtime's own saves are backed up
  first and none is replaced. If it has progress of its own in the same place,
  the button is **Compare saves** and shows both before anything is added. **Not
  now** is remembered until there are newer saves.
- **The first run finds your game** (X09) in your home folder and on your local
  disks, and names one runtime for your computer. What is left is one question,
  whether you trust that runtime, and Play. Before, it took seven steps. If there
  are several copies of the game or none is found, you choose. The game's folder
  can have any name.
- The first-run screen asks whether to look for new versions of VI Launcher. It
  stays off until you tick it.
- **Find the game** on Play, when the game is not where it was: it looks for it
  and asks for the folder only if that does not settle it. Before, the button led
  to the settings.
- **Native sessions show their numbers** (N05): FPS and frame time while you play
  and afterwards, how far the shaders are before the first picture, and how the
  session ended with PengVIn's own reason. **Diagnostic Play** adds the 1% lows
  and hitches of the last minute. Before, only memory was shown, and a first
  start that compiled shaders for minutes looked like a running game.
- **Quick settings on Play** (X02): preset, upscaler, frame generation and network
  access, without a trip to the Graphics page. They are the same settings. A
  change says from which preset it is and what is different, and both pages have
  **Undo** and **Reset**. Every preset says who it is for and what it gives up.
- **Shaders before the game** (X11). VIctory Bogdy's shaders are prepared before
  its first start, and again after an update or with a new graphics driver, and
  Play shows how far they are. **Cancel** keeps what is done, and the next Play
  goes on from there. Before, the game did it at its own start while the launcher
  said that it was running. **Shaders** on the Graphics page leaves it to the game
  again. An installed VIctory Bogdy gets this with its next update.
- **PengVIn's settings in the launcher:** output resolution, vertical sync, frame
  rate limit, upscaler and its mode, frame generation, ray tracing and console
  profile. **Set in PengVIn** leaves each to PengVIn; another choice counts for
  the games started here, and PengVIn's own settings are not changed.
- When PengVIn does not start, Play says why in one sentence, for example that it
  has to download the chosen upscaler first. Any wrapper can do the same with a
  `VI_FAILURE` line.
- A runtime descriptor can name PengVIn's output format (`"telemetry":
  ["pengvin-v1"]`), and any wrapper can offer **Diagnostic Play** with
  `detailedTiming`.
- **Add latest saves** and **Import saves** also work for a runtime that was
  never started, such as a PengVIn that was just installed.
- **Choose the Proton in Settings** (Advanced), for every installed runtime that
  uses one. **Automatic** leaves it to the runtime, as before.
- Downloads can be cancelled, and one that stopped goes on where it was.
- **Build LarpCity from source in one click** (F03). Rust, cargo-xwin and
  Microsoft's shader compiler are downloaded into the launcher's folder, and
  clang, lld and llvm are installed as packages, instead of a message that names
  them. One question says beforehand how long the build takes and what comes
  along, and the build shows how far it is.
- **The launcher says which runtime to take.** The Runtimes page and the
  first-run setup mark one as **Recommended for this computer**, with the reason,
  from the graphics card, its driver and the processor (N03). A native runtime
  comes first where it is known to work.
- A runtime descriptor can carry its launch script (`wrapperScript`), for a
  runtime whose folder must stay as it is.
- A runtime's card says when it needs a processor feature or graphics card this
  computer does not have.

### Changed

- Settings that are exactly those of a preset are shown as that preset. *Custom*
  is listed only while it applies.
- Play waits for a graphics change that is still being saved, and does not start
  the game when the change was refused.
- Going back to Play takes 0.08 instead of 0.33 seconds, and a runtime's
  executable is no longer read completely every time Play looks at it.
- **VIctory Bogdy comes from its new home,** `git.victorybogdy.com`. The project
  moved there in December 2026 and its old page on GTAHub gets no more
  versions, so the launcher stayed at 2.5.0. An installed copy asks you to trust
  the new page before its next update. New versions run on AMD Radeon RX 6000
  and newer only; the card and the question say so on other computers. DLSS and
  Reflex are gone from its Graphics page.
- **Remove build files** also removes the Windows SDK a build downloads, which
  used to stay in `~/.cache/cargo-xwin`, and is offered after a build that was
  cancelled.
- If the project behind an installed runtime moves, you are asked to trust the
  new project before the next update. Until then your copy stays as it is.
- An installed runtime stays on the Runtimes page, with **Delete**, even when the
  list no longer names it.

### Fixed

- Play says that the game is missing before the start for PengVIn and the
  runtimes you installed, too. They used to start and fail.
- Choosing the `GTA6-Build` folder itself in Settings works for every runtime.
- Ubuntu 24.04 does not let umu-launcher start its container unless umu-launcher
  came from a package made for it. The setup turns on the AppArmor profile that
  Ubuntu has for this, with your password.
- VIctory Bogdy starts without the audio switch its project dropped as the likely
  cause of quiet phone calls.
- **The launcher no longer animates while you do nothing.** The background
  picture drifted all the time, which kept the processor or graphics card busy
  on every page, also beside a running game.
- The question before an install, a build or a delete scrolls into view. It
  could open below the visible part of the page, so the button seemed to do
  nothing.
- An update that finds nothing new to download saves what it learned about the
  package, for example that its release tag can be checked again. The card kept
  the old warning before.

### Internal

- `qa/speed.py` measures start, page changes, Play and idle use of any launcher
  build against the 1.0 speed targets (D07).

## [0.9.6] - 2026-12-25

Tagged at `8b25f99`; the published artifacts are the attested bytes of
release workflow run `51818808787`.
See the [release notes](docs/RELEASE-NOTES-v0.9.6.md).

### Fixed

- **Playing with mods on LarpCity works more than once.** A mod with a folder of
  its own could be played one time. After that, Play with mods ended before the
  game started, with "Permission denied" in the session log, until all mods were
  switched off. Installed copies are repaired when the launcher starts; nothing
  has to be installed again.

## [0.9.5] - 2026-12-25

Tagged at `eb642b4`; the published artifacts are the attested bytes of
release workflow run `51710450905`.
See the [release notes](docs/RELEASE-NOTES-v0.9.5.md).

### Changed

- **VODKA is no longer offered.** GitHub blocked its repository on 22 December
  2026 and its developer ended the project two days later, so installing,
  updating and building it failed. If you have it installed, the Runtimes page
  marks it **No longer available**; it keeps playing, and you can delete it.

## [0.9.4] - 2026-12-21

Tagged at `efc9bc6`; the published artifacts are the attested bytes of
release workflow run `50901955420`.
See the [release notes](docs/RELEASE-NOTES-v0.9.4.md).

### Added

- **Native Linux runtimes.** A descriptor with `"platform": "native-linux"`
  starts a Linux game binary without Proton or a Wine prefix. Such a runtime
  may declare `.so` mods: each mod is deployed as its own package folder,
  Windows plugins are refused, and an optional writable `stateDir` (such as
  `.pengvin`) keeps the loader's state per mod profile.
- **A launcher restart finds the running session.** Play records the session
  it starts. If the launcher closes or crashes while the game runs, it finds
  the session again on start, shows it on Play with a working **Stop** and
  does not start a second one. A session that ended meanwhile is recorded as
  **Ended**.

### Changed

- **Play says when the game keeps network access.** When Network access is
  blocked but the game still starts with network, because umu-launcher has
  to download its runtime first, bubblewrap is not installed or it cannot
  make a network namespace, Play shows why during the session and afterwards,
  not only the session log. Installed runtimes get the new wrapper on the next
  launcher start.

### Fixed

- Sessions whose wrapper starts the game in a named systemd scope (the CNF
  wrappers' `cnf-<id>-….scope`) are now supervised like `run-*` scopes: the
  memory watchdog runs, RAM and GPU memory are recorded, and Stop kills the
  scope, so stable-3 sees a Stop as a stop on request instead of a crash.
  Before, these sessions had no watchdog and no memory figures.
- The scope memory warning now starts 3 GiB below the scope's own
  `MemoryMax` instead of at a fixed 19 GiB.
- The launcher starts without `libayatana-appindicator` instead of exiting at
  start, on the Arch package and every other build. It runs without a tray
  icon, **Minimize** minimizes the window, and **Diagnostics** lists the
  system tray as missing with the library to install (#16).
- A VODKA install or update no longer fails when AMD FSR cannot be
  downloaded. VODKA is installed or updated without it, its card on the
  Runtimes page says FSR is missing, and the next **Update** tries again.

## [0.9.3] - 2026-12-19

Tagged at `456c600`; the published artifacts are the attested bytes of
release workflow run `50449877358`.
See the [release notes](docs/RELEASE-NOTES-v0.9.3.md).

### Added

- **Import saves** on the Saves page: choose a folder (a profile or saves
  folder from another computer or an old install, one save folder) or a single
  save file, preview what is added, and add it with the same rules as
  **Add latest saves**: the profile is backed up first and no existing save is
  replaced. A loose save is placed by the slot name in its manifest.

### Changed

- **Add latest saves** works on every profile with versioned saves, including
  the stable CNF profile and imported runtimes, not only on experimental
  candidates and installed runtimes.
- Modded saves can be chosen as the source for **Add latest saves**, with a
  warning that they may not load without their mods.
- Adding saves is refused while a session runs, also when the request does
  not come from the Saves page.

## [0.9.2] - 2026-12-17

Tagged at `f378776`; the published artifacts are the attested bytes of
release workflow run `49927190026`.
See the [release notes](docs/RELEASE-NOTES-v0.9.2.md).

### Added

- **Installed runtimes play without network.** The game itself starts in a
  private network namespace (bubblewrap), so its own crash reporter can no
  longer upload memory dumps. The one-time setup on first Play keeps the
  network. **Network access** on the Graphics page allows it again for a
  runtime. Without bubblewrap, or where it cannot make a namespace, the game
  starts with network and the session log says so.
- **VODKA gets AMD FSR.** Installs, updates and builds of VODKA add AMD
  FidelityFX SDK 2.4.0 (upscaler and frame generation) from AMD, checked
  against the same pinned SHA-256 digests VODKA's own downloader uses. Its
  package ships none, so FSR settings fell back to the game's own upscaler.
  An existing install gets them on its next Update.
- **A package that cannot be traced to its source is flagged.** When a
  package carries a `build-info.json` (VIctory Bogdy), the install compares
  the commit it names with the release tag's commit, its uncommitted-changes
  flag and the program's SHA-256, and the Runtimes card says when they do
  not match.

## [0.9.1] - 2026-12-16

Tagged at `0146ee0`; the published artifacts are the attested bytes of
release workflow run `49900918278`.
See the [release notes](docs/RELEASE-NOTES-v0.9.1.md).

### Added

- **Build from source** for VODKA and LarpCity on the Runtimes page. The
  launcher checks out the source of the newest release (LarpCity: the Linux
  branch and commit its release notes name), runs the project's own build
  script on this computer and installs the result, so nothing comes from the
  release package. LarpCity's NVIDIA DLSS and AMD FSR libraries are
  downloaded from NVIDIA and AMD and checked against pinned SHA-256 digests.
  A build can be cancelled, Update builds again (reusing the checkout, and
  skipping the build when the commit is unchanged), and **Remove build
  files** frees the checkout and build output.
- One-click install of VIctory Bogdy, a VIctory-based runtime for AMD
  Radeon cards, from GTAHub. Its split package is joined and checked against
  the SHA-256 the project publishes with each release. The Graphics page
  offers its output resolution, window mode, V-Sync, frame rate, upscaler,
  upscaler mode, sharpening, FSR version, frame generation, ray tracing,
  Anti-Lag 2 and Reflex.
- **Add latest saves** works for installed runtimes: copy your newest saves
  from another profile into VODKA, LarpCity or VIctory Bogdy to try it
  without starting over. The target is backed up first and nothing is
  replaced.
- **Delete** on the Runtimes page removes an installed runtime with its
  saves, settings, Proton prefix and caches, after a warning. Backups of its
  saves stay on the Saves page.
- **Use these saves anyway** in **Add latest saves**: when the target already
  has newer saves, usually from a new game started there, the saves you pick
  are added above them so the game loads yours. A warning explains that the
  target's own progress stops loading; the backup taken first brings it back.
- Graphics settings for VODKA (output resolution, window mode, frame rate,
  upscaler, upscaler mode, sharpening, frame generation, frame generator and
  NVIDIA Reflex). Each starts at
  **Set in the game (F10)**, which leaves the setting to the game.

### Changed

- LarpCity installs and updates come from its own forge, git.larpcity.xyz,
  checked against the SHA-256 the project publishes with each release. Its
  GitHub repository is blocked.
- larp-amd, MiniXS and VIctory-xmem are no longer offered on the Runtimes
  page: their projects are no longer available from their publishers. An
  existing install stays on disk; delete its folder in
  `~/.local/share/vi-launcher/runtimes` to remove it.
- At start, the generated launch files of installed runtimes are brought up
  to date without a download while the install is still the one you trusted.
- The Graphics page lists each option's default first.

### Fixed

- VIctory Bogdy no longer crashes seconds after it starts on AMD cards. Its
  Linux script reserves a processor core for the game's main thread through
  a Windows function that Wine and Proton do not implement; the launcher
  turns that off.
- Adding saves to a profile that was never played no longer fails because
  its save folder does not exist yet.
- victory-hwrt no longer offers **Add latest saves**, which it could not
  complete.

## [0.9.0] - 2026-12-13

Tagged at `4c2d0ab`; the published artifacts are the attested bytes of
release workflow run `49118158054`.

The Simplicity & Usability update. Fewer pages, fewer steps and less code,
with the same visual identity and the same save, consent and sandbox
protections. One-click installs of five community runtimes, and mods on
LarpCity and VODKA as well as CNF v1.2.4-amd. Launcher data from `v0.8.0`
(dataset 4) and older is upgraded to dataset 5. See the
[release notes](docs/RELEASE-NOTES-v0.9.0.md).

### Added

- One-screen first run: choose the game folder, and the launcher finds a
  supported runtime in or around it, imports and selects it, and starts its
  graphics from the hardware recommendation.
- Mods On/Off switch on Play. With Mods on, Play prepares the active profile
  first and refuses to start if a mod needs attention; it never falls back to
  vanilla silently.
- Modded save backups appear on the Saves page, tagged **Mods**, and can be
  restored into their mod profile (#11).
- A failed action offers a button to the page that fixes it (Mods, Manage
  runtimes or Settings).
- One-click runtime installs on the Runtimes page and in first run: VODKA,
  LarpCity, larp-amd, MiniXS and VIctory-xmem (through its Xmemlauncher), always
  the newest release. The launcher asks you to make sure a project is safe
  first, verifies the download against the SHA-256 GitHub records, keeps saves
  and the Wine prefix across updates, and imports the result as a
  user-supplied runtime that Play starts without a further question.
  Importing a runtime folder you already have stays available and shows the
  same warning.
- Runtime cards say where a runtime came from and whether Play can start it,
  and link to Graphics, Saves, the runtime folder, the project page and the
  release notes. Hashes and paths are under Details.
- Environment variables on the Graphics page: your own variables for the
  selected runtime, passed on every Play. Reserved names (`PATH`, `LD_*`,
  `VI_*` and the like) and variables the descriptor or an option sets are
  refused, and the launcher's own values always win.
- Mods on LarpCity and VODKA. A runtime you trusted can declare that it loads
  mods itself (`"mods"` in its descriptor; installed LarpCity and VODKA do).
  Play with mods then runs its own wrapper with separate, launcher-owned
  saves, Wine prefix and settings for each mod profile, backs up those saves
  first, and still asks before mod code runs. With mods off, both start with
  their mod loader switched off.
- Transfer a mod profile to another runtime (Mods → Advanced). The copy gets
  the same mods, enabled state and conflict choices in a new profile there.
  Code consent is not copied: code mods ask again.

### Changed

- Seven pages: Play, Graphics, Runtimes, Mods, Saves, Diagnostics and
  Settings. Updates opens from Settings. Folder settings are saved as soon as
  a folder is chosen or removed; removing every runtime folder no longer
  brings back `~/Games`.
- Installing a mod starts from **Choose archive…** or **Choose folder…**; the
  preview opens at once. Installing is one step: the preview asks for code consent, a Default
  profile is created if needed, and the mod is enabled. Deployment, its
  verification and rollback are no longer user operations; Play rebuilds the
  deployment when the profile changed or verification fails.
- Trust is given once: the safety warning of an install or import, or, for
  a build whose executable differs from the reviewed one, or an imported
  runtime whose executable or wrapper changed after it was trusted,
  **Accept & Play** on Play. There is no separate trust to manage: the
  card's *Accept this build* and *Stop trusting* buttons are gone.
- Graphics changes are saved immediately.
- **Use this runtime** opens Play with the chosen runtime.
- The Mods page opens on the runtime selected for Play, whose profile Play
  uses, instead of the first runtime with mods.
- Mod profiles have their own panel on the Mods page instead of sitting
  under Advanced.
- Preferences, the active installation per runtime and the installation
  records live in one `state.json`, replaced atomically on every change.
  Importing a runtime no longer edits `host.json`.
- The execution mode is no longer a Settings choice; it stays an advanced
  `host.json` setting.
- The launcher locks the session directory and its private data directory
  only; the predictable `$TMPDIR` lock is gone.

### Removed

- Managed runtime installation, its download, repair, activation and
  rollback, and the developer source build pipeline.
- Runtime selection rollback, the import journal, the five unregistered
  historical runtime descriptors and the mod candidate-contract opt-in.

### Fixed

- Trusting a moved copy by importing it no longer blocks moving the
  original installation's settings and backups onto it (#12).
- First run imports only a layout that matches a bundled descriptor, never a
  `vi-runtime.json` found beside the game.

## [0.8.0] - 2026-12-13

Tagged at `8c8ce7b`; the published artifacts are the attested bytes of
release workflow run `49055806914`.

First release with mod management, completing the v0.8 milestone. The Mods
page keeps a local mod library with per-installation profiles, conflict and
dependency checks, consent and transactional deployment. Mods are loaded only
on CNF v1.2.4-amd with the verified contract `cnf-v124-amd@3`, and only while
the installation has the exact reviewed executable, wrappers and protected
runtime files. Every other runtime is organize-only. Launcher data from
`v0.7.0` (dataset 3) is upgraded to dataset 4, which adds
`mod-profiles.json`. Managed runtime installation remains unavailable.

### Added

- Mods page (Alt+4): a mod library with folder and archive import, a preview
  before anything is copied, several versions per mod, per-installation
  profiles, enable and disable, update and uninstall, conflict resolution,
  compatibility and dependency checks, the effective load order, and code
  consent bound to each exact version, with deployment verification, rollback
  and recovery controls.
- Mods are organize-only on every runtime without a verified mod contract:
  the page explains why and never deploys or loads mods there, and vanilla
  play does not depend on mod state. Installation switching, relocation and
  removal never transfer enabled mods or consent; a relocated installation
  with a different executable has its mods disabled and consent cleared. Profiles of missing installations are
  kept until moved or deleted on request.
- Forget of a missing installation is refused while it still has mod
  profiles or code consent: installation IDs come from the folder, so a
  later import of the same folder would otherwise inherit them. The Mods
  page now names each missing installation's folder and says to delete its
  profiles first. Deployments left under a forgotten installation are
  removed; its modded saves are kept without an owner, like vanilla backups.
- Dataset 4 adds `mod-profiles.json`; it never blocks migration or startup.
- The Play page shows a Session field. Modded can be chosen only on a runtime
  whose contract supports mods and with a deployed mod profile, and the
  launch then uses that profile's live deployment. Every other runtime
  always starts Vanilla.
- A synthetic end-to-end test (`qa/mod-e2e`, ignored by default) runs a
  self-built harmless plugin in an independent test host under Wine and
  bubblewrap, and checks load order and that vanilla and modded saves, caches
  and Wine prefixes stay apart.
- A backup of modded saves belongs to the installation whose modded state it
  was taken from, so the Saves page tells two installations' modded
  backups apart, as it does for vanilla backups.
- A harmless plugin for real-runtime acceptance (`qa/mod-e2e/real-plugin.c`,
  KERNEL32 only) and a prepared acceptance plan. Mod support research now
  covers the pinned larp v1.3.1 release and which runtime can carry the
  first reviewed mod contract.
- Mod support on CNF v1.2.4-amd (contract `cnf-v124-amd@3`, verified). It
  is available in every build without developer settings while the
  installation has the exact reviewed executable, wrappers and protected
  runtime files. Every other runtime stays organize-only. Native plugins run
  only after consent, in a sandbox with their own saves, caches, Wine prefix
  and logs. The modded wrapper
  (`qa/mod-acceptance/launch-cnf-v124-modded.sh`) runs no host-side memory
  watchdog or telemetry helper. VI Launcher supervises the session itself, so
  modded sessions show no live telemetry.
- Mod contracts are bound to the runtime release, executable digest, vanilla
  and modded wrapper digests, protected runtime inputs and a contract
  revision. A contract is verified only with an exact, owner-approved
  acceptance record. For `cnf-v124-amd@3`, these are
  `docs/v0.8.0-dev.4-m07-acceptance.md` and
  `docs/v0.8.0-dev.5-m07-regression.md`. The production-mode acceptance is
  `docs/v0.8.0-dev.6-production-acceptance.md`.
- The contract pins every runtime-local file its modded wrapper binds into
  the sandbox: the replacement shaders, the VIctory DLLs, DXC, the Mesa build
  and the FidelityFX DLLs. A modded session is refused before it starts if
  any of them is missing, linked or changed. Proton and the host system are
  documented as system trust dependencies with the tested versions. A
  modded session starts only the exact executable its contract names, never
  a build that was accepted only for vanilla play.
- Mod imports refuse files with a data name that start like a Windows
  program.
- An unreadable or newer `mod-profiles.json` is kept byte for byte and every
  mod operation that needs it fails with an error instead of starting over. A
  changed executable reported meanwhile still removes that installation's
  deployments and clears its consent once the file is readable again.

## [0.7.0] - 2026-12-13

Tagged at `2a61466` on `release/0.7`; the published artifacts are the
attested bytes of release workflow run `49055471677`.

First regular release, completing the v0.7 runtime lifecycle milestone. It
records each runtime installation separately, so several installations of one
runtime keep their own settings, executable acceptance and save backups, and a
moved installation can be relocated or forgotten safely. Launcher data from
`v0.5.0-alpha.1` to `v0.5.0-alpha.5` is upgraded to dataset 3 with a
byte-for-byte migration backup.

Managed runtime installation remains unavailable. No evaluated upstream
distribution has an authorized install contract, so the launcher stays
import-first: install a runtime as its upstream project instructs, then import
the folder.

### Added

- Declarative runtime contract foundation (v0.7 C01): stable installation
  identifiers, launcher-assigned contract sources, declared capabilities and
  protected/state path classification, exposed to the frontend as
  `runtimes[].contract` and `installations[].installationId`/`source`. Design
  in `docs/RUNTIME-LIFECYCLE-DESIGN.md` and `docs/RUNTIME-MOD-CONTRACT.md`.
- Persisted installation records (`installations.json`, dataset 3). Each
  installation keeps its own settings, executable acceptance and save-backup
  ownership.
- Moved installations are re-attached by an explicit, verified relocation from
  the new "Missing installations" panel. Acceptance carries over only for an
  identical executable.
- **Forget** in Missing installations removes the launcher's record of an
  installation that is no longer used: its settings, acceptance and selection.
  Its backups are kept without an owner, and no file changes. Mod management
  can refuse through the new `InstallationChange::Forget` event.
- The registry is now the only record of the active installation. It keeps a
  rollback history, and `active-versions.json` is kept as a read-only backup.
- Compatibility catalogue on the Runtimes page: Supported / Unsupported here,
  Reviewed / Imported / User-supplied / Managed, Managed install, Import-only
  or Managed install unavailable, and mod availability.
- `vi-launcher --validate-descriptor <file> [--json]` checks a runtime
  descriptor offline. Reference: `docs/RUNTIME-DESCRIPTORS.md`.
- Shared foundation for runtime lifecycle and mod management: archive
  extraction, unique staging, no-replace commits, free-space checks,
  cancellation and a recoverable filesystem transaction journal.

### Changed

- A user-supplied descriptor now registers only the folders it was imported
  from. Importing one runtime's folder no longer registers other imported
  runtimes whose files happen to be in it. While one of a runtime's
  installations is missing, its descriptor is still looked for in every
  runtime folder, so a moved copy can be relocated. Reviewed and legacy
  descriptors are unchanged. Found during the 0.7 owner acceptance.
- The managed runtime store, which is still disabled, was rebuilt on verified
  launcher records and filesystem transactions:
  - upstream checksums are matched by exact file name;
  - archive and executable digests are separate;
  - repair swaps in a verified replacement generation;
  - removal keeps saves, which now live outside the runtime files.
- Managed installation is decided per reviewed contract, not only by the
  global switch. It needs an upstream authorization record for the runtime's
  own repository (`nativeInstall.authorization`), a reviewed archive pin and
  the executable pin. A checksum published next to an archive is still
  checked, but no longer suffices without the reviewed pin. Install records
  name the reviewed pin as their provenance.
- An unreadable, newer or failed operation journal now blocks the operations
  that may depend on it: new managed installs, repairs, removals and mod
  deployments, and launching or activating the affected managed installation.
  It is reported at startup. Previously recovery problems were ignored.
- Installation changes (activation, rollback, import, repair, relocation and
  removal) are reported to mod management under the operation lease, and
  relocation records whether the executable is byte-identical.
- The modded-state contract lists every writable location (saves, caches,
  Wine prefix, configuration, logs and others) and must state whether a Wine
  prefix is used; a modded session gets its own copy of each. Modded sessions
  remain unavailable.
- The runtime import journal (version 2) also captures `installations.json`,
  so a crash after discovery saved a new installation record is rolled back on
  the next start. Version 1 journals are still recovered.

### Fixed

- The bundled CNF runtimes (v1.1.7, v1.1.8-stream, v1.2.3, v1.2.4) now get
  the `GTA6-Build` folder when the configured game directory differs from
  the runtime folder. They were given the folder above it, so the wrapper
  found no game files and exited with code 1 without a message. The launcher
  had checked the required files in `GTA6-Build`, so it and the wrapper now
  use the same tree. A test ties every descriptor's required files to the
  folder it forwards. Found during the 0.8 modded-session acceptance.
- The Saves page names the installation each backup belongs to. Installations
  of one runtime share a save profile name, so their backups could not be
  told apart. Found during the 0.7 owner acceptance.
- When the selected installation of a runtime is missing, the Play page and
  the runtime card say so, and say which installation Play uses instead.
  Previously the launcher switched to the other installation silently. Found
  during the 0.7 owner acceptance.
- Proton detection also searches `compatibilitytools.d` in the Steam root and
  `/usr/share/steam/compatibilitytools.d`. GE-Proton installed through Steam
  or ProtonUp-Qt, and distribution packages such as `proton-cachyos`, were
  reported missing, and runtimes that require Proton were refused. Found
  during the alpha.4 owner acceptance.
- Backups taken before an installation was relocated can be restored into it
  at its new folder. Previously the restore was refused because the backup
  recorded the old path. Only the relocated installation's own backups follow
  its move. A backup that belongs to another installation, such as a new copy
  placed in the old folder, is refused in both directions.
- A backup is owned only by an installation whose runtime uses the backup's
  save profile. When two runtime descriptors matched the same folder, its
  backups stayed unassigned and could pass to the wrong runtime once the other
  one moved away.
- Relocating the last missing installation no longer hides the confirmation
  message.

## [0.5.0-alpha.5] - 2026-12-12

Security maintenance pre-release on top of alpha.4. No data migration.
Tagged at `f795f63`; the published artifacts are the attested bytes of
release-candidate run `49009020264`, on which owner acceptance passed.
Descriptors gain the optional `launchRoot` field, and the Runtimes page
offers re-acceptance of a changed wrapper.

### Security

- A wrapper launch now starts only the installation the launcher verified.
  Wrappers run as a copy in the launcher's data folder, so a wrapper that
  names a fixed folder, such as `$HOME/Games/cnf-eval/runtime`, started that
  copy even when the verified installation was elsewhere, for example a
  reviewed layout imported from another folder. The launcher verified and
  backed up one installation while the wrapper ran another executable and
  wrote other saves. Found during the 0.7 owner acceptance.
  - Descriptors declare `launchRoot`: `"environment"` for a wrapper that
    reads the new `VI_INSTALLATION_ROOT` variable, or `{"home": "<folder>"}`
    for a wrapper that always starts one folder. Other installations are
    refused before the wrapper runs. Bundled descriptors declare
    `{"home": "Games"}`, each checked against its pinned wrapper bytes
    (`docs/LAUNCH-ROOT-REVIEW.md`). A reviewed descriptor without a
    declaration does not launch, and its card says so before Play. The
    retired cnf-481 and cnf-v116 descriptors declare none because their
    pinned wrappers could not be reviewed.
  - User descriptors without `launchRoot` keep a text check that the wrapper
    mentions `VI_INSTALLATION_ROOT` or the selected folder. It catches
    configuration mistakes and is not a security guarantee.
  - Descriptors can no longer set variables starting with `VI_`.

### Fixed

- A user or imported runtime whose launch wrapper changed after its
  executable was accepted could not be accepted again: Play asked to accept
  the current wrapper, but the Runtimes page offered no button. It now does.
  Official runtimes still never accept a changed wrapper.

## [0.5.0-alpha.4] - 2026-12-12

Security maintenance pre-release on top of alpha.3. No data, descriptor or UI
changes. Tagged at `7028dd2`; the published artifacts are the attested bytes
of release-candidate run `48920986833`, on which owner acceptance passed.

### Security

- The backend now refuses managed runtime download, activation and rollback
  while managed installation is disabled. Previously only the UI hid these
  actions.
- A prepared native installation can no longer launch without the reviewed
  wrapper, executable pin and acceptance checks.
- Manifests in the managed runtime store obey the same path and environment
  rules as user descriptors.
- Managed-store operations hold the operation lease, so they cannot overlap a
  session or another runtime operation.

### Fixed

- An accepted build of a user-supplied runtime, or an accepted update of a
  reviewed runtime, passed the launch checks and was then refused with
  "Runtime executable changed during preflight". The final re-hash now accepts
  the reviewed build or the exact accepted build, and nothing else.

## [0.5.0-alpha.3] - 2026-12-12

Import, session, save-safety and support hardening. Linux x86_64; import-first
runtime workflow; publication remains owner-approved.

### Added

- Launcher update notifications on the Updates page and in the header: manual
  check, opt-in daily check, stable and pre-release channels, SemVer-correct
  comparison, release notes, official links, dismiss and remind-later, and
  graceful offline, rate-limit and API failures. No telemetry and no automatic
  download, installation or execution.
- First-run folder creation, precise folder checks, runtime import and rescan in
  the setup wizard, recovery hints for host capabilities and an explanation for
  unsupported architectures.
- `scripts/glibc-baseline.sh` and a CI job running `shellcheck` and its tests.
- Diagnostic reports include safe host context (launcher/distribution/kernel/
  architecture/session/desktop/GPU/capabilities), a copy button and an explicit
  save location. Reports stay local and never include logs or save contents.
- A write-ahead journal for runtime imports, replayed before migration on the
  next start.
- Commit-message guards that reject unwanted AI co-author trailers in CI and in
  an optional local `commit-msg` hook.

### Changed

- Diagnostic report schema is version 2. The UID redaction now only replaces a
  standalone token, so digests and revisions are not corrupted.
- Memory-watchdog wording now matches the behaviour: watchdogs run for runtimes
  that define them and can be turned off in Settings.
- The AppImage is built in a pinned Ubuntu 22.04 container instead of the
  retiring `ubuntu-22.04` runner image; the glibc 2.35 baseline is verified from
  the build output.
- GitHub Actions re-pinned to current Node 24 releases (checkout v7.0.1,
  setup-node v7.2.0, upload-artifact v7.0.2, download-artifact v8.0.2,
  attest-build-provenance v4.2.2, setup-rust-toolchain v2.0.1).
- Tauri bundle targets list only the distributed AppImage; `deb` and `rpm` are
  no longer configured.
- Upstream failures and `host.json` errors are shown as actionable sentences.

### Fixed

- Runtime import rollback restores `host.json` and the active-runtime pointer
  atomically and reports a rollback that could not finish.
- A pre-created `$TMPDIR/vi-launcher-<uid>` directory no longer prevents the
  runtime lease.
- `lifecycle_download` validates the asset URL and checksum against the runtime
  descriptor's repository instead of trusting the webview.
- Installations outside `$HOME` get disk-usage labels.
- A stopped session escalates to SIGKILL after the grace period even without
  the memory watchdog; a failed `systemctl` call falls back to the session
  process group, and descendants left in that group are drained before the lease
  is released.
- A live native runtime is now reported as running without a discovered systemd
  scope.
- Save backups are bound to their installation root, backups without a digest
  are refused, writes made during a restore are preserved instead of deleted, and
  interrupted backup/restore staging is swept at startup.
- Save migration commits a version with a no-replace rename.
- Import recovery after a process interruption uses a journal instead of relying
  only on in-memory rollback.
- The Updates page network disclosure renders as a normal paragraph; inline code
  and text no longer break into separate flex columns.

## [0.5.0-alpha.2] - 2026-12-10

Release-readiness fixes and external testing infrastructure. Linux x86_64;
import-first runtime workflow; publication remains owner-approved.

### Added

- Release workflow retains the exact attested AppImage, Arch package, source
  tarball and aggregate `SHA256SUMS` as GitHub Actions artifacts, and a final
  job re-checks the hashes and verifies build provenance of the downloaded
  files.
- Pinned alpha testing guide, compatibility report issue template, compatibility
  matrix, known limitations and tester recruitment announcement.
- `.SRCINFO` checksum verification in the Arch pin check.

### Changed

- Benchmarks are developer-only: the Benchmarks tab and benchmark launches are
  hidden unless `VI_LAUNCHER_DEV=1` (or mock mode). Standalone telemetry import
  stays user-facing.
- Release jobs have a concurrency group and timeouts; source-tarball rejection
  uses `pipefail` and a strict glob; version checks cover `tauri.conf.json` and
  `.SRCINFO`.

### Fixed

- Startup failures now show the recovery dialog and exit after acknowledgement
  instead of deadlocking before the dialog can appear.
- A user descriptor without a Recommended/Balanced preset is rejected at import
  and no longer panics every later startup.
- Importing a runtime keeps configured runtime roots that are currently
  unmounted.
- Descriptor `stripTopLevel` is validated against path traversal.
- Managed `manifest.json` files are guarded like user descriptors (schema
  version, ID and directory).
- Upstream commit/release browsing is reachable in release builds again.

## [0.5.0-alpha.1] - 2026-12-09

First public v0.5 alpha pre-release. Linux x86_64; import-first runtime workflow.

### Added

- Portable application paths through XDG directories (Known Folders on
  Windows) and an optional `host.json` for runtime roots, GPU selection,
  Proton, execution mode and tool overrides.
- Executable discovery through PATH, platform conventions and user overrides.
- Host capability detection with available/unavailable details for display,
  audio, systemd, cgroup, Bubblewrap, ntsync, Proton, GPU, tray, power profile
  and keep-awake.
- Generic GPU enumeration for AMD, NVIDIA, Intel and multi-GPU systems, with
  graceful handling of missing memory counters.
- Per-runtime capability requirements and an execution policy that never
  silently downgrades requested protection.
- Standard execution without mandatory Bubblewrap, systemd scopes, Wayland,
  ntsync or watchdogs.
- Manifest v2 with backward-compatible v1 loading: runtime release, option
  groups, required game files, save layouts, telemetry parsers and launch
  profiles.
- Runtime registry separating descriptor identity from installation location,
  with multiple coexisting installations, managed/external origins and
  launcher-assigned trust.
- Configurable runtime roots and an independent game directory; in-place
  runtime folder import that never executes imported files.
- Remembered executable-digest acceptance for unverified runtime builds.
- Non-destructive, idempotent legacy import (`--import-legacy`) for existing
  preferences, history, backups, registry and host configuration.
- Skippable first-launch setup with hardware, dependency and installation
  detection, graphical legacy import, folder validation and an explainable
  recommended preset.
- Settings page for execution mode, runtime roots, game directory, watchdog
  toggle and host capabilities; upstream links for unavailable runtimes;
  redacted diagnostic report preview.
- Digest-bound wrapper acceptance for custom/legacy runtimes without weakening
  official reviewed runtimes; explicit errors for unknown launch profiles.
- GitHub Releases discovery, verified downloads, safe archive extraction,
  launcher-managed versioned installs, activation, rollback and removal.
- Hardware-aware graphics recommendations with explicit runtime-default
  labeling when descriptor data or GPU facts are unavailable.
- Hardened diagnostic redaction for usernames, hostnames, paths, UIDs and
  sensitive configuration keys.
- Generic ZIP/TAR.GZ upstream archive extraction and managed versioned install
  without requiring a launcher package manifest; positional game-directory
  contract matching the audited CNF wrappers.
- Clean upstream native install/launch path with declarative preparation,
  FULL-asset/platform/GPU filtering, persistent save/config directories, Ready
  validation and legacy/upstream distribution distinction.
- v0.5 release-foundation work: single-source version management, CI, license
  and third-party notices, asset provenance register, and repository
  documentation.
- Transactional runtime import: a failed import rolls back its descriptor and
  runtime-root changes, conflicting descriptors are rejected, and an identical
  descriptor supports a second installation of the same runtime.
- Reproducible source tarball, checksummed AppImage, release Arch package
  metadata, release-candidate CI workflow, installation guide, troubleshooting
  guide and release notes.

### Documentation

- MPL-2.0 approved by the project owner for v0.5.0-alpha.1.
- Artwork and icon provenance recorded: AI-generated by the owner for this
  project, released under MPL-2.0.
- Repository metadata and the Arch package `url` point at
  `Benflex1/VI-Launcher`.

### Security

- User runtime descriptors with unsafe paths or reserved environment variables
  are skipped at discovery and rejected at import, so one malformed file cannot
  block startup or inject launcher-affecting variables.
- ZIP and generic TAR.GZ extraction reject truncated or oversized entries
  against the declared size budget.
- Updated `serde_json` to 1.0.157 and `serde` to 1.0.230, clearing
  RUSTSEC-2026-0649, -0650 and -0659 and yanked-crate warnings.
- Bundled font license texts are included in the AppImage and Arch package.

### Changed

- The runtime root is configurable instead of fixed to `~/Games`.
- Session GPU metrics use the selected GPU device instead of a fixed AMD path.
- Development-only desktop actions are no longer installed by production
  packaging.

## [0.4.3]

### Added

- CNF v1.2.4-amd as an opt-in candidate with its own saves and caches.
- Sidecar telemetry import for CNF v1.2.4-amd sessions.

## [0.4.2]

### Added

- CNF v1.2.3-amd as an isolated opt-in candidate.
- **Saves → Add latest saves**: previews and additively copies newer save
  versions into an isolated profile after taking a backup.

## [0.4.1]

### Fixed

- Early session termination when the launch request's background worker
  exits. The thread that started the sandbox is retained until cleanup.

## [0.4.0]

### Added

- **Before you play** checks: game files, controller, free memory, VRAM held by
  other applications and shader cache details.
- Configurable automatic save snapshots, individual backup deletion and disk
  usage breakdown.
- Session logs, side-by-side session comparison and desktop notifications.
- Screen-awake and performance power-profile holds during gameplay.

## [0.3.x]

- v0.3.6: Vice City visual redesign and desktop-search improvements.
- v0.3.5: opt-in CNF v1.1.8-stream candidate and hitch timeline.
- v0.3.4: session diagnostics and exported reports.
- v0.3.3: Recommended graphics preset sent to the verified wrapper.
- v0.3.2: frozen CNF v1.1.7-amd runtime contract.
- v0.3.1: hardening and verification of runtime workflows.
- v0.3.0: runtime workflows, diagnostics and Arch packaging.

## [0.2.0]

- Initial packaged launcher build.
