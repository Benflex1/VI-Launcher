# VI Launcher v0.9.4

**Release:** 2026-12-21, a regular Linux release on top of
[v0.9.3](RELEASE-NOTES-v0.9.3.md). Tagged `v0.9.4` on `master`
(`efc9bc6`). The published artifacts are the exact bytes built, attested and
retained by release workflow run
[`50901955420`](https://github.com/Benflex1/VI-Launcher/actions/runs/50901955420).

v0.9.4 makes the launcher harder to break: it starts without the tray
library, keeps supervising CNF's named scopes, finds a running game again
after a launcher crash, and says when the game could not be kept offline.

## Highlights

- **Starts without `libayatana-appindicator`.** The Arch package, and every
  other build, used to exit at start without it
  ([#16](https://github.com/Benflex1/VI-Launcher/issues/16)). The launcher now
  runs without a tray icon, Minimize minimizes the window, and Diagnostics
  lists the tray as missing with the library to install.
- **Named scopes are supervised.** Wrappers that run the game in their own
  named systemd scope, such as the CNF launchers' `cnf-<id>-….scope`, now get
  the memory watchdog, memory figures and a Stop that ends the scope. The
  scope memory warning follows the scope's own limit.
- **A launcher restart finds the running session.** If the launcher closes or
  crashes during a session, it finds the session on its next start, shows it
  on Play with a working Stop and refuses a second launch. A session that
  ended meanwhile is recorded as **Ended**. Only a process the launcher
  started in this boot, matched by process ID and start time, is taken over.
- **Play says when the game keeps network access.** When Network access is
  blocked but the game still starts with network (umu-launcher's first
  download, no bubblewrap, or no network namespace), Play says so and why.
- **VODKA updates without AMD FSR.** A failed or mismatched FSR download no
  longer fails the whole install or update; the Runtimes card says FSR is
  missing and the next Update tries again.
- **Native Linux runtimes.** A descriptor with `"platform": "native-linux"`
  starts a Linux game binary without Proton, and may declare `.so` mods.

The full list is in the [changelog](../CHANGELOG.md#094---2026-12-21).

## Upgrading

No data migration: v0.9.3 data (dataset 5) is used as is. The launcher adds
`active-session.json` beside `sessions.json` while a session runs. Installed
runtimes get their regenerated wrapper on the first start.

## Acceptance

The automated suite (`npm run check`: 119 Vitest and 450 Rust tests, Clippy,
formatting and the synthetic smoke test) passes in CI. The tray fix was
checked under Xvfb with the library removed: v0.9.3 exits with code 101 and
this build keeps running. Session recovery was tested with a stand-in game
process after a simulated launcher crash. No game session was played for this
release, and the end-to-end session of the testing guide was not run.

## Release checks

- Release workflow run `50901955420` (tag `v0.9.4`, commit `efc9bc6`,
  `release.yml`) passed `npm run check`, the dependency audits and the tag
  check, built the AppImage, Arch package and source tarball, and verified
  `SHA256SUMS` and `gh attestation verify` for all three downloaded
  artifacts. The source tarball matches the pinned Arch checksum.
- A manual run of the same workflow on the same commit
  (`50897792262`) passed too.
- The owner re-ran `sha256sum --check --strict SHA256SUMS` and
  `gh attestation verify` on the downloaded artifacts before publishing; each
  matched an attestation from `release.yml@refs/tags/v0.9.4`.
- The digests GitHub records for the published assets match the published
  `SHA256SUMS`.

## Known limitations

- After a launcher crash, the wrapper usually ends soon by SIGPIPE, because
  the game's output reaches the launcher through pipes; a session that was
  found again has no live numbers, log or memory watchdog.
- A real source build of VODKA and LarpCity (roadmap F03) has not been run
  end to end.

See [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md). Linux x86_64 only.
