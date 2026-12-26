#!/usr/bin/env bash
# Downloads what Tauri makes an AppImage with, in fixed versions with known
# checksums, to where Tauri looks for it before it downloads by itself. The
# runtime is the first program that every AppImage starts on a user's computer.
#
# Usage:
#   scripts/appimage-tools.sh fetch <folder>   # Tauri's cache folder
#   scripts/appimage-tools.sh check <folder>   # nothing else was added since
set -euo pipefail
MODE="${1:?fetch or check}"
FOLDER="${2:?folder}"

# Checksum, place in the folder, address. A Tauri that wants another version
# puts it beside these, and the check after the build says so.
TOOLS="
f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f AppRun-x86_64 https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-x86_64
36a2d7e274d12e1050d0e9ecfe11d339ed54720b2bec464c286d53f8b07f5c62 linuxdeploy-07333c6-x86_64/linuxdeploy-07333c6-x86_64.AppImage https://github.com/tauri-apps/binary-releases/releases/download/linuxdeploy-07333c6/linuxdeploy-x86_64.AppImage
992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3 linuxdeploy-plugin-appimage-x86_64/linuxdeploy-plugin-appimage.AppImage https://github.com/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/1-alpha-20250213-1/linuxdeploy-plugin-appimage-x86_64.AppImage
2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d runtime-x86_64 https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
"
sums() { awk 'NF { print $1 "  " $2 }' <<<"$TOOLS"; }

case "$MODE" in
  fetch)
    mkdir -p "$FOLDER"
    while read -r sum place address; do
      [ -n "$sum" ] || continue
      file="$FOLDER/$place"
      if ! echo "$sum  $file" | sha256sum --check --status 2>/dev/null; then
        mkdir -p "$(dirname "$file")"
        curl --fail --silent --show-error --location --proto '=https' --retry 3 --output "$file" "$address"
      fi
    done <<<"$TOOLS"
    (cd "$FOLDER" && sums | sha256sum --check --strict --quiet)
    (cd "$FOLDER" && sums | cut -c 67- | tr '\n' '\0' | xargs -0 chmod 755)
    ;;
  check)
    (cd "$FOLDER" && sums | sha256sum --check --strict --quiet)
    # Everything in the folder has to be in the list.
    if ! diff <(cd "$FOLDER" && find . -type f -printf '%P\n' | sort) <(sums | cut -c 67- | sort); then
      echo "Tauri used AppImage tools that scripts/appimage-tools.sh does not name." >&2
      exit 1
    fi
    ;;
  *) echo "Usage: $0 fetch|check <folder>" >&2; exit 2 ;;
esac
