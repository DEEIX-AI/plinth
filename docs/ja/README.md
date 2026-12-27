<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/brand/plinth-on-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/brand/plinth-on-light.svg" />
    <img src="../../.github/assets/brand/plinth.svg" alt="Plinth" width="240" />
  </picture>

  <p><b>Rust 製のネイティブ・ローカルファーストな Markdown エディタ。</b></p>

  <p>
    <a href="../../README.md">English</a> ·
    <a href="../zh-CN/README.md">简体中文</a> ·
    <a href="../zh-TW/README.md">繁體中文</a> ·
    日本語 ·
    <a href="../ko/README.md">한국어</a>
  </p>

  <p>
    <a href="https://plinthwrite.com">ウェブサイト</a> ·
    <a href="https://docs.plinthwrite.com/docs">ドキュメント</a> ·
    <a href="https://github.com/DEEIX-AI/plinth/releases/latest">ダウンロード</a> ·
    <a href="https://x.com/Loosand12345">X</a> ·
    <a href="mailto:contact@plinthwrite.com">お問い合わせ</a>
  </p>

  <p>
    <a href="../../LICENSE"><img alt="GPL-3.0-or-later" src="https://img.shields.io/badge/License-GPL--3.0--or--later-415CFE?style=flat-square" /></a>
    <img alt="Rust Native" src="https://img.shields.io/badge/Rust-Native%20(No%20WebView)-b7410e?style=flat-square" />
    <img alt="Platforms" src="https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux-555?style=flat-square" />
  </p>
</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/readme-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/readme-home.webp" />
    <img src="../../.github/assets/readme-home.webp" width="100%" alt="Plinth ライブフォーマット Markdown エディタ" />
  </picture>
</p>

## 主な機能

- **ネイティブ**: 独自のテキスト組版・描画エンジンを Rust で実装。Electron も WebView も使いません。
- **ローカルファースト**: ノートは選んだフォルダ内の通常の `.md` ファイルのまま。Git や他のエディタ、AI ツールとそのまま連携できます。
- **シームレスな編集**: 組版されたページ上で直接執筆でき、ライブ・ソース・分割プレビューを共通のドキュメントと Undo 履歴で切り替えられます。
- **オールインワン**: オフラインの LaTeX 数式、Mermaid 図、テーブル、YAML プロパティ、アウトライン、ピンイン対応ワークスペース検索、多形式エクスポート（PDF、HTML、PNG、Markdown、DOCX、EPUB、LaTeX、RTF）に対応。
- **資料を隣に**: 画像、SVG、PDF、CSV、XLSX、DOCX、インタラクティブな JSON グラフを下書きの横でそのままプレビューできます。

<details>
<summary>その他のスクリーンショット</summary>
<br />
<p align="center">
  <img src="../../.github/assets/readme-write.webp" width="100%" alt="オフラインの LaTeX 数式とネイティブ Mermaid 図" />
</p>
<p align="center">
  <img src="../../.github/assets/readme-search.webp" width="100%" alt="統合ワークスペース検索" />
</p>
<p align="center">
  <img src="../../.github/assets/readme-reference.webp" width="100%" alt="インタラクティブな JSON グラフプレビュー" />
</p>
</details>

## インストール

[GitHub Releases](https://github.com/DEEIX-AI/plinth/releases/latest) または[ダウンロードページ](https://plinthwrite.com/downloads)から最新版を取得できます：

- **macOS**: DMG（Apple Silicon / Intel）
- **Windows**: インストーラー（`.exe` / `.msi`）またはポータブル ZIP（`x64` / `arm64`）
- **Linux**: AppImage、`.deb`、`.rpm`、または Arch パッケージ（`x64` / `arm64`）

### ソースからビルド

`rustup`（[固定ツールチェーン](../../rust-toolchain.toml)を使用）と各プラットフォームのビルドツールが必要です。

```sh
cargo build --locked -p plinth -p plinth-pty
cargo run --locked -p plinth -- --new-instance
```

## CLI

```sh
plinth open notes/draft.md:12:3        # 行・列を指定してファイルを開く
plinth workspaces                      # 登録済みワークスペースを一覧表示
plinth mv --dry-run old.md new.md      # リンク更新を含む移動を事前確認
plinth --help                          # 全コマンドのリファレンスを表示
```

## コントリビューション

Issue や Pull Request を歓迎します。ガイドラインは [CONTRIBUTING](../../.github/CONTRIBUTING.md)、脆弱性の非公開報告は [Security](../../.github/SECURITY.md) をご覧ください。

[変更履歴](../changelog/en.md) · [プライバシー](../privacy.md) · [リリースとベンチマーク](../../release/README.md)

## 謝辞

Plinth の開発は [Winc](https://github.com/DEEIX-AI/Winc) から始まりました。Winc は Rust 製のデスクトップエディタで、CPU で描画するネイティブ UI フレームワーク [CPUI](https://github.com/DEEIX-AI/cpui) を採用しています。Winc は、ローカルファーストの Markdown エディタを作るための土台となりました。現在は、Plinth 独自のデスクトップ UI ライブラリ [plinth-cpui](../../crates/plinth-cpui) を私たちが保守しています。

Plinth では、文書の内容はすべてプレーンテキストの Markdown 原文に基づいています。編集エンジンの設計にあたっては、ほかにも 2 つのオープンソースプロジェクトからヒントを得ました。

- [CodeMirror 6](https://codemirror.net/) からは、編集操作をトランザクションにまとめ、テキストの変更に合わせて選択範囲やハイライトの位置を調整する仕組みを学びました。
- [ProseMirror](https://prosemirror.net/) の入力規則とコマンドの設計からは、段落、リスト項目、引用ブロックといった文脈に応じて、同じキーに異なる役割を持たせる方法を学びました。

**私たちは巨人の肩の上に立っています。** これらのプロジェクトを立ち上げた方々、保守を担う方々、そしてすべての貢献者の皆さまに心から感謝します。

## ライセンス

[GPL-3.0-or-later](../../LICENSE) の下で提供されています。過去のリリースは元のライセンス条件（[v0.0.8 の Apache-2.0](https://github.com/DEEIX-AI/plinth/blob/v0.0.8/LICENSE) を含む）を維持します。Plinth は [Winc](https://github.com/DEEIX-AI/Winc) の派生として始まりました。クレジットは [NOTICE](../../NOTICE) をご覧ください。
