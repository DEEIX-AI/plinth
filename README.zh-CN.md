<p align="center">
  <img src="./.github/assets/icon.svg" alt="Plinth" width="112" />
</p>

<h1 align="center">Plinth</h1>

<p align="center">
  <b>零 WebView、纯 Rust 原生渲染的本地优先 Markdown 写作应用。</b><br />
  以纯文本 <code>.md</code> 为唯一事实来源：所见即所得与源码同源无缝切换、离线 LaTeX 与 Mermaid、统一 <code>⌘P</code> 检索及多格式参考资料预览。
</p>

<p align="center">
  <a href="./README.md">English</a> · 简体中文
</p>

<p align="center">
  <a href="https://plinthwrite.com/zh">产品官网</a> ·
  <a href="https://docs.plinthwrite.com/zh/docs">使用文档</a> ·
  <a href="https://github.com/DEEIX-AI/plinth/releases/latest">版本下载</a> ·
  <a href="https://x.com/Loosand12345">X</a> ·
  <a href="mailto:contact@plinthwrite.com">联系我们</a>
</p>

<p align="center">
  <a href="https://github.com/DEEIX-AI/plinth/releases/latest"><img src="./.github/assets/download-zh.svg" alt="下载 Plinth" width="208" /></a>
</p>

<p align="center">
  <a href="./LICENSE"><img alt="v0.0.8 Source: Apache 2.0" src="https://img.shields.io/badge/v0.0.8%20Source-Apache%202.0-415CFE" /></a>
  <img alt="零 WebView · 纯 Rust" src="https://img.shields.io/badge/%E9%9B%B6%20WebView-%E7%BA%AF%20Rust-b7410e" />
  <img alt="支持平台" src="https://img.shields.io/badge/Platforms-macOS%20%7C%20Linux%20%7C%20Windows-555" />
</p>

<p align="center">
  <a href="#为什么选择-plinth">为什么选择 Plinth</a> ·
  <a href="#核心功能">核心功能</a> ·
  <a href="#性能实测">性能实测</a> ·
  <a href="#快速开始">快速开始</a> ·
  <a href="#许可证与致谢">许可证</a>
</p>

> [!NOTE]
> **关于开源归档与后续版本说明**
>
> 本仓库公开源码停留在 **`v0.0.8`**（遵循 Apache License 2.0 协议），不再接受新的代码 Pull Request。从 `v0.1.0` 起，Plinth 的后续开发已转为独立闭源维护；最新安装包（含 Beta 与正式版，体积不到 10 MB）及应用内自动更新仍持续发布在本仓库的 [Releases](https://github.com/DEEIX-AI/plinth/releases) 与 [plinthwrite.com](https://plinthwrite.com/zh)。欢迎继续通过 [Issues](https://github.com/DEEIX-AI/plinth/issues) 反馈问题与建议。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./.github/assets/zh/readme-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="./.github/assets/zh/readme-home.webp" />
    <img src="./.github/assets/zh/readme-home.webp" width="100%" alt="Plinth 实时排版 Markdown 写作界面：左侧为工作区目录树，右侧展示语义提示块、可勾选任务清单、行内数学公式、脚注与对齐表格。" />
  </picture>
</p>

## 为什么选择 Plinth

**纯文本 `.md` 永远是唯一事实来源。** 首次启动即进入内置**个人工作区**，也可随时直接打开电脑上的任意文件夹——不复制文件、不绑定私有 `.xml` 文档格式、也不往你的目录写入隐藏配置。实时排版与纯文本源码（`⌘/`）直接操作同一份文本缓冲区并共用撤销栈，天然兼容 Git、iCloud、Obsidian 以及任何直接读写 `.md` 的 AI 编程工具。

**零 WebView，纯 Rust 自研 CPU 直接光栅化。** 没有 Chromium 运行时，不依赖重型 GPU 显存，安装包不到 10 MB；结合 `harfrust` 文本塑形与 macOS `IOSurface` 直接呈现，在保持极低内存占用的同时提供 120 Hz 跟手滚动与平滑滑动光标。

**所见即所得的书写体验，保存干净的标准 Markdown。** 标题、五类语义提示块、YAML 属性面板、离线 LaTeX 数学公式、16 类原生 Mermaid 图表与 `[[WikiLink]]` 双链在单一视图内实时排版；同时针对中文输入法（IME）、中英文自动间距、标点挤压与富文本粘贴做了深度打磨。

**多格式参考资料都在同一个安静的工作区里。** 在笔记旁直接查看交互式 JSON 节点图、CSV/XLSX 表格、矢量 SVG、PDF、Word（`docx`）与 `.base` 视图，无需在多个应用间反复切换。

---

## 核心功能

### 纯文本实时排版与源码无缝切换

- **同源无损编辑**：按 `⌘/` 随时在实时排版、专注模式与纯文本源码之间切换，共用同一份文本缓冲区与撤销栈；光标进入当前词时再温和浮现原语法标记，移出即恢复排版。
- **个人工作区与真实目录**：通过侧栏顶部的下拉菜单在内置**个人工作区**与任意本地文件夹间自由切换；配备正文左侧浮现式大纲与外部修改热重载，其他编辑器或 AI Agent 改动磁盘文件后自动同步。
- **YAML 属性与双向链接**：正文顶部内置可折叠属性面板，可视化编辑标签、日期、数字与布尔状态并原样写回 Frontmatter；支持 `[[WikiLink]]` 与标准 Markdown 链接跳转、同名消歧与反链索引。
- **为中文写作而生**：原生适配中文 IME 组字光标定位、中英文自动间距、中文标点挤压、真粗体与网页/富文本表格高保真粘贴。

### 离线数学公式与 16 类原生 Mermaid 图表

<p align="center">
  <img src="./.github/assets/zh/readme-write.webp" width="100%" alt="Plinth 离线渲染多行对齐 LaTeX 数学公式与原生 Mermaid 时序图，无需浏览器运行时。" />
</p>

- **离线 LaTeX 排版**：支持 `$...$` 与 `\(...\)` 行内公式（普通金额如 `$100` 保持原文不误判），以及 `equation`、`align*`、`gather` 等多行独立数学环境，纯本地离线渲染。
- **16 类原生 Mermaid 矢量图**：覆盖 `flowchart`、`sequenceDiagram`、`stateDiagram`、`erDiagram`、`classDiagram`、`gitGraph`、`gantt`、`timeline`、`xychart-beta` 等图表，单击就地编辑源码，失焦即刻渲染。

### 统一检索面板（`⌘P`）与外观主题

<p align="center">
  <img src="./.github/assets/zh/readme-search.webp" width="100%" alt="Plinth 统一检索面板：在当前工作区快速搜索笔记标题与正文并即时跳转。" />
</p>

- **统一检索与命令面板（`⌘P`）**：在一个干净的居中面板内同时检索文件、标题、正文、最近文档、编辑器命令与设置项；内置中文全拼与拼音首字母匹配、仅搜索标题筛选与全键盘直达。
- **多套预设主题与精细排版控制**：内置多套浅色与深色主题配色，支持可视化主题定制、字体筛选、行距字号实时调节与一键重置、专注模式，以及 Typora 风格 `⌘1–⌘6` 标题快捷键。

### 内置多格式参考资料预览

<p align="center">
  <img src="./.github/assets/zh/readme-reference.webp" width="100%" alt="Plinth 内置交互式 JSON 结构图预览：以可缩放、可拖拽、可折叠节点图展示 plinth-config.json。" />
</p>

把调研资料和原始数据直接放在笔记目录里，无需反复切出外部软件：

- **交互式 JSON 结构图**：以可缩放、可拖拽、可折叠节点的关系图直观浏览配置文件与嵌套 JSON，并支持一键切换源码 / 分栏 / 结构图视角。
- **文档与媒体预览**：内置 PNG/JPEG/GIF/WebP 图片、矢量 SVG、PDF（macOS / Windows）、Word（`docx`）、表格（`xlsx` / `csv`）与 `.base` 视图本地预览。

---

## 性能实测

运行 `cargo xtask bench` 可在本地设备上实测启动、内存与编辑延迟。

macOS（Apple Silicon）Release 构建参考实测：

| 指标 | 实测耗时 / 占用 | 性能预算 |
| --- | --- | --- |
| 启动中位数（3.2 MB 文件） | `159.9 ms` | `200 ms` |
| 实时 Markdown 键入出帧 p95（0.3 MB 长文档） | `1.5 ms`（`p50 1.19 ms`） | `4 ms` |
| 实时排版滚动单帧 p95（`README.md`） | `1.6 ms` | `3 ms` |
| 空载物理内存占用（0.3 MB Markdown / 100 MB 纯文本） | `34.0 MB` / `26.0 MB` | `50 MB` |

公开分享结果时，请附上构建版本、样本和设备信息。

---

## 快速开始

### 支持平台

| 平台 | 系统要求 |
| --- | --- |
| macOS | macOS 11 及以上（Apple 芯片 / Intel） |
| Linux | x86_64（X11 / Wayland） |
| Windows | Windows 10 1809 及以上（x86_64） |

当前主要在 macOS 上进行开发与桌面验收。

### 安装并打开目录

从[最新发行页](https://github.com/DEEIX-AI/plinth/releases/latest)或[官网下载页](https://plinthwrite.com/zh/downloads)获取安装包（免费、无需账号、零遥测）：

- **macOS** — 按 Apple 芯片或 Intel 选择 DMG，将 Plinth 拖入「应用程序」。
- **Windows** — x64 用户推荐运行 setup 安装程序。发行页也提供 MSI、便携 ZIP，以及 Scoop 安装（`scoop bucket add plinth https://github.com/DEEIX-AI/plinth && scoop install plinth/plinth`，升级运行 `scoop update plinth`）。
- **Linux** — 可选 x86_64 AppImage，或按发行版选择 deb、RPM、Arch 独立安装包。deb 要求 glibc 2.39 或更新版本。

当前安装包的签名状态见发行说明。启动 Plinth 后可直接在内置**个人工作区**开始写作，或点击**打开目录**打开本地任意 `.md` 文件夹。

联网设置和提交反馈前的脱敏说明见[隐私与反馈](./docs/privacy.zh-CN.md)。

<details>
<summary>从源码构建与开发者参考（仅适用于 v0.0.8 开源归档版本）</summary>

> 说明：本仓库源码已归档于 `v0.0.8`，不再接受新的代码 Pull Request；以下命令仅适用于编译与运行 `v0.0.8` 归档源码。

#### 构建与运行

工具链版本由 `rust-toolchain.toml` 自动指定：

```bash
cargo run --release                   # 构建并启动 Plinth
cargo run --release -- <笔记目录>      # 打开指定文件夹或 Markdown 文件
```

在 macOS 上可运行本地热重载开发脚本（使用独立隔离的测试配置与会话，不影响个人正式资料）：

```bash
python3 scripts/dev.py                # 监听改动、自动编译并重启开发版应用
python3 scripts/dev.py --once         # 仅构建并启动一次
```

#### 常用测试与基准命令

```bash
cargo xtask test                      # 测试相对 HEAD 有变动的 crate
cargo xtask test --all                # 运行整个 workspace 测试
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask bench                     # 运行启动、内存与滚动性能基准
```

#### 模块结构

界面由 Rust 编写，窗口使用 `winit`，渲染由自研 CPU 光栅化完成（macOS 上直接写入 `IOSurface`）：

| Crate | 职责 |
| --- | --- |
| `plinth-core` | 文本缓冲区（Rope）、编辑命令、撤销栈与词级 Diff |
| `plinth-editor` | 文档管理、文件树、项目搜索等编辑逻辑 |
| `plinth-preview` | Markdown 解析、笔记链接索引，以及图片、SVG、PDF、docx、表格、JSON 预览 |
| `plinth-typeset` | Markdown 实时排版布局 |
| `plinth-richtext` | 富文本编辑器内核：文本映射、排版几何、编辑会话与结构化命令 |
| `plinth-cpui` | 基于 CPU 渲染的声明式桌面界面层（布局、命中测试、快照复用与通用组件） |
| `plinth-render` | 字形处理、光栅化与画面呈现 |
| `plinth-watch` | 本地工作区目录文件变更监听 |
| `plinth-config` | 配置、主题与会话状态持久化 |
| `plinth-i18n` | 界面多语言文案（Fluent） |
| `plinth-app` | 桌面应用本体：窗口、事件分发与各视图界面 |
| `plinth` | 可执行程序入口 |
| `xtask` | 测试、性能基准与构建自动化脚本 |

> 注：仓库仍保留部分源自上游代码编辑器的底层模块（如 `plinth-syntax`、`plinth-vim`、`plinth-pty`、`plinth-backend`、`plinth-server`），后续将按路线图从写作界面中逐步收起或按需精简。

</details>

---

## 许可证与致谢

本仓库中 `v0.0.8` 及之前公开的源码基于 [Apache License, Version 2.0](LICENSE) 发布；从 `v0.1.0` 起发布的闭源安装包适用随应用提供的许可条款。

本项目为独立衍生作品，最初基于 [Winc](https://winc.si/zh-cn/)（`Copyright 2026 Chenyme and DEEIX AI`，其 CPU 渲染界面范式亦抽象为 [CPUI](https://cpui.io/)）进行开发与演进。所有原始许可、版权及第三方组件归属声明均完整保留在 [LICENSE](LICENSE) 与 [NOTICE](NOTICE) 中。
