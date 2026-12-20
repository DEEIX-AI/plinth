# Plinth 文档与源码导航

[English](../README.md) · [简体中文](../README.zh-CN.md) · [Contributing](../.github/CONTRIBUTING.md) · [贡献指南](../.github/CONTRIBUTING.zh-CN.md) · [协作约定](../AGENTS.md)

## Start here · 常用入口

| 任务 | 文档或示例 |
| --- | --- |
| Build and run · 本地构建 | [Desktop & WebAssembly](../release/README.md) · [CI](../.github/workflows/ci.yml) |
| Explore a notebook · 试用工作区 | [两篇互相引用的笔记](../examples/workspace) · [Studio notebook](public/example) · [录音室笔记](public/example-zh) |
| Use the CLI · 命令行与外部助手 | [Open a location, move a note, inspect configuration](AGENT_INSTALL.md) |
| Customize Plinth · 制作主题与扩展 | [主题创作指南](../skills/plinth-theme-author/SKILL.md) · [主题示例](../examples/themes) · [插件示例](examples/plugins) · [品牌素材](brand/README.md) |
| Release notes · 更新日志 | [English](../CHANGELOG.md) · [简体中文](../CHANGELOG.zh-CN.md) |
| Privacy and security · 隐私与安全 | [Privacy](privacy.md) · [隐私说明](privacy.zh-CN.md) · [安全问题反馈](../.github/SECURITY.md) |

## Workspace crates · 从问题定位源码

从一个具体的编辑问题开始。光标在汉字后偏移了一格，先看文档的字符位置怎样转换成源码字节位置。如果只在快速输入时发生，再看当前文档、后台解析结果和上一帧的命中位置是否来自同一次修订。

| 领域 | 模块 | 核对内容 |
| --- | --- | --- |
| Text and editing | [core](../crates/plinth-core) · [editor](../crates/plinth-editor) | 文本缓冲、选区、撤销、修订号、文档与工作区状态 |
| Markdown | [markdown](../crates/plinth-markdown) · [richtext](../crates/plinth-richtext) | 增量解析、源码位置、标记显隐、编辑会话与输入规则 |
| Layout and drawing | [typeset](../crates/plinth-typeset) · [render](../crates/plinth-render) · [cpui](../crates/plinth-cpui) · [emoji](../crates/plinth-emoji) | 块排版、字形、CPU 绘制、控件命中与字符序列 |
| Documents and search | [preview](../crates/plinth-preview) · [syntax](../crates/plinth-syntax) · [search](../crates/plinth-search) | 参考文件预览、语法着色和跨文件检索 |
| Files and processes | [backend](../crates/plinth-backend) · [watch](../crates/plinth-watch) · [server](../crates/plinth-server) · [pty](../crates/plinth-pty) | 原子保存、文件监听、远端文件访问和终端辅助进程 |
| Configuration and extensions | [config](../crates/plinth-config) · [theme](../crates/plinth-theme) · [i18n](../crates/plinth-i18n) · [ext](../crates/plinth-ext) · [plugin](../crates/plinth-plugin) · [lsp](../crates/plinth-lsp) | 配置持久化、外观、Fluent 消息、扩展与语言服务 |
| Application | [plinth](../crates/plinth) · [app](../crates/plinth-app) · [web](../crates/plinth-web) | 程序入口、平台事件、桌面窗口和浏览器编辑器 |
| Build and updates | [xtask](../xtask) · [version](../crates/plinth-version) · [update](../crates/plinth-update) | 工作区检查、基准测量、版本与更新校验 |

## Contracts and tests · 规范与验证

- **编辑行为**　[行为矩阵](specs/richtext-matrix.md)覆盖按键、选区、撤销、组字与解析时序。修改前对照[编辑器边界](../crates/plinth-editor/AGENTS.md)、[富文本会话](../crates/plinth-richtext/AGENTS.md)和[预览绘制](../crates/plinth-app/src/app/preview/markdown/AGENTS.md)。
- **用户文件**　[工作区与 CLI](specs/workspace-spec.md)说明移动和链接更新。[存储与恢复](specs/storage-spec.md)列出目录、锁和测试隔离方式。操作失败时按[安全与平台约束](specs/safety-and-platform-invariants.md)核对原件、恢复副本和用户提示。
- **性能**　[写作性能测量](specs/writing-performance.md)区分首屏、首次输入、连续滚动和长时间写作。记录样本、构建方式与设备环境，便于复测。
- **扩展格式**　[主题](specs/theme-spec.md)与[插件](specs/plugin-spec.md)说明支持的字段和加载规则。格式变化同步更新 [配置 Schema](schemas/config-v1.schema.json)、[主题 Schema](schemas/theme-v1.schema.json) 或 [插件 Schema](schemas/plugin.schema.json)。

## 维护文档

行为发生变化时，在同一份改动里更新对应规范和回归用例。面向用户的变更同步更新中英文说明。桌面端会读取两份更新日志，已发布客户端仍会访问 `docs/AGENT_INSTALL.md`，请保留这些入口。临时笔记和本机测试记录放在已忽略的 `docs/local/`。
