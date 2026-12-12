#!/usr/bin/env bash
# Starts the 0.8.0-dev.1 acceptance candidate against the disposable tree as a
# transient user service with an isolated HOME and XDG directories.
# Usage: VI_ACCEPT=<prepared dir> start.sh <unit name> <AppImage or binary>
#
# Only this run opts into the candidate contract: VI_LAUNCHER_DEV=1 and
# VI_LAUNCHER_MOD_CANDIDATE=cnf-v124-amd@1 are set for the service alone, and
# the launcher ignores them unless its version is a -dev build.
# XDG_RUNTIME_DIR stays the real session directory so Wayland and audio work
# and the shared CNF session lock still contends with any other session.
set -euo pipefail
: "${VI_ACCEPT:?set VI_ACCEPT to the prepared directory}"
unit="$1"; app="$(realpath -e -- "$2")"
accept="$(realpath -e -- "$VI_ACCEPT")"
[[ -d "$accept/home/Games/cnf-eval/runtime" ]] || { echo "run prepare.sh first" >&2; exit 1; }
exec systemd-run --user --collect --unit="$unit" --description="VI Launcher mod acceptance ($unit)" \
    --setenv=HOME="$accept/home" \
    --setenv=XDG_CONFIG_HOME="$accept/config" --setenv=XDG_DATA_HOME="$accept/data" \
    --setenv=XDG_CACHE_HOME="$accept/cache" --setenv=XDG_STATE_HOME="$accept/state" \
    --setenv=VI_LAUNCHER_DEV=1 --setenv=VI_LAUNCHER_MOD_CANDIDATE=cnf-v124-amd@1 \
    --setenv=WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-}" --setenv=DISPLAY="${DISPLAY:-}" \
    --setenv=XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" \
    --setenv=DBUS_SESSION_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:-unix:path=$XDG_RUNTIME_DIR/bus}" \
    --setenv=XDG_SESSION_TYPE="${XDG_SESSION_TYPE:-wayland}" \
    --setenv=XDG_CURRENT_DESKTOP="${XDG_CURRENT_DESKTOP:-}" \
    --working-directory="$accept" \
    /usr/bin/env bash -c 'exec "$0" >> "'"$accept"'/logs/'"$unit"'.log" 2>&1' "$app"
