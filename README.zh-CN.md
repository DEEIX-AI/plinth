<p align="center">
  <img src="./crates/plinth-app/assets/icon.svg" alt="Plinth" width="112" />
</p>

<h1 align="center">Plinth</h1>

<p align="center">
  <b>本地优先的 Markdown 写作应用，支持 Rust 原生渲染与实时排版。</b><br />
  自带个人工作区，也支持直接打开本地文件夹，配备统一 <code>⌘P</code> 面板、平滑滑动光标与多格式资料预览。
</p>

<p align="center">
  <a href="./README.md">English</a> · 简体中文 · <a href="https://plinthwrite.com/zh">官网</a>
</p>

<p align="center">
  <a href="https://plinthwrite.com/zh">产品官网</a> ·
  <a href="https://docs.plinthwrite.com/zh/docs">使用文档</a> ·
  <a href="https://github.com/DEEIX-AI/plinth/releases/latest">全部版本下载</a> ·
  <a href="mailto:contact@plinthwrite.com">联系我们</a>
</p>

<p align="center">
  <a href="https://github.com/DEEIX-AI/plinth/releases/latest"><img src="./.github/assets/download-zh.svg" alt="下载 Plinth" width="208" /></a>
</p>

<p align="center">
  <a href="./LICENSE"><img alt="v0.0.8 Source: Apache 2.0" src="https://img.shields.io/badge/v0.0.8%20Source-Apache%202.0-2f6feb" /></a>
  <img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024-b7410e" />
  <img alt="Platforms" src="https://img.shields.io/badge/Platforms-macOS%20%7C%20Linux%20%7C%20Windows-555" />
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
> 本仓库公开源码停留在 **`v0.0.8`**（遵循 Apache License 2.0 协议），不再接受新的代码 Pull Request。从 `v0.1.0` 起，Plinth 的后续开发已转为独立闭源维护；最新安装包（含 Beta 与正式版）及应用内自动更新仍会持续发布在本仓库的 [Releases](https://github.com/DEEIX-AI/plinth/releases) 页面。欢迎继续通过 [Issues](https://github.com/DEEIX-AI/plinth/issues) 反馈问题与建议。

<p align="center">
  <img src="./.github/assets/zh/readme-home.webp" width="100%" alt="Plinth 主页视图：左侧展示「声音与声学工作台」中文目录树，主区以叠放纸页文件夹与卡片呈现声学、录音史、乐理与 DSP 笔记。" />
</p>

## 为什么选择 Plinth

**笔记永远只是普通 `.md` 文件。** 首次启动即自动准备好自带中文 `Welcome.md` 的**个人工作区**，也可随时直接打开电脑上的任意文件夹开始写作——不复制文件、不迁移数据、不在你的文件夹里留下隐藏配置。配合 Git、iCloud 云盘或任意同步工具，数据始终由你掌控。

**Rust 原生渲染与跟手微交互。** 自研 CPU 光栅化引擎直接绘制编辑器（macOS 上写入 `IOSurface`），配备指数平滑滑动的硬件级光标、菜单胶囊滑动高亮与窄窗侧栏浮动抽屉切换。

**所见即所得的书写体验，保存标准干净的 Markdown。** 标题、提示块、LaTeX 公式、Mermaid 图表、表格与 `[[WikiLink]]` 双链在同一视图内实时排版；同时针对中文 IME 连续录入和网页表格/富文本粘贴做了深度保真适配。

**多格式参考资料都在同一个工作区里。** 在笔记库旁直接预览图片、SVG、PDF、Word（`docx`）、表格（`xlsx`/`csv`）与交互式 JSON 结构图，无需在多个应用间反复切换。

---

## 核心功能

### 个人工作区与本地文件夹

通过侧栏顶部的下拉菜单在内置**个人工作区**与任意本地文件夹间自由切换，不复制文件、也不往你的目录写入隐藏配置。支持纸页式卡片主页、按工作区隔离的私有置顶笔记、窄窗点击按钮滑出浮动侧栏抽屉、紧凑/舒适双密度排版、正文左侧可收起页内目录，并在**设置 › 工作区**统一管理各目录。

### 实时排版写作与 YAML 属性面板

<p align="center">
  <img src="./.github/assets/zh/readme-write.webp" width="100%" alt="Plinth 实时排版写作视图（采样定理、量化噪声与混叠）：顶部为可折叠 YAML 属性面板，下方呈现提示块、LaTeX 数学公式、Mermaid 信号链流程图与 PCM 对比表格。" />
</p>

在一个安静的单一可编辑排版视图里完成全部写作，无需在源码与预览双栏间反复切屏：

- **丰富 Markdown 表达**：支持标题、五类语义提示块（`NOTE`、`TIP`、`WARNING` 等）、任务列表、代码块、对齐表格、行内与独立 LaTeX 公式以及多种原生 Mermaid 图表（`flowchart`、`timeline`、`xychart-beta`、`radar-beta`、`packet-beta` 等）。
- **结构化笔记属性**：正文顶部内置可折叠属性面板，支持文本、数字、日期、复选框、单选与多选标签，原样存为标准 YAML Frontmatter。
- **双链与跳转**：支持 `[[WikiLink]]` 与标准 Markdown 链接跳转，遇到同名笔记时弹出候选消歧，并维护反链索引。
- **中文写作友好**：原生适配中文输入法（IME）组字光标定位、中英文自动间距、标点挤压、真粗体与网页表格/富文本高保真粘贴。

### 统一 `⌘P` 命令面板与外观体验

<p align="center">
  <img src="./.github/assets/zh/readme-search-dark.webp" width="100%" alt="Plinth 深色主题下的 Cmd+P 统一检索面板。" />
</p>

- **单栏居中统一面板（`⌘P`）**：在一个干净的居中列表内同时搜索文件、最近文档、编辑器命令与设置项；支持中文全拼与拼音首字母模糊匹配、快捷键徽章提示、布尔开关项面板内直切，以及危险操作回车二次确认。
- **自定义主题与精细排版**：内置多套浅色与深色预设配色，支持可视化主题定制、字体筛选与排版参数实时调节及一键重置；支持新笔记默认 `# ` 一级标题起笔、Typora 风格 `⌘1–⌘6` 标题快捷键以及超长块级内容折叠。

### 内置多格式参考资料预览

<p align="center">
  <img src="./.github/assets/zh/readme-reference.webp" width="100%" alt="Plinth 内置交互式 JSON 结构图预览：studio-rig-routing.json 展示录音棚时钟、话放、合成器与监听路由节点图。" />
</p>

把调研资料和原始数据直接放在笔记文件夹中，无需频繁切换外部软件：

- **交互式 JSON 结构图**：以可缩放、可拖拽、可折叠节点的关系图查看配置文件或录音棚信号路由，并支持源码 / 分栏 / 结构图自由切换。
- **多格式文档与媒体预览**：内置 PNG/JPEG/GIF/WebP 图片、矢量 SVG、PDF（macOS / Windows）、Word（`docx`）与表格（`xlsx` / `csv`）本地预览。

### 可选扩展：无界面 CLI（`plinth-cli`）与实验性 AI 归属

如果需要让外部编程 Agent（Claude Code、Codex、Cursor）配合本地 `.md` 目录协同工作：

- **无 GUI 命令行工具（`plinth-cli`）**：支持 `ls`、`outline`、`read`、`write`（`--expect-rev` 乐观锁、本机写锁、`--dry-run` 差分与 `--json` 输出），可在 **设置 › 连接 Agent** 安装，或参考 [docs/AGENT_INSTALL.md](./docs/AGENT_INSTALL.md)。
- **通用 Skill（`skills/plinth/`）**：运行 `npx skills add DEEIX-AI/plinth` 即可让 Agent 掌握工作区规范与 CLI 用法。
- **实验性 AI 内容归属（`.plinth/attribution/`）**：通过可选的工作区 sidecar 与 Hooks 记录外部 AI 改动区间，保持 `.md` 正文零污染。

---

## 性能实测

运行 `cargo xtask bench` 可测量启动、内存和编辑延迟。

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

从[最新发行页](https://github.com/DEEIX-AI/plinth/releases/latest)选择安装包。

- **macOS** — 按 Apple 芯片或 Intel 选择 DMG，将 Plinth 拖入「应用程序」。
- **Windows** — x64 用户推荐运行 setup 安装程序。发行页也提供 MSI、便携 ZIP，以及 Scoop 安装（`scoop bucket add plinth https://github.com/DEEIX-AI/plinth && scoop install plinth/plinth`，升级运行 `scoop update plinth`）。
- **Linux** — 可选 x86_64 AppImage，或按发行版选择 deb、RPM、Arch 独立安装包。deb 要求 glibc 2.39 或更新版本。

当前安装包的签名状态见发行说明。启动 Plinth 后选「打开目录」，打开现有 `.md` 或新建笔记。保存后可直接从原目录再次打开。也可以直接打开或复制[中文示例工作区（声音与声学工作台）](./docs/public/example-zh)到任意本地目录，试用声学长文、录音设备史、乐理分析、Rust DSP 代码、SVG 波谱图、JSON 路由图与 31 段房间实测 CSV 表格。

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

本项目为独立衍生作品，最初基于 [Winc](https://github.com/DEEIX-AI/Winc)（`Copyright 2026 Chenyme and DEEIX AI`）进行开发与演进。所有原始许可、版权及第三方组件归属声明均完整保留在 [LICENSE](LICENSE) 与 [NOTICE](NOTICE) 中。
