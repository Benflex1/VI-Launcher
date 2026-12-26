#!/usr/bin/env bash
# Pins the Arch source tarball checksum into packaging/arch/PKGBUILD and
# regenerates .SRCINFO. The tarball is built from HEAD and excludes
# packaging/arch, so pinning the checksum does not change the tarball.
#
# Run this only from a clean checkout of the commit that will be tagged:
#
#   scripts/pin-arch-checksum.sh
#   git add packaging/arch/PKGBUILD packaging/arch/.SRCINFO
#   git commit -m "Pin Arch source checksum"
#
# Use `scripts/pin-arch-checksum.sh --check` in CI to verify the committed
# checksum without modifying the tree. A candidate that is not tagged has no
# pinned checksum yet: `--candidate` writes it into the PKGBUILD only.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MODE="${1:-pin}"
VERSION="$(node -p "require('$ROOT/package.json').version")"
ARCH_VERSION="${VERSION//-/_}"
NAME="pierhead-$ARCH_VERSION"

PKGVER="$(sed -n 's/^pkgver=//p' "$ROOT/packaging/arch/PKGBUILD" | head -n1)"
if [ "$PKGVER" != "$ARCH_VERSION" ]; then
  # Otherwise a stale pkgver would get a checksum pinned for the wrong file.
  echo "PKGBUILD pkgver ($PKGVER) does not match package.json ($ARCH_VERSION)." >&2
  exit 1
fi

if [ -n "$(git -C "$ROOT" status --porcelain --untracked-files=no)" ]; then
  echo "Refusing to pin a checksum with uncommitted tracked changes." >&2
  echo "Commit the release tree first; packaging/arch is excluded from the tarball." >&2
  exit 1
fi

"$ROOT/scripts/make-release-tarball.sh" "$ROOT/release-artifacts" >/dev/null
SUM="$(sha256sum "$ROOT/release-artifacts/$NAME.tar.gz" | cut -d' ' -f1)"

if [ "$MODE" = "--check" ]; then
  PINNED="$(sed -n "s/^sha256sums=('\([0-9a-f]\{64\}\)')$/\1/p" "$ROOT/packaging/arch/PKGBUILD")"
  if [ -z "$PINNED" ] || [ "$PINNED" != "$SUM" ]; then
    echo "PKGBUILD checksum does not match $NAME.tar.gz." >&2
    echo "Committed: ${PINNED:-<missing>}" >&2
    echo "Expected:  $SUM" >&2
    exit 1
  fi
  # .SRCINFO is what AUR consumers actually read; keep it honest too.
  SRCINFO_SUM="$(sed -n 's/^\tsha256sums = \([0-9a-f]\{64\}\)$/\1/p' "$ROOT/packaging/arch/.SRCINFO" | head -n1)"
  if [ "$SRCINFO_SUM" != "$SUM" ]; then
    echo ".SRCINFO checksum does not match $NAME.tar.gz." >&2
    echo "Committed: ${SRCINFO_SUM:-<missing>}" >&2
    echo "Expected:  $SUM" >&2
    exit 1
  fi
  echo "Arch checksum matches $NAME.tar.gz"
  echo "sha256 $SUM"
  exit 0
fi

if [ "$MODE" != "pin" ] && [ "$MODE" != "--candidate" ]; then
  echo "Usage: $0 [--check|--candidate]" >&2
  exit 2
fi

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
[ "$MODE" = "--candidate" ] || makepkg --printsrcinfo > .SRCINFO
echo "Pinned $NAME.tar.gz"
echo "sha256 $SUM"
