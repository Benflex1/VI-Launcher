<div align="center">
  <img src="src-tauri/icons/icon.png" width="96" alt="Pierhead logo" />

  <h1>Pierhead</h1>

  <p>Called VI Launcher up to 0.10. Runtimes, saves, settings and mods stay where they are.</p>

  <p><strong>An independent Linux desktop launcher and runtime manager for Xbox Series compatibility runtimes.</strong></p>

  <p>Import existing runtimes, keep their settings and saves isolated, and supervise play — without bundling game files or runtime binaries.</p>

  <p>
    <a href="https://github.com/Benflex1/VI-Launcher/releases/latest">
      <img src="https://img.shields.io/badge/Download-v0.13.0-ff5f8f?style=for-the-badge&logo=github&logoColor=white" alt="Download Pierhead v0.13.0" />
    </a>
  </p>

  <p>
    <a href="https://github.com/Benflex1/VI-Launcher/actions/workflows/ci.yml"><img src="https://github.com/Benflex1/VI-Launcher/actions/workflows/ci.yml/badge.svg" alt="CI status" /></a>
    <a href="https://github.com/Benflex1/VI-Launcher/releases"><img src="https://img.shields.io/github/v/release/Benflex1/VI-Launcher?include_prereleases&label=release" alt="Latest release" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/github/license/Benflex1/VI-Launcher?label=license" alt="MPL-2.0 license" /></a>
    <img src="https://img.shields.io/badge/platform-Linux%20x86__64-6b5bd6?logo=linux&logoColor=white" alt="Linux x86_64" />
  </p>
</div>

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/play.webp" alt="Play page: a white convertible on a beach street at sunset, the Play button, the runtime, mods and quick settings" /></td>
    <td width="50%"><img src="docs/screenshots/runtimes.webp" alt="Runtimes page: a list of runtimes with their pictures, and the details of the selected one" /></td>
  </tr>
  <tr>
    <td align="center"><sub>Play: one button, with the runtime, mods and quick settings below it</sub></td>
    <td align="center"><sub>Runtimes: install, update or use one you already have</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/mods.webp" alt="Mods page: a grid of mods with pictures, search, kinds and sorting" /></td>
    <td width="50%"><img src="docs/screenshots/mod.webp" alt="The page of one mod: pictures, Install, what installing it does, and its data" /></td>
  </tr>
  <tr>
    <td align="center"><sub>Mods: browse, search and install in one click</sub></td>
    <td align="center"><sub>A mod: what Install does is said before you press it</sub></td>
  </tr>
</table>

<p align="center"><sub>Screenshots with example data; the mods in them do not exist. No game or runtime binary is included.</sub></p>

## Why Pierhead

- **Import-first by design.** Point the launcher at an existing runtime folder. Supported reviewed layouts are recognised automatically from the folder or its installation root; other builds use a `vi-runtime.json` descriptor. Importing does not move or execute its files, and nothing is bundled or redistributed.
- **Isolation per runtime.** Multiple installations can coexist with separate graphics settings and save profiles.
- **Supervised sessions.** Live FPS, frame time, memory and GPU telemetry; graceful Stop; an optional memory watchdog; optional screen-awake and performance-profile holds.
- **Save safety.** A backup is taken before play, restore is atomic and keeps a pre-restore copy, and saves can be migrated additively into an isolated profile.
- **Privacy by default.** No telemetry. Diagnostic reports are generated only on request and redact local paths, usernames, hostnames and sensitive configuration. By itself the launcher only reads public files of this repository: the list of installable runtimes, at most once an hour when you open a page that shows it, and, if you turn on the daily check, the release list of the launcher. The daily check asks the projects of your runtimes and mods too if you choose that, and so does **Check for updates**. When you browse mods, or open the Mods page with mods from there, it reads aVIary's public list of mods and their pictures from GitHub, and for native runtimes also the PengVIn community list from GTAHub and its mods’ pictures from GitHub, and what you install. No request sends an identifier or anything about you or your computer. A launcher update is downloaded when you ask for it, or by itself if you choose that.
- **Mods without the bookkeeping.** Find a mod under **Mods → Browse** and install it with everything it needs in one click, or add an archive you have; Play prepares it, keeps modded saves apart from vanilla saves and never falls back to vanilla silently. Mods load on runtimes with a verified mod contract and on trusted runtimes that load mods themselves, such as LarpCity.

## Features

- Runtime discovery across configurable folders, in-place import, automatic recognition of supported reviewed layouts and multiple installations per runtime.
- Per-runtime graphics presets that say what they give up, quick settings on Play with Undo, advanced options and hardware-aware recommendations.
- Session history, standalone telemetry/benchmark import and privacy-safe report export.
- Save backup, restore (including modded saves), migration, retention and disk-usage controls.
- A mod browser with search, kinds and pictures. Runtimes that load Windows mods get a list its curators sign. Native Linux runtimes get the mods of PengVIn's community, which nobody vouches for; the launcher links their code and builds them for you in a container. PengVIn also gets standalone VISE Luau scripts from the signed list. Mods can be updated one at a time or all at once, and a set of mods can be shared as one line of text.
- A mod library with profiles, conflict and load-order checks and per-version code consent, and a Mods On/Off switch on Play.
- Versioned launcher data with atomic upgrades, byte-for-byte migration backups and interrupted-migration recovery.
- Optional Bubblewrap sandboxing and systemd scopes; a requested sandbox that fails is reported, never silently bypassed.
- Start a runtime straight from the desktop menu or your Steam library, with the same checks as Play.
- Everything works with a controller. On a handheld or a TV it fills the screen with larger text, by itself in Steam's gaming mode.
- Portable AppImage, packages for Arch, Debian, Ubuntu, Fedora and openSUSE, and a deterministic source tarball.
- One page for everything that has a newer version: Pierhead, runtimes and mods, with what is new in each and **Update all**. An opt-in daily check looks for them.
- Launcher updates in one click, with stable and pre-release channels. Only files with the project's signature are installed, and an AppImage can keep itself current if you choose that.

## Getting started

1. **Install** it with one command. It takes the pacman package on Arch and its relatives and the AppImage everywhere else, and checks the signature first. Add `-s -- --package` at the end for a DEB or RPM package:

   ```bash
   curl -fsSL https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/install.sh | sh
   ```

   Or download the [file for your system](https://github.com/Benflex1/VI-Launcher/releases/latest) yourself and verify `SHA256SUMS`.
2. Have the game files on a disk of this computer. A **runtime** comes from its own project: the launcher installs one for you, or uses one you have.
3. Finish the first-run setup: the launcher finds your game and offers the runtime for your computer. You can also open the **Runtimes** tab later to install another community runtime in one click or to use a runtime folder you already have. Nothing is moved or executed during import.
4. Review **Graphics**; changes are saved automatically.
5. Start **Play** and stop the session from the launcher.

See the [installation guide](docs/INSTALL.md) for dependencies, first-run steps and checksum commands. If something goes wrong, start with [Troubleshooting](docs/TROUBLESHOOTING.md).

## Platform support

| Platform | Status |
| --- | --- |
| **Linux x86_64** — Wayland or X11 | **Released** (v0.13.0) — AppImage, packages for Arch, Debian, Ubuntu, Fedora and openSUSE, source build |
| **Windows, macOS, ARM** | **Not planned** |

## Runtime support

Pierhead is an import-first launcher. It does not include or download game files, runtime binaries or shaders.

| Runtime source | What to expect |
| --- | --- |
| **CNF** with a matching reviewed descriptor | Discovery/import; reviewed integrity pins are checked before launch |
| **VIctory-xmem** with a matching reviewed descriptor | Discovery/import; reviewed integrity pins are checked before launch |
| **Supported reviewed layout without a descriptor** | The folder or its installation root is recognised on import; nothing is executed and reviewed pins still apply |
| **Other builds** | Import in place with a `vi-runtime.json` descriptor. The build remains user-supplied; launch only code you trust. |
| **VIctory Flatpak layouts** | Import-only |
| **LarpCity, VIctory Bogdy** | One-click install of the newest release from the Runtimes tab, or of another version, checked against the SHA-256 the project publishes on its forge (LarpCity on git.larpcity.xyz, VIctory Bogdy on git.victorybogdy.com). `umu-run` and a Proton come along when they are missing. LarpCity can instead be built from source on your computer (missing build tools come along; about 4 GB). User-supplied: make sure you trust the project first |
| **PengVIn** (native Linux, no Proton) | One already on this computer is used in one click, with its saves and settings. Otherwise one click builds the newest release, or a version you choose, from the source its maintainer signed, without a Radicle client (missing build tools come along; about 6 GB). User-supplied: make sure you trust the project first |

A checksum proves transport integrity, not that a runtime is safe. Installed and imported runtimes are user-supplied code.

## Release status and limitations

- Linux x86_64 only. Windows is not planned.
- Runtime installs cover three community projects. Nobody reviews them: the launcher warns you to make sure a project is safe before it installs it, and that confirmation is the only one.
- Imported runtimes are user-supplied code. Importing does not sandbox them; sandboxing is optional and never silently downgraded.
- VIctory Flatpak layouts are import-only.
- The AppImage is portable but not self-contained: it needs the host GTK 3, X11/Wayland, OpenGL/EGL/GBM and graphics stack.
- Artifacts from v0.7.0 on are built by the release workflow and carry GitHub build-provenance attestations; verify them with `gh attestation verify`. The v0.5.0-alpha.1 artifacts are unsigned; verify their published SHA-256 checksums. See [release security](docs/RELEASE-SECURITY.md).
- One previous version of each runtime is kept to go back to. Older ones are downloaded or built again.

See the [roadmap](ROADMAP.md) for the current focus and [release notes](docs/RELEASE-NOTES-v0.13.0.md) for this build.

## Community and contributing

- **Questions, feedback and showcase:** [GitHub Discussions](https://github.com/Benflex1/VI-Launcher/discussions)
- **Bugs and feature requests:** use the [issue templates](https://github.com/Benflex1/VI-Launcher/issues/new/choose)
- **Runtime support reports:** use the runtime support template with the layout and error details; never attach game files or runtime binaries.
- **Translations:** a language is one file; see [docs/TRANSLATING.md](docs/TRANSLATING.md).
- **Code, docs and testing:** read [CONTRIBUTING.md](CONTRIBUTING.md).

## Development

Technical setup, build commands and checks live in [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/INSTALL.md](docs/INSTALL.md). The application is built with Rust, Tauri, React and WebKitGTK. Please keep runtime binaries, game files, shader caches and unlicensed assets out of the repository.

## Documentation

- [Installation and first run](docs/INSTALL.md)
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [Release notes](docs/RELEASE-NOTES-v0.13.0.md)
- [Testing guide](docs/TESTING-GUIDE.md)
- [Compatibility matrix](docs/COMPATIBILITY-MATRIX.md)
- [Known limitations](docs/KNOWN-LIMITATIONS.md)
- [Roadmap](ROADMAP.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Frontend regression testing](docs/FRONTEND-TESTING.md)
- [Translating Pierhead](docs/TRANSLATING.md)
- [Release security and artifact authenticity](docs/RELEASE-SECURITY.md)
- [Persistent data and migration contract](docs/DATA-MIGRATION.md)
- [Runtime integration checklist](docs/RUNTIME-INTEGRATION.md)
- [Runtime list](docs/RUNTIME-LIST.md)
- [Mod catalogue](docs/MOD-CATALOGUE.md)
- [Asset provenance](docs/ASSETS.md)
- [Third-party notices](THIRD-PARTY-NOTICES.md)

## License and independence

Pierhead is an independent project, not affiliated with or endorsed by Rockstar Games, Take-Two Interactive, Microsoft, or any runtime project. Game and console names are descriptive compatibility references only.

Pierhead is licensed under the [Mozilla Public License 2.0](LICENSE). Project artwork and icons are AI-generated for this project by the owner and released under the same license; see [docs/ASSETS.md](docs/ASSETS.md).
