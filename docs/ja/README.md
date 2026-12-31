<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/brand/plinth-on-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/brand/plinth-on-light.svg" />
    <img src="../../.github/assets/brand/plinth.svg" alt="Plinth" width="240" />
  </picture>

  <p><b>Rust 製ネイティブ WYSIWYG Markdown エディタ — WebView ゼロ、120Hz のライブ組版。</b></p>
  <p><i>構文ジャンプなしで組版済みのページ上に直接執筆。5,000 個の LaTeX 数式を 51 MB のメモリで開き、10,000 ノートを 16.3 ms で検索し、任意のフォルダに通常の <code>.md</code> ファイルを保ちます。</i></p>

  <p>
    <a href="../../README.md">English</a> ·
    <a href="../zh-CN/README.md">简体中文</a> ·
    <a href="../zh-TW/README.md">繁體中文</a> ·
    日本語 ·
    <a href="../ko/README.md">한국어</a>
  </p>

  <p>
    <a href="https://plinthwrite.com">ブラウザで試す</a> ·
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

## 主な特徴

- **本物のライブ WYSIWYG、ジャンプなし**: 組版されたページ上で直接編集でき、ライブ・ソース（`⌘ /`）・分割プレビューを共通の Undo 履歴で切り替えられます。
- **Rust ネイティブエンジン、WebView ゼロ**: 独自の CPU 組版・描画エンジン（`plinth-cpui`）。macOS DMG は `8.86 MiB`（アプリ本体 `28.8 MiB`、Obsidian 比 **18× 小型**）、ゼロ設定コールドスタート `198 ms`（5 回中央値 `238 ms`）、120Hz 下での編集・スクロール P95 は 2 ms 未満（中国語 IME ドロップフレーム `0`）。
- **重い数式と図表もオフラインで**: 5,000 個の LaTeX 数式を `51 MB` の物理メモリで描画（Typora 比 **63× 省メモリ**、入力 P50 `0.66 ms`）。Mermaid 図、テーブル、YAML プロパティ、コードハイライトもすべてオフライン対応。
- **10,000 ノートを 16.3 ms で検索**: 全文・ファイル名・中国語ピンイン検索に対応し、最初の結果を `16.3 ms`（`46 MB`、Obsidian 比 **16× 省メモリ**）で表示。WikiLink・バックリンク・タグ・プロパティにも対応します。
- **8 形式エクスポートと資料プレビュー**: Pandoc / Chrome 不要で PDF・HTML（目次付き）・DOCX・EPUB・PNG・LaTeX・RTF・Markdown に出力可能。画像・SVG・PDF・CSV・XLSX・DOCX・対話型 JSON グラフを並べて確認できます。
- **通常の `.md` フォルダ、ロックインなし**: 隠し `.plinth/` ディレクトリを作らず任意のフォルダを直接開けます。ローカル履歴と競合比較を備え、Git や AI ツール、他エディタと共存できます。

## 実測パフォーマンス

計測環境: `Apple M1 Pro · 16 GB RAM · macOS 26.6`（Plinth `0.1.4`、コミット `efd981a76`）。

### エディタ横断比較

| シナリオ | **Plinth 0.1.4** | Typora 1.10.9 | Obsidian 1.15.0 | MarkText 0.24.0 |
| :--- | :---: | :---: | :---: | :---: |
| **アプリ容量** | **`28.8 MiB`**（DMG `8.86 MiB`） | `41.3 MiB` | `525.3 MiB` | `428.9 MiB` |
| **エンジン** | Rust + CPUI（WebView ゼロ） | macOS WKWebView | Electron + CM6（素の構成） | Electron + Muya DOM |
| **LaTeX 数式 2,000 個** | **`46 MB`**（RSS `146 MB`） | `1,429 MB`（RSS `2,272 MB`、`13.2 s`） | `351 MB`（RSS `704 MB`）¹ | `3,409 MB`（RSS `3,822 MB`、`16.1 s`） |
| **LaTeX 数式 5,000 個** | **`51 MB`**（RSS `151 MB`） | `3,244 MB`（RSS `4,462 MB`、`23.0 s`） | `368 MB`（RSS `729 MB`）¹ | `> 6,456 MB`（RSS 上限中止） |
| **リッチ混在**（図 30、500×8 表、画像 50、コード 50） | **`49 MB`**（RSS `151 MB`） | `322 MB`（RSS `545 MB`） | `344 MB`（RSS `693 MB`） | `756 MB`（RSS `1,070 MB`） |
| **10,000 ノート保管庫** | **`46 MB`**（RSS `148 MB`） | `230 MB`（RSS `392 MB`） | `754 MB`（RSS `1,128 MB`、`21.5 s`） | タイムアウト（`> 40 s`） |
| **32 MiB Markdown** | **`50 MB`**（RSS `152 MB`）² | `647 MB`（RSS `939 MB`、`10.4 s`） | タイムアウト（`> 30 s`） | タイムアウト（`> 30 s`） |

> メモリは **macOS 物理フットプリント**と括弧内のプロセスツリー全体の **Peak RSS**（メイン＋描画・WebKit・GPU ヘルパー）を併記しています。macOS 版 Typora は WKWebView（`enable_inline_math=1`、`restoreWhenLaunch=0`）、Windows / Linux 版は Electron です。  
> ¹ Obsidian はコミュニティプラグイン 0 のデフォルト構成（`livePreview: true`）で、表示領域内の数式のみ描画します。  
> ² Plinth は 32 MiB 超で大ファイルモードに切り替わります。`10 MiB` のフルライブプレビュー時はフットプリント `116 MB`（Peak RSS `253 MB`）です。

### Plinth 120Hz フレームレイテンシ（`PLINTH_BENCH`）

初回フレームまでのコールドスタート: **`198 ms`**（ゼロ設定 / 5 回中央値 **`238.4 ms`**）/ **`241.7 ms`**（10K 中国語記事）· 10,000 ノート全文検索の初回結果: **`16.3 ms`** · 120Hz 予算: **`8.33 ms`**。
*極限テスト（Release オフスクリーン）: `100 MiB` Markdown（`152,837` ブロック）の初回フレーム **`10.4 ms`**、スクロール **`2.36 ms` P50 / `5.28 ms` P95**、**`295 MB` RSS**。*

| アクション | P50 | P95 | Max | 備考 |
| :--- | :---: | :---: | :---: | :--- |
| 10K 中国語記事 · 入力 | `0.80 ms` | `1.11 ms` | `5.72 ms` | ライブ WYSIWYG |
| 10K 中国語 IME · 変換・確定 | `0.88 ms` | `1.10 ms` | `3.53 ms` | **`0` フレーム > 8.33 ms** |
| 10K 中国語記事 · スクロール | `0.81 ms` | `1.77 ms` | `4.50 ms` | — |
| 2,000 LaTeX 数式 · 入力 | `0.54 ms` | `0.93 ms` | `2.86 ms` | オフライン数式 |
| 2,000 LaTeX 数式 · スクロール | `0.80 ms` | `1.07 ms` | `2.95 ms` | — |
| 5,000 LaTeX 数式 · 入力 | `0.66 ms` | `1.06 ms` | `3.10 ms` | オフライン数式 |
| 5,000 LaTeX 数式 · スクロール | `0.81 ms` | `1.03 ms` | `4.66 ms` | — |
| リッチ混在 · スクロール | `0.80 ms` | `1.76 ms` | `4.31 ms` | 図表・表・画像 |
| 10 MiB Markdown · スクロール | `0.88 ms` | `2.21 ms` | `3.36 ms` | フルライブプレビュー |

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

## 既存フォルダをそのまま開く（Typora / Obsidian / MarkText）

エクスポートや DB 移行は不要です。フォルダを開けば既存の `.md` ファイルをそのまま編集できます。

- **プレーン Markdown をそのまま**: 隠し `.plinth/` フォルダを作らず通常の `.md` ファイルを読み書きします。
- **添付ファイルパス互換**: 相対画像フォルダ（`${filename}.assets` を含む）や Obsidian 形式の `![[image.png]]` 埋め込みに対応。
- **WikiLink・YAML・Callout**: `[[WikiLinks]]`、バックリンク、YAML Front Matter、Callout ブロックに対応。
- **HTML ペースト変換**: Web ページからの貼り付けをクリーンな Markdown に自動変換します。

詳細は[移行ガイド](https://docs.plinthwrite.com/docs/getting-started/migrating)をご覧ください。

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

## 拡張機能

**設定 → 拡張機能**から[公式カタログ](https://github.com/DEEIX-AI/plinth-extensions/blob/main/index.json)のテーマ、ファイル／UI アイコンパック、執筆テンプレート、言語パックを管理できます。テンプレートは **F1** やオプションの右サイドバーパネルから呼び出せます。

[ユーザーガイド](https://docs.plinthwrite.com/docs/customization/extensions) · [パッケージ作成ガイド](https://github.com/DEEIX-AI/plinth-extensions/blob/main/docs/quickstart.md) · [コミュニティ登録](https://github.com/DEEIX-AI/plinth-registry/blob/main/CONTRIBUTING.md)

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
