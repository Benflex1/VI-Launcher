# Install From the Catalogue (B02–B04, back end) Implementation Plan

**Goal:** One call installs a mod from the signed list together with what it needs, and only mods that fit the selected runtime are listed.

**Architecture:** `mods/package.rs` turns a downloaded file into an ordinary mod package: the files the entry names, where it wants them, with a `vi-mod.json` made from the entry. From there everything is the path a mod from disk takes: scan, library, profile, consent, plan, deployment. `mods/offer.rs` works out what an install does before anything is downloaded, and does it.

**Spec:** `ROADMAP.md` B02, B03, B04; `docs/V1-PRODUCT-SPEC.md` sections 5 and 10; [the mod catalogue](../../MOD-CATALOGUE.md).

## Global constraints

- Pressing Install is the consent, so the page shows an **offer** first: every mod it downloads, with publisher, licence, version and size, and every mod it turns off. The install carries the offer's identity and is refused when anything in it has changed.
- Every file is checked against the SHA-256 in the signed list before it is opened.
- No check of today's import is skipped: protected names, scripts, 32-bit or disguised programs and nested libraries are refused.
- Mods from disk keep today's rule (spec section 10).
- Nothing changes while the game runs, and a failed install leaves the profile as it was.

## What fits

Today's deployment is one read-only mods folder. 209 of the mods on 25 December 2026 only need that, more than half of them together with ViceHook or another loader that lies in the mods folder itself. The others put files next to the game's program, nearly all for VISE. That needs new modded wrappers and a session with the real game, so it is a step of its own; until then those mods are not listed.

A mod is listed for a runtime when its newest version and everything it needs

- only puts files in `{mods}/` or `{exe}/mods/`, which is the same folder;
- has no plugin type the runtime does not load;
- is not marked as broken on that runtime.

## Decisions

- **Patterns** work as in aVIary: upper and lower case are the same, `*` stays inside one folder, `**` takes everything below, a rule that finds nothing is an error, and scripts are skipped by patterns. Patterns of other kinds, unused today, are not offered.
- **Dependencies** come first. One that is installed and new enough stays as it is, and is turned on when it was off; one that is too old is updated.
- **Conflicts** the authors declare: the installed mod is turned off, which the offer says. When something else needs it, there is no offer, but the reason.
- **Hotkeys** two mods share are named in the offer and stop nothing.
- **The same file** in two mods is no conflict any more.
- **Where a version came from** is kept in its library record as the digest of the downloaded file. So a version that is already in the library is not downloaded again, and updates (B05) know what they may replace.
- The download runs without the operation lease, so Play and the library work meanwhile; the offer is worked out again under the lease before the profile changes.

## Tasks

- [x] `package.rs`: patterns, placing, assembling; tests for each rule above.
- [x] `catalogue.rs`: readable patterns only, version comparison, a mod with everything it needs.
- [x] `library.rs`: `Source.asset` and `import_package`; script mods that need a loader.
- [x] `service.rs`: the part of `install` that puts a version into a profile becomes `enrol`, used by both ways.
- [x] `offer.rs`: fit, offer, download, install; tests with generated archives and no network.
- [x] `commands.rs` and `mods.ts`: `mods_offer`, `mods_accept_offer`; the list only holds what fits.
- [x] A real check: a sample of the published mods into an empty data folder with the reviewed contract, up to a verified deployment.
- [x] Documentation and checks.

## Review focus

- An archive in which two rules, or two spellings, end at the same place.
- A mod that needs something that needs it back.
- The profile changes while the download runs.
- An installed mod with the same ID that did not come from the list.
- A cancelled or failed download.

## What the real check found

The first run installed 136 of 160 published mods. Two things were changed for the others; now it is 159.

- 16 archives were packed by Windows programs that write `\` between folders. They were refused from disk as well. ZIPs with mods are now read with `\` as `/`, before every check.
- 8 mods load a second plugin from a folder of their own. That is allowed when the signed entry puts it there, and not for mods from disk, where nobody has said so.

The remaining one only has a plugin in a folder and nothing that would load it.
