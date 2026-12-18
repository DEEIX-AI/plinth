<p align="center">
  <img src="./.github/assets/icon.svg" alt="Plinth" width="112" />
</p>

<h1 align="center">Plinth</h1>

<p align="center">
  <b>Fast, calm, local-first Markdown writing—built in pure Rust with zero WebView.</b><br />
  Plain <code>.md</code> files as the single source of truth: live WYSIWYG and source mode on one lossless buffer, offline LaTeX &amp; Mermaid, unified <code>⌘P</code> search, and built-in reference previews.
</p>

<p align="center">
  English · <a href="./README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://plinthwrite.com">Website</a> ·
  <a href="https://docs.plinthwrite.com/docs">Docs</a> ·
  <a href="https://github.com/DEEIX-AI/plinth/releases/latest">Releases</a> ·
  <a href="https://x.com/Loosand12345">X</a> ·
  <a href="mailto:contact@plinthwrite.com">Contact</a>
</p>

<p align="center">
  <a href="https://github.com/DEEIX-AI/plinth/releases/latest"><img src="./.github/assets/download-en.svg" alt="Download Plinth" width="208" /></a>
</p>

<p align="center">
  <a href="./LICENSE"><img alt="v0.0.8 Source: Apache 2.0" src="https://img.shields.io/badge/v0.0.8%20Source-Apache%202.0-415CFE" /></a>
  <img alt="Zero WebView · Pure Rust" src="https://img.shields.io/badge/Zero%20WebView-Pure%20Rust-b7410e" />
  <img alt="Platforms" src="https://img.shields.io/badge/Platforms-macOS%20%7C%20Linux%20%7C%20Windows-555" />
</p>

<p align="center">
  <a href="#why-plinth">Why Plinth</a> ·
  <a href="#features">Features</a> ·
  <a href="#performance">Performance</a> ·
  <a href="#get-started">Get Started</a> ·
  <a href="#license--attribution">License</a>
</p>

> [!NOTE]
> **Open-Source Archive & Ongoing Releases**
>
> Public source code in this repository stops at **`v0.0.8`** (under the Apache License 2.0) and pull requests are no longer accepted. Starting with `v0.1.0`, active development continues in a private repository. The latest installers (both Stable and Beta, under 10 MB) and in-app auto-updates continue to be published in [Releases](https://github.com/DEEIX-AI/plinth/releases) and on [plinthwrite.com](https://plinthwrite.com). Please keep sharing bug reports and suggestions in [Issues](https://github.com/DEEIX-AI/plinth/issues).

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./.github/assets/readme-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="./.github/assets/readme-home.webp" />
    <img src="./.github/assets/readme-home.webp" width="100%" alt="Plinth live-formatted Markdown editor showing the sidebar file tree, callouts, interactive checklists, inline math, footnotes, and formatted tables." />
  </picture>
</p>

## Why Plinth

**Plain `.md` is the single source of truth.** Start writing immediately in a built-in **Personal** workspace or open any local folder directly—no file copying, no proprietary `.xml` document lock-in, and no hidden metadata written into your folders. Live preview and plain source (`⌘/`) edit the exact same text buffer with a shared undo stack, so your notes work seamlessly with Git, iCloud Drive, Obsidian, or any AI coding agent reading `.md` files directly.

**Zero WebView, direct CPU rendering.** Built in pure Rust with a custom CPU rasterizer (presenting directly to `IOSurface` on macOS) and `harfrust` text shaping—no Chromium runtime, no heavy GPU memory footprint, installers under 10 MB, and crisp 120 Hz scrolling with an exponential gliding caret.

**Write in formatted prose, store clean Markdown.** CommonMark, GFM tables, callouts, YAML properties, offline LaTeX math, 16 Mermaid diagram types, and `[[WikiLinks]]` render live in a single editable view—with dependable CJK IME composition, punctuation squeeze, and rich paste fidelity.

**All your references in one calm workspace.** Inspect interactive JSON node graphs, CSV/XLSX spreadsheets, vector SVG, PDF, Word (`docx`), and `.base` views right beside your drafts without leaving your folder.

---

## Features

### Pure Plain-Text Writing & Instant Mode Switching

- **Single Lossless Buffer**: Flip between live WYSIWYG formatting, Focus Mode, and plain Markdown source (`⌘/`) at any time with a single shared undo stack—raw syntax reveals gently only when the cursor enters a token.
- **Personal Workspace & Real Folders**: Switch between your built-in **Personal** workspace and any local folder from the top sidebar dropdown with zero lock-in, collapsible outline dashes beside the prose, and external hot-reload when another tool edits a file on disk.
- **Note Properties & WikiLinks**: Collapsible YAML frontmatter panel for tags, dates, numbers, and checkboxes; `[[WikiLinks]]` and standard Markdown links with path disambiguation and backlink indexing.
- **Built for Bilingual & CJK Writing**: Dependable CJK IME composition, automatic CJK-Latin spacing, punctuation squeeze, and formatting-preserving paste from web pages and rich-text tables.

### Offline Math & Native Mermaid Diagrams

<p align="center">
  <img src="./.github/assets/readme-write.webp" width="100%" alt="Plinth rendering display LaTeX align equations and a native Mermaid sequence diagram directly inside a Markdown note with zero browser runtime." />
</p>

- **Offline LaTeX Math**: Inline `$...$` / `\(...\)` (leaving ordinary currency like `$100` untouched) plus multi-line display environments (`equation`, `align*`, `gather`, and more)—rendered natively offline with zero network fetches.
- **16 Native Mermaid Diagram Types**: `flowchart`, `sequenceDiagram`, `stateDiagram`, `erDiagram`, `classDiagram`, `gitGraph`, `gantt`, `timeline`, `xychart-beta`, and more—click to edit source inline, blur to render immediately.

### Unified Search (`⌘P`) & Appearance

<p align="center">
  <img src="./.github/assets/readme-search.webp" width="100%" alt="Plinth unified search overlay matching notes across the workspace with title-only filtering and instant navigation." />
</p>

- **Unified Workspace Search & Command Palette (`⌘P`)**: Search across files, headings, body text, recent notes, commands, and settings from one centered palette—with Chinese Pinyin and initials matching, title-only filtering, and keyboard-first navigation.
- **Built-In Themes & Fine-Grained Typography**: Curated light and dark presets, visual theme customization, custom font selection, live typography controls with one-click reset, Focus Mode, and Typora-style `⌘1–⌘6` heading shortcuts.

### Built-In Multi-Format Reference Previews

<p align="center">
  <img src="./.github/assets/readme-reference.webp" width="100%" alt="Plinth displaying plinth-config.json as an interactive, zoomable JSON node graph beside the workspace tree." />
</p>

Keep source materials next to your drafts without context-switching to external viewers:

- **Interactive JSON Graph**: Inspect nested JSON configs and payloads as a zoomable, pannable, collapsible node graph—or switch between source, split, and graph views in one click.
- **Documents & Data**: Local previews for PNG/JPEG/GIF/WebP images, vector SVG, PDF (macOS / Windows), Word (`docx`), spreadsheets (`xlsx` / `csv`), and `.base` views.

---

## Performance

Run `cargo xtask bench` to measure startup, memory, and editing latency on your own hardware.

Representative release run on macOS (Apple silicon):

| Benchmark | Measured | Budget |
| --- | --- | --- |
| Cold startup median (3.2 MB file) | `159.9 ms` | `200 ms` |
| Live Markdown typing p95 (0.3 MB note) | `1.5 ms` (`p50 1.19 ms`) | `4 ms` |
| Live preview scroll p95 (`README.md`) | `1.6 ms` | `3 ms` |
| Idle memory footprint (0.3 MB Markdown / 100 MB text) | `34.0 MB` / `26.0 MB` | `50 MB` |

Record the build, sample, and hardware when sharing results.

---

## Get Started

### Supported Platforms

| Platform | Requirements |
| --- | --- |
| macOS | macOS 11 or later (Apple silicon / Intel) |
| Linux | x86_64 (X11 / Wayland) |
| Windows | Windows 10 1809 or later (x86_64) |

Primary development and desktop verification currently target macOS.

### Install and Open a Folder

Choose an installer from the [latest release](https://github.com/DEEIX-AI/plinth/releases/latest) or the [downloads page](https://plinthwrite.com/downloads) (free, no account required, zero telemetry):

- **macOS** — Choose the DMG for Apple silicon or Intel and drag Plinth to Applications.
- **Windows** — Choose the x64 setup executable for a per-user installation. Releases also provide MSI, portable ZIP, and Scoop (`scoop bucket add plinth https://github.com/DEEIX-AI/plinth && scoop install plinth/plinth`; update with `scoop update plinth`).
- **Linux** — Choose the x86_64 AppImage or use the deb, RPM, or standalone Arch package for your distribution. The deb requires glibc 2.39 or later.

See the release notes for the signing status of current downloads. Open Plinth, start in the built-in **Personal** workspace or choose **Open Folder** to open any existing directory of `.md` files.

See [privacy and feedback](./docs/privacy.md) for network settings and what to share when reporting a problem.

<details>
<summary>Build from Source & Developer Reference (v0.0.8 open-source archive only)</summary>

> Note: Public source code in this repository is archived at `v0.0.8` and pull requests are no longer accepted. The commands below apply only to building and running the `v0.0.8` source archive.

#### Build & Run

The Rust toolchain is pinned automatically via `rust-toolchain.toml`:

```bash
cargo run --release                   # build and launch Plinth
cargo run --release -- <notes-dir>    # open a specific folder or Markdown file
```

On macOS, launch the isolated local dev app (keeps dev settings and sessions separate from personal notes):

```bash
python3 scripts/dev.py                # watch, rebuild, and relaunch on save
python3 scripts/dev.py --once         # build and launch once
```

#### Tests & Benchmarks

```bash
cargo xtask test                      # test crates changed since HEAD
cargo xtask test --all                # test the entire workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask bench                     # run startup, memory, and scroll benchmarks
```

#### Workspace Crates

The UI uses `winit` for windowing and a custom CPU rasterizer (presenting directly to `IOSurface` on macOS):

| Crate | Responsibility |
| --- | --- |
| `plinth-core` | Text buffer (Rope), editing commands, undo stack, and word-level diffing |
| `plinth-editor` | Document state, file tree, and workspace search |
| `plinth-preview` | Markdown parsing, note-link indexing, and previews for images, SVG, PDF, docx, spreadsheets, and JSON |
| `plinth-typeset` | Layout engine for live-formatted Markdown |
| `plinth-richtext` | Rich-text editor kernel: source mapping, layout geometry, editing session, and structured commands |
| `plinth-cpui` | CPU-rendered declarative desktop UI layer (layout, hit-testing, surface cache, and widgets) |
| `plinth-render` | Glyph handling, rasterization, and presentation |
| `plinth-watch` | Local workspace file watching |
| `plinth-config` | Configuration, themes, and session persistence |
| `plinth-i18n` | Interface localization (Fluent bundles) |
| `plinth-app` | Desktop application: windows, events, and views |
| `plinth` | Binary entry point |
| `xtask` | Testing, benchmarking, and build automation |

> Note: Several lower-level crates inherited from the upstream code editor (`plinth-syntax`, `plinth-vim`, `plinth-pty`, `plinth-backend`, `plinth-server`) remain in the workspace and are gradually being hidden from the writing UI or trimmed as the roadmap progresses.

</details>

---

## License & Attribution

The open-source code in this repository through `v0.0.8` is licensed under the [Apache License, Version 2.0](LICENSE). Closed-source builds from `v0.1.0` onward are governed by the license terms distributed with the application.

This project is an independent derivative work originally based on [Winc](https://winc.si/) (`Copyright 2026 Chenyme and DEEIX AI`, whose CPU-rendered UI paradigm is also published as [CPUI](https://cpui.io/)). All original license, copyright, and third-party attribution notices are preserved in [LICENSE](LICENSE) and [NOTICE](NOTICE).
