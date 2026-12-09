#!/usr/bin/env bash
# Builds a deterministic source tarball for a release from the committed tree.
# The Arch distribution metadata (packaging/arch) and local QA fixtures are
# excluded, so the PKGBUILD checksum does not depend on itself and no
# development fixtures are redistributed. The git-archive commit/time metadata
# is normalized so packaging-only commits do not change the tarball.
#
# Usage: scripts/make-release-tarball.sh [output-dir]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-$ROOT/release-artifacts}"
VERSION="$(node -p "require('$ROOT/package.json').version")"
ARCH_VERSION="${VERSION//-/_}"
NAME="vi-launcher-$ARCH_VERSION"

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
TAR="$OUT/$NAME.tar"
git -C "$ROOT" archive --format=tar --prefix="$NAME/" HEAD -- \
  . ':(exclude)packaging/arch' ':(exclude)qa' \
  | python3 "$ROOT/scripts/normalize-git-archive.py" > "$TAR"
gzip -9n -c "$TAR" > "$OUT/$NAME.tar.gz"
rm -f "$TAR"
(
  cd "$OUT"
  sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256"
)
echo "$OUT/$NAME.tar.gz"
cat "$OUT/$NAME.tar.gz.sha256"
