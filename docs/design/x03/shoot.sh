#!/usr/bin/env bash
# Draws both directions: docs/design/x03/shoot.sh <folder for the pictures>
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); out=${1:?folder}; mkdir -p "$out"
shot() { # name file page size
    "${CHROMIUM:-chromium}" --headless --disable-gpu --hide-scrollbars --allow-file-access-from-files --virtual-time-budget=2000 \
        --window-size="$4" --screenshot="$out/$1.png" "file://$here/$2.html?page=$3" 2>/dev/null
    magick "$out/$1.png" -quality 88 "$out/$1.webp" && rm "$out/$1.png"
}
for p in play preparing runtimes mods; do shot "dusk-$p" dusk "$p" 1360,900; shot "facade-$p" facade "$p" 1360,900; done
shot dusk-mod dusk mod 1360,900
for p in play runtimes mods; do shot "dusk-small-$p" dusk "$p" 740,580; shot "facade-small-$p" facade "$p" 740,580; done
