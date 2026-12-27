#!/usr/bin/env bash
# Makes the two commits of a release on a branch: the version everywhere, and
# the checksum of the source that has it. The release notes are written before.
#
# Usage: scripts/prepare-release.sh <version>
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION="${1:?version}"
NOTES="docs/RELEASE-NOTES-v$VERSION.md"

fail() { echo "$*" >&2; exit 1; }
[ "$(git branch --show-current)" != master ] || fail "Make a branch for the release first."
[ -z "$(git status --porcelain)" ] || fail "Commit or remove your changes first."
[ -f "$NOTES" ] || fail "Write $NOTES first."
[ "$VERSION" != "$(node -p "require('./package.json').version")" ] || fail "This tree has version $VERSION already."

node scripts/version.mjs set "$VERSION"
python3 - "$VERSION" "$(date +%F)" <<'PY'
import re, sys
from pathlib import Path
new, date = sys.argv[1:]
changes = Path('CHANGELOG.md')
text = changes.read_text()
section = re.search(r'^## \[Unreleased\]\n(.*?)(?=^## \[)', text, re.M | re.S)
if not section or not section[1].strip():
    sys.exit('CHANGELOG.md has nothing under Unreleased.')
head = f'## [Unreleased]\n\n## [{new}] - {date}\n\nSee the [release notes](docs/RELEASE-NOTES-v{new}.md).\n'
changes.write_text(text.replace('## [Unreleased]\n', head, 1))
notes = Path(f'docs/RELEASE-NOTES-v{new}.md')
notes.write_text(re.sub(r'\bDATE\b', date, notes.read_text()))
# The pages that lead to the newest release, which a pre-release is not.
pages = [Path(name) for name in ['README.md', 'docs/INSTALL.md'] if '-' not in new]
for page in pages:
    old = re.search(r'/releases/(?:tag|download)/v([\d.]+)|badge/Download-v([\d.]+)-', page.read_text())
    old = re.escape(old[1] or old[2])
    page.write_text(re.sub(rf'(?<![\d.]){old}(?!\d)', new, page.read_text()))
PY
scripts/release-body.mjs "$VERSION" >/dev/null
git commit --quiet --all --message "Release $VERSION"
scripts/pin-arch-checksum.sh
git commit --quiet --message "Pin the source checksum of $VERSION" packaging/arch
git --no-pager log --stat --oneline -2
echo "Next: a pull request. Once it is merged, tag that commit v$VERSION."
