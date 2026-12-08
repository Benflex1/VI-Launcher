# Third-party notices

VI Launcher itself is licensed under the Mozilla Public License 2.0
(`LICENSE`), pending owner approval before publication.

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
| `tauri` | MIT |
| `tauri-build` | Apache-2.0 OR MIT |
| `serde` | MIT OR Apache-2.0 |
| `serde_json` | MIT OR Apache-2.0 |
| `sha2` | MIT OR Apache-2.0 |
| `libc` | MIT OR Apache-2.0 |
| `tempfile` | MIT OR Apache-2.0 |

## Frontend dependencies

| Package | License |
| --- | --- |
| `react`, `react-dom` | MIT |
| `@radix-ui/react-slot` | MIT |
| `class-variance-authority` | Apache-2.0 |
| `clsx` | MIT |
| `lucide-react` | ISC |
| `tailwind-merge` | MIT |
| `@tauri-apps/api` | Apache-2.0 OR MIT |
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

OFL font licenses are available at https://openfontlicense.org.

## Artwork and icons

Project artwork and icons are listed with their provenance in
[`docs/ASSETS.md`](docs/ASSETS.md).
