<p align="center">
  <img src="./.github/assets/icon.svg" alt="Plinth" width="112" />
</p>

<h1 align="center">Plinth</h1>

<p align="center">
  <b>A local-first Markdown editor for macOS, Windows and Linux, built in Rust.</b><br />
  Write on the typeset page or switch to source at any time. Your notes stay in the folder you choose as ordinary <code>.md</code> files.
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
  <a href="./LICENSE"><img alt="GPL-3.0-or-later" src="https://img.shields.io/badge/License-GPL--3.0--or--later-415CFE" /></a>
  <img alt="Native rendering" src="https://img.shields.io/badge/Rust-Native-b7410e" />
  <img alt="Platforms" src="https://img.shields.io/badge/Platforms-macOS%20%7C%20Linux%20%7C%20Windows-555" />
</p>

<p align="center">
  <a href="#why-plinth">Why Plinth</a> ·
  <a href="#features">Features</a> ·
  <a href="#performance">Performance</a> ·
  <a href="#get-started">Get Started</a> ·
  <a href="#license--attribution">License</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./.github/assets/readme-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="./.github/assets/readme-home.webp" />
    <img src="./.github/assets/readme-home.webp" width="100%" alt="Plinth live-formatted Markdown editor showing the sidebar file tree, callouts, interactive checklists, inline math, footnotes, and formatted tables." />
  </picture>
</p>

## Why Plinth

Open a folder of notes and start writing. Plinth parses Markdown, lays out text and draws the page locally without a WebView. The live editor, source view and split preview share one document and undo history.

Try the [sample workspace](examples/workspace). Follow `[[Route-notes]]` from `Field-notes.md`, then search for `lookout`. Edit a sentence and inspect the change with Git.

## Features

### Edit the text on the page

Move the caret into a bold phrase to reveal its Markdown markers. Move away to see the formatted result. Collapse the YAML properties, jump to a heading in the outline, and work with formulas and Mermaid diagrams offline.

<p align="center">
  <img src="./.github/assets/readme-write.webp" width="100%" alt="Plinth rendering display LaTeX align equations and a native Mermaid sequence diagram directly inside a Markdown note with zero browser runtime." />
</p>

### Search across a folder

Press `⌘P` to jump to a file by name or path. You can also use pinyin for Chinese titles. For changes across multiple notes, inspect each match in context and review the replacement preview before applying it.

<p align="center">
  <img src="./.github/assets/readme-search.webp" width="100%" alt="Plinth unified search overlay matching notes across the workspace with title-only filtering and instant navigation." />
</p>

### Keep reference material beside your notes

Open the [studio notebook](docs/public/example) and explore the [JSON routing graph](docs/public/example/studio-rig-routing.json). You can also preview images, SVG, CSV, XLSX, DOCX and PDF files. Format support varies by platform.

<p align="center">
  <img src="./.github/assets/readme-reference.webp" width="100%" alt="Plinth displaying plinth-config.json as an interactive, zoomable JSON node graph beside the workspace tree." />
</p>

## Performance

Run `cargo xtask bench 20 --record target/reference.jsonl` to measure startup, first input, scrolling and memory use locally. Keep the machine, display, scaling and samples fixed when comparing builds. See [Writing performance](docs/specs/writing-performance.md).

## Get Started

Choose the installer for your platform and architecture on the [latest release](https://github.com/DEEIX-AI/plinth/releases/latest) or the [download page](https://plinthwrite.com/downloads). Package availability varies by release.

| Platform | Installation |
| --- | --- |
| macOS | Open the Apple silicon or Intel DMG and drag Plinth to Applications |
| Windows | Choose the setup program, MSI or portable ZIP |
| Linux | Launch the AppImage or install the Debian, RPM or Arch package for your distribution |

### Build from source

Install rustup and your platform's build tools. Run the following commands at the repository root using the [pinned toolchain](rust-toolchain.toml). Keep the `plinth-pty` helper beside the desktop binary for the integrated terminal.

```sh
cargo build --locked -p plinth -p plinth-pty
cargo run --locked -p plinth -- --version
cargo run --locked -p plinth -- --new-instance examples/workspace
```

### Contribute

[Issues](https://github.com/DEEIX-AI/plinth/issues/new/choose) and pull requests are welcome. For editing bugs, include a short example, the starting caret position and the keystrokes. Replace personal notes with synthetic text. Report security issues [privately](.github/SECURITY.md).

[Contributing](.github/CONTRIBUTING.md) · [Project map](docs/README.md) · [Builds and releases](release/README.md) · [CLI](docs/AGENT_INSTALL.md) · [Privacy](docs/privacy.md) · [Changelog](CHANGELOG.md)

## License & Attribution

This edition of Plinth is licensed under the [GNU GPL version 3 or later](LICENSE) (`GPL-3.0-or-later`). Earlier releases retain their original terms, including [Apache-2.0 for v0.0.8](https://github.com/DEEIX-AI/plinth/blob/v0.0.8/LICENSE). Plinth began as a derivative of [Winc](https://github.com/DEEIX-AI/Winc). See [NOTICE](NOTICE) for upstream and third-party credits.
