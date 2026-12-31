<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./.github/assets/brand/plinth-on-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="./.github/assets/brand/plinth-on-light.svg" />
    <img src="./.github/assets/brand/plinth.svg" alt="Plinth" width="240" />
  </picture>

  <p><b>A native Rust Markdown editor — live WYSIWYG formatting, zero WebView, 120Hz speed.</b></p>
  <p><i>Edit directly on the typeset page without syntax jumping. Open 5,000 LaTeX formulas in 51 MB of memory, search 10,000 notes in 16.3 ms, and keep plain <code>.md</code> files in any folder.</i></p>

  <p>
    English ·
    <a href="./docs/zh-CN/README.md">简体中文</a> ·
    <a href="./docs/zh-TW/README.md">繁體中文</a> ·
    <a href="./docs/ja/README.md">日本語</a> ·
    <a href="./docs/ko/README.md">한국어</a>
  </p>

  <p>
    <a href="https://plinthwrite.com">Try Live in Browser</a> ·
    <a href="https://plinthwrite.com">Website</a> ·
    <a href="https://docs.plinthwrite.com/docs">Docs</a> ·
    <a href="https://github.com/DEEIX-AI/plinth/releases/latest">Download</a> ·
    <a href="https://x.com/Loosand12345">X</a> ·
    <a href="mailto:contact@plinthwrite.com">Contact</a>
  </p>

  <p>
    <a href="./LICENSE"><img alt="GPL-3.0-or-later" src="https://img.shields.io/badge/License-GPL--3.0--or--later-415CFE?style=flat-square" /></a>
    <img alt="Rust Native" src="https://img.shields.io/badge/Rust-Native%20(No%20WebView)-b7410e?style=flat-square" />
    <img alt="Platforms" src="https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux-555?style=flat-square" />
  </p>
</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./.github/assets/readme-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="./.github/assets/readme-home.webp" />
    <img src="./.github/assets/readme-home.webp" width="100%" alt="Plinth live-formatted Markdown editor" />
  </picture>
</p>

## Highlights

- **True Live WYSIWYG, Zero Jump**: Edit directly on the typeset page, or switch between live, source (`⌘ /`), and split views with a shared undo history.
- **Native Rust Engine, Zero WebView**: Custom CPU text layout and rasterizer (`plinth-cpui`) — `8.86 MiB` macOS DMG (`28.8 MiB` installed app, **18× smaller** than Obsidian), `198 ms` zero-config cold start (`238 ms` 5-run harness median), and sub-millisecond P95 editing/scrolling at 120Hz (`0` dropped frames on Chinese IME).
- **Heavy Math & Diagrams Offline**: 5,000 LaTeX equations in `51 MB` physical memory (**63× less RAM** than Typora, `0.66 ms` P50 typing), native Mermaid diagrams, tables, YAML properties, and syntax-highlighted code blocks — all offline.
- **Instant Across 10,000 Notes**: Full-text and filename search with Chinese Pinyin support returns first results in `16.3 ms` (`46 MB` memory, **16× less RAM** than Obsidian), with WikiLinks, backlinks, tags, and workspace properties.
- **8-Format Publishing & Reference Previews**: Built-in export to PDF, HTML (with clickable TOC), DOCX, EPUB, PNG, LaTeX, RTF, and Markdown with zero Pandoc/Chrome dependency; preview images, SVG, PDF, CSV, XLSX, DOCX, and interactive JSON graphs beside your notes.
- **Plain `.md` Folders, Zero Lock-In**: Open any folder directly without creating hidden `.plinth/` config directories; built-in local version history and conflict comparison; works alongside Git, AI tools, or other editors.

## Measured Performance

Measured on `Apple M1 Pro · 16 GB RAM · macOS 26.6` (Plinth `0.1.4`, commit `efd981a76`).

### Cross-Editor Comparison

| Scenario | **Plinth 0.1.4** | Typora 1.10.9 | Obsidian 1.15.0 | MarkText 0.24.0 |
| :--- | :---: | :---: | :---: | :---: |
| **App bundle size** | **`28.8 MiB`** (`8.86 MiB` DMG) | `41.3 MiB` | `525.3 MiB` | `428.9 MiB` |
| **Engine** | Rust + CPUI (Zero WebView) | macOS WKWebView | Electron + CM6 (Vanilla) | Electron + Muya DOM |
| **2,000 LaTeX formulas** | **`46 MB`** (`146 MB` RSS) | `1,429 MB` (`2,272 MB` RSS, `13.2 s`) | `351 MB` (`704 MB` RSS)¹ | `3,409 MB` (`3,822 MB` RSS, `16.1 s`) |
| **5,000 LaTeX formulas** | **`51 MB`** (`151 MB` RSS) | `3,244 MB` (`4,462 MB` RSS, `23.0 s`) | `368 MB` (`729 MB` RSS)¹ | `> 6,456 MB` (RSS abort) |
| **Rich mix** (30 diagrams, 500×8 table, 50 images, 50 code blocks) | **`49 MB`** (`151 MB` RSS) | `322 MB` (`545 MB` RSS) | `344 MB` (`693 MB` RSS) | `756 MB` (`1,070 MB` RSS) |
| **10,000 notes vault** | **`46 MB`** (`148 MB` RSS) | `230 MB` (`392 MB` RSS) | `754 MB` (`1,128 MB` RSS, `21.5 s`) | Timeout (`> 40 s`) |
| **32 MiB Markdown** | **`50 MB`** (`152 MB` RSS)² | `647 MB` (`939 MB` RSS, `10.4 s`) | Timeout (`> 30 s`) | Timeout (`> 30 s`) |

> Memory values report **macOS physical footprint** with full process-tree **Peak RSS** in parentheses (main process plus all render, WebKit, and GPU helper processes). macOS Typora uses native WKWebView (`enable_inline_math=1`, `restoreWhenLaunch=0`); Windows and Linux versions of Typora use Electron.  
> ¹ Obsidian ran vanilla (0 community plugins, `livePreview: true`) and renders LaTeX formulas only inside the visible viewport.  
> ² Plinth enters large-file mode above 32 MiB. At `10 MiB` in full live preview, Plinth uses `116 MB` footprint (`253 MB` Peak RSS).

### Plinth 120Hz Interactive Frame Latency (`PLINTH_BENCH`)

Cold start to first frame: **`198 ms`** (zero-config HOME; **`238.4 ms`** 5-run harness median) / **`241.7 ms`** (10K Chinese article) · 10,000-note full-text search first results: **`16.3 ms`** · 120Hz frame budget: **`8.33 ms`**.
*Extreme stress (release offscreen): `100 MiB` Markdown (`152,837` blocks) opens its first frame in **`10.4 ms`**, scrolls at **`2.36 ms` P50 / `5.28 ms` P95**, and uses **`295 MB` RSS**.*

| Action | P50 | P95 | Max | Notes |
| :--- | :---: | :---: | :---: | :--- |
| 10K Chinese article · typing | `0.80 ms` | `1.11 ms` | `5.72 ms` | Live WYSIWYG |
| 10K Chinese IME · composition & commit | `0.88 ms` | `1.10 ms` | `3.53 ms` | **`0` frames > 8.33 ms** |
| 10K Chinese article · scrolling | `0.81 ms` | `1.77 ms` | `4.50 ms` | — |
| 2,000 LaTeX formulas · typing | `0.54 ms` | `0.93 ms` | `2.86 ms` | Offline math |
| 2,000 LaTeX formulas · scrolling | `0.80 ms` | `1.07 ms` | `2.95 ms` | — |
| 5,000 LaTeX formulas · typing | `0.66 ms` | `1.06 ms` | `3.10 ms` | Offline math |
| 5,000 LaTeX formulas · scrolling | `0.81 ms` | `1.03 ms` | `4.66 ms` | — |
| Rich mix · scrolling | `0.80 ms` | `1.76 ms` | `4.31 ms` | Diagrams, tables, images |
| 10 MiB Markdown · scrolling | `0.88 ms` | `2.21 ms` | `3.36 ms` | Full live preview |

<details>
<summary>More screenshots</summary>
<br />
<p align="center">
  <img src="./.github/assets/readme-write.webp" width="100%" alt="Offline LaTeX equations and native Mermaid diagrams" />
</p>
<p align="center">
  <img src="./.github/assets/readme-search.webp" width="100%" alt="Unified workspace search" />
</p>
<p align="center">
  <img src="./.github/assets/readme-reference.webp" width="100%" alt="Interactive JSON graph preview" />
</p>
</details>

## Open Your Existing Folder (Typora / Obsidian / MarkText)

No export or database migration is required — open your folder directly and keep using your existing `.md` files:

- **Plain Markdown in place**: Reads and writes standard `.md` files with zero hidden `.plinth/` folder pollution.
- **Compatible attachments & paths**: Supports relative image folders (including `${filename}.assets`) and Obsidian-style `![[image.png]]` embeds.
- **WikiLinks, YAML & Callouts**: Supports `[[WikiLinks]]`, backlinks, YAML front matter properties, and GFM/Obsidian-style Callouts.
- **Clean HTML paste**: Pasting from web pages converts directly to clean Markdown.

See the [Migration Guide](https://docs.plinthwrite.com/docs/getting-started/migrating) for trying a copy of your existing vault.

## Installation

Download the latest release from [GitHub Releases](https://github.com/DEEIX-AI/plinth/releases/latest) or the [download page](https://plinthwrite.com/downloads):

- **macOS**: DMG (Apple Silicon & Intel)
- **Windows**: Installer (`.exe` / `.msi`) or portable ZIP (`x64` & `arm64`)
- **Linux**: AppImage, `.deb`, `.rpm`, or Arch package (`x64` & `arm64`)

### Build from source

Requires `rustup` (uses the [pinned toolchain](rust-toolchain.toml)) and platform build tools.

```sh
cargo build --locked -p plinth -p plinth-pty
cargo run --locked -p plinth -- --new-instance
```

## CLI

```sh
plinth open notes/draft.md:12:3        # Open a file at line:column
plinth workspaces                      # List registered workspaces
plinth mv --dry-run old.md new.md      # Preview safe move with link updates
plinth --help                          # Full command reference
```

## Extensions

Open **Settings → Extensions** to manage themes, icon packs and language packs. Plinth 0.1.3 and 0.1.4 use the [official catalog](https://github.com/DEEIX-AI/plinth-extensions/blob/main/index.json). Plinth 0.1.5 uses the [combined catalog](https://github.com/DEEIX-AI/plinth-registry/blob/main/index.json) and adds writing templates with an optional panel in the right sidebar. A template can be invoked from **F1** even if its author provides no panel.

In Plinth 0.1.5 for desktop, **Settings → Appearance → Icon Theme** follows the theme by default. Choose **Plinth** or an installed [icon pack](docs/icon-themes.md) to keep the same icons across themes. Turn off **Show File Icons** to hide file and folder icons while keeping toolbar icons visible. macOS also offers system file icons. Theme authors can recommend an installed pack with `file_icon_theme = "example.notes:ink"` at the top of the theme file. Missing icons use Plinth defaults.

[User guide](https://docs.plinthwrite.com/docs/customization/extensions) · [Build and test a package](https://github.com/DEEIX-AI/plinth-extensions/blob/main/docs/quickstart.md) · [Submit a community listing](https://github.com/DEEIX-AI/plinth-registry/blob/main/CONTRIBUTING.md)

## Contributing

Issues and pull requests are welcome. See [Contributing](.github/CONTRIBUTING.md) for guidelines and [Security](.github/SECURITY.md) for private vulnerability reports.

[Changelog](docs/changelog/en.md) · [Privacy](docs/privacy.md) · [Release & Benchmarks](release/README.md)

## Acknowledgements

Plinth grew out of [Winc](https://github.com/DEEIX-AI/Winc), a Rust desktop editor built with [CPUI](https://github.com/DEEIX-AI/cpui), a native UI framework that renders on the CPU. Winc gave us the foundation for a local-first Markdown editor. Today we maintain our own [plinth-cpui](crates/plinth-cpui) library for Plinth’s desktop interface.

Plain Markdown remains the single source of truth for document content. Two other open-source projects helped shape our editing engine.

- [CodeMirror 6](https://codemirror.net/) influenced how we group edits into transactions and keep selections and highlights aligned with the text as it changes.
- [ProseMirror](https://prosemirror.net/) showed us how input rules and commands can give the same key different meanings in a paragraph, a list item, or a blockquote.

**We stand on the shoulders of giants.** Our thanks go to the creators, maintainers, and contributors behind these projects.

## License

Licensed under [GPL-3.0-or-later](LICENSE). Earlier releases retain their original terms (including [Apache-2.0 for v0.0.8](https://github.com/DEEIX-AI/plinth/blob/v0.0.8/LICENSE)). Plinth began as a derivative of [Winc](https://github.com/DEEIX-AI/Winc); see [NOTICE](NOTICE) for credits.
