# Installation

Pierhead is a Linux desktop application, called VI Launcher up to 0.10. The
release artifacts are built from the tagged commit and published on the
[GitHub release](https://github.com/Benflex1/VI-Launcher/releases/tag/v0.12.0).
They never contain game runtimes, game files or shaders.

Source: <https://github.com/Benflex1/VI-Launcher>.

## One command

```bash
curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh
```

[The script](../install.sh) takes the pacman package on Arch and its relatives
and the AppImage everywhere else, which it puts into `~/.local/bin` with an entry
in the application menu. It checks the release's signature and the file's
checksum first. Run it again to update, or with `| sh -s -- --remove` to
uninstall; settings, saves and runtimes stay.

On Debian, Ubuntu, Fedora and openSUSE you can have a package of your system
instead, from 0.12 on:

```bash
curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh -s -- --package
```

| | AppImage | DEB or RPM package |
| --- | --- | --- |
| Download | 85 MB | 8 MB, and WebKitGTK from your distribution if it is missing |
| Installing and updating | without a password | your system asks for your password |
| Security updates of WebKitGTK | with a new version of Pierhead | with your system |

The package takes the place of an AppImage that the command installed before.
Systems that take no packages, like SteamOS, Bazzite and Silverblue, use the AppImage.

The sections below do the same by hand.

## AppImage

```bash
curl -fLO https://github.com/Benflex1/VI-Launcher/releases/download/v0.12.0/pierhead-0.12.0-x86_64.AppImage
curl -fLO https://github.com/Benflex1/VI-Launcher/releases/download/v0.12.0/SHA256SUMS
sha256sum -c SHA256SUMS --ignore-missing
chmod +x pierhead-0.12.0-x86_64.AppImage
./pierhead-0.12.0-x86_64.AppImage
```

If your distribution has no FUSE (`fusermount3`), run the AppImage with
`--appimage-extract-and-run`. The AppImage is built in a pinned Ubuntu 22.04 container (glibc 2.35
baseline) and bundles GTK/WebKit libraries, but it still needs the host's normal
GTK 3 runtime dependencies: X11 or Wayland client libraries, OpenGL, OpenGL ES,
EGL and GBM, fontconfig, freetype, harfbuzz, fribidi, expat, xcb,
`shared-mime-info` and the graphics driver. Every desktop has them; a window that
stays empty or closes at once on a small installation means that one is missing. It
also uses the host audio stack, desktop portal and WebKit data. It is not a
self-contained runtime environment and is not intended for a bare server or a
slim container without a desktop graphics stack.

Requirements: Linux x86_64 with a Wayland or X11 session, GTK 3 and WebKitGTK
4.1 (bundled in the AppImage), `librsvg`, OpenSSL, and a runtime you install
yourself. For native file dialogs install `xdg-desktop-portal` plus the
implementation for your desktop (`xdg-desktop-portal-kde` on Plasma,
`xdg-desktop-portal-gtk` on GTK desktops). Without a portal you can type the
path directly into the folder field.

## DEB and RPM packages

For Debian 12, Ubuntu 22.04, Fedora 44, openSUSE Tumbleweed and newer. Download
the file for your system and `SHA256SUMS` from the
[release page](https://github.com/Benflex1/VI-Launcher/releases/latest), then:

```bash
sha256sum -c SHA256SUMS --ignore-missing
sudo apt install ./pierhead_*_amd64.deb                              # Debian, Ubuntu
sudo dnf install ./pierhead-*.x86_64.rpm                             # Fedora
sudo zypper install --allow-unsigned-rpm ./pierhead-*.x86_64.rpm     # openSUSE
```

The files themselves carry no signature of a package manager. What proves them is
`SHA256SUMS`, which is signed: the command at the top and the launcher check that
signature before they install anything.

## Arch Linux package

The source tarball is a release asset; the `PKGBUILD` lives in the repository.
This downloads the tarball, compares it with the checksum in the `PKGBUILD` and
builds it:

```bash
cd packaging/arch
makepkg -si
```

Or install the published package directly:

```bash
curl -fLO https://github.com/Benflex1/VI-Launcher/releases/download/v0.12.0/pierhead-0.12.0-1-x86_64.pkg.tar.zst
sha256sum -c SHA256SUMS --ignore-missing
sudo pacman -U pierhead-0.12.0-1-x86_64.pkg.tar.zst
```

Install `libayatana-appindicator` too if you want the tray icon. Releases up to
`v0.9.3` exit at start without it
([#16](https://github.com/Benflex1/VI-Launcher/issues/16)); later releases
start without a tray instead.

Hard dependencies: `webkit2gtk-4.1`, `gtk3` and
`hicolor-icon-theme`. Optional dependencies: `libayatana-appindicator` (tray),
`xdg-desktop-portal` and a desktop implementation (native dialogs),
`bubblewrap` (blocks the game's network, sandbox), `polkit` (password prompt when
the launcher installs packages a runtime needs), `systemd` (scopes and
notifications), `power-profiles-daemon` and `kde-inhibit` (gameplay holds),
`curl` (upstream downloads), `libarchive` (offline source builds).

## Build from source

Requirements: Rust 1.98.1 (pinned by `rust-toolchain.toml`), Node.js 22.12+ and
npm, `pkg-config`, plus the WebKitGTK 4.1/GTK 3 development packages. On Arch:

```bash
sudo pacman -S --needed base-devel nodejs npm rustup pkgconf \
  webkit2gtk-4.1 gtk3 librsvg openssl
rustup toolchain install
npm ci
npm run tauri build
```

Release-candidate artifacts can be produced reproducibly from a committed tree:

```bash
scripts/make-release-tarball.sh release-artifacts
scripts/package-appimage.sh release-artifacts
scripts/package-deb-rpm.sh release-artifacts   # packs the same program; needs dpkg-dev and rpm
scripts/pin-arch-checksum.sh        # from a clean tagged commit
```

The source tarball is deterministic for a given commit. The AppImage is
checksummed but not bit-for-bit reproducible because Tauri's bundler embeds
tooling and timestamps; compare the published SHA-256 instead.

## First run

1. Pierhead looks for your game: the folder with `game_scarlett_master.exe`
   and `shaders.rpf`, up to five folders below your home folder or a local disk.
   Hidden folders and network drives are left out. If it finds several copies or
   none, choose the folder yourself. Then it looks for a supported runtime in and
   around it, imports it and selects it. Nothing there is moved, run or changed.
2. If no supported runtime is found, it offers the one for your computer, or the
   PengVIn you already have. Confirm its safety warning, and it is installed with
   everything it needs. **Choose another** shows the other runtimes, and
   **I already have a runtime** takes the
   folder of a runtime you installed. Supported reviewed layouts are recognised from the selected
   folder or its installation root. For any other build, place a
   `vi-runtime.json` descriptor in the folder and select it. Its wrapper should
   start the installation in `$VI_INSTALLATION_ROOT` and the descriptor should
   declare `"launchRoot": "environment"`. Reviewed CNF and Victory layouts play
   only from `~/Games`, the folder their wrappers start.
3. The screen goes to Play when that is done. Tick **Tell me about new versions**
   before if you want it to look for new versions of Pierhead, runtimes and mods
   once a day; you can change it in the settings. Graphics start from a recommendation for your hardware;
   changes on the Graphics page are saved at once.
4. Play starts a supervised session and backs up the runtime's saves first.
   A build that differs from the reviewed one asks once before it runs.
   Runtimes you install or import are trusted when you confirm their safety
   warning, and Play does not ask again.

Data from an earlier launcher installation is offered for import on the same
screen; the original is never changed.

The launcher stores configuration in
`${XDG_CONFIG_HOME:-~/.config}/vi-launcher` and data (settings, sessions,
backups, reports) in `${XDG_DATA_HOME:-~/.local/share}/vi-launcher`, under its
first name, so that an update finds everything. Removing the
application does not delete these directories; remove them manually only after
backing up anything you want to keep.

## Start a runtime from the desktop menu or Steam

On the **Runtimes** page, the menu of a runtime has **Add to the desktop menu**
and **Add to Steam**. The new entry opens Pierhead, chooses the runtime and
presses Play, with the same checks, mods and backup as always. When the game
ends normally, Pierhead closes too. If something is missing or went wrong, it
stays open and says what.

- Steam has to be closed while an entry is added or removed: it would write its
  own list back. The entry goes to the account that was used last, with pictures
  for the library. The list from before is kept beside it as
  `shortcuts.vdf.before-pierhead`. Steam from Flatpak or Snap cannot start
  programs outside of its sandbox, so there is nothing to add to.
- The same menu removes an entry. Deleting or removing the runtime does too, for
  Steam the next time Pierhead starts while Steam is closed. When the AppImage
  moves, the entries follow it at its next start.
- `pierhead --play <runtime ID>` is what they run. While Pierhead is open, it
  passes the request on and stays until the game ends; ending it stops the game.

## On a handheld or a TV

Pierhead can be used with a controller, and in Steam's gaming mode it fills the
screen with larger text. Elsewhere, turn on **Settings → Full screen**.

To have it in gaming mode, switch to the desktop once, install it and choose the
game's folder: the window for choosing a folder cannot be used with a controller.
Then use **Add to Steam** for a runtime, which starts the game at once, or add
Pierhead itself in Steam under **Games → Add a Non-Steam Game**.

## Updating

**Settings → Open updates** lists what has a newer version, with what is new in
it: Pierhead, your runtimes and your mods. Update them one by one or with **Update
all**; saves and settings stay, and runtimes and mods can go back to the version
before. The number of updates is also in the lower left corner.

For Pierhead, **Update and restart** does it: the launcher downloads the
new version, checks its signature, puts it in place and starts it. An AppImage is
replaced where it is, after the new one has started once, and the old one is kept
in the data folder. A package goes through the package manager of your system,
which asks for your password. The same page can look for new versions once a day, for Pierhead
only or for everything, and an AppImage can install new versions of itself; both are
off until you choose them. Runtimes and mods are only updated when you click.

A copy that you built yourself cannot do that. It shows the command from the top
of this page instead.

Releases up to 0.9.6 only tell you about a new version. Run the command once to
get from there to the newest one; for an AppImage of yours, give it the path:

```bash
curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh -s -- ~/Applications/VI-Launcher.AppImage
```

### What happens to your data

**From VI Launcher (0.10 and older) to Pierhead:** the update in the launcher and
the command do it. Your runtimes, saves, settings and mods stay where they are.

- Arch package: pacman replaces `vi-launcher` with `pierhead`. If you install the
  package yourself, it asks whether to remove `vi-launcher`; answer yes.
- An AppImage keeps the place and file name you gave it. The one that the command
  put into `~/.local/bin` becomes `pierhead` the next time you run the command.

The command `vi-launcher` and icons pinned to a panel start Pierhead.

On first start, the launcher validates its existing preferences, session
history, runtime and installation records, archived-recording IDs, mod profiles
and `host.json`, then upgrades them to the current schema. Original bytes are copied
to `vi-launcher/migrations/from-<old>-to-<new>-<timestamp>/` first, and an
interrupted upgrade is recovered from `migrations/pending.json` on the next
start. Malformed data or data written by a newer launcher stops startup with a
native dialog and stderr message without changing anything. If the message says
the data belongs to a newer launcher, update instead of downgrading.

**Downgrading is not supported in place.** After an upgrade, v0.5.0-alpha.1
cannot read the schema-2 session history or host configuration. To downgrade,
close the newer launcher and restore the pre-migration documents from
`migrations/from-1-to-2-*/`. See [DATA-MIGRATION.md](DATA-MIGRATION.md) for the
contract and recovery steps.

## Verification

Every published artifact has a SHA-256 checksum in `SHA256SUMS`. Verify all
downloaded files before running them:

```bash
sha256sum -c SHA256SUMS
```

From 0.9.6 on, `SHA256SUMS` is signed. `install.sh` and the launcher check that by
themselves. By hand, with the key from
[`packaging/release-key.pem`](../packaging/release-key.pem):

```bash
openssl pkeyutl -verify -pubin -inkey release-key.pem -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig
```

The checksum proves the download was not corrupted or altered in transit. It
does not by itself prove that a runtime downloaded from an upstream project is
safe.

Artifacts produced by the release workflow also have GitHub build-provenance
attestations. After downloading an attested release, verify it with:

```bash
gh attestation verify <artifact> --repo Benflex1/VI-Launcher
```

Artifacts from v0.7.0 on are attested by the release workflow. Older
v0.5.0-alpha.1 and v0.5.0-alpha.2 artifacts may predate the current run; use
their published SHA-256 checksums and attestations where present. See [RELEASE-SECURITY.md](RELEASE-SECURITY.md) for the release
workflow, dependency audits and remaining limitations.
