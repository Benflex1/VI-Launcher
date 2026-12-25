# The mod catalogue

The list behind the mod browser and what installing from it does (B01 to B04 in
the [roadmap](../ROADMAP.md)), for mods that live in the mods folder. The browser
is on the Mods page under **Browse**, and is what that page opens with until a
mod is installed.

## Where it comes from

[aVIary's registry](https://github.com/CrumbleCode/aVIary-registry) (MIT) lists
mods for runtimes that load Windows mods. Its curators review every change, and
the published list is signed with an Ed25519 key that is compiled into the
launcher. **The signature decides, not the server**: a list without it is never
used, and the stored copy is checked again every time it is read. A list that is
older than the one in use is refused.

There is no list for native Linux runtimes yet. PengVIn's own list was a branch
of its Radicle project; the refs its maintainer signs today name only `main` and
`unstable`. The community's copy lies elsewhere and is not signed. It will
be listed whole, with a note that nobody signed or reviewed it
([decision](V1-PRODUCT-SPEC.md#10-decisions)).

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

## What Install does

Pressing Install is the consent to run the mod's code, so the launcher works out
an **offer** first and the page shows it: every mod that is downloaded, with its
publisher, licence, version and size, every mod that is turned off, and hotkeys
that another enabled mod uses too. The install sends the offer's identity back.
If anything in it has changed by then, nothing is installed.

1. **Dependencies come first.** One that is installed and new enough stays; one
   that is off is turned on; one that is too old is updated.
2. **Each file is checked** against the SHA-256 in the signed list before it is
   opened, and unpacked with the same limits as a mod from disk.
3. **Only the files the entry names** go into the package, where it wants them.
   Patterns work as in aVIary and skip scripts. The launcher adds a
   `vi-mod.json` made from the entry.
4. **The package takes the way of every mod**: scan, library, profile,
   consent, conflict check, deployment. Scripts, protected runtime files, 32-bit
   and disguised programs are refused. Two things are different, because a
   curator vouches for them: a plugin may lie in a folder of its own, and a mod
   may consist of scripts only when it needs another mod that loads them.
5. **The profile changes at the end and at once.** A mod that would block Play,
   for example because two mods bring different files with the same name, stays
   off and the reason is given.

The download can be cancelled and leaves nothing behind. The rest of the launcher
can be used meanwhile. Mods do not change while the game runs, so when it was
started during the download, the last step is refused and nothing is installed.

The library record keeps the SHA-256 of the downloaded file. So a version is not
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
it. **Add a list…** reads such a line, also out of quotes or broken into several
lines, and **Use them on another runtime** does the same with the user's own
mods.

The line only says what to look for. Files come from the signed list or from the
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
| A mod is installed or updated | `github.com` and the server it sends release files from, for the files in the offer |
| A picture is shown for the first time, and again after 30 days | `raw.githubusercontent.com`, only for addresses in the signed list |

The requests say nothing about the user. The page opens from the stored copy and
never waits for them.

**Pictures** are links into the authors' repositories. The launcher decodes them
itself, at most 8000 pixels wide or high and 16 MB large, and hands small JPEG
copies to the window, which still loads nothing from the internet. The copies
take at most about 200 MB.

Everything is kept in `mod-catalogue/` in the data folder and can be deleted at
any time.

A mod without a picture of its own shows a still life of its kind, drawn for the
launcher (`public/kinds`), which nobody can take for a picture of the mod.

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
