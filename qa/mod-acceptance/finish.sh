#!/usr/bin/env bash
# Ends the session: stops the acceptance launcher, checks that no game process,
# scope or lock remains, and compares the production fingerprint with the one
# taken before. Usage: VI_ACCEPT=<prepared dir> finish.sh <unit name>
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
: "${VI_ACCEPT:?set VI_ACCEPT to the prepared directory}"
accept="$(realpath -e -- "$VI_ACCEPT")"; unit="${1:?unit name}"
systemctl --user stop "$unit" 2>/dev/null || true
"$here/evidence.sh" final
"$here/manifest.sh" > "$accept.after.sha"
if cmp -s "$accept.before.sha" "$accept.after.sha"; then
    echo "production: PASS fingerprint identical ($(wc -l < "$accept.after.sha") files)"
else
    echo "production: FAIL fingerprint changed"
    diff -u "$accept.before.sha" "$accept.after.sha" | head -n 40
    exit 1
fi
