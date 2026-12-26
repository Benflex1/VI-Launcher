#!/usr/bin/env python3
"""Installs, updates and removes Pierhead on the supported distributions.

    qa/install-check.py                        # the newest release and the one before it
    qa/install-check.py --files release/       # files that are not published yet
    qa/install-check.py --package              # with the DEB and RPM packages
    qa/install-check.py debian fedora          # only these
    qa/install-check.py --pictures /tmp/shots  # also saves what was on the screen

In a fresh container of each distribution, as a user does it:

  1. install.sh installs the version before;
  2. the launcher starts with the data of an old installation, and Play starts a runtime;
  3. install.sh updates it;
  4. it starts again, everything the user had is there, and Play works;
  5. install.sh --remove takes away the program and nothing else.

With --package, the new version is the DEB or RPM package. The version before is
one too if its release has them; otherwise the package takes the place of the
AppImage. On Arch, both are the pacman package anyway.

Only the file list is made up: install.sh is told which release is the newest.
With --files, that one comes from the folder with the packages. Without
SHA256SUMS.sig there, a key made for this check signs them, and the install.sh
that installs these files knows that key instead of the real one.

The home, the X server and the D-Bus session are those of qa/speed.py, inside the
container. No window appears, and nothing is installed on this computer. Needs
Docker, with or without root, and /dev/fuse.
"""

import argparse
import concurrent.futures
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
RELEASES = "https://api.github.com/repositories/1490209194/releases?per_page=20"
# The image, the libraries that every desktop has and a container does not (the
# AppImage leaves them to the system), and what this script needs itself.
DEBIAN = (
    "export DEBIAN_FRONTEND=noninteractive; apt-get update && apt-get install -y --no-install-recommends curl openssl sudo ca-certificates fuse3 "
    "libx11-6 libx11-xcb1 libxcb1 libwayland-client0 libegl1 libgl1 libgles2 libgbm1 libdrm2 libexpat1 libgpg-error0 libcom-err2 libfontconfig1 libfreetype6 libfribidi0 libharfbuzz0b shared-mime-info fonts-dejavu-core "
    "python3-gi gir1.2-atspi-2.0 at-spi2-core dbus xvfb libxtst6 imagemagick"
)
FAMILIES = {
    "arch": ("archlinux:latest", "pacman -Syu --noconfirm --needed curl openssl sudo ttf-dejavu "
             "python-gobject at-spi2-core dbus xorg-server-xvfb libxtst imagemagick"),
    "debian": ("debian:13", DEBIAN),
    "debian-12": ("debian:12", DEBIAN),
    "fedora": ("fedora:45", "dnf install -y curl openssl sudo fuse3 "
               "libX11 libX11-xcb libxcb libwayland-client mesa-libEGL mesa-libGL libglvnd-gles mesa-libgbm libdrm expat libgpg-error libcom_err fontconfig freetype fribidi harfbuzz dejavu-sans-fonts "
               "python3-gobject gobject-introspection gsettings-desktop-schemas at-spi2-core dbus-daemon xorg-x11-server-Xvfb libXtst ImageMagick util-linux"),
    "opensuse": ("opensuse/tumbleweed:latest", "zypper --non-interactive install --no-recommends curl openssl sudo fuse3 "
                 "libX11-6 libX11-xcb1 libxcb1 libwayland-client0 Mesa-libEGL1 Mesa-libGL1 libglvnd libgbm1 libdrm2 libexpat1 libgpg-error0 libcom_err2 libfontconfig1 libfreetype6 libfribidi0 libharfbuzz0 dejavu-fonts "
                 "python3 python3-gobject girepository-1_0 typelib-1_0-Atspi-2_0 gsettings-desktop-schemas at-spi2-core dbus-1-daemon xorg-x11-server-Xvfb libXtst6 ImageMagick util-linux shadow"),
    "ubuntu": ("ubuntu:24.04", DEBIAN),
    "ubuntu-22.04": ("ubuntu:22.04", DEBIAN),
}
# Runs as root in the container and hands over to a user, who may use sudo as on
# a desktop. The pictures leave through root, because without a rootful Docker
# the user is nobody on this computer.
INSIDE = """
({needed}) >/tmp/packages 2>&1 || {{ tail -n 20 /tmp/packages; exit 1; }}
useradd -m tester
[ ! -d /etc/sudoers.d ] || echo 'tester ALL=(ALL) NOPASSWD: ALL' >/etc/sudoers.d/tester
su tester -c 'python3 /check/qa/install-check.py --inside {family} --old {old} --new {new} --packages={packages}'
result=$?
cp /tmp/pictures/*.png /pictures/ 2>/dev/null
exit $result
"""
# Stands in for curl: says which release is the newest, and has the files of one
# that is not published.
CURL = """#!/bin/sh
out= before=
for word; do [ "$before" != --output ] || out=$word; before=$word; done
case $before in
  */releases/latest) printf %s "https://github.com/Benflex1/VI-Launcher/releases/tag/v$NEWEST"; exit ;;
  */releases/download/*) [ ! -f "/files/v$NEWEST/${before##*/}" ] || exec cp "/files/v$NEWEST/${before##*/}" "$out" ;;
esac
exec /usr/bin/curl "$@"
"""


class Failed(Exception):
    pass


class Computer:
    """The container as its user sees it."""

    def __init__(self, family, folder):
        # Only here: this computer does not need what that script needs.
        sys.path.insert(0, str(HERE))
        import speed

        self.family, self.speed = family, speed
        self.session = speed.Session(folder, 1)
        self.home = self.session.home
        tools = folder / "tools"
        tools.mkdir()
        (tools / "curl").write_text(CURL)
        (tools / "curl").chmod(0o755)
        self.env = {**self.session.env, "PATH": f"{tools}:{self.home}/.local/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin"}
        self.session.env["PATH"] = self.env["PATH"]

    def do(self, *command, **variables):
        return run(command, env={**self.env, **variables}, cwd=self.home)

    def install(self, version, *arguments):
        own = Path(f"/files/v{version}/install.sh")
        return self.do("sh", own if own.exists() else "/check/install.sh", *arguments, NEWEST=version)

    def packaged(self):
        """The files of the installed package."""
        return self.do("sh", "-c", "{ pacman -Qlq pierhead || dpkg-query -L pierhead || { rpm -q pierhead >&2 && rpm -ql pierhead; }; } 2>/dev/null || true").split()

    def version(self):
        return self.do("pierhead", "--version").split()[-1]

    def play(self, version):
        """Starts the launcher as the user does, presses Play and waits for the runtime."""
        program = "/usr/bin/pierhead" if self.packaged() else self.home / ".local/bin/pierhead"
        try:
            self.speed.play(self.session, program, seen=lambda: self.picture(version))
        except SystemExit as error:
            raise Failed(f"Play did not work: {error}") from None

    def picture(self, name):
        """Waits until there is something to see in the window."""
        file = Path(f"/tmp/pictures/{self.family}-{name}.png")
        file.parent.mkdir(exist_ok=True)
        tool = "magick" if shutil.which("magick") else "convert"
        deadline = time.monotonic() + 15
        while True:
            time.sleep(0.5)
            self.do("import", "-window", "root", file)
            if int(self.do(tool, file, "-format", "%k", "info:")) > 1000:
                return
            if time.monotonic() > deadline:
                raise Failed(f"The window of {name} stayed empty.")


def run(command, **how):
    result = subprocess.run(command, capture_output=True, text=True, check=False, **how)
    if result.returncode:
        raise Failed(f"{' '.join(map(str, command[:3]))}\n{(result.stdout + result.stderr).strip()[-1500:]}")
    return result.stdout.strip()


def theirs(home):
    """Everything of the user that an update has to leave alone."""
    data = home / ".local/share/vi-launcher"
    state = json.loads((data / "state.json").read_text())
    return {
        "runtime": state["preferences"]["selected"],
        "trust": {id: record["accepted"]["sha256"] for id, record in state["installations"]["records"].items()},
        "settings": state["preferences"].get("settings"),
        "folders": json.loads((home / ".config/vi-launcher/host.json").read_text())["runtimeRoots"],
        "saves": {str(path.relative_to(home)): path.read_bytes() for path in (home / "Games").rglob("*.sav")},
        "backups": sorted(path.name for path in (data / "backups").rglob("*.sav")) if (data / "backups").is_dir() else [],
        "mine": (data / "mods" / "mine.txt").read_text(),
    }


def ours(computer):
    """The files of the program in the user's home."""
    share = computer.home / ".local/share"
    return [str(path) for path in [
        computer.home / ".local/bin/pierhead", share / "applications/pierhead.desktop", share / "icons/hicolor/256x256/apps/pierhead.png",
    ] if path.exists()]


def inside(family, old, new, packages):
    """The check itself, in the container. `packages` says which versions are a
    DEB or RPM: none, the new one or both."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        computer = Computer(family, Path(folder))
        mine = computer.home / ".local/share/vi-launcher/mods/mine.txt"
        mine.parent.mkdir(parents=True)
        mine.write_text("a file of the user\n")

        computer.install(old, *(["--package"] if packages == "both" else []))
        expect(computer.version(), old, "The version before was not installed")
        expect((bool(computer.packaged()), bool(ours(computer))), (True, False) if family == "arch" or packages == "both" else (False, True),
               "The version before is not where it belongs (package, home)")
        computer.play(old)
        before = theirs(computer.home)

        # An installed package is updated without asking for one again.
        computer.install(new, *(["--package"] if packages == "new" else []))
        expect(computer.version(), new, "The update did not install the new version")
        expect((bool(computer.packaged()), bool(ours(computer))), (True, False) if family == "arch" or packages else (False, True),
               "The new version is not where it belongs (package, home)")
        computer.play(new)
        after = theirs(computer.home)
        for what, value in before.items():
            if what == "backups":
                if not set(value) <= set(after[what]):
                    raise Failed("A backup is gone after the update.")
            else:
                expect(after[what], value, f"The update changed the user's {what}")

        computer.install(new, "--remove")
        if left := ours(computer) + computer.packaged():
            raise Failed(f"These files of the program are left: {left}")
        if computer.do("sh", "-c", "command -v pierhead || true"):
            raise Failed("The command is still there.")
        expect(theirs(computer.home), after, "Removing the program changed the user's data")
        computer.session.close()


def check(family, old, new, packages, files, pictures):
    """Runs this script in a container of the distribution."""
    began = time.monotonic()
    image, needed = FAMILIES[family]
    folders = [f"{HERE}:/check/qa:ro", f"{HERE.parent / 'install.sh'}:/check/install.sh:ro",
               *([f"{files}:/files/v{new}:ro"] if files else []), *([f"{pictures.resolve()}:/pictures"] if pictures else [])]
    run(["docker", "run", "--rm", "--init",
         # An AppImage is a file system of its own, and Fedora's image loaders
         # run in a sandbox of theirs.
         "--device", "/dev/fuse", "--cap-add", "SYS_ADMIN", "--security-opt", "apparmor=unconfined", "--security-opt", "seccomp=unconfined",
         *sum((["-v", folder] for folder in folders), []),
         image, "sh", "-c", INSIDE.format(needed=needed, family=family, old=old, new=new, packages=packages)])
    return f"{old} installed, updated to {new}, played with both, removed; the data stayed. {time.monotonic() - began:.0f} s"


def signed(files, folder):
    """The folder `files`, or a copy in `folder` that a key made for this check signs."""
    if (files / "SHA256SUMS.sig").exists():
        return files.resolve()
    for file in files.glob("pierhead[-_]*"):
        shutil.copy(file, folder)
    sums, key = folder / "SHA256SUMS", folder / "key.pem"
    sums.write_text("".join(f"{hashlib.sha256(file.read_bytes()).hexdigest()}  {file.name}\n" for file in sorted(folder.iterdir())))
    run(["openssl", "genpkey", "-algorithm", "ed25519", "-out", key])
    run(["openssl", "pkeyutl", "-sign", "-inkey", key, "-rawin", "-in", sums, "-out", f"{sums}.sig"])
    public = run(["openssl", "pkey", "-in", key, "-pubout"])
    script = (HERE.parent / "install.sh").read_text()
    (folder / "install.sh").write_text(re.sub(r"-----BEGIN PUBLIC KEY-----.*?-----END PUBLIC KEY-----", public, script, flags=re.DOTALL))
    key.unlink()
    # The user in the container is another one.
    folder.chmod(0o755)
    return folder


def expect(is_, should, what):
    if is_ != should:
        raise Failed(f"{what}: {is_!r} instead of {should!r}.")


def published():
    """The final releases, newest first, and whether they have DEB and RPM packages."""
    # A token raises the hourly limit, which GitHub's own computers share.
    token = os.environ.get("GH_TOKEN")
    request = urllib.request.Request(RELEASES, headers={"User-Agent": "pierhead-install-check"} | ({"Authorization": f"Bearer {token}"} if token else {}))
    with urllib.request.urlopen(request, timeout=20) as answer:
        return {release["tag_name"].removeprefix("v"): any(asset["name"].endswith(".deb") for asset in release["assets"])
                for release in json.load(answer) if not release["prerelease"] and not release["draft"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("families", nargs="*", metavar="distribution", help=", ".join(FAMILIES))
    parser.add_argument("--old", help="the version that is updated (default: the release before)")
    parser.add_argument("--files", type=Path, help="folder with the files of a release that is not published")
    parser.add_argument("--package", action="store_true", help="install the DEB or RPM package")
    parser.add_argument("--pictures", type=Path, help="save what was on the screen in this folder")
    parser.add_argument("--inside", choices=FAMILIES, help=argparse.SUPPRESS)
    parser.add_argument("--packages", default="", help=argparse.SUPPRESS)
    parser.add_argument("--new", help="the version it becomes (default: the newest release)")
    options = parser.parse_args()
    if options.inside:
        try:
            return inside(options.inside, options.old, options.new, options.packages)
        except Failed as error:
            sys.exit(str(error))
    if unknown := set(options.families) - set(FAMILIES):
        parser.error(f"unknown distribution: {', '.join(sorted(unknown))}")
    if options.pictures:
        options.pictures.mkdir(parents=True, exist_ok=True)
    releases = published()
    files = None
    if options.files:
        images = [match[1] for path in options.files.iterdir() if (match := re.fullmatch(r"pierhead-(.+)-x86_64\.AppImage", path.name))]
        if len(images) != 1:
            parser.error(f"{options.files} does not hold exactly one AppImage")
        copy = tempfile.TemporaryDirectory()
        new, files = images[0], signed(options.files, Path(copy.name))
    else:
        new = options.new or next(iter(releases))
    old = options.old or next(version for version in releases if version != new)
    packages = ("both" if releases.get(old) else "new") if options.package else ""

    failed = False
    chosen = options.families or list(FAMILIES)
    with concurrent.futures.ThreadPoolExecutor(len(chosen)) as pool:
        jobs = {pool.submit(check, family, old, new, packages, files, options.pictures): family for family in chosen}
        for job in concurrent.futures.as_completed(jobs):
            try:
                print(f"ok    {jobs[job]:9} {job.result()}", flush=True)
            except Failed as error:
                failed = True
                print(f"FAIL  {jobs[job]:9} {error}", flush=True)
    sys.exit(failed)


if __name__ == "__main__":
    main()
