<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/brand/plinth-on-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/brand/plinth-on-light.svg" />
    <img src="../../.github/assets/brand/plinth.svg" alt="Plinth" width="240" />
  </picture>

  <p><b>以 Rust 建置的原生所見即所得 Markdown 編輯器 —— 零 WebView，120Hz 級即時排版。</b></p>
  <p><i>直接在排好版的頁面上寫作，游標不跳動。5,000 個 LaTeX 公式僅佔 51 MB 實體記憶體，10,000 篇筆記 16.3 ms 首屏秒搜，始終讀寫普通本地 <code>.md</code> 檔案。</i></p>

  <p>
    <a href="../../README.md">English</a> ·
    <a href="../zh-CN/README.md">简体中文</a> ·
    繁體中文 ·
    <a href="../ja/README.md">日本語</a> ·
    <a href="../ko/README.md">한국어</a>
  </p>

  <p>
    <a href="https://plinthwrite.com/zh">瀏覽器線上試寫</a> ·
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

## 核心亮點

- **真所見即所得，游標不跳動**：直接在排好版的頁面上寫作，隨時在即時排版、原始碼（`⌘ /`）與分割檢視間切換，共享同一份文件與復原紀錄。
- **純 Rust 原生引擎，零 WebView**：自研 CPU 文字排版與渲染引擎（`plinth-cpui`）—— macOS 安裝包僅 `8.86 MiB`（安裝後 `28.8 MiB`，比 Obsidian 小 **18×**），零設定冷啟動 `198 ms`（5 輪腳本中位數 `238 ms`），120Hz 下編輯與捲動 P95 低於 2 ms（中文 IME 零掉幀）。
- **重度公式與圖表全離線**：5,000 個 LaTeX 公式僅佔 `51 MB` 實體記憶體（比 Typora 省 **63×** 記憶體，打字 P50 `0.66 ms`），內建離線 Mermaid 流程圖、表格、YAML 屬性與程式碼醒目標示。
- **萬篇筆記 16.3 ms 秒搜**：支援全文、檔名與中文拼音模糊搜尋，10,000 篇筆記首批結果僅需 `16.3 ms`（記憶體 `46 MB`，比 Obsidian 省 **16×**），並提供雙向連結、反向連結、標籤與工作區屬性。
- **8 格式出版級匯出與伴隨預覽**：無需外裝 Pandoc / Chrome，原生匯出 PDF、HTML（含可點擊目錄）、DOCX、EPUB、PNG、LaTeX、RTF 與 Markdown；旁側直接預覽圖片、SVG、PDF、CSV、XLSX、DOCX 與互動式 JSON 節點圖。
- **純 `.md` 資料夾，零鎖定**：開啟任意資料夾即可寫作，不建立隱藏的 `.plinth/` 設定目錄；內建本地版本歷史與衝突比較，無縫搭配 Git、AI 工具或其他編輯器。

## 實測效能

測試環境：`Apple M1 Pro · 16 GB RAM · macOS 26.6`（Plinth `0.1.4`，提交 `efd981a76`）。

### 跨編輯器橫向比較

| 測試場景 | **Plinth 0.1.4** | Typora 1.10.9 | Obsidian 1.15.0 | MarkText 0.24.0 |
| :--- | :---: | :---: | :---: | :---: |
| **應用程式大小** | **`28.8 MiB`**（DMG `8.86 MiB`） | `41.3 MiB` | `525.3 MiB` | `428.9 MiB` |
| **底層架構** | Rust + CPUI（零 WebView） | macOS WKWebView | Electron + CM6（純淨版） | Electron + Muya DOM |
| **2,000 個 LaTeX 公式** | **`46 MB`**（RSS `146 MB`） | `1,429 MB`（RSS `2,272 MB`，`13.2 s`） | `351 MB`（RSS `704 MB`）¹ | `3,409 MB`（RSS `3,822 MB`，`16.1 s`） |
| **5,000 個 LaTeX 公式** | **`51 MB`**（RSS `151 MB`） | `3,244 MB`（RSS `4,462 MB`，`23.0 s`） | `368 MB`（RSS `729 MB`）¹ | `> 6,456 MB`（RSS 超限中止） |
| **富內容混排**（30 圖表、500×8 表、50 圖、50 程式碼區塊） | **`49 MB`**（RSS `151 MB`） | `322 MB`（RSS `545 MB`） | `344 MB`（RSS `693 MB`） | `756 MB`（RSS `1,070 MB`） |
| **10,000 篇本地筆記庫** | **`46 MB`**（RSS `148 MB`） | `230 MB`（RSS `392 MB`） | `754 MB`（RSS `1,128 MB`，`21.5 s`） | 逾時（`> 40 s`） |
| **32 MiB Markdown 檔案** | **`50 MB`**（RSS `152 MB`）² | `647 MB`（RSS `939 MB`，`10.4 s`） | 逾時（`> 30 s`） | 逾時（`> 30 s`） |

> 記憶體數據同時報告 **macOS 實體記憶體佔用（Footprint）** 與括號內的全程序樹 **Peak RSS**（彙總主程序及全部渲染 / WebKit / GPU 子程序）。macOS 版 Typora 採用原生 WKWebView（統一開啟 `enable_inline_math=1`、`restoreWhenLaunch=0`）；Windows / Linux 版 Typora 為 Electron。  
> ¹ Obsidian 為純淨預設版（0 社群外掛，開啟 `livePreview: true`），僅渲染目前可視區域內的公式。  
> ² Plinth 超過 32 MiB 會自動切換至大檔案模式；在 `10 MiB` 全量即時預覽下，實體記憶體為 `116 MB`（Peak RSS `253 MB`）。

### Plinth 120Hz 互動影格耗時（`PLINTH_BENCH`）

冷啟動至首幀：**`198 ms`**（零設定目錄；5 輪腳本中位數 **`238.4 ms`**）/ **`241.7 ms`**（萬字中文文章）· 10,000 篇筆記全文搜尋首批結果：**`16.3 ms`** · 120Hz 單幀預算：**`8.33 ms`**。
*極限壓測（Release 離屏）：`100 MiB` Markdown（`152,837` 塊）首幀 **`10.4 ms`**，捲動 **`2.36 ms` P50 / `5.28 ms` P95**，總記憶體 **`295 MB` RSS**。*

| 測試項 | P50 | P95 | Max | 說明 |
| :--- | :---: | :---: | :---: | :--- |
| 10K 中文長文 · 即時打字 | `0.80 ms` | `1.11 ms` | `5.72 ms` | 即時所見即所得 |
| 10K 中文 IME · 組字與提交 | `0.88 ms` | `1.10 ms` | `3.53 ms` | **`0` 幀超過 8.33 ms** |
| 10K 中文長文 · 即時捲動 | `0.81 ms` | `1.77 ms` | `4.50 ms` | — |
| 2,000 個 LaTeX 公式 · 打字 | `0.54 ms` | `0.93 ms` | `2.86 ms` | 離線公式渲染 |
| 2,000 個 LaTeX 公式 · 捲動 | `0.80 ms` | `1.07 ms` | `2.95 ms` | — |
| 5,000 個 LaTeX 公式 · 打字 | `0.66 ms` | `1.06 ms` | `3.10 ms` | 離線公式渲染 |
| 5,000 個 LaTeX 公式 · 捲動 | `0.81 ms` | `1.03 ms` | `4.66 ms` | — |
| 富內容混排 · 捲動 | `0.80 ms` | `1.76 ms` | `4.31 ms` | 圖表、大表、圖片混排 |
| 10 MiB Markdown · 捲動 | `0.88 ms` | `2.21 ms` | `3.36 ms` | 全量即時預覽 |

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

## 直接開啟既有資料夾（Typora / Obsidian / MarkText）

無需匯出或轉換資料庫，開啟現有資料夾即可繼續寫作：

- **原位讀寫純 Markdown**：直接編輯普通 `.md` 檔案，不建立隱藏的 `.plinth/` 目錄。
- **相容既有附件路徑**：支援相對路徑圖片資料夾（包含 `${filename}.assets`）與 Obsidian 風格的 `![[圖片.png]]` 嵌入。
- **雙向連結、YAML 與 Callout**：原生支援 `[[WikiLinks]]`、反向連結、YAML Front Matter 屬性與 Callout 提示區塊。
- **網頁貼上自動轉 Markdown**：從瀏覽器複製富文字內容時，自動轉為乾淨的 Markdown。

首次試用建議先複製一份筆記副本，詳見[遷移指南](https://docs.plinthwrite.com/zh/docs/getting-started/migrating)。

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

## 擴充功能

在 **設定 → 擴充** 中從[官方目錄](https://github.com/DEEIX-AI/plinth-extensions/blob/main/index.json)安裝主題、檔案與介面圖示包、寫作範本及語言包。寫作範本可透過 **F1** 指令面板呼叫，也可在可選的原生右側欄面板中使用。

在 **設定 → 外觀 → 圖示主題** 中預設跟隨目前主題。選擇 **Plinth** 或已安裝的[圖示包](../icon-themes.md)可在切換主題時保持圖示一致，也可獨立開關 **顯示檔案圖示**。

[使用者指南](https://docs.plinthwrite.com/zh/docs/customization/extensions) · [打包與試裝](https://github.com/DEEIX-AI/plinth-extensions/blob/main/docs/zh-CN/quickstart.md) · [提交社群擴充](https://github.com/DEEIX-AI/plinth-registry/blob/main/CONTRIBUTING.md#社区投稿)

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
