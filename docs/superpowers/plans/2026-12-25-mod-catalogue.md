# Mod Catalogue (B01, back end) Implementation Plan

**Goal:** The launcher knows a signed list of mods, opens it from its own copy at once, refreshes it in the background, and has small copies of the pictures. The page itself is built with the visual system (X03), once a direction is chosen.

**Architecture:** `mods/catalogue.rs` fetches, checks, stores and reads the list; `mods/pictures.rs` fetches pictures and stores small ones; `mods/commands.rs` hands both to the window, which still loads nothing from the internet. Nothing here installs anything (B02).

**Tech stack:** Rust; new direct dependencies `image` (PNG, JPEG, WebP and GIF only) and `base64`, which Tauri already brings.

**Spec:** `ROADMAP.md` B01; `docs/V1-PRODUCT-SPEC.md` sections 5 (Mods) and 7.

## Global constraints

- A list is used only with the Ed25519 signature of its publisher, checked again every time the stored copy is read.
- Contacted: `raw.githubusercontent.com`, and `api.github.com` when the first serves a list and a signature that do not belong together. Files on other hosts are left out.
- Opening the list never waits for the network.
- The list is read at most once an hour; a mistake in one entry leaves out that entry, not the list.

## What the two catalogues are today

| Catalogue | State on 25 December 2026 |
| --- | --- |
| aVIary's registry, for Windows mods | 413 entries, signed, 3 MB; 376 have a version that needs nothing but files put in place and lies on GitHub. |
| PengVIn's list, for native mods | No longer on Radicle: the maintainer's signed refs name only `main` and `unstable`. The community's copy is on GTAHub and unsigned, so it fails the rule above. Needs a decision by the owner; native runtimes get an empty list with the reason until then. |

## Decisions

- **Unchanged?** The 88-byte signature is fetched first. Only when it differs is the list itself fetched.
- **Older lists** are refused by the date inside the signed list, so nobody can hand out an old one.
- **Newest version** is the highest version number, as in aVIary; the order in the list says nothing.
- **Listed** is a mod with at least one version that is available, lies on GitHub with a SHA-256 and only needs files put in place. Versions with an installer, a program of their own, a web page, settings in another mod's file or downloads of their own are left out, and so are multiplayer clients.
- **Pictures** are links into the authors' repositories without a digest. They are decoded by the launcher with limits and stored as JPEG in two sizes, so the window never sees the original file. At most four are fetched at once; a stored one is kept for 30 days and then fetched again; together they take at most 200 MB.

## Tasks

- [x] `catalogue.rs`: parse and validate; signature; store and read; refresh with the mirror; tests with a list signed by a test key.
- [x] `pictures.rs`: decode, scale, store, prune; tests with generated pictures, one that is too large and one that is no picture.
- [x] Commands and typed API; no network in synthetic mode.
- [x] A real check: the published list and forty of its pictures, in an empty data folder.
- [x] Documentation, notices, changelog, checks.

## Review focus

- A server that sends the new list with the old signature.
- An entry with a path that leaves the mod folder, or a link that only looks like GitHub.
- A picture of 30,000 × 30,000 pixels in a small file.
- No network, and no stored copy.
- Two windows or two requests that refresh at the same time.
