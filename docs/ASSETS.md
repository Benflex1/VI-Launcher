# Asset provenance

Every image, icon, font or other creative asset in the repository must be
recorded here with its author, source and license before it is merged. This
register is intentionally explicit about what is still unknown.

| Asset | Used in | Author / source | License | Status |
| --- | --- | --- | --- | --- |
| `public/basalt.webp` | Background art | Original project artwork (per README) | Not recorded | **Owner to confirm author and license** |
| `public/biscayne.webp` | Background art | Original project artwork (per README) | Not recorded | **Owner to confirm author and license** |
| `public/vice-sunset.webp` | Background art | Original project artwork (per README) | Not recorded | **Owner to confirm author and license** |
| `src-tauri/icons/icon.png` | Application icon | Project asset | Not recorded | **Owner to confirm author and license** |
| `packaging/linux/vi-launcher.svg` | Desktop icon | Project asset | Not recorded | **Owner to confirm author and license** |
| `docs/screenshots/**` | Documentation | Screenshots of this application | Project documentation | OK (contains only the launcher UI) |
| Inter (via `@fontsource-variable/inter`) | Interface | The Inter Project Authors | OFL-1.1 | OK, notice in `THIRD-PARTY-NOTICES.md` |
| Archivo (via `@fontsource-variable/archivo`) | Interface | The Archivo Project Authors | OFL-1.1 | OK, notice in `THIRD-PARTY-NOTICES.md` |
| Yellowtail (via `@fontsource/yellowtail`) | Interface accent | Brian J. Bonislawsky, Astigmatic (AOETI) | Apache-2.0 | OK, notice in `THIRD-PARTY-NOTICES.md` |
| `licenses/Inter-OFL-1.1.txt` | Bundled font license | The Inter Project Authors | OFL-1.1 | OK, copied from the installed package |
| `licenses/Archivo-OFL-1.1.txt` | Bundled font license | The Archivo Project Authors | OFL-1.1 | OK, copied from the installed package |
| `licenses/Yellowtail-Apache-2.0.txt` | Bundled font license | Brian J. Bonislawsky, Astigmatic (AOETI) | Apache-2.0 | OK, copied from the installed package |

No third-party game artwork, logos or fonts are included. References to game or
console titles in text are descriptive compatibility statements only.

## Audit record (2026-12-09)

- Image metadata and strings were checked for embedded author/copyright fields;
  none were present in the WebP artwork or PNG icon.
- UI screenshots were OCR-sampled for `/home/...`, usernames, UIDs and runtime
  paths; none were found.
- The font packages' own `LICENSE` files were verified and copied into
  `licenses/` for distribution with the application.
- The artwork and icon origin/license fields remain **unresolved**. Do not
  replace them with a guessed license; the owner must confirm authorship and
  license before publication.

## Rules

- Do not add an asset without recording its origin and license here.
- Prefer assets that are original or under a permissive license.
- Keep the license text next to the asset when the license requires it.
- Review the branding against trademark policy before a public release.
