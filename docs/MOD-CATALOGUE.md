# The mod catalogue

The lists behind the mod browser and what installing from them does (B01 to B04
and B08 in the [roadmap](../ROADMAP.md)), for mods that live in the mods folder.
Runtimes that load Windows mods get aVIary's list, native Linux runtimes that of
[PengVIn's community](#mods-for-native-linux-runtimes) plus
[VISE scripts](#vise-scripts-on-pengvin) from aVIary. The browser
is on the Mods page under **Browse**, and is what that page opens with until a
mod is installed.

## Where it comes from

[aVIary's registry](https://github.com/CrumbleCode/aVIary-registry) (MIT) lists
mods for runtimes that load Windows mods. Its curators review every change, and
the published list is signed with an Ed25519 key that is compiled into the
launcher. **The signature decides, not the server**: a list without it is never
used, and the stored copy is checked again every time it is read. A list that is
older than the one in use is refused.

## What is listed

An entry may only say which files of a mod belong in which place. The launcher
leaves out

- versions that ask for more: an installer, a program to start, a web page,
  settings in another mod's file, further downloads, or anything this launcher
  has not heard of;
- files that are not a release or source archive of the mod's own project on
  GitHub, that have no SHA-256, or that are larger than 2 GB;
- multiplayer clients, because the game plays without network;
- entries with a mistake, such as a path that leaves the mod folder. The rest of
  the list still counts.

The newest version is the one with the highest version number. On 25 December
2026 that left 376 of 413 entries.

**For a runtime** only those are shown whose newest version, and everything it
needs,

- puts files in the mods folder and nowhere else (`{mods}/`, or `{exe}/mods/`,
  which is the same folder);
- has no plugin type that the runtime does not load;
- is not marked as broken on that runtime.

That was 209 mods for a runtime that loads `.dll` and `.asi`. Most of the others
put files next to the game's program, nearly always for VISE. That takes modded
wrappers that place them, tested with the real game.

## Mods for native Linux runtimes

PengVIn's community collects them in
[one project](https://git.gtahub.st/pengvin-community/pengvin-community-mods),
which PengVIn's own installer reads too. Its maintainers take additions by merge
request. **Nobody signs this list, and nobody vouches for a mod in it.** The
browser says so, asks the user to verify a mod before they install it, and links
exactly the code or the file that would be installed.

What the launcher can do is hold an entry to what it says:

- The list is read at one commit, and everything else belongs to that commit. The
  offer's identity covers the state of the mod's folder, or the digest of its
  file, and every file that comes along.
- A mod whose author published it ready-made is downloaded. Everything else is
  built from its source, which is a folder of the community's project or a commit
  of a project on GitHub.
- Files come from GitHub with a SHA-256 in the list, or from the community's
  project, and from nowhere else. An entry that asks for another server or
  project is left out, as is one with a mistake.
- The rest is the same as for every mod: the scan, the conflict check, one offer
  for everything and the consent that goes with it.

On 25 December 2026 that left 73 of 81 mods, and all of them can be installed
together. Eight are left out:

- Leonida Patrol, Topper Trainer and brake-check, whose files or source are in
  other projects of that server;
- FruitBridge and ViceNet, which want a script of theirs to be run first, and
  Game DeVIce and Leonida Outfitters, which start a program of their own. No file
  in the launcher's library can be started;
- FasterMP, which is for playing with others.

### VISE scripts on PengVIn

Select PengVIn for Play, open **Mods → Browse** and search for **No Honor** or
**No Relationship**. Install includes the native VISE host if needed. For the
native **Custom Radio** port, select **All** or **Music** and search by name or
by its ID, `custom-radio`.

The browser adds entries from aVIary’s signed list when their only dependency
is VISE and their install rules put scripts in `{exe}/scripts/` without settings
to preserve. The native entry takes precedence if both lists have the same ID.
The launcher checks the actual archive before installing. Only standalone
`.luau` files directly inside the script folder are supported. A wildcard that
also selects other files or subfolders can make an install fail. The listing
does not guarantee that a script works with the native port.

Enabled scripts go into the read-only `vise/scripts/` folder for that profile,
where PengVIn’s VISE loads them. The launcher checks conflicts and consent for
each script mod separately. Disabling a script removes it from the next
deployment. The launcher leaves VISE’s personal `user-scripts` folder alone.

### How a mod is built

62 of the 73 are built on the user's computer, each in a folder that is deleted
afterwards (`src-tauri/src/mods/compile.rs`):

1. **git** fetches the commit, without the folders of the other mods and without
   the user's git settings and logins.
2. **Cargo downloads the libraries** the source names. This runs in a container
   (`bwrap`) with network and starts nothing of the mod, whose own Cargo
   settings are not read here.
3. **Cargo builds the mod** in the same container without network. A build runs
   code of its author, so the container shows the system's programs, one version
   of Rust and the folder of this build. The user's files, their logins and the
   launcher's data are not in it.
4. **The launcher takes** the library, `mod.toml` and the files the mod reads.
   Source, scripts and hidden files stay behind, and a link that points anywhere
   else ends the install.

It needs git, a C and a C++ compiler, bubblewrap and Rust. What is missing is on
the mod's page before the install, with the exact command for the system's
packages, as for a runtime that is built. Rust comes from rustup, in the version
the list names. Half of the builds took less than three seconds on a desktop with
16 threads and nine of ten less than 20; VISE, which many mods need, took up to
three minutes. The first one also downloads Rust. The output of the last one is in
`mod-build.log` in the data folder.

A container protects the computer from the build and not from the mod: once Play
loads it, it can do whatever the user can.

A few mods need headers of system libraries, such as PipeWire's for the radios.
Without them the build ends and the page shows its last lines.

An update is offered when the list has a newer version number. The source of a
mod changes more often than that, for example with its description.

### Settings and files of these mods

The settings and keys of a mod are changed in the game, under *Pause, Settings,
PengVIn, Mods*. What a mod keeps, and what it wants from you, such as your own music,
is in a folder of its own. The Mods page links that folder after the first Play with
the mod. It is what a mod's text calls `.pengvin/data/<mod>` in the mods folder, and
every mod profile has its own. The folder with the mod itself is read-only, so
options that a mod reads from a file next to its library, such as VISE's
`vise-vfs.ini`, cannot be set.

## What Install does

Pressing Install is the consent to run the mod's code, so the launcher works out
an **offer** first and the page shows it: every mod that is downloaded, with its
publisher, licence, version and size, every mod that is turned off, and hotkeys
that another enabled mod uses too. The install sends the offer's identity back.
If anything in it has changed by then, nothing is installed.

1. **Dependencies come first.** One that is installed and new enough stays; one
   that is off is turned on; one that is too old is updated.
2. **Each file is checked** against the SHA-256 in the list before it is
   opened, and unpacked with the same limits as a mod from disk.
3. **Only the files the entry names** go into the package, where it wants them.
   Patterns work as in aVIary and skip scripts. The launcher adds a
   `vi-mod.json` made from the entry.
4. **The package takes the way of every mod**: scan, library, profile,
   consent, conflict check, deployment. Scripts, protected runtime files, 32-bit
   and disguised programs are refused. Two things are different from a mod from
   disk, because the list says how its package is put together: a plugin may lie in a folder of its own, and a mod
   may consist of scripts only when it needs another mod that loads them.
5. **The profile changes at the end and at once.** A mod that would block Play,
   for example because two mods bring different files with the same name, stays
   off and the reason is given.

The download can be cancelled and leaves nothing behind. The rest of the launcher
can be used meanwhile. Mods do not change while the game runs, so when it was
started during the download, the last step is refused and nothing is installed.

The library record keeps the SHA-256 of the downloaded file, or of all a native
mod is made of. So a version is not
downloaded twice, and an update can tell it from your own copy of the same mod.
A launcher from before this change cannot read these records and shows the mods
as missing; they are back with the newer one.

## Updates

The Mods page compares the mods that are on with the stored list. It offers an
update when the listed version is newer than the installed one, or when the same
version was published with another file. There is none for a mod that is off,
that is your own copy, that the user keeps on its version, or whose new version
does not work on the runtime.

An update is an install with the same offer and the same checks. **Update** and
**Update all** make only those that are plain: new versions, from the projects
the user already trusts, of mods that may run their code now. An update needs a
look at the mod's page, which says what is different, when

- a mod comes from another project than before,
- another mod is installed, turned on or turned off with it,
- it would replace your own copy of a mod, or one you keep on its version, or
- you withdrew the consent for its code.

*Update all* works out each offer when its turn comes, because the one before may
have changed it. One that fails does not stop the others. Cancelling leaves the
finished ones as they are. When the new version of a mod that is on would block
Play, the old version stays on and the page gives the reason.

**One step back.** The version that an update replaced stays in the library, and
**Go back to …** on the mod's page returns to it. Its consent is still there. The
mod then stays on that version until the user updates it or turns off
**Stay on …**. The version before that one is deleted, unless another profile or
runtime uses it.

Settings files stay through updates and steps back, in the profile's own mods
folder.

A launcher from before this change cannot read mod profiles with an updated mod
or one that stays on its version. It says so and plays without mods; nothing is
lost, and the newer launcher reads them again.

## Lists to share

**Share these mods** writes the mods that are on as one line of text:

```text
vi-mods/1 storm-season@1.6#0a1b2c3d4e5f6071 my-overlay#8899aabbccddeeff
```

Each word is a mod's ID, its version if it has one (anything but letters, digits
and `._+-` is written as `%` and two hex digits), and the first 16 digits of a
SHA-256: of the published file for a mod from the list, of the content for one
from the user's disk. There is no address, no path and nothing about the user in
it. **Add a mod**, **From a shared list…** reads such a line, also out of quotes or broken into several
lines, and **Use them on another runtime** does the same with the user's own
mods.

The line only says what to look for. Files come from the runtime's list or from the
user's own library, and the usual rules decide what fits (`src-tauri/src/mods/sets.rs`):

- A mod that is on already stays as it is, whatever its version.
- A mod from the list is installed in its **newest** version, with what it
  needs. The page says when the line was made with another one.
- A mod from the user's disk is added when this version is in their library. It
  stays off until they allow its code for that runtime.
- The rest is named with the reason and left out.

All of it is one offer: the page shows what is downloaded, what comes along and
what goes off, and *Install* does exactly that or nothing. A mod that turns out
to bring a file another one has with other contents is added but stays off, and
the others are on.

## What is contacted, and when

| When | Where |
| --- | --- |
| The browser is opened, a shared list is added, or the Mods page is opened with mods from the list, at most once an hour | `raw.githubusercontent.com`: first the 88-byte signature, and the list (3 MB, less when compressed) only when the signature changed. `api.github.com` when the first serves a list and a signature that do not belong together, which happens for some minutes after a publication. |
| The same for a native runtime | `git.gtahub.st`: the newest commit of the community's project, and the list, the version of Rust and the names of its folders (0.1 MB) only when that changed |
| A mod is installed or updated | `github.com` and the server it sends release files from, for the files in the offer |
| A native mod is built | `git.gtahub.st` or `github.com` for its source; `crates.io`, and for one mod `github.com`, for the libraries it names; `static.rust-lang.org` when that version of Rust is not there yet |
| The browser is opened for a native runtime | `raw.githubusercontent.com`: aVIary's list as above, for the pictures in it, and the README of each mod that this list does not know, again after a week |
| A picture is shown for the first time, and again after 30 days | `raw.githubusercontent.com`, or `github.com` and the servers it keeps attached pictures on, only for addresses that were found as described below |

The requests say nothing about the user. The page opens from the stored copy and
never waits for them.

**Pictures** are the mods' own. aVIary's list names them. The list of PengVIn's
community names none, so the launcher looks in two places:

1. aVIary's signed list, when it has the same mod: the same name or ID, and the
   same GitHub project or author. A mod with the same name by somebody else is
   another mod.
2. The README of the mod's own project on GitHub, and the pictures it shows. A
   README that several mods share is left alone, since nothing says whose picture
   is whose. Badges and pictures on other servers are left out.

On 26 December 2026 that gave 51 of 88 mods their pictures. The others show the
symbol that the list has for them, or one of their kind.

All of them are links into the authors' repositories. The launcher decodes them
itself, at most 8000 pixels wide or high and 16 MB large, and hands small JPEG
copies to the window, which still loads nothing from the internet. The copies
take at most about 200 MB.

Everything is kept in `mod-catalogue/` in the data folder and can be deleted at
any time.

The texts of a mod are laid out by the launcher: paragraphs, the keys, and notes
as a list. Notes about a version are read as Markdown into the launcher's own
elements. Tags and pictures in them are left out, and only `https` links lead
anywhere, in the browser.

## Removing

**Remove** on the Mods page takes a mod out of the profile. When it had brought
others along that nothing in the profile needs any more, the page offers to
remove them too. Mods from your own disk are never part of that offer.

## Checking it against the real list

```bash
cargo test --manifest-path src-tauri/Cargo.toml the_published_list -- --ignored --nocapture
```

fetches the published list and some of its pictures into an empty folder and
says how many could be used.

```bash
cargo test --manifest-path src-tauri/Cargo.toml the_published_mods -- --ignored --nocapture
```

installs every sixth of the fitting mods up to 5 MB, each into an empty folder,
and prepares it for a session of the reviewed runtime. No mod is run.

```bash
cargo test --manifest-path src-tauri/Cargo.toml the_community_mods -- --ignored --nocapture
```

downloads or builds every native mod and puts them all into one profile, which
takes some minutes. `PIERHEAD_MODS=vise,select-fire` in front of it tries only
those. No mod is run here either.
