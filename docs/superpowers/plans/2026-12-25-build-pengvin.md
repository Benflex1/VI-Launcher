# Install PengVIn from the Runtimes page (N02) — implementation plan

**Goal:** one click on the Runtimes page installs PengVIn, without a Radicle
client, identity or node. The launcher fetches the source over HTTPS, checks
that the maintainer signed it, builds it, and says beforehand what that costs.

**Spec:** N02 in [ROADMAP.md](../../../ROADMAP.md); read against PengVIn 0.3.2
(`install.sh`, `scripts/install-release.sh`, `apps/pengvin/src/install.rs`).
Continues [the use of an existing PengVIn](2026-12-25-use-pengvin.md).

## Decisions

- **Same result as PengVIn's own installer.** The build goes to
  `$XDG_DATA_HOME/PengVIn` through the same script from the verified source
  (`scripts/install-release.sh`), under PengVIn's own `update.lock`. PengVIn's
  launcher, its updates and "use the PengVIn you have" (N01) work unchanged,
  and PengVIn itself keeps the previous version.
- **The project ID decides who may sign.** A Radicle ID is the hash of the
  project's first identity document, and that document names the maintainer's
  key. The runtime list therefore only names the project, as it does for every
  other source; it carries no key and no digest.
- **What is checked:** the identity document against the ID; the Ed25519
  signature over the maintainer's list of refs; that this list belongs to this
  project (the same key signs other projects too); the fetched commit against
  the signed one; and that it follows the installed version, so a server cannot
  hand out an older one.
- **No ready-made builds.** The project publishes none (checked 2026-12-25).
- **Needs before the build starts:** the tools and the free space, named at once
  with the command that installs what is missing. Downloading a Rust toolchain
  or packages for the user is X10.

## Review focus

1. A server answers with another project's correctly signed refs.
2. The maintainer publishes while the source is being fetched.
3. Cancel in the middle of a compile; the installed version keeps working.
4. The disk is full, or a tool is missing: said before minutes of building.
5. The user already has a `pengvin.json` of their own.

## Tasks

- [x] **1.** `radicle.rs`: `signed_branch(tools, project, seeds, scratch, cancel)
  -> Signed`, `fetch(tools, &Signed, repo, cancel)`. Tests with a project
  made and signed in the test.
- [x] **2.** `Source::Radicle` and `Kind::Pengvin` in the runtime list; the
  entry; an entry without a package.
- [x] **3.** `pengvin_build.rs`: needs, build with progress and Cancel.
- [x] **4.** `install_runtime` for it; the card; Update; Delete.
- [x] **5.** A real build through the launcher, documents, `npm run check`, pull
  request.
