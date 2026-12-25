# Third-party notices

VI Launcher itself is licensed under the Mozilla Public License 2.0
(`LICENSE`). The project owner approved this license for the v0.5.0-alpha.1
release. Project artwork and icons are AI-generated for this project by the
owner and released under the same license; see `docs/ASSETS.md`.

This file lists the direct third-party dependencies and their licenses. Exact
versions are pinned in `src-tauri/Cargo.lock` and `package-lock.json`; the
transitive dependency trees and their full license texts are available from
those lockfiles.

VI Launcher does not bundle or redistribute game runtimes. Runtime executables,
wrappers, shaders and game files are installed by the user or downloaded from
their own upstream projects, and are covered by those projects' licenses.

## Rust dependencies

| Crate | License |
| --- | --- |
| `tauri`, `tauri-build` | Apache-2.0 OR MIT |
| `tauri-plugin-dialog` | Apache-2.0 OR MIT |
| `serde`, `serde_json` | MIT OR Apache-2.0 |
| `sha2`, `libc`, `tempfile`, `flate2`, `tar` | MIT OR Apache-2.0 |
| `base64`, `image`, `toml` | MIT OR Apache-2.0 |
| `ed25519-dalek` | BSD-3-Clause |
| `zip` | MIT |

## Frontend dependencies

| Package | License |
| --- | --- |
| `react`, `react-dom` | MIT |
| `@radix-ui/react-slot` | MIT |
| `class-variance-authority` | Apache-2.0 |
| `clsx` | MIT |
| `lucide-react` | ISC |
| `tailwind-merge` | MIT |
| `@tauri-apps/api`, `@tauri-apps/plugin-dialog` | Apache-2.0 OR MIT |
| `@fontsource-variable/inter`, `@fontsource-variable/archivo` | OFL-1.1 |
| `@fontsource/yellowtail` | Apache-2.0 |
| `vite`, `@vitejs/plugin-react` | MIT |
| `tailwindcss`, `@tailwindcss/vite` | MIT |
| `typescript` | Apache-2.0 |
| `@tauri-apps/cli` | Apache-2.0 OR MIT |

## Fonts

The interface loads these fonts through Fontsource packages:

| Font | License | Attribution |
| --- | --- | --- |
| Inter | OFL-1.1 | Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter) |
| Archivo | OFL-1.1 | Copyright 2020 The Archivo Project Authors (https://github.com/Omnibus-Type/Archivo) |
| Yellowtail | Apache-2.0 | Copyright (c) 2011 by Brian J. Bonislawsky DBA Astigmatic (AOETI) |

Full font license texts are kept in `licenses/` and shipped with the
application. OFL font licenses are also available at
https://openfontlicense.org.

## System libraries

The Linux packages link against system WebKitGTK, GTK 3, libsoup, OpenSSL and,
optionally, libayatana-appindicator. These are not bundled by the Arch package
and remain under their own distribution licenses. The AppImage bundles the GTK
and WebKit runtime libraries it needs; their licenses are those of the
corresponding upstream projects.

## Artwork and icons

Project artwork and icons are listed with their provenance in
[`docs/ASSETS.md`](docs/ASSETS.md).
