#!/usr/bin/env bash
# Records the state of both disposable installations after an acceptance case.
# Usage: VI_ACCEPT=<prepared dir> evidence.sh <case label>
# Writes VI_ACCEPT/evidence/<label>/: loader and plugin lines, the modded state
# tree, hashes of each installation's vanilla state and the launcher log tail.
set -euo pipefail
: "${VI_ACCEPT:?set VI_ACCEPT to the prepared directory}"
accept="$(realpath -e -- "$VI_ACCEPT")"; label="$1"
out="$accept/evidence/$label"; mkdir -p "$out"
mod_state="$accept/data/vi-launcher/mod-state"
{
    echo "# plugin lines (expected only below mod-state, only after modded Play)"
    find "$accept" -name vi-test-plugin.log -print -exec cat {} \; 2>/dev/null
    echo "# loader lines in larp logs"
    grep -rHa -e 'vi-test-plugin' -e 'Mod .* loaded' \
        "$accept/home/Games/cnf-eval/runtime/state/logs" "$accept/second/cnf-eval/runtime/state/logs" \
        "$mod_state" 2>/dev/null | grep -v 'vi-test-plugin.log:' || true
} > "$out/lines.txt"
[[ -d "$mod_state" ]] && find "$mod_state" -maxdepth 3 | sort > "$out/mod-state.txt"
for inst in home/Games second; do
    name="${inst//\//-}"
    ( cd "$accept/$inst/cnf-eval/runtime" && find state/data-v124 home -type f -print0 \
        | sort -z | xargs -0 -r sha256sum ) > "$out/vanilla-$name.sha"
    ( cd "$accept/$inst" && sha256sum cnf-eval/runtime/launch-cnf-v124.sh \
        cnf-eval/runtime/launch-cnf-v124-modded.sh cnf-eval/runtime/app-cnf-v124/larp-v124.exe ) \
        > "$out/pins-$name.sha"
done
tail -n 200 "$accept"/logs/*.log > "$out/launcher-log-tail.txt" 2>/dev/null || true
echo "Evidence in $out"
