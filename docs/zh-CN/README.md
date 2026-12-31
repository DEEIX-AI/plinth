<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/brand/plinth-on-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/brand/plinth-on-light.svg" />
    <img src="../../.github/assets/brand/plinth.svg" alt="Plinth" width="240" />
  </picture>

  <p><b>用 Rust 构建的原生所见即所得 Markdown 编辑器 —— 零 WebView，120Hz 级实时排版。</b></p>
  <p><i>直接在排好版的页面上写作，光标不跳动。5,000 个 LaTeX 公式仅占 51 MB 物理内存，10,000 篇笔记 16.3 ms 首屏秒搜，始终读写普通本地 <code>.md</code> 文件。</i></p>

  <p>
    <a href="../../README.md">English</a> ·
    简体中文 ·
    <a href="../zh-TW/README.md">繁體中文</a> ·
    <a href="../ja/README.md">日本語</a> ·
    <a href="../ko/README.md">한국어</a>
  </p>

  <p>
    <a href="https://plinthwrite.com/zh">浏览器在线试写</a> ·
    <a href="https://plinthwrite.com/zh">官网</a> ·
    <a href="https://docs.plinthwrite.com/zh/docs">文档</a> ·
    <a href="https://github.com/DEEIX-AI/plinth/releases/latest">下载</a> ·
    <a href="https://x.com/Loosand12345">X</a> ·
    <a href="mailto:contact@plinthwrite.com">联系我们</a>
  </p>

  <p>
    <a href="../../LICENSE"><img alt="GPL-3.0-or-later" src="https://img.shields.io/badge/License-GPL--3.0--or--later-415CFE?style=flat-square" /></a>
    <img alt="Rust 原生" src="https://img.shields.io/badge/Rust-原生渲染%20(无%20WebView)-b7410e?style=flat-square" />
    <img alt="支持平台" src="https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux-555?style=flat-square" />
  </p>
</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/zh/readme-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/zh/readme-home.webp" />
    <img src="../../.github/assets/zh/readme-home.webp" width="100%" alt="Plinth 实时排版 Markdown 写作界面" />
  </picture>
</p>

## 核心亮点

- **真所见即所得，光标不跳动**：直接在排好版的页面上写作，随时在实时排版、源码（`⌘ /`）与分栏视图间切换，共享同一份文档与撤销历史。
- **纯 Rust 原生引擎，零 WebView**：自研 CPU 文本排版与渲染引擎（`plinth-cpui`）—— macOS 安装包仅 `8.86 MiB`（安装后 `28.8 MiB`，比 Obsidian 小 **18×**），零配置冷启动 `198 ms`（5 轮脚本中位数 `238 ms`），120Hz 下编辑与滚动 P95 低于 2 ms（中文 IME 零掉帧）。
- **重度公式与图表全离线**：5,000 个 LaTeX 公式仅占 `51 MB` 物理内存（比 Typora 省 **63×** 内存，打字 P50 `0.66 ms`），内置离线 Mermaid 流程图、表格、YAML 属性与代码高亮。
- **万篇笔记 16.3 ms 秒搜**：支持全文、文件名与中文拼音模糊检索，10,000 篇笔记首批结果仅需 `16.3 ms`（内存 `46 MB`，比 Obsidian 省 **16×**），并提供双链、反向链接、标签与工作区属性。
- **8 格式出版级导出与伴随预览**：无需外装 Pandoc / Chrome，原生导出 PDF、HTML（含可点击目录）、DOCX、EPUB、PNG、LaTeX、RTF 与 Markdown；旁侧直接预览图片、SVG、PDF、CSV、XLSX、DOCX 与交互式 JSON 节点图。
- **纯 `.md` 文件夹，零锁定**：打开任意文件夹即可写作，不往目录里塞入隐藏的 `.plinth/` 配置；内置本地版本历史与冲突对比，无缝配合 Git、AI 工具或其他编辑器。

## 实测性能

测试环境：`Apple M1 Pro · 16 GB RAM · macOS 26.6`（Plinth `0.1.4`，提交 `efd981a76`）。

### 跨编辑器横向对比

| 测试场景 | **Plinth 0.1.4** | Typora 1.10.9 | Obsidian 1.15.0 | MarkText 0.24.0 |
| :--- | :---: | :---: | :---: | :---: |
| **应用包体积** | **`28.8 MiB`**（DMG `8.86 MiB`） | `41.3 MiB` | `525.3 MiB` | `428.9 MiB` |
| **底层架构** | Rust + CPUI（零 WebView） | macOS WKWebView | Electron + CM6（纯净版） | Electron + Muya DOM |
| **2,000 个 LaTeX 公式** | **`46 MB`**（RSS `146 MB`） | `1,429 MB`（RSS `2,272 MB`，`13.2 s`） | `351 MB`（RSS `704 MB`）¹ | `3,409 MB`（RSS `3,822 MB`，`16.1 s`） |
| **5,000 个 LaTeX 公式** | **`51 MB`**（RSS `151 MB`） | `3,244 MB`（RSS `4,462 MB`，`23.0 s`） | `368 MB`（RSS `729 MB`）¹ | `> 6,456 MB`（RSS 超限中止） |
| **富内容混排**（30 图表、500×8 表、50 图、50 代码块） | **`49 MB`**（RSS `151 MB`） | `322 MB`（RSS `545 MB`） | `344 MB`（RSS `693 MB`） | `756 MB`（RSS `1,070 MB`） |
| **10,000 篇本地笔记库** | **`46 MB`**（RSS `148 MB`） | `230 MB`（RSS `392 MB`） | `754 MB`（RSS `1,128 MB`，`21.5 s`） | 超时（`> 40 s`） |
| **32 MiB Markdown 文件** | **`50 MB`**（RSS `152 MB`）² | `647 MB`（RSS `939 MB`，`10.4 s`） | 超时（`> 30 s`） | 超时（`> 30 s`） |

> 内存数据同时报告 **macOS 物理内存占用（Footprint）** 与括注的全进程树 **Peak RSS**（汇总主进程及全部渲染 / WebKit / GPU 子进程）。macOS 版 Typora 采用原生 WKWebView（统一开启 `enable_inline_math=1`、`restoreWhenLaunch=0`）；Windows / Linux 版 Typora 为 Electron。  
> ¹ Obsidian 为纯净默认版（0 社区插件，开启 `livePreview: true`），仅渲染当前可视区域内的公式。  
> ² Plinth 超过 32 MiB 会自动切换至大文件模式；在 `10 MiB` 全量实时预览下，物理内存为 `116 MB`（Peak RSS `253 MB`）。

### Plinth 120Hz 交互帧耗时（`PLINTH_BENCH`）

冷启动至首帧：**`198 ms`**（零配置目录；5 轮脚本中位数 **`238.4 ms`**）/ **`241.7 ms`**（万字中文文章）· 10,000 篇笔记全文检索首批结果：**`16.3 ms`** · 120Hz 单帧预算：**`8.33 ms`**。
*极限压测（Release 离屏）：`100 MiB` Markdown（`152,837` 块）首帧 **`10.4 ms`**，滚动 **`2.36 ms` P50 / `5.28 ms` P95**，总内存 **`295 MB` RSS**。*

| 测试项 | P50 | P95 | Max | 说明 |
| :--- | :---: | :---: | :---: | :--- |
| 10K 中文长文 · 实时打字 | `0.80 ms` | `1.11 ms` | `5.72 ms` | 实时所见即所得 |
| 10K 中文 IME · 组字与提交 | `0.88 ms` | `1.10 ms` | `3.53 ms` | **`0` 帧超过 8.33 ms** |
| 10K 中文长文 · 实时滚动 | `0.81 ms` | `1.77 ms` | `4.50 ms` | — |
| 2,000 个 LaTeX 公式 · 打字 | `0.54 ms` | `0.93 ms` | `2.86 ms` | 离线公式渲染 |
| 2,000 个 LaTeX 公式 · 滚动 | `0.80 ms` | `1.07 ms` | `2.95 ms` | — |
| 5,000 个 LaTeX 公式 · 打字 | `0.66 ms` | `1.06 ms` | `3.10 ms` | 离线公式渲染 |
| 5,000 个 LaTeX 公式 · 滚动 | `0.81 ms` | `1.03 ms` | `4.66 ms` | — |
| 富内容混排 · 滚动 | `0.80 ms` | `1.76 ms` | `4.31 ms` | 图表、大表、图片混排 |
| 10 MiB Markdown · 滚动 | `0.88 ms` | `2.21 ms` | `3.36 ms` | 全量实时预览 |

<details>
<summary>更多界面截图</summary>
<br />
<p align="center">
  <img src="../../.github/assets/zh/readme-write.webp" width="100%" alt="离线渲染 LaTeX 数学公式与 Mermaid 图表" />
</p>
<p align="center">
  <img src="../../.github/assets/zh/readme-search.webp" width="100%" alt="工作区统一检索" />
</p>
<p align="center">
  <img src="../../.github/assets/zh/readme-reference.webp" width="100%" alt="交互式 JSON 节点图预览" />
</p>
</details>

## 直接打开已有笔记文件夹（Typora / Obsidian / MarkText）

无需导出或转换数据库，打开现有文件夹即可继续写作：

- **原位读写纯 Markdown**：直接编辑普通 `.md` 文件，不创建隐藏的 `.plinth/` 目录污染你的笔记库。
- **兼容既有附件路径**：支持相对路径图片目录（包括 `${filename}.assets`）与 Obsidian 风格的 `![[图片.png]]` 嵌入。
- **双链、YAML 与 Callout**：原生支持 `[[WikiLinks]]` 双链、反向链接、YAML Front Matter 属性与 Callout 提示块。
- **网页粘贴自动转 Markdown**：从浏览器复制富文本内容时，自动转为干净的 Markdown。

首次试用建议先复制一份笔记副本，详见[迁移指南](https://docs.plinthwrite.com/zh/docs/getting-started/migrating)。

## 安装

从 [GitHub Releases](https://github.com/DEEIX-AI/plinth/releases/latest) 或[下载页](https://plinthwrite.com/zh/downloads)获取最新版本：

- **macOS**：DMG（Apple 芯片 / Intel）
- **Windows**：安装程序（`.exe` / `.msi`）或便携 ZIP（`x64` / `arm64`）
- **Linux**：AppImage、`.deb`、`.rpm` 或 Arch 安装包（`x64` / `arm64`）

### 从源码构建

安装 `rustup`（项目固定了 [Rust 工具链](../../rust-toolchain.toml)）与平台开发工具后运行：

```sh
cargo build --locked -p plinth -p plinth-pty
cargo run --locked -p plinth -- --new-instance
```

## 命令行

```sh
plinth open notes/draft.md:12:3        # 打开文件并跳到指定行列
plinth workspaces                      # 列出已登记的工作区
plinth mv --dry-run old.md new.md      # 预演移动并检查双链改写
plinth --help                          # 查看完整命令说明
```

## 扩展

在 **设置 → 扩展** 中管理主题、图标包和语言包。Plinth 0.1.3 和 0.1.4 读取[官方目录](https://github.com/DEEIX-AI/plinth-extensions/blob/main/index.json)。0.1.5 改用[汇总目录](https://github.com/DEEIX-AI/plinth-registry/blob/main/index.json)，并新增写作模板。按 **F1** 可搜索模板命令，作者也可以把这些命令放在原生右侧栏。

桌面端 0.1.5 的 **设置 → 外观 → 图标主题** 默认跟随主题。选「Plinth」或已安装的[图标包](../icon-themes.md)，切换主题时会保留所选图标。关闭「显示文件图标」只隐藏文件和文件夹图标。macOS 还可以使用系统文件图标。主题作者可以在主题文件顶层用 `file_icon_theme = "example.notes:ink"` 推荐已安装的图标包。缺少的图标沿用 Plinth 内置样式。

[用户指南](https://docs.plinthwrite.com/zh/docs/customization/extensions) · [打包与试装](https://github.com/DEEIX-AI/plinth-extensions/blob/main/docs/zh-CN/quickstart.md) · [提交社区扩展](https://github.com/DEEIX-AI/plinth-registry/blob/main/CONTRIBUTING.md#社区投稿)

## 参与贡献

欢迎提交 [Issue](https://github.com/DEEIX-AI/plinth/issues/new/choose) 和 Pull Request，详见[协作指南](CONTRIBUTING.md)；安全漏洞请通过[私密渠道](../../.github/SECURITY.md)报告。

[更新日志](../changelog/zh-CN.md) · [隐私说明](privacy.md) · [旧版升级](upgrade.md) · [构建与性能](../../release/README.md)

## 致谢

Plinth 最初基于 [Winc](https://github.com/DEEIX-AI/Winc) 开发。Winc 是一款用 Rust 编写的桌面编辑器，采用基于 CPU 渲染的原生界面框架 [CPUI](https://github.com/DEEIX-AI/cpui)。Winc 为我们打造本地优先的 Markdown 编辑器奠定了基础。如今，Plinth 也维护着自己的桌面界面库 [plinth-cpui](../../crates/plinth-cpui)。

我们始终以纯 Markdown 原文作为文档内容的唯一依据。在设计编辑内核时，另外两个开源项目也给了我们重要启发。

- [CodeMirror 6](https://codemirror.net/) 启发我们用事务组织修改，让选区和高亮标记随文字变化而准确移动。
- [ProseMirror](https://prosemirror.net/) 的输入规则和命令设计让我们看到，同一个按键在段落、列表项和引用中可以有不同的含义。

**我们站在巨人的肩膀上。** 谨向这些项目的创造者、维护者和贡献者致以诚挚的谢意。

## 许可证

采用 [GPL-3.0-or-later](../../LICENSE) 许可。历史发行版沿用各自随附的许可（包括 [v0.0.8 的 Apache-2.0](https://github.com/DEEIX-AI/plinth/blob/v0.0.8/LICENSE)）。Plinth 最初基于 [Winc](https://github.com/DEEIX-AI/Winc) 开发，完整致谢见 [NOTICE](../../NOTICE)。
