#!/usr/bin/env bash
# Puts the PKGBUILD of the published release into the AUR. Without --push it
# only shows what would change.
#
# Needs an AUR account with the SSH key of this computer.
# Usage: scripts/publish-aur.sh [--push]
set -euo pipefail
cd "$(dirname "$0")/../packaging/arch"
field() { sed -n "s/^\t$1 = //p" .SRCINFO | head -n 1; }

VERSION="$(field pkgver)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
curl --fail --silent --show-error --location --proto '=https' --output "$WORK/source" "$(field source)"
# What people build has to be what was released.
echo "$(field sha256sums)  $WORK/source" | sha256sum --check

git -c init.defaultBranch=master clone --quiet ssh://aur@aur.archlinux.org/pierhead.git "$WORK/aur"
cp PKGBUILD .SRCINFO "$WORK/aur/"
git -C "$WORK/aur" add PKGBUILD .SRCINFO
if git -C "$WORK/aur" diff --cached --quiet; then
  echo "The AUR has $VERSION already."
  exit
fi
git -C "$WORK/aur" --no-pager diff --cached
if [ "${1:-}" != --push ]; then
  echo "Nothing was published. Run it with --push to publish $VERSION."
  exit
fi
git -C "$WORK/aur" -c user.name="$(git config user.name)" -c user.email="$(git config user.email)" \
  commit --quiet --message "Update to $VERSION"
git -C "$WORK/aur" push --quiet origin HEAD:master
echo "https://aur.archlinux.org/packages/pierhead has $VERSION."
