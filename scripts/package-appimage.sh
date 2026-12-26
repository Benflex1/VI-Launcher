#!/usr/bin/env bash
# Builds the AppImage release artifact and writes a SHA-256 checksum next to it.
# Requires npm dependencies installed and the toolchain already present.
#
# Usage: scripts/package-appimage.sh [output-dir]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-$ROOT/release-artifacts}"
VERSION="$(node -p "require('$ROOT/package.json').version")"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"

cd "$ROOT"
export XDG_CACHE_HOME="$ROOT/src-tauri/target/appimage-tools"
scripts/appimage-tools.sh fetch "$XDG_CACHE_HOME/tauri"
LDAI_RUNTIME_FILE="$XDG_CACHE_HOME/tauri/runtime-x86_64" npm run tauri build -- --bundles appimage
scripts/appimage-tools.sh check "$XDG_CACHE_HOME/tauri"
BUILT="$ROOT/src-tauri/target/release/bundle/appimage/Pierhead_${VERSION}_amd64.AppImage"
TARGET="$OUT/pierhead-${VERSION}-x86_64.AppImage"
cp "$BUILT" "$TARGET"
(
  cd "$OUT"
  sha256sum "$(basename "$TARGET")" > "$(basename "$TARGET").sha256"
)
echo "$TARGET"
cat "$TARGET.sha256"
