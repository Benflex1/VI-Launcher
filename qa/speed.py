#!/usr/bin/env python3
"""Measures the speed targets of docs/V1-PRODUCT-SPEC.md, section 7.

    qa/speed.py                          # the installed pierhead
    qa/speed.py path/to/pierhead         # any other build
    qa/speed.py --json out.json --check  # exit status 1 when a target is missed
    qa/speed.py --only pages             # one part; a full run takes over a minute

The launcher is measured from outside, so any released build can be compared
with any other. It runs in its own X server (Xvfb), D-Bus session, home and
XDG folders, with a synthetic runtime that is imported and trusted already. No
window appears, and no real launcher data, runtime or game is read or changed.

A page counts as usable once the picture has reached the state it settles in.
Times are taken with the desktop's animations turned off, so a fade does not
count as waiting; CPU use at rest is taken with them on, as most users have it.
Xvfb renders in software, so pictures take a little longer here than on a
desktop with a graphics card: the numbers are comparable with each other, and
on the safe side of what a user sees.

Needs Xvfb, dbus-daemon, libX11, libXtst, at-spi2-core and PyGObject.
"""

import argparse
import contextlib
import ctypes
import hashlib
import json
import mmap
import os
import platform
import shutil
import signal
import statistics
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

SCREEN = (1360, 948)  # The launcher's default window and room for a panel, or it would open smaller.
PAGES = ["Play", "Graphics", "Runtimes", "Mods", "Saves", "Diagnostics", "Settings"]
RUNTIME = "speed-probe"
TILE = (64 * 4, 20)  # Bytes and rows of the picture compared at once.
SCROLLBAR = 16  # Pixels at the right edge, where a scrollbar fades by itself.
SAME = 0.995  # Share of equal tiles that makes two pictures the same.
QUIET = 1.0  # Seconds without a change after which a started launcher has settled.
PAGE_QUIET = 0.4  # The same for a page change, which waits for much less.
TICKS = os.sysconf("SC_CLK_TCK")

# Seconds, except where the unit says otherwise. `None` is reported only.
TARGETS = {
    "start, started before": 1.0,
    "start, files not in memory": 2.0,
    "page change, slowest": 0.3,
    "Play pressed to runtime start": 1.0,
}


class Screen:
    """The X server's picture, read from its memory-mapped framebuffer."""

    def __init__(self, folder):
        path = Path(folder) / "Xvfb_screen0"
        with path.open("rb") as file:
            self.map = mmap.mmap(file.fileno(), 0, prot=mmap.PROT_READ)
        header = struct.unpack(">25I", self.map[:100])
        self.width, self.height, self.line = header[4], header[5], header[12]
        self.start = header[0] + header[19] * 12

    def picture(self):
        """One hash per tile, so two pictures can be compared by share."""
        view = self.map
        tiles = []
        for top in range(0, self.height, TILE[1]):
            rows = [
                view[self.start + y * self.line : self.start + (y + 1) * self.line]
                for y in range(top, min(top + TILE[1], self.height))
            ]
            for left in range(0, (self.width - SCROLLBAR) * 4, TILE[0]):
                right = min(left + TILE[0], (self.width - SCROLLBAR) * 4)
                tiles.append(hash(b"".join(row[left:right] for row in rows)))
        return tiles

    def settle(self, since, quiet=QUIET, limit=30.0):
        """Waits until the picture rests. Returns the seconds from `since` to
        the first change and to the first picture equal to the final one."""
        frames = [(time.monotonic(), self.picture())]
        while True:
            now = time.monotonic()
            if now - since > limit:
                raise SystemExit("The picture never settled; is something animated?")
            if len(frames) > 1 and now - frames[-1][0] > quiet:
                break
            if len(frames) == 1 and now - since > limit / 2:
                raise SystemExit("Nothing appeared on the screen.")
            picture = self.picture()
            if picture != frames[-1][1]:
                frames.append((now, picture))
            time.sleep(0.004)
        final = frames[-1][1]
        settled = next(at for at, picture in frames if alike(picture, final))
        return frames[1][0] - since, settled - since


def alike(one, other):
    return sum(a == b for a, b in zip(one, other)) >= SAME * len(other)


class Input:
    """Sends keys and clicks to the launcher's window through the XTEST extension."""

    def __init__(self, display):
        self.x = ctypes.CDLL("libX11.so.6")
        self.test = ctypes.CDLL("libXtst.so.6")
        self.x.XOpenDisplay.restype = ctypes.c_void_p
        self.x.XStringToKeysym.restype = ctypes.c_ulong
        self.x.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
        self.x.XDefaultRootWindow.restype = ctypes.c_ulong
        self.x.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
        self.x.XSetInputFocus.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_ulong]
        self.x.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
        self.x.XFree.argtypes = [ctypes.c_void_p]
        for call in (self.x.XUnmapWindow, self.x.XMapWindow):
            call.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
        self.test.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
        self.test.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p] + [ctypes.c_int] * 3 + [ctypes.c_ulong]
        self.test.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
        self.display = self.x.XOpenDisplay(display.encode())
        if not self.display:
            raise SystemExit("Could not open the X display.")

    def window(self):
        """The largest visible top-level window: there is no window manager."""

        class Attributes(ctypes.Structure):
            _fields_ = [
                ("x", ctypes.c_int), ("y", ctypes.c_int), ("width", ctypes.c_int), ("height", ctypes.c_int),
                ("border_width", ctypes.c_int), ("depth", ctypes.c_int), ("visual", ctypes.c_void_p),
                ("root", ctypes.c_ulong), ("c_class", ctypes.c_int), ("bit_gravity", ctypes.c_int),
                ("win_gravity", ctypes.c_int), ("backing_store", ctypes.c_int),
                ("backing_planes", ctypes.c_ulong), ("backing_pixel", ctypes.c_ulong),
                ("save_under", ctypes.c_int), ("colormap", ctypes.c_ulong), ("map_installed", ctypes.c_int),
                ("map_state", ctypes.c_int), ("all_event_masks", ctypes.c_long),
                ("your_event_mask", ctypes.c_long), ("do_not_propagate_mask", ctypes.c_long),
                ("override_redirect", ctypes.c_int), ("screen", ctypes.c_void_p),
            ]

        root, parent, count = ctypes.c_ulong(), ctypes.c_ulong(), ctypes.c_uint()
        children = ctypes.POINTER(ctypes.c_ulong)()
        self.x.XQueryTree.argtypes = [ctypes.c_void_p, ctypes.c_ulong] + [ctypes.c_void_p] * 4
        self.x.XGetWindowAttributes.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_void_p]
        self.x.XQueryTree(
            self.display, self.x.XDefaultRootWindow(self.display),
            ctypes.byref(root), ctypes.byref(parent), ctypes.byref(children), ctypes.byref(count),
        )
        found = []
        for index in range(count.value):
            attributes = Attributes()
            self.x.XGetWindowAttributes(self.display, children[index], ctypes.byref(attributes))
            if attributes.map_state == 2:
                found.append((attributes.width * attributes.height, children[index]))
        if count.value:
            self.x.XFree(children)
        if not found:
            raise SystemExit("The launcher shows no window.")
        return max(found)[1]

    def focus(self, window):
        self.x.XSetInputFocus(self.display, window, 1, 0)
        self.x.XSync(self.display, 0)

    def press(self, *names):
        codes = [self.x.XKeysymToKeycode(self.display, self.x.XStringToKeysym(name.encode())) for name in names]
        for code in codes:
            self.test.XTestFakeKeyEvent(self.display, code, 1, 0)
        for code in reversed(codes):
            self.test.XTestFakeKeyEvent(self.display, code, 0, 0)
        self.x.XSync(self.display, 0)

    def click(self, x, y):
        self.test.XTestFakeMotionEvent(self.display, -1, x, y, 0)
        for down in (1, 0):
            self.test.XTestFakeButtonEvent(self.display, 1, down, 0)
        self.x.XSync(self.display, 0)

    def show(self, window, visible):
        (self.x.XMapWindow if visible else self.x.XUnmapWindow)(self.display, window)
        self.x.XSync(self.display, 0)


def sha256(path):
    with open(path, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def seed(home, size):
    """A first run that is over: one imported and trusted synthetic runtime,
    with a program as large as a real one, since the launcher hashes it."""
    root = home / "Games" / RUNTIME
    (root / "saves").mkdir(parents=True)
    (root / "saves" / "slot.sav").write_bytes(b"speed probe\n")
    program = root / "game.bin"
    with program.open("wb") as file:
        for _ in range(size):
            file.write(os.urandom(1 << 20))
    wrapper = root / "run.sh"
    wrapper.write_text(
        "#!/bin/bash\n"
        'cd "$VI_INSTALLATION_ROOT" || exit 1\n'
        'printf "%s" "$EPOCHREALTIME" > started.new && mv started.new started\n'
        "exec sleep 600\n"
    )
    wrapper.chmod(0o755)
    descriptor = {
        "version": 2, "id": RUNTIME, "family": "Cnf", "name": "Speed probe", "revision": "1",
        "provenance": "Synthetic runtime of qa/speed.py; not a game", "launchRoot": "environment",
        "wrapper": "run.sh", "wrapperHash": "", "binary": "game.bin", "binaryHash": "",
        "cacheRoot": "cache", "cacheCompatibility": RUNTIME, "profile": RUNTIME, "savePath": "saves",
        "modes": [{"id": "default", "output": "1920x1080", "internal": "1280x720",
                   "upscaler": "none", "quality": "Fixed", "frameGeneration": "Off"}],
        "presets": {"Balanced": "default"}, "options": [], "marker": None, "rayTracing": None,
        "shaderSet": None, "recording": None, "benchmark": None, "shaderPreparation": None,
        "updateReview": None,
    }
    config, data = home / ".config" / "vi-launcher", home / ".local" / "share" / "vi-launcher"
    (config / "runtimes").mkdir(parents=True)
    data.mkdir(parents=True)
    (config / "runtimes" / f"{RUNTIME}.json").write_text(json.dumps(descriptor))
    (config / "host.json").write_text(json.dumps({
        "runtimeRoots": [str(home / "Games")], "gameDirectory": str(root), "execution": "standard",
    }))
    installation = f"{RUNTIME}.{'0' * 16}"
    now = int(time.time())
    # The format of v0.9.0 to v0.9.5; later launchers migrate it.
    (data / "state.json").write_text(json.dumps({
        "version": 1,
        "preferences": {"selected": RUNTIME, "onboarded": True, "keepAwake": False, "performanceProfile": False},
        "active": {RUNTIME: installation},
        "installations": {"records": {installation: {
            "runtimeId": RUNTIME, "root": str(root), "created": now,
            "accepted": {"sha256": sha256(program), "wrapperSha256": sha256(wrapper), "at": now},
        }}},
    }))
    return root


class Session:
    """The private X server, D-Bus session and home the launcher runs in."""

    def __init__(self, folder, size):
        self.folder = folder
        self.home = folder / "home"
        self.home.mkdir()
        run = folder / "run"
        run.mkdir(mode=0o700)
        self.root = seed(self.home, size)
        frame = folder / "frame"
        frame.mkdir()
        read, write = os.pipe()
        self.server = subprocess.Popen(
            ["Xvfb", "-displayfd", str(write), "-screen", "0", f"{SCREEN[0]}x{SCREEN[1]}x24",
             "-fbdir", str(frame), "-nolisten", "tcp",
             # Its monitor is 1280x1024 whatever the screen, and the window would shrink to that.
             "-extension", "RANDR"],
            pass_fds=[write], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        os.close(write)
        with os.fdopen(read) as pipe:
            number = pipe.readline().strip()
        if not number:
            raise SystemExit("Xvfb did not start.")
        self.display = f":{number}"
        self.env = {
            "PATH": os.environ["PATH"], "LANG": "C.UTF-8", "USER": os.environ.get("USER", "user"),
            "HOME": str(self.home), "XDG_RUNTIME_DIR": str(run), "DISPLAY": self.display,
            "GDK_BACKEND": "x11", "XDG_SESSION_TYPE": "x11",
            # dbus-broker needs systemd to start the accessibility registry.
            "ATSPI_DBUS_IMPLEMENTATION": "dbus-daemon",
            "XDG_CONFIG_HOME": str(self.home / ".config"), "XDG_DATA_HOME": str(self.home / ".local/share"),
            "XDG_CACHE_HOME": str(self.home / ".cache"), "XDG_STATE_HOME": str(self.home / ".local/state"),
        }
        self.bus = subprocess.Popen(
            ["dbus-daemon", "--session", "--nofork", "--print-address=1"],
            env=self.env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
        )
        self.env["DBUS_SESSION_BUS_ADDRESS"] = self.bus.stdout.readline().strip()
        self.screen = Screen(frame)
        self.input = Input(self.display)

    def close(self):
        for process in (self.bus, self.server):
            process.terminate()
            process.wait()
        # The desktop's document portal mounts a folder here and ends with the
        # bus, but not at once. The folder cannot be deleted before that.
        mount = str(self.folder / "run" / "doc")
        deadline = time.monotonic() + 3
        while mount in Path("/proc/self/mounts").read_text():
            if time.monotonic() > deadline:
                subprocess.run(["fusermount3", "-u", "-z", mount], check=False)
                break
            time.sleep(0.05)


class Launcher:
    def __init__(self, session, binary, animations=False):
        self.session = session
        settings = session.home / ".config" / "gtk-3.0" / "settings.ini"
        settings.parent.mkdir(exist_ok=True)
        settings.write_text(f"[Settings]\ngtk-enable-animations={int(animations)}\n")
        self.started = time.monotonic()
        self.process = subprocess.Popen(
            [binary], env=session.env, cwd=session.home, start_new_session=True,
            stdout=subprocess.DEVNULL, stderr=(session.folder / "launcher.log").open("ab"),
        )

    def __enter__(self):
        return self

    def __exit__(self, *_):
        # Everything here is disposable, so nothing is asked to end by itself.
        for pid in self.tree():
            with contextlib.suppress(ProcessLookupError):
                os.kill(pid, signal.SIGKILL)
        self.process.wait()

    def tree(self):
        """The launcher and everything it started, WebKit's processes included."""
        parents = {}
        for entry in Path("/proc").iterdir():
            if entry.name.isdigit():
                with contextlib.suppress(OSError):
                    parents[int(entry.name)] = int((entry / "stat").read_text().rpartition(")")[2].split()[1])
        found = [self.process.pid]
        for pid in found:
            found += [child for child, parent in parents.items() if parent == pid]
        return found

    def cpu(self):
        total = 0
        for pid in self.tree():
            with contextlib.suppress(OSError):
                fields = Path(f"/proc/{pid}/stat").read_text().rpartition(")")[2].split()
                total += int(fields[11]) + int(fields[12])
        return total / TICKS

    def memory(self):
        total = 0
        for pid in self.tree():
            with contextlib.suppress(OSError):
                for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
                    if line.startswith("Pss:"):
                        total += int(line.split()[1])
        return total / 1024

    def files(self):
        found = {str(self.process.args[0])}
        for pid in self.tree():
            with contextlib.suppress(OSError):
                for line in Path(f"/proc/{pid}/maps").read_text().splitlines():
                    path = line.split(maxsplit=5)[5:]
                    if path and path[0].startswith("/") and os.path.isfile(path[0]):
                        found.add(path[0])
        return found


def forget(files):
    """Drops files from the page cache, as far as nobody else is using them."""
    for path in files:
        with contextlib.suppress(OSError):
            handle = os.open(path, os.O_RDONLY)
            os.posix_fadvise(handle, 0, 0, os.POSIX_FADV_DONTNEED)
            os.close(handle)


def start(session, binary, files=()):
    forget(files)
    with Launcher(session, binary) as launcher:
        return session.screen.settle(launcher.started)[1]


# Runs in its own process, so its D-Bus connection is the private one.
BUTTON = """
import sys, time, gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

def find(node, name, depth=0):
    # The header's Play tab is a button named Play as well.
    if node is None or depth > 60 or node.get_name() == "Launcher pages":
        return None
    if node.get_role_name() in ("push button", "button") and (node.get_name() or "").strip().lower() == name.lower():
        return node
    for index in range(node.get_child_count()):
        found = find(node.get_child_at_index(index), name, depth + 1)
        if found:
            return found

deadline = time.monotonic() + 5
while time.monotonic() < deadline:
    try:
        button = find(Atspi.get_desktop(0), sys.argv[1])
        if button and button.get_state_set().contains(Atspi.StateType.SENSITIVE):
            box = button.get_extents(Atspi.CoordType.WINDOW)
            print(box.x + box.width // 2, box.y + box.height // 2)
            sys.exit(0)
    except gi.repository.GLib.Error:
        pass
    time.sleep(0.1)
sys.exit(sys.argv[1] + " is not on the page or cannot be pressed.")
"""


def button(session, name):
    """The middle of the enabled button with this name."""
    result = subprocess.run(
        [sys.executable, "-I", "-c", BUTTON, name], env=session.env, cwd=session.home, capture_output=True, text=True,
    )
    if result.returncode:
        log = (session.folder / "launcher.log").read_text()[-1500:]
        raise SystemExit(f"{result.stderr.strip()}\nThe launcher said:\n{log}")
    return [int(part) for part in result.stdout.split()]


def play(session, binary, seen=lambda: None):
    """Presses Play and returns how long the runtime took to start. `seen` is
    called when the page is there."""
    marker = session.root / "started"
    marker.unlink(missing_ok=True)
    with Launcher(session, binary) as launcher:
        session.screen.settle(launcher.started)
        at = button(session, "Play")
        seen()
        pressed = time.time()
        session.input.click(*at)
        deadline = time.monotonic() + 10
        while not marker.exists():
            if time.monotonic() > deadline:
                raise SystemExit("Play was pressed, but the runtime never started.")
            time.sleep(0.01)
        return float(marker.read_text()) - pressed


def pages(session, launcher, rounds):
    slowest = {}
    session.input.focus(session.input.window())
    for _ in range(rounds):
        for index in [*range(1, len(PAGES)), 0]:
            pressed = time.monotonic()
            session.input.press("Alt_L", str(index + 1))
            _, settled = session.screen.settle(pressed, PAGE_QUIET)
            slowest.setdefault(PAGES[index], []).append(settled)
    return {page: statistics.median(times) for page, times in slowest.items()}


def rest(launcher, seconds):
    before, at = launcher.cpu(), time.monotonic()
    time.sleep(seconds)
    return 100 * (launcher.cpu() - before) / (time.monotonic() - at)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("binary", nargs="?", default=shutil.which("pierhead"))
    parser.add_argument("--only", choices=["start", "pages", "rest", "play"], help="measure one part")
    parser.add_argument("--runs", type=int, default=5, help="starts and plays measured (default 5)")
    parser.add_argument("--idle", type=int, default=10, help="seconds of rest measured (default 10)")
    parser.add_argument("--program", type=int, default=150, metavar="MB", help="size of the runtime's program (default 150)")
    parser.add_argument("--json", type=Path, help="also write the results to this file")
    parser.add_argument("--check", action="store_true", help="fail when a target is missed")
    options = parser.parse_args()
    if not options.binary or not os.access(options.binary, os.X_OK):
        parser.error("no launcher found; name its executable")
    for tool in ("Xvfb", "dbus-daemon"):
        if not shutil.which(tool):
            parser.error(f"{tool} is not installed")
    binary = os.path.realpath(options.binary)

    def wanted(part):
        return options.only in (None, part)

    results = {}
    with tempfile.TemporaryDirectory(prefix="vi-speed-", dir=os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) as folder:
        session = Session(Path(folder), options.program)
        try:
            # Fills the caches, and proves that what is timed below is the Play
            # page with a Play button that works, not an error message.
            with Launcher(session, binary) as launcher:
                session.screen.settle(launcher.started)
                button(session, "Play")
                files = launcher.files()
            if wanted("start"):
                results["start, started before"] = statistics.median(
                    start(session, binary) for _ in range(options.runs))
                results["start, files not in memory"] = statistics.median(
                    start(session, binary, files) for _ in range(options.runs))
            if wanted("pages"):
                with Launcher(session, binary) as launcher:
                    session.screen.settle(launcher.started)
                    changes = pages(session, launcher, 2)
                results["page change, slowest"] = max(changes.values())
                results |= {f"page change, {page}": value for page, value in changes.items()}
            if wanted("rest"):
                with Launcher(session, binary, animations=True) as launcher:
                    time.sleep(4)
                    results["CPU at rest on Play (%)"] = rest(launcher, options.idle)
                    results["memory on Play (MiB)"] = launcher.memory()
                    session.input.show(session.input.window(), False)
                    time.sleep(2)
                    results["CPU while minimised (%)"] = rest(launcher, options.idle)
            if wanted("play"):
                results["Play pressed to runtime start"] = statistics.median(
                    play(session, binary) for _ in range(options.runs))
        finally:
            session.close()

    print(f"{binary} on {platform.machine()}, {os.cpu_count()} threads")
    missed = []
    for name, value in results.items():
        target = TARGETS.get(name)
        unit = "" if name.endswith(")") else " s"
        verdict = ""
        if target is not None:
            verdict = f"target {target:g}{unit}, " + ("met" if value <= target else "MISSED")
            if value > target:
                missed.append(name)
        print(f"  {name:<34} {value:8.2f}{unit:<3} {verdict}")
    if options.json:
        options.json.write_text(json.dumps({"binary": binary, "results": results}, indent=2) + "\n")
    return 1 if options.check and missed else 0


if __name__ == "__main__":
    sys.exit(main())
