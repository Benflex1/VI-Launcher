#!/usr/bin/env bash
# Tests scripts/glibc-baseline.sh with synthetic objdump output and synthetic
# directories. Runs anywhere bash and coreutils exist; no build is required.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
tool="$here/glibc-baseline.sh"
fail() { echo "FAIL: $*" >&2; exit 1; }

dump=$'0000 g    DF *UND*  0000 (GLIBC_2.2.5) memcpy\n0000 g    DF *UND*  0000 (GLIBC_2.34) pthread_create\n0000 g    DF *UND*  0000 (GLIBC_2.9) pipe2\n0000 g    DF .text  0000 GLIBC_2.38 strlcpy\n'
[ "$("$tool" max <<<"$dump")" = "2.34" ] || fail "defined symbols must not count, and 2.34 is the highest requirement"
[ "$("$tool" max <<<$'0000 g DF *UND* 0000 (GLIBC_2.9) a\n0000 g DF *UND* 0000 (GLIBC_2.10) b')" = "2.10" ] || fail "2.10 must outrank 2.9"
[ -z "$("$tool" max <<<$'no symbols here')" ] || fail "no requirement expected"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/empty" "$work/text"
echo "just text" > "$work/text/readme"
if "$tool" scan "$work/empty" >/dev/null 2>&1; then fail "a directory without ELF files must not pass"; fi
if "$tool" scan "$work/text" >/dev/null 2>&1; then fail "a directory without ELF files must not pass"; fi
if "$tool" scan "$work/missing" >/dev/null 2>&1; then fail "a missing directory must fail"; fi

# A real ELF file from this host: the scan must run and enforce the limit.
sh_path="$(command -v sh)"
mkdir -p "$work/elf"
cp "$(readlink -f "$sh_path")" "$work/elf/sh"
if "$tool" scan "$work/elf" 99.0 >/dev/null 2>&1; then :; else fail "a generous limit must pass"; fi
if "$tool" scan "$work/elf" 2.0 >/dev/null 2>&1; then fail "an impossible limit must fail"; fi
echo "glibc-baseline tests passed"
