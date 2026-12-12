#!/usr/bin/env bash
# Installs Ubuntu packages on a hosted CI runner using only the Ubuntu archive.
#
# The hosted ubuntu-24.04 image preconfigures third-party repositories, among
# them packages.microsoft.com, which intermittently answers 403 Forbidden. A
# failed InRelease fetch makes `apt-get update` exit 100 although none of our
# packages come from there. This script reads only the Ubuntu sources, through
# a private APT configuration, and leaves the runner's own configuration as it
# is.
#
# Package verification is unchanged: signatures on InRelease are still
# required, unauthenticated packages are still refused, and every update
# error is still fatal after the retries are exhausted.
#
# Usage: scripts/ci-apt-install.sh package...
set -euo pipefail

if [ "$#" -eq 0 ]; then
    echo "usage: $0 package..." >&2
    exit 2
fi

sudo=()
if [ "$(id -u)" -ne 0 ]; then
    sudo=(sudo)
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/sources.list.d"

# Ubuntu sources live in deb822 form in sources.list.d/ubuntu.sources on 24.04
# and in sources.list on older releases. Keep only files whose every URI is the
# Ubuntu archive, its security or ports hosts, or the runner's mirror list of
# them. Third-party `.list` files in sources.list.d are never read.
ubuntu_host='^https?://([a-z0-9.-]+\.)?(archive|security|ports)\.ubuntu\.com/'
ubuntu_uri="(${ubuntu_host#^}|mirror\+file:/etc/apt/apt-mirrors\.txt)"
found=0
for file in /etc/apt/sources.list.d/*.sources; do
    [ -f "$file" ] || continue
    uris="$(sed -n 's/^URIs:[[:space:]]*//p' "$file" | tr ' ' '\n' | sed '/^$/d')"
    [ -n "$uris" ] || continue
    if ! grep -Evq "^${ubuntu_uri}" <<< "$uris"; then
        cp "$file" "$work/sources.list.d/"
        found=1
    else
        echo "Skipping non-Ubuntu source $file" >&2
    fi
done
if [ -f /etc/apt/apt-mirrors.txt ]; then
    echo "Mirror list:"
    cat /etc/apt/apt-mirrors.txt
fi
if [ -f /etc/apt/sources.list ]; then
    grep -E "^deb(-src)?[[:space:]]+(\[[^]]*\][[:space:]]+)?${ubuntu_host#^}" \
        /etc/apt/sources.list > "$work/sources.list" || true
    if [ -s "$work/sources.list" ]; then
        found=1
    fi
fi
if [ "$found" -eq 0 ]; then
    echo "No Ubuntu archive source found in /etc/apt." >&2
    exit 1
fi
touch "$work/sources.list"
chmod -R a+rX "$work"

cat > "$work/apt.conf" <<EOF
Dir::Etc::sourcelist "$work/sources.list";
Dir::Etc::sourceparts "$work/sources.list.d";
Acquire::Retries "5";
Acquire::http::Timeout "30";
Acquire::https::Timeout "30";
APT::Get::AllowUnauthenticated "false";
Acquire::AllowInsecureRepositories "false";
Acquire::AllowDowngradeToInsecureRepositories "false";
EOF

echo "Using Ubuntu sources only:"
# Ubuntu 22.04 keeps everything in sources.list and has no .sources files, so
# the parts directory may be empty. An unmatched glob would make cat fail.
listing=("$work/sources.list")
for file in "$work/sources.list.d"/*.sources; do
    [ -f "$file" ] && listing+=("$file")
done
cat "${listing[@]}" | grep -E '^(URIs|Suites|deb)' | sort -u

attempt=1
until "${sudo[@]}" env APT_CONFIG="$work/apt.conf" \
    apt-get -o APT::Update::Error-Mode=any update; do
    if [ "$attempt" -ge 3 ]; then
        echo "apt-get update failed after $attempt attempts." >&2
        exit 1
    fi
    echo "apt-get update failed, retrying in $((attempt * 15))s ($attempt/3)." >&2
    sleep $((attempt * 15))
    attempt=$((attempt + 1))
done

attempt=1
until "${sudo[@]}" env APT_CONFIG="$work/apt.conf" DEBIAN_FRONTEND=noninteractive \
    apt-get install -y --no-install-recommends "$@"; do
    if [ "$attempt" -ge 3 ]; then
        echo "apt-get install failed after $attempt attempts." >&2
        exit 1
    fi
    echo "apt-get install failed, retrying in $((attempt * 15))s ($attempt/3)." >&2
    sleep $((attempt * 15))
    attempt=$((attempt + 1))
done
