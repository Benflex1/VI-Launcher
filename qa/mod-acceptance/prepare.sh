#!/usr/bin/env bash
# Builds the disposable tree for the CNF v1.2.4-amd mod acceptance session.
# Usage: VI_ACCEPT=<empty dir> prepare.sh
#
# Reads the lawful runtime from VI_ACCEPT_SOURCE (default: $HOME/Games) and
# never writes there. Everything it creates is below VI_ACCEPT:
#   home/Games/...   installation P, the isolated launcher's ~/Games
#   second/...       installation S, a second copy outside ~/Games
#   plugin/vi-test-plugin/vi-test-plugin.dll   built fresh from real-plugin.c
# Copies are btrfs reflinks (cp --reflink=always fails rather than copying in
# full). No save is copied: data-v124 starts empty in both installations.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
: "${VI_ACCEPT:?set VI_ACCEPT to an empty directory for this session}"
src="$(realpath -e -- "${VI_ACCEPT_SOURCE:-$HOME/Games}")"
accept="$(realpath -m -- "$VI_ACCEPT")"
[[ "$accept" != "$src"* && "$src" != "$accept"* ]] || { echo "VI_ACCEPT overlaps the source" >&2; exit 1; }
if [[ -e "$accept" && -n "$(ls -A "$accept")" ]]; then
    echo "$accept is not empty" >&2; exit 1
fi

wrapper_sha=a592fc2700797efbcae4952aa82939029ce8394feff61593e585883d89acd91f
larp_sha=57f74952e7c90f97dff19777ba7f798608616a9b52e315d65ded6b84932bd03e
modded_sha="$(sed -n 's/^    "\([0-9a-f]\{64\}\)";$/\1/p' "$repo/src-tauri/src/mod_contract.rs" | head -1)"
run="$src/cnf-eval/runtime"
echo "$wrapper_sha  $run/launch-cnf-v124.sh" | sha256sum -c --quiet
echo "$larp_sha  $run/app-cnf-v124/larp-v124.exe" | sha256sum -c --quiet
echo "$modded_sha  $here/launch-cnf-v124-modded.sh" | sha256sum -c --quiet

copy() { # copy <relative path> <installation root>
    mkdir -p "$2/$(dirname "$1")"
    cp -a --reflink=always -- "$src/$1" "$2/$1"
}

install_tree() { # install_tree <installation root>
    local root="$1" base="$1/cnf-eval/runtime"
    for item in GTA6-Build victory-amd/fidelityfx victory-xmem-runtime-97c995c/app \
                victory-xmem-build-97c995c/deps/mesa-inst; do
        copy "$item" "$root"
    done
    for item in launch-cnf-v124.sh app-cnf-v124 cnf-mem-watchdog.sh cnf-telemetry.py; do
        copy "cnf-eval/runtime/$item" "$root"
    done
    # A Wine prefix and shader caches spare a slow first start; saves are not copied.
    for item in prefix-cachyos cache-v124 mesa-cache-v124 vkd3d-cache-v124; do
        [[ -e "$run/state/$item" ]] && copy "cnf-eval/runtime/state/$item" "$root"
    done
    mkdir -p "$base/home/proton" "$base/home/state" "$base/state/data-v124" "$base/state/logs"
    install -m 0755 "$here/launch-cnf-v124-modded.sh" "$base/launch-cnf-v124-modded.sh"
    echo "$modded_sha  $base/launch-cnf-v124-modded.sh" | sha256sum -c --quiet
}

mkdir -p "$accept"/{home/Games,second,config,data,cache,state,logs,evidence,plugin/vi-test-plugin}
install_tree "$accept/home/Games"
install_tree "$accept/second"

x86_64-w64-mingw32-gcc -shared -O2 -s -nostdlib -Wl,--entry,DllMain \
    -o "$accept/plugin/vi-test-plugin/vi-test-plugin.dll" "$repo/qa/mod-e2e/real-plugin.c" -lkernel32
sha256sum "$accept/plugin/vi-test-plugin/vi-test-plugin.dll" > "$accept/evidence/plugin.sha256"
echo "Prepared $accept (modded wrapper $modded_sha)."
