#!/usr/bin/env bash
# Validates that a release candidate is built from the expected version and,
# on tag builds, from the matching tag. It never publishes anything.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="$(node -p "require('./package.json').version")"
CARGO_VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' src-tauri/Cargo.toml | head -n1)"
TAURI_VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"

if [ -z "$VERSION" ] || [ "$VERSION" = "0.0.0" ]; then
  echo "Refusing a release build without a real package version." >&2
  exit 1
fi
if [ "$VERSION" != "$CARGO_VERSION" ]; then
  echo "package.json ($VERSION) and src-tauri/Cargo.toml ($CARGO_VERSION) disagree." >&2
  exit 1
fi
# Tauri names the built binary and AppImage from tauri.conf.json while the
# packaging scripts build paths from package.json; a drift there surfaces as
# an opaque "cannot stat" later instead of a version error here.
if [ "$VERSION" != "$TAURI_VERSION" ]; then
  echo "package.json ($VERSION) and src-tauri/tauri.conf.json ($TAURI_VERSION) disagree." >&2
  exit 1
fi

ARCH_VERSION="${VERSION//-/_}"
PKGVER="$(sed -n 's/^pkgver=//p' packaging/arch/PKGBUILD | head -n1)"
if [ "$PKGVER" != "$ARCH_VERSION" ]; then
  echo "packaging/arch/PKGBUILD pkgver ($PKGVER) does not match $ARCH_VERSION." >&2
  exit 1
fi
SRCINFO_PKGVER="$(sed -n 's/^\tpkgver = //p' packaging/arch/.SRCINFO | head -n1)"
if [ "$SRCINFO_PKGVER" != "$ARCH_VERSION" ]; then
  echo "packaging/arch/.SRCINFO pkgver ($SRCINFO_PKGVER) does not match $ARCH_VERSION." >&2
  exit 1
fi

if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
  echo "Refusing a release build with uncommitted tracked files." >&2
  exit 1
fi

case "$VERSION" in
  *-alpha*|*-beta*|*-rc*) CHANNEL="pre-release" ;;
  *) CHANNEL="stable" ;;
esac

if [ "${GITHUB_REF_TYPE:-}" = "tag" ]; then
  EXPECTED="v$VERSION"
  if [ "${GITHUB_REF_NAME:-}" != "$EXPECTED" ]; then
    echo "Tag ${GITHUB_REF_NAME:-<unset>} does not match version $EXPECTED." >&2
    exit 1
  fi
  # The changelog and the notes belong to the release, not after it.
  scripts/release-body.mjs "$VERSION" >/dev/null
  echo "Tag $GITHUB_REF_NAME matches version $VERSION ($CHANNEL)."
else
  echo "Candidate build for $VERSION ($CHANNEL). This workflow does not publish artifacts."
fi
