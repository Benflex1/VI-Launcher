#!/usr/bin/env bash
# Records and checks the state of both disposable installations after an
# acceptance case. Usage: VI_ACCEPT=<prepared dir> evidence.sh <case label>
#
# Writes VI_ACCEPT/evidence/<NN-label>/ and prints summary.txt, the automated
# part of the verdict:
#   processes  no larp.exe, wineserver or bwrap process and no session scope
#              remain (waits up to 30 s for a session that is ending)
#   lock       the shared CNF session lock is free
#   plugin     plugin output exists only below the modded state, and no plugin
#              file exists in either installation tree
#   changes    deployments, modded state listing and each installation's
#              vanilla saves and home, compared with the previous case
# The interactive observations (what the launcher showed) are recorded by the
# tester next to it in notes.txt.
# VI_ACCEPT_SECOND names S's folder below VI_ACCEPT (default: second), for the
# cases after S was relocated. Its fingerprints keep the name "second".
set -euo pipefail
: "${VI_ACCEPT:?set VI_ACCEPT to the prepared directory}"
accept="$(realpath -e -- "$VI_ACCEPT")"; label="${1:?case label}"
data="$accept/data/vi-launcher"
mod_state="$data/mod-state"
second="${VI_ACCEPT_SECOND:-second}"
count=$(find "$accept/evidence" -mindepth 1 -maxdepth 1 -type d | wc -l)
out="$accept/evidence/$(printf %02d "$count")-$label"
previous="$(find "$accept/evidence" -mindepth 1 -maxdepth 1 -type d | sort | tail -n 1)"
mkdir -p "$out"
summary="$out/summary.txt"
: > "$summary"
note() { echo "$*" | tee -a "$summary"; }

game_processes() {
    # larp, the CNF sandbox and any wineserver (another Wine program's
    # wineserver shows up here too; tell them apart by the listed command).
    ps -eo pid=,comm=,args= \
        | awk '$2 ~ /^(larp\.exe|wineserver)$/ || ($2 == "bwrap" && /cnf-v124/)'
}
scopes() { # active user scopes that contain larp or the CNF sandbox
    local unit cgroup pid comm
    for unit in $(systemctl --user list-units --no-legend --plain --type=scope --state=active 2>/dev/null | awk '{print $1}'); do
        cgroup="$(systemctl --user show -p ControlGroup --value "$unit" 2>/dev/null)"
        [[ -n "$cgroup" && -r "/sys/fs/cgroup$cgroup/cgroup.procs" ]] || continue
        while read -r pid; do
            comm="$(cat "/proc/$pid/comm" 2>/dev/null || true)"
            if [[ "$comm" == larp.exe ]] || { [[ "$comm" == bwrap ]] \
                && [[ "$(tr '\0' ' ' < "/proc/$pid/cmdline" 2>/dev/null)" == *cnf-v124* ]]; }; then
                echo "$unit"; break
            fi
        done < "/sys/fs/cgroup$cgroup/cgroup.procs"
    done
}

# Processes and scopes, after a grace period for a session that is ending.
for _ in $(seq 30); do
    [[ -z "$(game_processes)" && -z "$(scopes)" ]] && break
    sleep 1
done
{ echo "# game processes"; game_processes; echo "# game scopes"; scopes; } > "$out/processes.txt"
if [[ -z "$(game_processes)" && -z "$(scopes)" ]]; then
    note "processes: PASS none left"
else
    note "processes: ATTENTION see processes.txt (expected only while a session runs)"
fi

lock="$XDG_RUNTIME_DIR/cnf-larp.lock"
if [[ ! -e "$lock" ]] || flock -n "$lock" true; then
    note "lock: PASS free"
else
    note "lock: ATTENTION held (expected only while a session runs)"
fi

# Plugin output and plugin files.
find "$accept" -path "$accept/evidence" -prune -o -name vi-test-plugin.log -print \
    | sort > "$out/plugin-logs.txt"
outside="$(grep -v "^$mod_state/" "$out/plugin-logs.txt" || true)"
while read -r log; do [[ -n "$log" ]] && { echo "== $log"; cat "$log"; }; done \
    < "$out/plugin-logs.txt" > "$out/plugin-lines.txt"
if [[ -n "$outside" ]]; then
    note "plugin: FAIL plugin output outside the modded state: $outside"
else
    note "plugin: PASS output only below mod-state ($(grep -c . "$out/plugin-lines.txt" || true) lines in total)"
fi
in_tree="$(find "$accept/home/Games" "$accept/$second" -iname 'vi-test-plugin*' -print)"
if [[ -n "$in_tree" ]]; then
    note "plugin: FAIL plugin file in an installation tree: $in_tree"
else
    note "plugin: PASS no plugin file in either installation tree"
fi
grep -rHa -e 'vi-test-plugin' "$accept/home/Games/cnf-eval/runtime/state/logs" \
    "$accept/$second/cnf-eval/runtime/state/logs" "$mod_state" 2>/dev/null \
    | grep -v 'vi-test-plugin.log:' > "$out/loader-lines.txt" || true
note "loader: $(grep -c . "$out/loader-lines.txt" || true) larp log lines name the plugin (see loader-lines.txt)"

# Fingerprints, compared with the previous case.
fingerprint() { # fingerprint <dir> <relative paths...>; paths that do not exist yet are skipped
    local dir="$1" path existing=()
    shift
    [[ -d "$dir" ]] || return 0
    for path in "$@"; do
        if [[ -e "$dir/$path" ]]; then existing+=("$path"); fi
    done
    (( ${#existing[@]} )) || return 0
    ( cd "$dir" && find "${existing[@]}" -type f -print0 | sort -z | xargs -0 -r sha256sum )
}
fingerprint "$data" mods/deploy > "$out/deployments.sha"
if [[ -d "$mod_state" ]]; then find "$mod_state" -maxdepth 3 | sort; fi > "$out/mod-state.txt"
fingerprint "$mod_state" . | grep -e '-saves/' > "$out/modded-saves.sha" || true
for inst in home/Games "$second"; do
    name="${inst//\//-}"
    if [[ "$inst" == "$second" ]]; then name=second; fi
    fingerprint "$accept/$inst/cnf-eval/runtime" state/data-v124 home > "$out/vanilla-$name.sha"
    ( cd "$accept/$inst" && sha256sum cnf-eval/runtime/launch-cnf-v124.sh \
        cnf-eval/runtime/launch-cnf-v124-modded.sh cnf-eval/runtime/app-cnf-v124/larp-v124.exe ) \
        > "$out/pins-$name.sha"
done
if [[ -n "$previous" && "$previous" != "$out" ]]; then
    for file in deployments.sha modded-saves.sha vanilla-home-Games.sha vanilla-second.sha pins-home-Games.sha pins-second.sha; do
        if cmp -s "$previous/$file" "$out/$file"; then
            note "changes: $file unchanged since $(basename "$previous")"
        else
            note "changes: $file CHANGED since $(basename "$previous") (diff in $file.diff)"
            diff -u "$previous/$file" "$out/$file" > "$out/$file.diff" || true
        fi
    done
fi
tail -n 200 "$accept"/logs/*.log > "$out/launcher-log-tail.txt" 2>/dev/null || true
echo "Evidence in $out"
