#!/usr/bin/env bash
# Fails when a commit message carries the unwanted Command Code co-author
# trailer. Every commit reachable from the given revision is scanned so that a
# push, a cherry-pick or a rewrite cannot reintroduce it.
#
# Usage: scripts/check-commit-messages.sh [revision]   (default: HEAD)
set -euo pipefail

rev="${1:-HEAD}"
pattern='co-authored-by:.*command ?code|noreply@commandcode\.ai'

if ! git rev-parse --verify --quiet "$rev^{commit}" >/dev/null; then
  echo "FAIL: '$rev' is not a commit" >&2
  exit 2
fi

failed=0
while read -r commit; do
  message="$(git log -1 --format=%B "$commit")"
  if grep -qEi "$pattern" <<<"$message"; then
    echo "unwanted AI attribution in $commit" >&2
    git log -1 --format='    %h %s' "$commit" >&2
    grep -nEi "$pattern" <<<"$message" | sed 's/^/    /' >&2
    failed=1
  fi
done < <(git rev-list "$rev")

if [ "$failed" -ne 0 ]; then
  echo "Remove the Command Code co-author trailer from the commits above." >&2
  exit 1
fi

echo "commit message policy: clean ($(git rev-list --count "$rev") commits scanned)"
