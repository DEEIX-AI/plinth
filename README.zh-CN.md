<p align="center">
  <img src="./crates/plinth-app/assets/icon.svg" alt="Plinth" width="112" />
</p>

<h1 align="center">Plinth</h1>

<p align="center">
  <b>本地优先的 Markdown 写作应用，支持 Rust 原生渲染和实时排版。</b><br />
  目录即磁盘真实文件夹，所见即所得实时排版，内置 YAML 属性、全文快搜与多格式参考资料预览。
</p>

<p align="center">
  <a href="./README.md">English</a> · 简体中文 · <a href="https://plinthwrite.vercel.app/zh">官网</a>
</p>

<p align="center">
  <a href="https://plinthwrite.vercel.app/zh">产品官网</a> ·
  <a href="https://github.com/DEEIX-AI/plinth/releases/latest">全部版本下载</a>
</p>

<p align="center">
  <a href="https://github.com/DEEIX-AI/plinth/releases/latest"><img src="./.github/assets/download-zh.svg" alt="下载 Plinth" width="208" /></a>
</p>

<p align="center">
  <a href="./LICENSE"><img alt="License: Apache 2.0" src="https://img.shields.io/badge/License-Apache%202.0-2f6feb" /></a>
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

<p align="center">
  <img src="./.github/assets/zh/readme-home.webp" width="100%" alt="Plinth 主页视图：左侧展示「声音与声学工作台」中文目录树，主区以叠放纸页文件夹与卡片呈现声学、录音史、乐理与 DSP 笔记。" />
</p>

## 为什么选择 Plinth

**笔记永远只是普通 `.md` 文件。** 直接打开电脑上的任意本地目录即可开始写作，无需注册账号、不设专有数据库、没有云端锁定。配合 Git、iCloud 云盘或你习惯的任何同步工具，数据所有权始终留在自己手里。

**Rust 原生渲染。** 自研 CPU 光栅化引擎直接绘制编辑器，macOS 上使用 `IOSurface`。

**所见即所得的书写体验，保存标准干净的 Markdown。** 标题、提示块、LaTeX 公式、Mermaid 图表、表格与 `[[WikiLink]]` 双链在同一视图内实时排版；同时针对中文 IME 连续录入和网页表格/富文本粘贴做了深度保真适配。

**多格式参考资料都在同一个工作区里。** 在笔记库旁直接预览图片、SVG、PDF、Word（`docx`）、表格（`xlsx`/`csv`）与交互式 JSON 结构图，无需在多个应用间反复切换。

---

## 核心功能

### 纸页式卡片主页与真实文件夹

打开本地文件夹即自动生成纸页式卡片主页：子目录呈现为可悬停展开的纸页文件夹，单篇笔记展示正文摘要。支持可折叠侧栏、文件夹前进/后退历史导航以及 iCloud 同步状态徽标，无需导入迁移，文件就在原处。

### 实时排版写作与 YAML 属性面板

<p align="center">
  <img src="./.github/assets/zh/readme-write.webp" width="100%" alt="Plinth 实时排版写作视图（采样定理、量化噪声与混叠）：顶部为可折叠 YAML 属性面板，下方呈现提示块、LaTeX 数学公式、Mermaid 信号链流程图与 PCM 对比表格。" />
</p>

在一个安静的单一可编辑排版视图里完成全部写作，无需在源码与预览双栏间反复切屏：

- **丰富 Markdown 表达**：支持标题、五类语义提示块（`NOTE`、`TIP`、`WARNING` 等）、任务列表、代码块、对齐表格、行内与独立 LaTeX 公式以及多种原生 Mermaid 图表（`flowchart`、`timeline`、`xychart-beta`、`radar-beta`、`packet-beta` 等）。
- **结构化笔记属性**：正文顶部内置可折叠属性面板，支持文本、数字、日期、复选框、单选与多选标签，原样存为标准 YAML Frontmatter。
- **双链与跳转**：支持 `[[WikiLink]]` 与标准 Markdown 链接跳转，遇到同名笔记时弹出候选消歧，并维护反链索引。
- **中文写作友好**：原生适配中文输入法（IME）组字光标定位、中英文自动间距、标点挤压、真粗体与网页表格/富文本高保真粘贴。

### 极速全文检索与内置主题

<p align="center">
  <img src="./.github/assets/zh/readme-search-dark.webp" width="100%" alt="Plinth 深色主题下的 Cmd+P 快速检索弹窗：搜索「泛音」跨目录命中声学、律制与乐理笔记，右侧同步预览命中正文。" />
</p>

- **`⌘P` 全文快速检索**：毫秒级搜索笔记标题与正文内容，右侧实时预览命中笔记正文，一键直达。
- **六套内置主题**，浅色和深色各三套。界面支持简体中文和英文，也支持触控板缩放及触屏手势。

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

运行 `cargo xtask bench` 可测量启动、内存和编辑延迟。公开分享结果时，请附上构建版本、样本和设备信息。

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

联网设置和提交反馈前的脱敏说明见[隐私与反馈](./docs/public/privacy.zh-CN.md)。

### 从源码构建与运行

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

<details>
<summary>开发者参考：模块结构、测试与性能基准命令</summary>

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

Plinth 基于 [Apache License, Version 2.0](LICENSE) 开源许可发布。

本项目为独立衍生作品，最初基于 [Winc](https://github.com/DEEIX-AI/Winc)（`Copyright 2026 Chenyme and DEEIX AI`）进行开发与演进。所有原始许可、版权及第三方组件归属声明均完整保留在 [LICENSE](LICENSE) 与 [NOTICE](NOTICE) 中。
