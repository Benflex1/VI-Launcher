#!/bin/sh
# Installs or updates VI Launcher.
#
#   curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh
#
# Arch and its relatives get the pacman package, everything else the AppImage
# in ~/.local/bin with an entry in the application menu. With the path of an
# AppImage, that file is updated instead:
#
#   curl -fsSL … | sh -s -- ~/Applications/VI-Launcher.AppImage
#
# "--remove" uninstalls it. Settings, saves and runtimes stay either way.
#
# Every file is checked against the release's signed SHA256SUMS first.
set -eu

repo=https://github.com/Benflex1/VI-Launcher
key='-----BEGIN PUBLIC KEY-----
MCowBQYDK2VwAyEAz00HGBOnSEpZBOX2pIEFs++7vFwG9fp1lO0Fw94y/w4=
-----END PUBLIC KEY-----'
bin=$HOME/.local/bin/vi-launcher
share=${XDG_DATA_HOME:-$HOME/.local/share}
entry=$share/applications/vi-launcher.desktop
icon=$share/icons/hicolor/256x256/apps/vi-launcher.png

say() { printf '%s\n' "$*"; }
fail() { say "$*" >&2; exit 1; }
has() { command -v "$1" >/dev/null 2>&1; }
get() { curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' "$@"; }
root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }
menu() { ! has update-desktop-database || update-desktop-database -q "$share/applications" || :; }

# SteamOS has pacman, but its system takes no packages.
uses_pacman() { has pacman && ! grep -qs '^ID=.*steamos' /etc/os-release; }

remove() {
  if uses_pacman && pacman -Q vi-launcher >/dev/null 2>&1; then root pacman -R vi-launcher; fi
  rm -f "$bin" "$entry" "$icon"
  menu
  say 'VI Launcher is removed. Its settings, saves and runtimes are still there.'
}

# Names the newest release without asking the API, which has an hourly limit.
newest() {
  get --head --output /dev/null --write-out '%{url_effective}' "$repo/releases/latest" | sed -n 's|.*/tag/v||p'
}

# Downloads SHA256SUMS and checks who signed it.
signed_list() {
  get --output "$work/SHA256SUMS" "$from/SHA256SUMS"
  get --output "$work/SHA256SUMS.sig" "$from/SHA256SUMS.sig" || fail 'This release is not signed. Nothing was installed.'
  if has openssl; then
    say "$key" >"$work/key.pem"
    openssl pkeyutl -verify -pubin -inkey "$work/key.pem" -rawin -in "$work/SHA256SUMS" \
      -sigfile "$work/SHA256SUMS.sig" >/dev/null 2>&1 || fail 'The signature of this release is wrong. Nothing was installed.'
  else
    say 'openssl is not installed, so only the checksum is checked, not the signature.'
  fi
}

# Downloads the release file that ends in $1 and prints its path.
download() {
  name=$(sed -n "s/^[0-9a-f]\{64\} [ *]\([A-Za-z0-9._+-]*$1\)\$/\1/p" "$work/SHA256SUMS" | head -n 1)
  case $name in *-"$2"-*) ;; *) fail "The release has no file for this computer. Look at $repo/releases." ;; esac
  say "Downloading $name" >&2
  get --output "$work/$name" "$from/$name"
  (cd "$work" && grep -F "$name" SHA256SUMS | sha256sum --check --quiet >&2) ||
    fail 'The download does not match its checksum. Nothing was installed.'
  say "$work/$name"
}

install_package() {
  file=$(download '-x86_64\.pkg\.tar\.zst' "$(say "$version" | tr - _)")
  # A terminal is there even when this script comes through a pipe.
  if [ -r /dev/tty ] && (: </dev/tty) 2>/dev/null; then root pacman -U "$file" </dev/tty
  else root pacman -U --noconfirm --ask 4 "$file"; fi
}

install_image() {
  file=$(download '-x86_64\.AppImage' "$version")
  chmod 755 "$file"
  mkdir -p "$(dirname "$1")"
  cp "$file" "$1.new"
  mv -f "$1.new" "$1"
}

# The menu entry and its icon, for the AppImage in ~/.local/bin.
add_to_menu() {
  mkdir -p "$(dirname "$entry")" "$(dirname "$icon")"
  get --output "$icon" "https://raw.githubusercontent.com/Benflex1/VI-Launcher/v$version/src-tauri/icons/icon.png" || :
  cat >"$entry" <<END
[Desktop Entry]
Type=Application
Name=VI Launcher
Comment=Launch and manage Xbox Series compatibility runtimes
Exec="$bin"
Icon=vi-launcher
Categories=Game;
Keywords=GTA;GTA VI;GTA 6;GTA6;Grand Theft Auto;Vice City;Xbox;
Terminal=false
StartupWMClass=vi-launcher
END
  menu
}

main() {
  [ "${1:-}" != --remove ] || { remove; return; }
  [ "$(uname -s) $(uname -m)" = 'Linux x86_64' ] || fail 'VI Launcher needs Linux on an x86-64 processor.'
  for program in curl sha256sum; do has "$program" || fail "Install $program first."; done
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  version=$(newest)
  [ -n "$version" ] || fail "Could not find the newest release. Look at $repo/releases."
  from=$repo/releases/download/v$version
  signed_list
  if [ -n "${1:-}" ]; then
    [ -f "$1" ] || fail "There is no AppImage at $1."
    install_image "$1"
    say "VI Launcher $version is installed at $1."
    return
  elif uses_pacman; then
    install_package
  else
    install_image "$bin"
    add_to_menu
  fi
  say "VI Launcher $version is installed. Start it from the application menu."
}

# Last, so that a script that was cut off while downloading does nothing.
main "$@"
