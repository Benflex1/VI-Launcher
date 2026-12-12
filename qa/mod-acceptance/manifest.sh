#!/usr/bin/env bash
# Read-only SHA-256 manifest of production launcher data and the real CNF save
# profiles. Taken before and after the session; the two must be identical.
# Usage: manifest.sh > before.sha
set -euo pipefail
games="$(realpath -e -- "${VI_ACCEPT_SOURCE:-$HOME/Games}")"
{
    for dir in "${XDG_DATA_HOME:-$HOME/.local/share}/vi-launcher" "${XDG_CONFIG_HOME:-$HOME/.config}/vi-launcher"; do
        [[ -d "$dir" ]] && find "$dir" -type f -print0
    done
    find "$games/cnf-eval/runtime/state" -maxdepth 1 -name 'data*' -print0 \
        | xargs -0 -I{} find {} -type f -print0
    find "$games/cnf-eval/runtime/launch-cnf-v124.sh" "$games/cnf-eval/runtime/app-cnf-v124/larp-v124.exe" -print0
} | sort -z | xargs -0 -r sha256sum
