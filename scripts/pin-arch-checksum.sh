#!/usr/bin/env bash
# Pins the Arch source tarball checksum into packaging/arch/PKGBUILD and
# regenerates .SRCINFO. The tarball is built from HEAD and excludes
# packaging/arch, so pinning the checksum does not change the tarball.
#
# Run this only from a clean checkout of the commit that will be tagged, after
# scripts/make-release-tarball.sh is committed:
#
#   scripts/pin-arch-checksum.sh
#   git add packaging/arch/PKGBUILD packaging/arch/.SRCINFO
#   git commit -m "Pin Arch source checksum"
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="$(node -p "require('$ROOT/package.json').version")"
ARCH_VERSION="${VERSION//-/_}"
NAME="vi-launcher-$ARCH_VERSION"

if [ -n "$(git -C "$ROOT" status --porcelain --untracked-files=no)" ]; then
  echo "Refusing to pin a checksum with uncommitted tracked changes." >&2
  echo "Commit the release tree first; packaging/arch is excluded from the tarball." >&2
  exit 1
fi

"$ROOT/scripts/make-release-tarball.sh" "$ROOT/release-artifacts" >/dev/null
SUM="$(sha256sum "$ROOT/release-artifacts/$NAME.tar.gz" | cut -d' ' -f1)"

cd "$ROOT/packaging/arch"
python3 - "$SUM" <<'PY'
import re, sys
from pathlib import Path
checksum = sys.argv[1]
path = Path('PKGBUILD')
text = path.read_text()
text, count = re.subn(r"^sha256sums=\(.*\)$", f"sha256sums=('{checksum}')", text, flags=re.M)
if count != 1:
    raise SystemExit('expected exactly one sha256sums line')
path.write_text(text)
PY
makepkg --printsrcinfo > .SRCINFO
echo "Pinned $NAME.tar.gz"
echo "sha256 $SUM"
