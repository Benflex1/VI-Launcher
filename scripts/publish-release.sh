#!/usr/bin/env bash
# Publishes the files that the release workflow built for a tag. It downloads
# them, checks who built them from what, signs their list and creates the GitHub
# release. Without --publish it stops before the signature.
#
# Run it on the tagged commit. Needs gh, signed in, and the private key.
# Usage: scripts/publish-release.sh <private key> [--publish]
set -euo pipefail
cd "$(dirname "$0")/.."
KEY="${1:?private key}"
VERSION="$(node -p "require('./package.json').version")"
TAG="v$VERSION"
REPO=Benflex1/VI-Launcher
WORKFLOW=release.yml

fail() { echo "$*" >&2; exit 1; }
[ "$(git rev-parse HEAD)" = "$(git rev-parse --verify --quiet "$TAG^{commit}")" ] || fail "Check out $TAG first."
[ -z "$(git status --porcelain --untracked-files=no)" ] || fail "There are uncommitted changes."
COMMIT="$(git rev-parse HEAD)"
[ "$(gh api "repos/$REPO/commits/$TAG" --jq .sha)" = "$COMMIT" ] || fail "$TAG on GitHub is another commit."

RUN="$(gh run list --repo "$REPO" --workflow "$WORKFLOW" --branch "$TAG" --event push --commit "$COMMIT" --limit 1 --json databaseId --jq '.[0].databaseId // empty')"
[ -n "$RUN" ] || fail "The release workflow has no run for $TAG."
gh run watch "$RUN" --repo "$REPO" --exit-status >/dev/null || fail "Run $RUN did not succeed: https://github.com/$REPO/actions/runs/$RUN"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
FILES="$WORK/files"
mkdir "$FILES"
gh run download "$RUN" --repo "$REPO" --pattern "pierhead-$VERSION-*" --dir "$WORK/artifacts"
find "$WORK/artifacts" -type f ! -name '*.sha256' -exec mv -n -t "$FILES" {} +
cd "$FILES"
sha256sum --check --strict SHA256SUMS
# The list names every file, and nothing else is there.
diff <(cut -c 67- SHA256SUMS | sort) <(find . -type f ! -name SHA256SUMS -printf '%P\n' | sort)
for file in pierhead[-_]*; do
  gh attestation verify "$file" --repo "$REPO" --source-ref "refs/tags/$TAG" --source-digest "$COMMIT" \
    --signer-workflow "$REPO/.github/workflows/$WORKFLOW" >/dev/null || fail "$file was not built by run $RUN from $TAG."
  echo "$file: built by $WORKFLOW from $TAG"
done
cd "$OLDPWD"
PINNED="$(sed -n "s/^sha256sums=('\(.*\)')$/\1/p" packaging/arch/PKGBUILD)"
grep -q "^$PINNED  pierhead-.*\.tar\.gz$" "$FILES/SHA256SUMS" || fail "The PKGBUILD has another checksum than the source tarball."
{
  scripts/release-body.mjs "$VERSION"
  echo
  echo "Built from ${COMMIT:0:7} by [run $RUN](https://github.com/$REPO/actions/runs/$RUN) of the release workflow."
} >"$WORK/body.md"

if [ "${2:-}" != --publish ]; then
  echo "Everything is as it should be. Nothing was published; run it with --publish to do that."
  exit
fi
scripts/sign-release.sh "$FILES" "$KEY"
case "$VERSION" in *-*) channel=--prerelease ;; *) channel=--latest ;; esac
gh release create "$TAG" --repo "$REPO" --verify-tag "$channel" --title "Pierhead $TAG" --notes-file "$WORK/body.md" "$FILES"/*
# What people get is what was signed.
gh release download "$TAG" --repo "$REPO" --dir "$WORK/again"
diff --recursive "$FILES" "$WORK/again"
echo "Published: https://github.com/$REPO/releases/tag/$TAG"
