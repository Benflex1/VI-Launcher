# Setup Does the Work (X10) Implementation Plan

**Goal:** Installing a runtime also gets what the runtime needs to start. The user confirms once and does nothing by hand.

**Architecture:** A new module (`needs.rs`) knows what each kind of runtime needs, finds what is there and downloads what can live in the user's folder: fixed versions with a SHA-256 in the code, into `tools` in the launcher's data folder. A second one (`packages.rs`) turns missing system programs into the distribution's own command and runs it through `pkexec`. The Runtimes page and first-run setup show both in the question they already ask. Play offers **Set up** when something is missing for the selected runtime.

**Tech stack:** Rust (`tar`, `flate2`, `curl`), React.

**Spec:** `ROADMAP.md` X10, `docs/V1-PRODUCT-SPEC.md` sections 3 and 5.

## Constraints

- A download is a fixed version from its publisher with a digest compiled into the launcher. The runtime list cannot change either.
- What is already installed is used. Nothing outside the launcher's data folder is changed, except by the distribution's package manager.
- The command that runs as administrator comes from a table in the code, is shown word for word before, and needs the system's own password prompt. The page sends back the command it showed; another one is refused.
- No new question: the trust question names what comes with the install.
- A runtime that works today must not ask for anything new on Play.

## What each runtime needs

| Need | Proton runtimes | PengVIn | Where it comes from |
| --- | --- | --- | --- |
| `umu-run` | yes | no | umu-launcher zipapp |
| Proton | one its script accepts | no | GE-Proton |
| `cabextract` | until its first setup is done | no | the one inside GE-Proton, or the package |
| Python 3 | for the zipapp | no | package |
| bubblewrap | to block the game's network (optional) | yes | package |
| Rust | no | to build | rustup, in the launcher's folder |
| C compiler, Git, glslang | no | to build | packages |

Ubuntu since 23.10 lets only programs with an AppArmor profile make containers. A fresh Ubuntu 24.04 in a virtual machine showed that the downloaded umu then cannot start its container. There, bubblewrap is needed and not optional, and so is Ubuntu's own profile for it, which 24.04 ships but does not turn on.

A Proton counts when the runtime's own script would take it. GE-Proton 11-1 to 11-15 and proton-cachyos 11.0 before 20 November 2026 crash on AMD cards (LarpCity's scripts skip them), so they do not count there. The launcher's own is only handed over when no other counts, or when the user chose one in Settings.

## Tasks

- [x] `packages.rs`: family from `os-release`, command, `pkexec`, messages. Names checked in containers of the five supported families.
- [x] `needs.rs`: `missing`, `fetch`, `proton_for`; `Tools` finds programs in the launcher's folder last.
- [x] Install, update and build use them; downloads can be cancelled.
- [x] Wrapper and session: `VI_PROTON`.
- [x] PengVIn: Rust from the launcher's folder when rustup is missing; packages through the same question.
- [x] Pages: the question, **Set up** on Play, Proton in Settings.
- [x] Real run in a sandbox with an empty home folder and no tools: LarpCity's own setup with the downloaded umu and Proton. No game.
- [x] Docs, changelog.

## Review focus

- The password prompt is closed, or there is no prompt at all: nothing half done, the command is shown for the terminal.
- The download stops half way or has the wrong digest: the next try continues or starts over, never uses it.
- A system that takes no packages (SteamOS, Bazzite, NixOS): say what is missing, offer no button that cannot work.
- A second launcher version with a newer pin: the old folder goes only after the new one works.
- Delete of the last runtime that needs them also deletes the tools.
