#!/usr/bin/env bash
# Puts the built launcher and everything that belongs to it where a package has
# it. The Arch, DEB and RPM packages all use this list.
#
# Usage: scripts/install-files.sh <root folder>
set -euo pipefail
cd "$(dirname "$0")/.."
root="${1:?root folder}"

install -Dm755 src-tauri/target/release/pierhead "$root/usr/bin/pierhead"
install -Dm644 packaging/linux/pierhead.desktop -t "$root/usr/share/applications"
install -Dm644 packaging/linux/pierhead.svg -t "$root/usr/share/icons/hicolor/scalable/apps"
install -Dm644 src-tauri/icons/icon.png "$root/usr/share/icons/hicolor/256x256/apps/pierhead.png"
# Scripts and pinned icons made for the old name keep working.
ln -s pierhead "$root/usr/bin/vi-launcher"
install -Dm644 packaging/linux/vi-launcher.desktop -t "$root/usr/share/applications"
install -Dm644 LICENSE THIRD-PARTY-NOTICES.md -t "$root/usr/share/licenses/pierhead"
install -Dm644 licenses/* -t "$root/usr/share/licenses/pierhead/licenses"
