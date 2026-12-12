#!/usr/bin/env bash
# Verifies that no ELF file in a directory needs a newer glibc than the release
# baseline. Nothing in the directory is executed: files are only inspected with
# objdump.
#
# Usage:
#   scripts/glibc-baseline.sh scan <directory> [limit]   # default limit 2.35
#   scripts/glibc-baseline.sh max < objdump-T-output     # prints the highest GLIBC_x.y needed
set -euo pipefail

BASELINE="2.35"

# Highest GLIBC_x.y among *undefined* symbols (the ones a file needs from the
# system). Defined symbols of a bundled libc are not requirements.
max_required() {
  grep -E '\*UND\*' | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' | sed 's/^GLIBC_//' | sort -uV | tail -n 1
}

is_elf() {
  [ "$(head -c 4 "$1" 2>/dev/null | od -An -tx1 | tr -d ' \n')" = "7f454c46" ]
}

newer_than() {
  # True when $1 is a strictly higher version than $2.
  [ "$1" != "$2" ] && [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -n 1)" = "$1" ]
}

scan() {
  local dir="$1" limit="${2:-$BASELINE}" file need worst="" worst_file="" checked=0
  [ -d "$dir" ] || { echo "Not a directory: $dir" >&2; exit 2; }
  command -v objdump >/dev/null || { echo "objdump (binutils) is required." >&2; exit 2; }
  while IFS= read -r -d '' file; do
    is_elf "$file" || continue
    checked=$((checked + 1))
    need="$(objdump -T "$file" 2>/dev/null | max_required || true)"
    [ -n "$need" ] || continue
    if newer_than "$need" "$limit"; then
      echo "TOO NEW  GLIBC_$need  ${file#"$dir"/}" >&2
    fi
    if [ -z "$worst" ] || newer_than "$need" "$worst"; then
      worst="$need"
      worst_file="$file"
    fi
  done < <(find "$dir" -type f -print0)
  echo "Checked $checked ELF files; highest glibc requirement: ${worst:-none}${worst_file:+ (${worst_file#"$dir"/})}; baseline: $limit"
  if [ "$checked" -eq 0 ]; then
    echo "No ELF files found; refusing to report a pass." >&2
    exit 1
  fi
  if [ -n "$worst" ] && newer_than "$worst" "$limit"; then
    exit 1
  fi
}

case "${1:-}" in
  scan) shift; scan "$@" ;;
  max) max_required ;;
  *) echo "Usage: $0 scan <directory> [limit] | max" >&2; exit 2 ;;
esac
