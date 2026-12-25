# The mod catalogue

The list behind the mod browser (B01 in the [roadmap](../ROADMAP.md)). The back
end is finished; the page is built with the visual system (X03).

## Where it comes from

[aVIary's registry](https://github.com/CrumbleCode/aVIary-registry) (MIT) lists
mods for runtimes that load Windows mods. Its curators review every change, and
the published list is signed with an Ed25519 key that is compiled into the
launcher. **The signature decides, not the server**: a list without it is never
used, and the stored copy is checked again every time it is read. A list that is
older than the one in use is refused.

There is no list for native Linux runtimes yet. PengVIn's own list was a branch
of its Radicle project; the refs its maintainer signs today name only `main` and
`unstable`. The community's copy lies elsewhere and is not signed. What to do
about it is an [open decision](V1-PRODUCT-SPEC.md#10-decisions).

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

## What is contacted, and when

| When | Where |
| --- | --- |
| The browser is opened, at most once an hour | `raw.githubusercontent.com`: first the 88-byte signature, and the list (3 MB, less when compressed) only when the signature changed. `api.github.com` when the first serves a list and a signature that do not belong together, which happens for some minutes after a publication. |
| A picture is shown for the first time, and again after 30 days | `raw.githubusercontent.com`, only for addresses in the signed list |

The requests say nothing about the user. The page opens from the stored copy and
never waits for them.

**Pictures** are links into the authors' repositories. The launcher decodes them
itself, at most 8000 pixels wide or high and 16 MB large, and hands small JPEG
copies to the window, which still loads nothing from the internet. The copies
take at most about 200 MB.

Everything is kept in `mod-catalogue/` in the data folder and can be deleted at
any time.

## Checking it against the real list

```bash
cargo test --manifest-path src-tauri/Cargo.toml the_published_list -- --ignored --nocapture
```

fetches the published list and some of its pictures into an empty folder and
says how many could be used.
