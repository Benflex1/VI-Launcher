# Saves Follow the User (N04) Implementation Plan

**Goal:** After choosing another runtime, one click on Play continues with the latest saves, from Proton to native and back.

**Architecture:** `migration.rs` finds the vanilla save profile with the most recent story save and says what copying it into the selected runtime's profile would do. A command answers that for the selected runtime; Play shows the offer below the hero, next to its one main action. The click runs the existing `migrate_saves`: backup first, only additions.

**Tech stack:** Rust, React.

**Spec:** `ROADMAP.md` N04, `docs/V1-PRODUCT-SPEC.md` section 7 (*Changing runtime*).

## Rules

- **What counts as progress:** every save container except `Player` and `SettingsProfileSettings`. The game writes those two at every start, so a runtime that was only tried has no progress, and its start does not make it the latest.
- **When it is offered:** another profile's last story save is more recent than the selected one's, and copying brings that save. Nothing is offered while the selected profile is the latest, already holds it, or has unreadable versions in its place.
- **One click or a look first:** when the container with the latest save can be added, one click does it. When the selected profile has progress of its own there (a higher version), the copy would keep that from loading. This is not a one-click matter: the button opens *Add latest saves* on the Saves page with both profiles chosen.
- **Never replaced:** `migrate` without `anyway`. What the target holds newer stays.
- **Not now:** remembered per profile with the time of the offered save. A later save is offered again.
- **Mods:** a modded Play has its own saves, so nothing is offered there, and modded saves are never offered. They stay a choice on the Saves page.
- **A runtime that was never started:** a missing save folder is made when saves are added, one checked level at a time. Reviewed experimental builds (`optIn`) still need theirs prepared.

## Tasks

- [x] `storage::ensure_dir` (from `migration::ensure_container`), `plan` for a target without a folder.
- [x] `migration::latest(candidates, target, layout)` with tests: both directions, a runtime only tried, own progress, identical, unreadable.
- [x] Commands `latest_saves` and `decline_latest_saves`, `Preferences.declined_saves`; `receiving_profile` for a missing folder; the Saves page offers its two buttons there too.
- [x] Play: the offer, the click, *Not now*, *Compare saves*, opening the dialog on Saves.
- [x] Docs, changelog, checks, a look at the real window with two synthetic runtimes.

## Review focus

- The click while a session or an install runs: refused with the reason, nothing copied.
- A target folder that is a link: refused, never followed or created through.
- Choosing a third runtime while the answer for the second is under way: the late answer is dropped.
- A save written between the offer and the click: the plan is made again at the click.
