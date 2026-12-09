#!/usr/bin/env bash
# QA environment B: completely isolated fresh user.
# Separate HOME, XDG config/data/cache/state and runtime dir under ./qa/fresh-home.
# Mock mode is OFF so first-launch setup and real host detection are exercised,
# but no real ~/Games or settings are referenced. An isolated runtime/game root
# and host.json are seeded on every run if missing.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
BIN="$ROOT/src-tauri/target/release/vi-launcher"
FRESH="$HERE/fresh-home"

GAMES="$FRESH/home/Games"
CONFIG="$FRESH/.config/vi-launcher"
mkdir -p "$FRESH/home" "$FRESH/.config" "$FRESH/.local/share" "$FRESH/.cache" \
         "$FRESH/.local/state" "$FRESH/run/user/qa" "$GAMES" "$CONFIG"
chmod 700 "$FRESH/run/user/qa"

# Isolated host config: runtime/game roots stay inside the sandbox. Written with
# absolute paths for this checkout; safe to regenerate after `rm -rf fresh-home`.
cat > "$CONFIG/host.json" <<EOF
{
  "runtimeRoots": ["$GAMES"],
  "gameDirectory": "$GAMES",
  "execution": "standard"
}
EOF

export HOME="$FRESH/home"
export XDG_CONFIG_HOME="$FRESH/.config"
export XDG_DATA_HOME="$FRESH/.local/share"
export XDG_CACHE_HOME="$FRESH/.cache"
export XDG_STATE_HOME="$FRESH/.local/state"
export XDG_RUNTIME_DIR="$FRESH/run/user/qa"
unset VI_LAUNCHER_MOCK

echo "[QA] FRESH isolated user: $FRESH"
echo "[QA] Runtime/game root: $GAMES"
echo "[QA] No access to real ~/.config/vi-launcher, ~/.local/share/vi-launcher or ~/Games."
exec "$BIN"
