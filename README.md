<p align="center">
  <img src="./crates/plinth-app/assets/icon.svg" alt="Plinth" width="112" />
</p>

<h1 align="center">Plinth</h1>

<p align="center">
  <b>Fast, calm, local-first Markdown writing—built on a native Rust foundation.</b><br />
  A built-in Personal workspace or real folders opened directly, live formatting, unified <code>⌘P</code> palette, gliding caret, and reference previews.
</p>

<p align="center">
  English · <a href="./README.zh-CN.md">简体中文</a> · <a href="https://plinthwrite.com">Website</a>
</p>

<p align="center">
  <a href="https://plinthwrite.com">Website</a> ·
  <a href="https://docs.plinthwrite.com/docs">Docs</a> ·
  <a href="https://github.com/DEEIX-AI/plinth/releases/latest">Releases</a> ·
  <a href="mailto:contact@plinthwrite.com">Contact</a>
</p>

<p align="center">
  <a href="https://github.com/DEEIX-AI/plinth/releases/latest"><img src="./.github/assets/download-en.svg" alt="Download Plinth" width="208" /></a>
</p>

<p align="center">
  <a href="./LICENSE"><img alt="v0.0.8 Source: Apache 2.0" src="https://img.shields.io/badge/v0.0.8%20Source-Apache%202.0-2f6feb" /></a>
  <img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024-b7410e" />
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
> Public source code in this repository stops at **`v0.0.8`** (under the Apache License 2.0) and pull requests are no longer accepted. Starting with `v0.1.0`, active development continues in a private repository. The latest installers (both Stable and Beta) and in-app auto-updates continue to be published in [Releases](https://github.com/DEEIX-AI/plinth/releases). Please keep sharing bug reports and suggestions in [Issues](https://github.com/DEEIX-AI/plinth/issues).

<p align="center">
  <img src="./.github/assets/readme-home.webp" width="100%" alt="Plinth Home view showing the Sound & Acoustics Lab sidebar tree, stacked paper-card folders (Acoustics & Spectrum, Gear & Audio History, Music Theory & Harmony, Synthesis & DSP, Assets), and flagship note cards." />
</p>

## Why Plinth

**Your notes stay plain `.md` files.** Start writing immediately in a built-in **Personal** workspace with a starter `Welcome.md`, or open any local folder directly without copying files, creating symlinks, or writing hidden metadata into your folders. Every note remains pure text on disk, ready for Git, iCloud Drive, or any sync tool you trust.

**Native Rust rendering & gliding motion.** A CPU rasterizer draws directly (presenting to `IOSurface` on macOS) with an exponential gliding hardware caret, smooth menu highlight pills, and collapsible sidebar sheet mode on narrow windows.

**Write in formatted prose, store clean Markdown.** Headings, callouts, LaTeX math, Mermaid diagrams, tables, and `[[WikiLinks]]` render live in a single editable view—with dependable CJK IME composition and rich HTML/table paste fidelity.

**All your references in one calm workspace.** Inspect images, SVG, PDF, Word (`docx`), spreadsheets (`xlsx` / `csv`), and interactive JSON graphs right inside your library without leaving your folder.

---

## Features

### Personal Workspace & Local Folders

Switch between your built-in **Personal** workspace and any local folder from the top sidebar dropdown menu—no file copying and no hidden config files inside your folders. Browse stacked paper-card subfolders on Home, pin priority notes privately per workspace, collapse the sidebar (and toggle a floating sheet on narrow windows), choose compact or comfortable row density, open an in-document collapsible outline beside the prose, and configure per-workspace sync in **Settings › Workspaces**.

### Live-Formatted Writing & YAML Properties

<p align="center">
  <img src="./.github/assets/readme-write.webp" width="100%" alt="Live-formatted Markdown note in Plinth (Sampling, Nyquist & Aliasing) showing YAML frontmatter properties, a note callout, display LaTeX equations, a Mermaid signal-chain flowchart, and a formatted PCM comparison table." />
</p>

Edit directly in a calm, single-view formatted canvas instead of juggling split panes:

- **Rich Markdown**: Headings, callouts (`NOTE`, `TIP`, `WARNING`, etc.), task lists, code blocks, aligned tables, inline and display LaTeX math, and native Mermaid diagrams (`flowchart`, `timeline`, `xychart-beta`, `radar-beta`, `packet-beta`, and more).
- **Note Properties**: Collapsible frontmatter panel for text, numbers, dates, checkboxes, and single/multi-select tags—saved cleanly as standard YAML.
- **WikiLinks & Navigation**: Link across notes with `[[WikiLinks]]` or standard Markdown links, complete with path disambiguation and backlink indexing.
- **Built for Bilingual Writing**: Smooth CJK IME input composition, automatic CJK-Latin spacing, punctuation squeeze, and formatting-preserving paste from web pages and rich-text tables.

### Unified Command Palette (`⌘P`) & Appearance

<p align="center">
  <img src="./.github/assets/readme-search-dark.webp" width="100%" alt="Plinth dark mode with the Cmd+P quick search overlay matching Harmonic across Acoustics, Tuning, and Theory notes." />
</p>

- **Single-Column Unified Palette (`⌘P`)**: Search across files, recent notes, editor commands, and settings from one centered palette—with built-in Chinese Pinyin and initials matching, shortcut keycaps, direct inline switches for boolean settings, and double-Enter safety confirmation for destructive actions.
- **Custom Themes & Fine-Grained Typography**: Multiple built-in light and dark color presets, visual theme customization, font filtering, live typography controls with one-click reset, optional `⌘1–⌘6` Typora-style heading shortcuts, automatic `# ` H1 on blank Markdown notes, and collapsible tall blocks.

### Built-In Reference Previews

<p align="center">
  <img src="./.github/assets/readme-reference.webp" width="100%" alt="Plinth displaying studio-rig-routing.json as an interactive JSON structure graph with zoom, pan, and collapsible nodes." />
</p>

Keep source materials next to your drafts without context-switching to external viewers:

- **Interactive JSON Graph**: Inspect nested configs and studio routing payloads as a zoomable, collapsible node graph—or switch to split source + graph mode on click.
- **Documents & Media**: Local previews for PNG/JPEG/GIF/WebP images, vector SVG, PDF (macOS / Windows), Word (`docx`), and spreadsheets (`xlsx` / `csv`).

### Optional: Headless CLI (`plinth-cli`) & Experimental Agent Attribution

For workflows that pair local `.md` libraries with external coding agents (Claude Code, Codex, Cursor):

- **Headless CLI (`plinth-cli`)**: List, outline, read, and safely update workspace notes (`--expect-rev` optimistic locking, local write lock, `--dry-run`, `--json`), installable via **Settings › Agent Connector** or [docs/AGENT_INSTALL.md](./docs/AGENT_INSTALL.md).
- **Agent Skill (`skills/plinth/`)**: Install with `npx skills add DEEIX-AI/plinth` so compatible agents follow the workspace contract.
- **Experimental AI Attribution (`.plinth/attribution/`)**: Optional sidecars and hooks track AI-contributed spans without adding annotations to `.md` files.

---

## Performance

Run `cargo xtask bench` to measure startup, memory, and editing latency.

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

### Install and open a folder

Choose an installer from the [latest release](https://github.com/DEEIX-AI/plinth/releases/latest).

- **macOS** — Choose the DMG for Apple silicon or Intel and drag Plinth to Applications.
- **Windows** — Choose the x64 setup executable for a per-user installation. The release also offers MSI, portable ZIP, and Scoop (`scoop bucket add plinth https://github.com/DEEIX-AI/plinth && scoop install plinth/plinth`; update with `scoop update plinth`).
- **Linux** — Choose the x86_64 AppImage or use the deb, RPM, or standalone Arch package for your distribution. The deb requires glibc 2.39 or later.

See the release notes for the signing status of the current downloads. Open Plinth, choose **Open Folder**, then open an existing `.md` file or create a note. Save it and reopen it from the same folder. You can also copy or open [./docs/public/example](./docs/public/example) (*Sound & Acoustics Lab*) to explore long-form acoustics, audio hardware history, music theory, Rust DSP, SVG diagrams, JSON rig routing, and 31-band CSV room-sweep previews.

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

This project is an independent derivative work originally based on [Winc](https://github.com/DEEIX-AI/Winc) (`Copyright 2026 Chenyme and DEEIX AI`). All original license, copyright, and third-party attribution notices are preserved in [LICENSE](LICENSE) and [NOTICE](NOTICE).
