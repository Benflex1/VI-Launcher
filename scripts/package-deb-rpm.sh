#!/usr/bin/env bash
# Packs the launcher that scripts/package-appimage.sh built as DEB and RPM.
# Both say themselves which libraries they need, read from the program, so they
# have to be made where it was built: on the oldest supported system.
#
# Needs dpkg-dev and rpm. Usage: scripts/package-deb-rpm.sh [output-dir]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-$ROOT/release-artifacts}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
cd "$ROOT"
VERSION="$(node -p "require('./package.json').version")"
# Both formats sort 1.0.0~rc.1 before 1.0.0, and 1.0.0-rc.1 after it.
SORTED="${VERSION/-/\~}"
MAINTAINER='Benflex <83509294+Benflex1@users.noreply.github.com>'
HOMEPAGE='https://github.com/Benflex1/VI-Launcher'
SUMMARY='Independent desktop launcher and runtime manager for compatibility runtimes'
DESCRIPTION='Pierhead installs, checks, updates and starts community runtimes, and looks
after their saves, mods and settings. It contains no runtime and no game.'
SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)"
export SOURCE_DATE_EPOCH

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
umask 022
FILES="$WORK/files"
scripts/install-files.sh "$FILES"
strip --strip-unneeded "$FILES/usr/bin/pierhead"
find "$FILES" -exec touch --no-dereference --date="@$SOURCE_DATE_EPOCH" {} +

make_deb() {
  local package="$WORK/deb" file="$OUT/pierhead_${VERSION}_amd64.deb" libraries description
  cp -a "$FILES" "$package"
  mkdir -p "$package/DEBIAN" "$package/usr/share/doc" "$WORK/debian"
  # Debian has the license here, under this name.
  mv "$package/usr/share/licenses/pierhead" "$package/usr/share/doc/pierhead"
  mv "$package/usr/share/doc/pierhead/LICENSE" "$package/usr/share/doc/pierhead/copyright"
  rmdir "$package/usr/share/licenses"
  printf 'Source: pierhead\n\nPackage: pierhead\nArchitecture: any\n' >"$WORK/debian/control"
  libraries="$(cd "$WORK" && dpkg-shlibdeps -O "$package/usr/bin/pierhead" | sed -n 's/^shlibs:Depends=//p')"
  [ -n "$libraries" ] || { echo "No libraries found for the DEB." >&2; exit 1; }
  # Every further line starts with a space.
  description="${DESCRIPTION//$'\n'/$'\n '}"
  cat >"$package/DEBIAN/control" <<END
Package: pierhead
Version: $SORTED
Architecture: amd64
Maintainer: $MAINTAINER
Installed-Size: $(du -k --summarize --exclude=DEBIAN "$package" | cut -f1)
Depends: $libraries, curl, hicolor-icon-theme
Recommends: bubblewrap, libayatana-appindicator3-1, pkexec | policykit-1, xdg-desktop-portal
Section: games
Priority: optional
Homepage: $HOMEPAGE
Description: $SUMMARY
 $description
END
  (cd "$package" && find usr -type f -exec md5sum {} + | sort -k 2 >DEBIAN/md5sums)
  # Debian 11 and Ubuntu 20.04, which cannot unpack zstd, are too old anyway.
  dpkg-deb --root-owner-group -Zxz --build "$package" "$file" >&2
  echo "$file"
}

make_rpm() {
  local file="$OUT/pierhead-${VERSION}-1.x86_64.rpm"
  cat >"$WORK/pierhead.spec" <<END
%global __os_install_post %{nil}
%global _build_id_links none
%global debug_package %{nil}
%global use_source_date_epoch_as_buildtime 1
%global _buildhost pierhead
Name: pierhead
Version: $SORTED
Release: 1
Summary: $SUMMARY
License: MPL-2.0
URL: $HOMEPAGE
Packager: $MAINTAINER
Requires: curl, hicolor-icon-theme
Recommends: bubblewrap, libayatana-appindicator3.so.1()(64bit), polkit, xdg-desktop-portal

%description
$DESCRIPTION

%install
cp -a "$FILES/." "%{buildroot}/"

%files
/usr/bin/*
/usr/share/applications/*
/usr/share/icons/hicolor/*/apps/*
/usr/share/licenses/pierhead
END
  rpmbuild -bb --quiet --target x86_64 --define "_topdir $WORK/rpm" "$WORK/pierhead.spec" >&2
  cp "$WORK"/rpm/RPMS/x86_64/pierhead-*.rpm "$file"
  echo "$file"
}

make_deb
make_rpm
