<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/brand/plinth-on-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/brand/plinth-on-light.svg" />
    <img src="../../.github/assets/brand/plinth.svg" alt="Plinth" width="240" />
  </picture>

  <p><b>用 Rust 构建的原生、本地优先 Markdown 编辑器。</b></p>

  <p>
    <a href="../../README.md">English</a> ·
    简体中文 ·
    <a href="../zh-TW/README.md">繁體中文</a> ·
    <a href="../ja/README.md">日本語</a> ·
    <a href="../ko/README.md">한국어</a>
  </p>

  <p>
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

## 特性

- **原生轻量**：纯 Rust 自研排版与渲染引擎，不依赖 Electron 与 WebView。
- **本地优先**：笔记始终是你所选文件夹里的普通 `.md` 文件，可自由配合 Git、其他编辑器或 AI 助手使用。
- **自由写作**：在排版后的页面上直接编辑，也可随时切换源码或分屏预览，三种视图共享同一份文档与撤销记录。
- **开箱即用**：离线支持 LaTeX 数学公式、Mermaid 图表、表格、YAML 属性、大纲、支持拼音的工作区检索，以及 PDF / HTML / PNG / Markdown / DOCX / EPUB / LaTeX / RTF 导出。
- **资料伴随写作**：在工作区内直接预览图片、SVG、PDF、CSV、XLSX、DOCX 与交互式 JSON 结构图。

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
