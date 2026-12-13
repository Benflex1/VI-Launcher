# Working in this repository

Instructions for coding agents (Claude, Codex, Command Code, Cursor, Copilot and
similar tools) working on VI Launcher. Read this before your first commit.

## Commit messages

- **Never add an AI co-author or generator trailer.** No
  `Co-authored-by: CommandCodeBot <noreply@commandcode.ai>`, no equivalent line
  for any other assistant. Commits are attributed to the repository owner only.
- `scripts/check-commit-messages.sh` enforces this in CI and
  `.githooks/commit-msg` enforces it locally. Enable the hook once per clone:

  ```bash
  git config core.hooksPath .githooks
  ```

- Use an imperative subject line and explain the user-facing change and the
  verification you ran in the body.

## Branch and release handling

- Do not force-push, rewrite published history, amend merged commits, merge pull
  requests, tag releases or publish artifacts without explicit owner approval.
- Routine implementation decisions, ordinary fixes and version changes on a
  development branch need no separate approval. Ask first only when a change
  alters product scope, risks existing user data or weakens a security
  boundary.
- Work on a feature branch and open a pull request. Do not push directly to
  `master`.
- Force-pushing a review branch is fine when the owner asks for it, and only
  with `--force-with-lease`.

## Before you finish

- Run `npm run check`, which covers version consistency, the frontend build and
  Vitest suite, `cargo fmt --check`, Clippy with warnings denied, the Rust tests
  and the synthetic runtime smoke test.
- Keep runtime binaries, game files, shader caches and unlicensed assets out of
  the tree, and never commit real user data or paths.
- Add focused tests for meaningful changes and delete tests that only cover
  removed code. Keep coverage of save safety, code consent, archive extraction
  and sandbox isolation.
- Manual acceptance is one short end-to-end session using the launcher as a
  normal user ([docs/TESTING-GUIDE.md](docs/TESTING-GUIDE.md)). Do not add
  evidence harnesses or per-case acceptance records.
- Update documentation when behaviour, installation or limitations change; see
  [CONTRIBUTING.md](CONTRIBUTING.md).
