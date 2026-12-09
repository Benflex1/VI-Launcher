#!/usr/bin/env bash
# Resize the VI Launcher window via a one-shot KWin script (KDE Wayland/X11).
# Usage: qa/resize-window.sh WIDTH [HEIGHT]
set -euo pipefail
W="${1:?width}"; H="${2:-900}"
SCRIPT="$(mktemp /tmp/kwin-vi-XXXXXX.js)"
cat > "$SCRIPT" <<JS
const width = $W, height = $H;
function windows() {
  if (typeof workspace.windowList === 'function') return workspace.windowList();
  if (workspace.stackingOrder) return workspace.stackingOrder;
  return [];
}
for (const c of windows()) {
  const name = (c.caption || c.resourceName || '').toString();
  if (name.includes('VI Launcher')) {
    const g = c.frameGeometry;
    c.frameGeometry = { x: g.x, y: g.y, width: width, height: height };
  }
}
JS
NAME="vi-resize-$$"
qdbus org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript "$SCRIPT" "$NAME" >/dev/null
qdbus org.kde.KWin /Scripting org.kde.kwin.Scripting.start >/dev/null
sleep 0.6
qdbus org.kde.KWin /Scripting org.kde.kwin.Scripting.unloadScript "$NAME" >/dev/null 2>&1 || true
rm -f "$SCRIPT"
