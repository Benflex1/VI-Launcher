# Question Budget (X09) Implementation Plan

**Goal:** From the first start to a running game in at most three decisions, and every question that is left on the four core journeys has a reason in the product spec.

**Architecture:** A new module, `game_folder.rs`, knows what the game's folder looks like and looks for it on local disks. The first-run screen uses what it finds, opens the question about the recommended runtime by itself and goes to Play when nothing is left to decide. Play opens the folder dialog itself instead of sending the user to Settings.

**Tech stack:** Rust standard library, React; nothing new.

**Spec:** `docs/V1-PRODUCT-SPEC.md` section 3 (budget) and section 5 (first run); `ROADMAP.md` X09.

## The four journeys today

| Journey | Decisions now | After this |
| --- | --- | --- |
| First run | Browse, pick the folder, Find, Install, *I trust it*, Continue, Play: 7 | *I trust it*, Play: 2. With several copies of the game, or none found: 3 |
| Play again | Play: 1 | 1 |
| Add a mod | From disk: choose, tick, Install | Unchanged. The browser (B02) brings it to 1; the owner decided that archives from disk keep their own consent |
| Update mods | From disk, each mod | Unchanged. With B05, *Update all*: 1, for mods from the list |

## Rules

- Setting the game folder changes nothing in it and can be changed at any time, so one certain find is used without a question. Several finds are a question of taste: the user picks.
- A folder counts only with `game_scarlett_master.exe` **and** `shaders.rpf`. PengVIn asks for the same two.
- The search looks at names only. It reads local disks, not network drives, follows no links, skips hidden folders, and ends after a few seconds whatever a disk does.
- Trust stays a question, with the whole warning. It is only opened without a click.
- The update check is a checkbox on the same screen, off until ticked.
- The screen leaves by itself only after the user decided something on it. If everything was there already, **Continue to Play** stays, so nobody misses the screen.

## Tasks

- [x] `game_folder.rs`: `inside(folder)`, `directory(folder, templates)`, `search(home, mounts, wait)`; `find_game` command. Tests with a made-up home, mounts, links, a stray program, several copies.
- [x] `first_run`, Settings and Play use it: a folder that holds the game directly counts, and Play names a missing game before the start for installed runtimes, too.
- [x] First-run screen: looks, uses, asks; the recommended runtime's question opens by itself; the update checkbox; goes to Play.
- [x] Play: **Choose the folder** opens the dialog; Settings only when there is no dialog.
- [x] Spec: what is still asked and why. Docs, changelog, checks, a look at the window.

## Review focus

- A disk that hangs, or a home with a hundred thousand folders.
- An install under way while the folder changes: the screen stays.
- The game in a folder with another name than `GTA6-Build`.
- A search that ends after the user has chosen by hand: their choice stays.
- No recommendation (no list, no graphics card): the list, as before.
