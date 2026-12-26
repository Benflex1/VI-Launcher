# Runtime Versions and One Place for Updates (R01, R02) Implementation Plan

**Goal:** Every update of Pierhead, a runtime or a mod is in one list with **Update all**, and every runtime update can be taken back.

**Architecture:** `runtime_install.rs` keeps the version an update replaces and can swap it back. A new `runtime_versions.rs` reads what a project publishes, remembers newer versions and which runtimes stay on theirs. The Runtimes page shows versions, Play offers the way back after a failed start, and the Updates page lists launcher, runtimes and mods together.

**Tech stack:** Rust, React.

**Spec:** `ROADMAP.md` R01 and R02, `docs/V1-PRODUCT-SPEC.md` section 5 (*Updating*).

## Rules

- **One previous version.** An update keeps the replaced package with its install record in `previous/`, beside `app/`. `state/` (saves, prefix, caches) is shared by all versions and never touched. PengVIn keeps its own previous build in `versions/`; the launcher only points `current` at it.
- **Trust.** The previous version is trusted again only when its program is still the file that was trusted. Otherwise Play asks.
- **Another version.** Everything the project publishes with a package and a checksum can be chosen, pre-releases included and marked. PengVIn's versions are the commits of the signed history. The checks are the ones of an update.
- **Staying.** Going back, or choosing a version other than the newest, keeps the runtime on it: no update is announced and *Update all* leaves it out. *Get updates again* ends that. The same rule as for mods.
- **Newer means newer.** Somebody on a pre-release is not offered an older final release.
- **After a failed start.** Play offers the previous version while no session with the present one went well (60 seconds, ended normally) since it was installed.
- **Looking for updates.** On click, or once a day when the user agreed. Each host is asked on its own and for at most 30 seconds, so one that does not answer costs only its own result. Nothing is installed by looking.
- **Agreement.** Whoever agreed to a daily check before 0.12 agreed to one request to GitHub. It stays that until they choose *Pierhead, runtimes and mods*. The first run asks for all three at once.
- **Update all.** Runtimes, then mods, then Pierhead, which restarts. What needs an answer first (a moved project, system packages, a mod that brings something new) is left in the list with the reason. One failure does not stop the rest; Cancel does. Never during a session.

## Tasks

1. `runtime_install`: `place` keeps the previous version, `swap` goes back, `kept` says what is there, `remove_kept`; engine `go_back`, trust rule.
2. `runtime_versions`: published versions of GitHub, Gitea and Radicle; the document with found versions and pins; `install_runtime` with a chosen version.
3. PengVIn: a chosen commit of the signed history, the kept build.
4. Play: `previous` in the failed state, **Go back and retry**.
5. Runtimes page: versions dialog, stay and follow, what is new.
6. `updates` back end: the wider agreement, checks side by side.
7. Updates page: one list, **Update all**, the count in the rail; first run; Settings.
8. Docs, changelog, demo states for the layout check, a look at the real window.

## Review focus

- Power loss or an error between setting the old package aside and placing the new one: the old one is put back, or the next update repairs it.
- A previous version whose files were changed on disk: Play asks, nothing is trusted silently.
- The version that is chosen is the one kept: swapped, not downloaded.
- A runtime updated or changed by hand after a check: the remembered result no longer applies.
- A host that times out, is blocked or answers nonsense: the others are still listed, and what was known stays.
