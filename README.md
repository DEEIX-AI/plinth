<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./.github/assets/brand/plinth-on-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="./.github/assets/brand/plinth-on-light.svg" />
    <img src="./.github/assets/brand/plinth.svg" alt="Plinth" width="240" />
  </picture>

  <p><b>A native, local-first Markdown editor built in Rust.</b></p>

  <p>
    English ·
    <a href="./docs/zh-CN/README.md">简体中文</a> ·
    <a href="./docs/zh-TW/README.md">繁體中文</a> ·
    <a href="./docs/ja/README.md">日本語</a> ·
    <a href="./docs/ko/README.md">한국어</a>
  </p>

  <p>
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

## Features

- **Native**: Built in Rust with its own text layout and rendering engine — no Electron, no WebView.
- **Local-first**: Your notes stay as ordinary `.md` files in any folder you choose, ready for Git, other editors, or AI tools.
- **Seamless editing**: Write directly on the typeset page, or switch between live, source, and split views with a shared undo history.
- **Batteries included**: Offline LaTeX math, Mermaid diagrams, tables, YAML properties, outline, pinyin-aware workspace search, and multi-format export (PDF, HTML, PNG, Markdown, DOCX, EPUB, LaTeX, RTF).
- **Reference beside notes**: Preview images, SVG, PDF, CSV, XLSX, DOCX, and interactive JSON graphs alongside your drafts.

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
