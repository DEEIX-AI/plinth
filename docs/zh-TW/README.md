<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/brand/plinth-on-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/brand/plinth-on-light.svg" />
    <img src="../../.github/assets/brand/plinth.svg" alt="Plinth" width="240" />
  </picture>

  <p><b>以 Rust 建置的原生、本地優先 Markdown 編輯器。</b></p>

  <p>
    <a href="../../README.md">English</a> ·
    <a href="../zh-CN/README.md">简体中文</a> ·
    繁體中文 ·
    <a href="../ja/README.md">日本語</a> ·
    <a href="../ko/README.md">한국어</a>
  </p>

  <p>
    <a href="https://plinthwrite.com/zh">官網</a> ·
    <a href="https://docs.plinthwrite.com/zh/docs">文件</a> ·
    <a href="https://github.com/DEEIX-AI/plinth/releases/latest">下載</a> ·
    <a href="https://x.com/Loosand12345">X</a> ·
    <a href="mailto:contact@plinthwrite.com">聯絡我們</a>
  </p>

  <p>
    <a href="../../LICENSE"><img alt="GPL-3.0-or-later" src="https://img.shields.io/badge/License-GPL--3.0--or--later-415CFE?style=flat-square" /></a>
    <img alt="Rust 原生" src="https://img.shields.io/badge/Rust-原生渲染%20(無%20WebView)-b7410e?style=flat-square" />
    <img alt="支援平台" src="https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux-555?style=flat-square" />
  </p>
</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/zh/readme-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/zh/readme-home.webp" />
    <img src="../../.github/assets/zh/readme-home.webp" width="100%" alt="Plinth 即時排版 Markdown 寫作介面" />
  </picture>
</p>

## 特色

- **原生輕量**：純 Rust 自研排版與渲染引擎，不依賴 Electron 與 WebView。
- **本地優先**：筆記始終是你所選資料夾裡的普通 `.md` 檔案，可自由搭配 Git、其他編輯器或 AI 助理使用。
- **流暢編輯**：在排版後的頁面上直接編輯，也可隨時切換原始碼或分割預覽，三種檢視共享同一份文件與復原紀錄。
- **開箱即用**：離線支援 LaTeX 數學公式、Mermaid 圖表、表格、YAML 屬性、大綱、支援拼音的工作區搜尋，以及 PDF / HTML / PNG / Markdown / DOCX / EPUB / LaTeX / RTF 匯出。
- **資料伴隨寫作**：在工作區內直接預覽圖片、SVG、PDF、CSV、XLSX、DOCX 與互動式 JSON 結構圖。

<details>
<summary>更多介面截圖</summary>
<br />
<p align="center">
  <img src="../../.github/assets/zh/readme-write.webp" width="100%" alt="離線渲染 LaTeX 數學公式與 Mermaid 圖表" />
</p>
<p align="center">
  <img src="../../.github/assets/zh/readme-search.webp" width="100%" alt="工作區統一搜尋" />
</p>
<p align="center">
  <img src="../../.github/assets/zh/readme-reference.webp" width="100%" alt="互動式 JSON 節點圖預覽" />
</p>
</details>

## 安裝

從 [GitHub Releases](https://github.com/DEEIX-AI/plinth/releases/latest) 或[下載頁](https://plinthwrite.com/zh/downloads)取得最新版本：

- **macOS**：DMG（Apple 晶片 / Intel）
- **Windows**：安裝程式（`.exe` / `.msi`）或可攜式 ZIP（`x64` / `arm64`）
- **Linux**：AppImage、`.deb`、`.rpm` 或 Arch 安裝套件（`x64` / `arm64`）

### 從原始碼建置

安裝 `rustup`（專案固定了 [Rust 工具鏈](../../rust-toolchain.toml)）與平台開發工具後執行：

```sh
cargo build --locked -p plinth -p plinth-pty
cargo run --locked -p plinth -- --new-instance
```

## 指令列

```sh
plinth open notes/draft.md:12:3        # 開啟檔案並跳至指定行列
plinth workspaces                      # 列出已登記的工作區
plinth mv --dry-run old.md new.md      # 預演搬移並檢查雙向連結改寫
plinth --help                          # 檢視完整指令說明
```

## 參與貢獻

歡迎提交 [Issue](https://github.com/DEEIX-AI/plinth/issues/new/choose) 與 Pull Request，詳見[協作指南](../zh-CN/CONTRIBUTING.md)；安全漏洞請透過[私密管道](../../.github/SECURITY.md)回報。

[更新日誌](../changelog/zh-CN.md) · [隱私權說明](../zh-CN/privacy.md) · [舊版升級](../zh-CN/upgrade.md) · [建置與效能](../../release/README.md)

## 致謝

Plinth 最初以 [Winc](https://github.com/DEEIX-AI/Winc) 為基礎開發。Winc 是一款以 Rust 撰寫的桌面編輯器，採用由 CPU 繪製介面的原生 UI 框架 [CPUI](https://github.com/DEEIX-AI/cpui)。Winc 為我們打造本地優先的 Markdown 編輯器奠定了基礎。如今，我們也為 Plinth 維護自己的桌面介面函式庫 [plinth-cpui](../../crates/plinth-cpui)。

我們始終以純文字格式的 Markdown 原文作為文件內容的唯一依據。設計編輯核心時，另外兩個開源專案也給了我們重要的啟發。

- [CodeMirror 6](https://codemirror.net/) 啟發我們以交易（transaction）為單位組織編輯操作，讓選取範圍和醒目標示的位置隨文字變動而調整。
- [ProseMirror](https://prosemirror.net/) 的輸入規則與指令設計，讓我們看到同一個按鍵在段落、清單項目和引言區塊中可以有不同的作用。

**我們站在巨人的肩膀上。** 衷心感謝這些專案的創作者、維護者和所有貢獻者。

## 授權條款

採用 [GPL-3.0-or-later](../../LICENSE) 授權。歷史發行版沿用各自隨附的授權條款（包含 [v0.0.8 的 Apache-2.0](https://github.com/DEEIX-AI/plinth/blob/v0.0.8/LICENSE)）。Plinth 最初基於 [Winc](https://github.com/DEEIX-AI/Winc) 開發，完整致謝見 [NOTICE](../../NOTICE)。
