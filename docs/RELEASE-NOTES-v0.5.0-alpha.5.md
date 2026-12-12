# VI Launcher v0.5.0-alpha.5

**Status:** release candidate, not published. Publication requires owner
approval after the acceptance below.

This is a security maintenance release on top of `v0.5.0-alpha.4`. It fixes
two defects found during the v0.7 runtime lifecycle owner acceptance. It has no
data migration and adds no features. The launcher is still **import-first**:
managed runtime installation, mod management and launcher self-update are not
included.

## Security fixes

- **A launch starts only the installation the launcher verified.** Launch
  wrappers run as a copy in the launcher's data folder. A wrapper that names a
  fixed folder, as the reviewed CNF and Victory wrappers do with
  `$HOME/Games`, therefore started that folder's copy even when the selected
  installation was elsewhere, for example a reviewed layout imported from
  another folder. The launcher verified the executable and backed up the saves
  of one installation, while the wrapper ran another executable and wrote other
  saves.
  - Descriptors declare which installation their wrapper starts:
    `"launchRoot": "environment"` (the folder in the new `VI_INSTALLATION_ROOT`
    variable) or `{"home": "<folder>"}`. The launcher compares folders before
    any wrapper runs.
  - Every registered reviewed runtime declares `{"home": "Games"}`. Each
    declaration was checked against the exact pinned wrapper bytes,
    including recording wrappers and every launch mode; see
    [LAUNCH-ROOT-REVIEW.md](LAUNCH-ROOT-REVIEW.md). A reviewed descriptor
    without a declaration never launches.
  - A user descriptor without `launchRoot` gets a check that its wrapper
    mentions `VI_INSTALLATION_ROOT` or the selected folder. This catches
    configuration mistakes but is not a security guarantee; declare
    `launchRoot` instead.
  - Descriptors can no longer set variables starting with `VI_`.

## Fixed

- **A changed wrapper can be accepted again.** When the wrapper of a user or
  imported runtime changed after its executable was accepted, Play asked for
  the current wrapper to be accepted, but the Runtimes page offered no button.
  It now offers "Accept this build". Reviewed runtimes still never accept a
  changed wrapper.

## Behaviour changes

- A reviewed CNF or Victory layout imported from a folder other than
  `~/Games` is still recognised, but Play is refused with an explanation,
  because its wrapper would start the copy in `~/Games`.
- A user wrapper written against a fixed folder other than its own is
  refused. Write it against `$VI_INSTALLATION_ROOT` and declare
  `"launchRoot": "environment"`.
- Launchers without this release reject a descriptor that contains
  `launchRoot` as an unknown field instead of misreading it.

## Verification performed

- `npm run check` passes: version consistency, the frontend build, 60 Vitest
  tests, `cargo fmt --check`, Clippy `-D warnings`, 245 Rust tests (8
  ignored) and the synthetic smoke test.
- New tests cover:
  - the contract and its parsing, and the reserved prefix;
  - every descriptor file against the launch-root review;
  - the refusal shown before Play;
  - an engine refusal of an undeclared fixed-folder wrapper and of a declared
    folder whose wrapper text names `VI_INSTALLATION_ROOT`;
  - re-acceptance in the runtime view and on the Runtimes page.

## Owner acceptance

Open. To be run on the CI-built AppImage in an environment isolated from
production data and saves:

- [ ] `gh attestation verify` and `SHA256SUMS` on all candidate artifacts.
- [ ] alpha.4 launcher data opens unchanged.
- [ ] Wrong-installation refusal: a reviewed layout imported from another
      folder is refused before anything runs, and nothing starts.
- [ ] Changed-wrapper re-acceptance: a user runtime with a changed wrapper
      offers "Accept this build", and launches after acceptance.
- [ ] Reviewed runtime Play/Stop from `~/Games`.
- [ ] Locks released after Stop; no processes or scopes remain; production
      data and saves unchanged.

## Upgrade notes

- alpha.4 data opens unchanged. The dataset is the same and no migration
  runs, so downgrading to alpha.4 is also supported.
- Descriptors that add `launchRoot` cannot be read by alpha.4 or older.
