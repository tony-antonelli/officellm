# Third-party software

OfficeLLM includes the software below. Each is used under its own license, and none of those licenses is changed
by the OfficeLLM License. The full license texts ship with each package: in `node_modules/<package>/` for npm
packages, and in the crate sources on crates.io for Rust crates.

## Bundled with the desktop app

| Component | Version | License | Source |
|---|---|---|---|
| Tectonic (LaTeX engine, bundled binary) | 0.17.0 | MIT | https://github.com/tectonic-typesetting/tectonic |
| Tauri and its plugins | 2.x | MIT or Apache-2.0 | https://github.com/tauri-apps/tauri |
| PDF.js (`pdfjs-dist`) | 4.10.38 | Apache-2.0 | https://github.com/mozilla/pdf.js |
| KaTeX | 0.16.x | MIT | https://github.com/KaTeX/KaTeX |
| CodeMirror and Lezer | 6.x | MIT | https://github.com/codemirror |
| marked | 15.x | MIT | https://github.com/markedjs/marked |
| React and React DOM | 19.x | MIT | https://github.com/facebook/react |
| Amplitude SDK (`@amplitude/unified`) | 1.x | MIT | https://github.com/amplitude/Amplitude-TypeScript |
| Newsreader font (`@fontsource-variable/newsreader`) | 5.x | SIL Open Font License 1.1 | https://github.com/productiontype/Newsreader |

## Reels engine

The Reels project type (short vertical videos) is based on the work below. Its license texts ship in
`resources/reels/` and in each reels template's `files/fonts/` folder.

| Component | Version | License | Source |
|---|---|---|---|
| lumreels (reels engine), Copyright (c) 2026 Lumtek | | MIT | `resources/reels/LICENSE-lumreels` |
| three.js | r187 | MIT | https://github.com/mrdoob/three.js |
| GSAP (GreenSock Animation Platform) | 3.15.1 | GreenSock standard "no charge" license | https://gsap.com/standard-license |
| Fonts used by the reels styles (Alfa Slab One, Anton, Baloo 2, Be Vietnam Pro, Bungee, Grenze Gotisch, IBM Plex Mono, JetBrains Mono, Lobster, Lora, Mali, Manrope, Montserrat, Nunito, Oswald, Pacifico, Patrick Hand, Playfair Display, Space Grotesk, Space Mono, VT323) | | SIL Open Font License 1.1 | `content/resources/templates/reels-*/files/fonts/` |

## Rust crates

The desktop app is built from several hundred Rust crates. Almost all are licensed under MIT, Apache-2.0 or both;
the rest use BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, CC0-1.0, CDLA-Permissive-2.0 or MPL-2.0. The
MPL-2.0 crates (`cssparser`, `cssparser-macros`, `dtoa-short`, `option-ext`, `selectors`) are used unmodified, and
their source is available on crates.io. To list every crate and its license:

```bash
cd src-tauri && cargo metadata --format-version 1 | jq -r '.packages[] | "\(.name) \(.version) \(.license)"'
```
