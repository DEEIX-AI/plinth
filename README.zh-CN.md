<p align="center">
  <img src="./.github/assets/icon.svg" alt="Plinth" width="112" />
</p>

<h1 align="center">Plinth</h1>

<p align="center">
  <b>用 Rust 编写的本地优先 Markdown 编辑器，支持 macOS、Windows 和 Linux。</b><br />
  在排版后的页面上直接写作，随时切回源码。笔记保存在你选择的文件夹里，仍然是普通的 <code>.md</code> 文件。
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
  <a href="./LICENSE"><img alt="GPL-3.0-or-later" src="https://img.shields.io/badge/License-GPL--3.0--or--later-415CFE" /></a>
  <img alt="原生渲染" src="https://img.shields.io/badge/Rust-Native-b7410e" />
  <img alt="支持平台" src="https://img.shields.io/badge/Platforms-macOS%20%7C%20Linux%20%7C%20Windows-555" />
</p>

<p align="center">
  <a href="#为什么选择-plinth">为什么选择 Plinth</a> ·
  <a href="#核心功能">核心功能</a> ·
  <a href="#性能实测">性能实测</a> ·
  <a href="#快速开始">快速开始</a> ·
  <a href="#许可证与致谢">许可证</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./.github/assets/zh/readme-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="./.github/assets/zh/readme-home.webp" />
    <img src="./.github/assets/zh/readme-home.webp" width="100%" alt="Plinth 实时排版 Markdown 写作界面：左侧为工作区目录树，右侧展示语义提示块、可勾选任务清单、行内数学公式、脚注与对齐表格。" />
  </picture>
</p>

## 为什么选择 Plinth

把一个已有的笔记目录拖进窗口就能开始写。Plinth 在本地解析 Markdown、排版并绘制文字，桌面编辑器无需 WebView。实时排版、源码和分屏预览使用同一份文档。切换视图后，仍可以撤销刚才的编辑。

想先试一试，可以打开[示例工作区](examples/workspace)，从 `Field-notes.md` 跳到 `[[Route-notes]]`，再搜索 `lookout`。回到文件夹，你可以用 Git 看清改了哪几行。

## 核心功能

### 在排版页面上修改原文

把光标移进加粗的词，直接修改显示出来的 Markdown 标记。光标移开后，文字恢复排版。文章顶部的 YAML 属性可以折叠，侧边大纲可以直接跳转到标题。公式和 Mermaid 图表都能离线显示。

<p align="center">
  <img src="./.github/assets/zh/readme-write.webp" width="100%" alt="Plinth 离线渲染多行对齐 LaTeX 数学公式与原生 Mermaid 时序图，无需浏览器运行时。" />
</p>

### 从文件名找到正文

用 `⌘P` 打开快速搜索，按文件名或路径跳转。中文标题可以用拼音检索。需要处理同一个词的多处引用时，在工作区搜索中逐条查看上下文，核对替换预览后再应用。

<p align="center">
  <img src="./.github/assets/zh/readme-search.webp" width="100%" alt="Plinth 统一检索面板：在当前工作区快速搜索笔记标题与正文并即时跳转。" />
</p>

### 把参考资料放在笔记旁边

打开[录音室笔记](docs/public/example-zh)，试着把 [JSON 接线表](docs/public/example-zh/studio-rig-routing.json) 展开成关系图。还可以在工作区查看图片、SVG、CSV、XLSX、DOCX、PDF 等资料。可用的预览格式取决于平台。

<p align="center">
  <img src="./.github/assets/zh/readme-reference.webp" width="100%" alt="Plinth 内置交互式 JSON 结构图预览：以可缩放、可拖拽、可折叠节点图展示 plinth-config.json。" />
</p>

## 性能实测

用 `cargo xtask bench 20 --record target/reference.jsonl` 记录本机的启动时间、首次输入、滚动和内存使用情况。比较两个版本时，请保持设备、显示器、缩放和样本一致。详见[写作性能测量](docs/specs/writing-performance.md)。

## 快速开始

从[发行页](https://github.com/DEEIX-AI/plinth/releases/latest)或[官网](https://plinthwrite.com/zh/downloads)下载对应架构的安装包。各版本提供的格式以发行页为准。

| 平台 | 安装方式 |
| --- | --- |
| macOS | 选择 Apple 芯片或 Intel 版 DMG，将 Plinth 拖到「应用程序」 |
| Windows | 选择对应架构的安装程序、MSI 或便携 ZIP |
| Linux | 运行 AppImage，或使用对应发行版的 Debian、RPM 或 Arch 安装包 |

### 从源码运行

安装 rustup 和平台开发工具后，在仓库根目录运行以下命令。项目固定了 [Rust 工具链](rust-toolchain.toml)。内置终端需要与桌面程序同目录的 `plinth-pty`。

```sh
cargo build --locked -p plinth -p plinth-pty
cargo run --locked -p plinth -- --version
cargo run --locked -p plinth -- --new-instance examples/workspace
```

### 参与开发

欢迎提交 [Issue](https://github.com/DEEIX-AI/plinth/issues/new/choose) 和 Pull Request。报告编辑问题时，附上最小示例、起始光标位置和按键顺序。请用虚构内容替代私人笔记。安全问题请走[私密报告渠道](.github/SECURITY.md)。

[贡献指南](.github/CONTRIBUTING.zh-CN.md) · [模块索引](docs/README.md) · [构建与发布](release/README.md) · [命令行](docs/AGENT_INSTALL.md) · [隐私说明](docs/privacy.zh-CN.md) · [更新日志](CHANGELOG.zh-CN.md)

## 许可证与致谢

本分支的 Plinth 采用 [GNU GPL 第 3 版或后续版本](LICENSE)（`GPL-3.0-or-later`）。历史发行版沿用各自随附的许可，包括 [v0.0.8 的 Apache-2.0](https://github.com/DEEIX-AI/plinth/blob/v0.0.8/LICENSE)。Plinth 最初基于 [Winc](https://github.com/DEEIX-AI/Winc) 开发，上游和第三方声明见 [NOTICE](NOTICE)。
