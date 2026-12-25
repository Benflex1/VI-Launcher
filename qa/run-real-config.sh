#!/usr/bin/env bash
# QA environment A: your REAL configuration and ~/Games.
# Uses the release build. Reads/writes the normal XDG locations.
set -euo pipefail
cd "$(dirname "$0")/.."
BIN="src-tauri/target/release/pierhead"
echo "[QA] REAL config: HOME=$HOME  XDG_DATA_HOME=${XDG_DATA_HOME:-$HOME/.local/share}"
echo "[QA] Runtime root: ${VI_QA_RUNTIME_ROOT:-$HOME/Games}"
exec env -u VI_LAUNCHER_MOCK "$BIN"
