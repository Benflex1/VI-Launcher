#!/bin/sh
# Installs or updates Pierhead, called VI Launcher up to 0.10.
#
#   curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh
#
# Arch and its relatives get the pacman package, everything else the AppImage
# in ~/.local/bin with an entry in the application menu. Three things are
# different when you ask for them:
#
#   … | sh -s -- --package     the DEB or RPM package on Debian, Ubuntu, Fedora
#                              and openSUSE. It is updated without asking again.
#   … | sh -s -- ~/Applications/Pierhead.AppImage     updates that file.
#   … | sh -s -- --remove      uninstalls Pierhead.
#
# Settings, saves and runtimes stay either way.
#
# Every file is checked against the release's signed SHA256SUMS first.
set -eu

repo=https://github.com/Benflex1/VI-Launcher
key='-----BEGIN PUBLIC KEY-----
MCowBQYDK2VwAyEAz00HGBOnSEpZBOX2pIEFs++7vFwG9fp1lO0Fw94y/w4=
-----END PUBLIC KEY-----'
share=${XDG_DATA_HOME:-$HOME/.local/share}

say() { printf '%s\n' "$*"; }
fail() { say "$*" >&2; exit 1; }
has() { command -v "$1" >/dev/null 2>&1; }
get() { curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' "$@"; }
root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }
menu() { ! has update-desktop-database || update-desktop-database -q "$share/applications" || :; }

# Sets what a launcher called $1 is made of.
names() {
  id=$1
  bin=$HOME/.local/bin/$id
  entry=$share/applications/$id.desktop
  icon=$share/icons/hicolor/256x256/apps/$id.png
  title=Pierhead
  [ "$id" = pierhead ] || title='VI Launcher'
}
# The release decides by the name of its files.
names_of() { case ${1##*/} in vi-launcher-*) names vi-launcher ;; *) names pierhead ;; esac; }

# Prints what installs packages here. SteamOS has pacman and Fedora's images
# have dnf, but their systems take no packages.
manager_of() {
  if [ -e /run/ostree-booted ]; then return; fi
  # shellcheck source=/dev/null
  case $(. /etc/os-release && say " ${ID:-} ${ID_LIKE:-} ") in
    *' steamos '*) ;;
    *' debian '* | *' ubuntu '*) say apt-get ;;
    *' fedora '*) say dnf ;;
    *' suse '* | *' opensuse '*) say zypper ;;
    *) ! has pacman || say pacman ;;
  esac
}

# Whether the package $1 is installed.
installed() {
  case $manager in
    pacman) pacman -Q "$1" ;;
    apt-get) dpkg-query -W -f '=${db:Status-Status}=' "$1" | grep '=installed=' ;;
    dnf | zypper) rpm -q "$1" ;;
    *) false ;;
  esac >/dev/null 2>&1
}

# Lets the package manager ask. The terminal is there even when this script
# comes through a pipe; without one, the user who started this wants it done.
manage() {
  if [ -r /dev/tty ] && (: </dev/tty) 2>/dev/null; then root "$manager" "$@" </dev/tty
  else
    case $manager in
      pacman) root pacman "$@" --noconfirm --ask 4 ;;
      zypper) root zypper --non-interactive "$@" ;;
      *) root "$manager" "$@" -y ;;
    esac
  fi
}

# Takes away what this script put into the home for the launcher called $1.
remove_files() {
  names "$1"
  rm -f "$bin" "$entry" "$icon"
}

remove() {
  for name in vi-launcher pierhead; do
    if ! installed "$name"; then :
    elif [ "$manager" = pacman ]; then manage -R "$name"
    else manage remove "$name"; fi
    remove_files "$name"
  done
  # The menu entries of single runtimes.
  grep -ls '^X-Pierhead-Runtime=' "$share/applications"/pierhead-*.desktop | while read -r shortcut; do rm -f "$shortcut"; done
  menu
  say 'Pierhead is removed. Its settings, saves and runtimes are still there.'
}

# Names the newest release without asking the API, which has an hourly limit.
newest() {
  get --head --output /dev/null --write-out '%{url_effective}' "$repo/releases/latest" | sed -n 's|.*/tag/v||p'
}

# Downloads SHA256SUMS and checks who signed it.
signed_list() {
  get --output "$work/SHA256SUMS" "$from/SHA256SUMS"
  get --output "$work/SHA256SUMS.sig" "$from/SHA256SUMS.sig" || fail 'This release is not signed. Nothing was installed.'
  say "$key" >"$work/key.pem"
  openssl pkeyutl -verify -pubin -inkey "$work/key.pem" -rawin -in "$work/SHA256SUMS" \
    -sigfile "$work/SHA256SUMS.sig" >/dev/null 2>&1 || fail 'The signature of this release is wrong. Nothing was installed.'
}

# Downloads the release file that ends in $1 and prints its path.
download() {
  name=$(sed -n "s/^[0-9a-f]\{64\} [ *]\([A-Za-z0-9._+-]*$1\)\$/\1/p" "$work/SHA256SUMS" | head -n 1)
  case $name in *[-_]"$2"[-_]*) ;; *) fail "The release has no file for this computer. Look at $repo/releases." ;; esac
  say "Downloading $name" >&2
  get --output "$work/$name" "$from/$name"
  (cd "$work" && grep -F "$name" SHA256SUMS | sha256sum --check --quiet >&2) ||
    fail 'The download does not match its checksum. Nothing was installed.'
  say "$work/$name"
}

install_package() {
  case $manager in
    pacman)
      file=$(download '-x86_64\.pkg\.tar\.zst' "$(say "$version" | tr - _)")
      manage -U "$file" ;;
    apt-get)
      file=$(download '_amd64\.deb' "$version")
      # apt reads the file as a user of its own.
      chmod 755 "$work"
      manage install --allow-downgrades "$file" ;;
    dnf)
      file=$(download '\.x86_64\.rpm' "$version")
      manage install "$file" ;;
    zypper)
      file=$(download '\.x86_64\.rpm' "$version")
      # It knows no key for this file, which is checked already.
      manage install --allow-unsigned-rpm "$file" ;;
    *) fail 'This system takes no packages. Leave out --package.' ;;
  esac
  # The AppImage that this script installed before makes way for the package.
  for name in vi-launcher pierhead; do
    names "$name"
    ! grep -qsF "Exec=\"$bin\"" "$entry" || remove_files "$name"
  done
  old=$HOME/.local/bin/vi-launcher
  [ -e "$old" ] || [ "$(readlink "$old")" != pierhead ] || rm -f "$old"
  menu
  names_of "$file"
}

# Puts the AppImage at $1, or in ~/.local/bin.
install_image() {
  file=$(download '-x86_64\.AppImage' "$version")
  names_of "$file"
  target=${1:-$bin}
  chmod 755 "$file"
  mkdir -p "$(dirname "$target")"
  cp "$file" "$target.new"
  mv -f "$target.new" "$target"
}

# What this script installed under the first name makes way for the new one. The
# old command starts the new launcher.
tidy() {
  old=$HOME/.local/bin/vi-launcher
  [ "$bin" != "$old" ] && [ -f "$old" ] && [ ! -L "$old" ] || return 0
  grep -qsF "Exec=\"$old\"" "$share/applications/vi-launcher.desktop" || return 0
  ln -sf "$id" "$old"
  rm -f "$share/applications/vi-launcher.desktop" "$share/icons/hicolor/256x256/apps/vi-launcher.png"
}

# The menu entry and its icon, for the AppImage in ~/.local/bin.
add_to_menu() {
  mkdir -p "$(dirname "$entry")" "$(dirname "$icon")"
  get --output "$icon" "https://raw.githubusercontent.com/Benflex1/VI-Launcher/v$version/src-tauri/icons/icon.png" || :
  cat >"$entry" <<END
[Desktop Entry]
Type=Application
Name=$title
Comment=Launch and manage Xbox Series compatibility runtimes
Exec="$bin"
Icon=$id
Categories=Game;
Keywords=GTA;GTA VI;GTA 6;GTA6;Grand Theft Auto;Vice City;Xbox;
Terminal=false
StartupWMClass=$id
END
  menu
}

main() {
  manager=$(manager_of)
  package=
  case ${1:-} in
    --remove) remove; return ;;
    --package) package=yes; shift ;;
  esac
  [ "$(uname -s) $(uname -m)" = 'Linux x86_64' ] || fail 'Pierhead needs Linux on an x86-64 processor.'
  for program in curl openssl sha256sum; do has "$program" || fail "Install $program first."; done
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  version=$(newest)
  [ -n "$version" ] || fail "Could not find the newest release. Look at $repo/releases."
  from=$repo/releases/download/v$version
  signed_list
  if [ -n "${1:-}" ]; then
    [ -f "$1" ] || fail "There is no AppImage at $1."
    install_image "$1"
    say "$title $version is installed at $1."
    return
  elif [ -n "$package" ] || [ "$manager" = pacman ] || installed pierhead; then
    install_package
  else
    install_image
    tidy
    add_to_menu
  fi
  say "$title $version is installed. Start it from the application menu."
}

# Last, so that a script that was cut off while downloading does nothing.
main "$@"
