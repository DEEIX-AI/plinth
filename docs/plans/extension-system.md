# Plinth 扩展与插件体系实施计划（E1 → E4）

> 类型：实施计划（待启动）
>
> 前置依赖：[`docs/specs/theme-spec.md`](../specs/theme-spec.md)｜后续生态分发：[`docs/plans/extension-store.md`](./extension-store.md)
>
> 参考规范：[`docs/README.md`](../README.md)｜目标契约落点（结项时沉淀）：`docs/specs/extension-spec.md`
>
> 本文档面向执行 Agent，聚焦 **L0 纯声明式扩展包** 与 **L1 外部命令/标准 JSON 协议插件**，包含架构边界、现状源码锚点、`plinth-extension.toml` v1 与通信协议草案、四阶段实施步骤与避坑清单，可直接按 **E1 → E4** 分 PR 实施。

---

## 1. 目标、非目标与能力分级（L0 / L1 / 远期 L2）

### 核心哲学

不嵌入 WebView 或 JS/V8 运行时，不破坏 Plinth 秒开、低内存、纯 Rust 原生自绘质感；通过 **「L0 纯声明式数据 + L1 外部子进程 JSON 协议 + 显式最小权限」** 覆盖 Markdown 写作场景 90% 以上的高频扩展诉求：主题、语言包、笔记模板、`/` 片段、键位方案、LaTeX 宏、外部图表转 SVG、图床上传、导出发布与文档命令。

### 能力分级

| 层级 | 定位 | 可贡献能力 | 安全模型与运行时 |
| :--- | :--- | :--- | :--- |
| **L0** | 纯声明式数据（零代码、零权限） | `themes`、`localizations`（Fluent `.ftl`）、`templates`（纯 `.md`）、`snippets`（`/` 片段，支持 `$1`/`${1:default}`/`$0` 占位符）、`keymaps`（支持 `os` 与视图作用域）、`tex_macros`（LaTeX 宏），及可选的轻量声明式代码块高亮规则 | 纯数据解析，无脚本引擎、无进程启动与网络能力；安装即生效，**免权限确认弹窗** |
| **L1** | 外部命令 / 协议型插件 | `fence_renderers`（源码 → SVG）、`image_uploaders`（图片文件 → URL）、`commands`（文档命令）、`publish_adapters`（导出/发布）、`configuration`（自动生成原生设置表单），并可向受限声明式 `plinth-cpui` 原生视图演进 | 进程隔离（支持 `oneshot` 默认无状态 JSON 与按需激活的 `daemon` JSON-RPC 2.0 会话）或声明式 HTTP；具备懒启动、空闲回收、崩溃熔断，必须显式声明最小权限并获用户授权 |
| **L2** | 进程内沙盒扩展（**本期不做，仅预留边界**） | 高频编辑期装饰、受限原生声明式侧边/内嵌视图 | 远期由 `wasmtime` Component Model（WIT）+ `plinth-cpui` 受限组件协议承载，与 L1 共用同套权限与视图约束 |

### 非目标

- **不引入浏览器/JS 引擎**：不提供 HTML/CSS/iframe 插件沙盒，不让第三方网页破坏应用整体视觉与帧率稳定性。
- **不接受预编译闭源原生二进制**：扩展不得携带平台原生可执行文件，外部工具统一通过 `permissions.process` 调用用户系统命令或随包分发可读脚本。
- **不污染 `.md` 正文**：所有扩展配置、启用状态与插件偏好全部外置于配置目录，保持 `.md` 100% 纯文本。
- **不破坏 `wasm32` 编译**：`plinth-web` 目标下禁用进程/本地扩展目录加载，确保浏览器交互预览继续编译通过。

---

## 2. 已拍板的架构决策（D1–D8）

以下 8 项决策已在设计阶段确定，执行 Agent 直接遵循即可：

- **D1 · 统一清单元格式 `plinth-extension.toml`（`schema_version = 1`）**：
  - 全部扩展包共用包 ID 规范：`^[a-z0-9][a-z0-9-]*(\.[a-z0-9][a-z0-9-]*)+$`（≤ 64 字符），且目录名必须严格等于 `id`。
  - 纯主题包（仅声明 `contributes.themes`，无 `permissions`、无 L1 执行入口）自动归为 L0 主题包，直接复用 [`theme-spec.md`](../specs/theme-spec.md) 中的 `plinth-theme` 解析与校验管线。
- **D2 · 新增零 GUI 依赖纯数据 Crate `crates/plinth-ext`**：
  - 与 `plinth-theme` 处于同一架构层，**严禁依赖 `plinth-render` / `winit`**，确保 `plinth-cli` 零 GUI 依赖且兼容 `plinth-web`（`wasm32`）。
  - 负责：`plinth-extension.toml` 解析与 `deny_unknown_fields` 严格校验、权限模型与风险分级（`low` / `medium` / `high` / `critical`）、`configuration` Schema 校验、L1 子进程 JSON 请求/响应结构体、路径安全校验（禁止符号链接与 `..` 穿越）。
- **D3 · 开放扩展目录与独立状态文件**：
  - 在 [`crates/plinth-config/src/files.rs`](../../crates/plinth-config/src/files.rs#L86-L122) 新增 `pub fn extensions_dir() -> Option<PathBuf>`（基于 `config_dir().map(|d| d.join("extensions"))`）及 `extensions_state_path()`（`extensions-state.json`）：
    - macOS：`~/Library/Application Support/plinth/extensions/`
    - Windows：`%APPDATA%\plinth\extensions\`（便携版 `<exe_dir>\data\extensions\`）
    - Linux：`$XDG_CONFIG_HOME/plinth/extensions/` 或 `~/.config/plinth/extensions/`
  - 扩展启用状态、已授予的 `permissions_hash` 快照以及各扩展的 `configuration` 值保存在 `extensions-state.json`，避免污染主 `config.json`；`type = "secret"` 凭据写入系统钥匙串或权限收紧（Unix `0600`）的独立凭据存储，不进入明文状态文件与诊断日志。
- **D4 · L1 通信协议：双模式（`oneshot` 无状态 JSON + `daemon` 按需激活 JSON-RPC 2.0）**：
  - 宿主直接通过 `std::process::Command` 启动命令与参数（**严禁拼接 `sh -c` / `cmd /C`**，杜绝命令注入），`stderr` 仅收集作为诊断日志，支持以下两种进程模式：
    - **`oneshot`（默认）**：向 `stdin` 写入单次请求 JSON（`protocol_version = 1`），从 `stdout` 读取单份 JSON 响应后退出；适用于图床上传、一次性文档命令、发布适配器等低频任务，零常驻内存。
    - **`daemon`（常驻会话型，按需激活）**：长驻子进程通过 `stdin`/`stdout` 使用 **JSON-RPC 2.0 + 类 LSP `Content-Length` 消息帧**通信（适用于单篇文档批量渲染数十个图表避免冷启动、以及后续有状态工具与声明式视图扩展）。必须严格遵守懒启动与自动回收：仅在匹配清单 `activation_events` 时拉起（应用冷启动零开销），超过 `idle_timeout_ms`（默认 60000 ms）自动发送 `shutdown` 并在超时后强杀回收；若进程异常崩溃，按指数退避策略重试，**3 分钟内连续崩溃 ≥ 3 次触发自动熔断**（自动停用该扩展并在状态栏/设置页标红提示，支持手动重启/恢复）。
  - **资源与环境隔离**：默认超时按能力分级（图表渲染 10s、图床上传 30s、命令/发布 60s；超时后参考根 [`Cargo.toml`](../../Cargo.toml#L53-L55) 模式使用 `libc` 清理进程组），单次消息/输出 `stdout` 最大读取上限 8 MB，子进程只继承最小环境变量白名单（`PATH`、`HOME` / `USERPROFILE`、`LANG` / `LC_ALL` 等，不透传无关宿主密钥）。
- **D5 · 显式最小权限与变更再授权**：
  - 仅允许以下权限键：
    - `document = "read" | "write"`
    - `workspace = "read"`
    - `clipboard = true`
    - `network = ["https://exact.host[:port]" | "{config.<key>}"]`（`{config.<key>}` 的 `default` 必须为空或本身已在静态 `network` 列表中）
    - `process = ["d2", "pandoc"]`（纯命令名或包内 `scripts/` 解释器白名单；禁止路径分隔符与通配符 `"*"`）
  - **授权生命周期**：L1 插件首次启用前必须由用户通过原生弹窗明确授权并记录 `permissions_hash`；插件更新后只要检测到权限扩大（新增权限键、新增命令、新增域名、`document: read → write`），必须自动停用该插件并提示用户重新授权。
  - 声明式 HTTP 能力（如 `kroki`）由宿主统一复用 `crates/plinth-app/src/web.rs` 发起请求，自动走系统代理并强校验目标源是否在 `permissions.network` 白名单内。
- **D6 · `plinth-i18n` 动态语言包改造约束**：
  - 现状锚点：[`crates/plinth-i18n/src/lib.rs`](../../crates/plinth-i18n/src/lib.rs#L24-L120) 当前使用固定大小 `[OnceLock<&'static str>; Locale::COUNT]` 缓存内置语言消息。
  - 为接入 L0 `localizations` 外部 `.ftl` 语言包，须升级为「内置无锁快路径 + 可选外部覆盖 Bundle（原子 `locale_rev` 标识）」：选用内置语言且无外部扩展覆盖时零额外开销；切换外部语言包时递增 `locale_rev` 并从 `RwLock<Option<Arc<FluentBundle>>>` 查询覆盖文案，缺失键按既有规则自动回退至 `Locale::SOURCE`。
- **D7 · 外部围栏图表复用现有 SVG 矢量管线**：
  - `fence_renderers` 扩展输出标准 SVG 字符串 → 后台工作线程调用 [`plinth_preview::image::load_svg`](../../crates/plinth-preview/src/image.rs#L137-L152) 光栅/矢量解析并存入独立异步缓存（键包含 `lang`、`source_hash`、`dark`、`config_hash`）→ 交由 `plinth-typeset` 绘制。
  - **不闪烁、不阻塞**：编辑态延迟 300ms 去抖后触发重渲染；后台渲染期间保留上一版结果或柔和占位；渲染报错时回退代码块源码并在角标展示可折叠错误详情，主线程输入与滚动保持零阻塞。
- **D8 · 开发态原位挂载与多来源安装**：
  - 支持通过 `plinth-cli ext link <DIR>` 或设置页将任意本地开发目录原位挂载为扩展，外部目录映射列表保存在 `extensions-state.json` 的 `dev_links` 字段（保持主 `config.json` 干净），宿主对其启用文件变更热重载并在设置列表打上醒目的 `Dev` 徽标。
  - 除官方静态商店外，客户端支持导入本地 `.plinth-extension` / `.zip` 归档包以及从外部 Git URL 拉取安装；所有非商店来源一律复用本地 `plinth-ext` 校验与防 Zip Slip/Bomb 解压检查，且在启用/权限授权弹窗中显著展示「未经官方商店审核」风险警示横幅。

---

## 3. 现有代码锚点地图

| 现状文件与符号 | 当前能力 | 扩展体系接入点 |
| :--- | :--- | :--- |
| [`crates/plinth-config/src/files.rs`](../../crates/plinth-config/src/files.rs#L86-L122) (`config_dir`) | 管理配置与状态目录 | D3 新增 `extensions_dir()` 与 `extensions_state_path()` |
| [`crates/plinth-i18n/src/lib.rs`](../../crates/plinth-i18n/src/lib.rs#L24-L120) (`Locale`, `Slot`, `bundle`, `lookup`) | 编译期固定语言表与无锁槽位 | E1 升级为内置快路径 + 外部 `.ftl` 语言包覆盖层 |
| [`crates/plinth-app/src/app/preview/markdown/slash.rs`](../../crates/plinth-app/src/app/preview/markdown/slash.rs) (`Slash`, `command_hits`, `apply_slash`) & `suggest.rs` | 硬编码 `/` 斜杠写作命令枚举 | E1 扩展外部 `snippets` 条目与新建 `templates` 候选 |
| `crates/plinth-app/src/keymap/` (`Preset`, `install`, `current`) | 内置键位方案与基础用户覆盖 | E1 接入 L0 自定义 `keymaps` 方案 |
| `crates/plinth-typeset/src/math.rs` & `crates/plinth-preview/src/markdown/math.rs` | 内置 TeX 数学解析与排版 | E1 接入 L0 `tex_macros` 宏展开映射 |
| [`crates/plinth-typeset/src/lib.rs`](../../crates/plinth-typeset/src/lib.rs#L948-L953) (`Block::Code`) & [`image.rs`](../../crates/plinth-preview/src/image.rs#L137-L152) (`load_svg`) | 仅对 `"mermaid"` 走图表管线，其余走代码高亮；已有完整 SVG 解析绘制能力 | E2 对已启用 `fence_renderers` 覆盖的语言接入异步 SVG 渲染缓存 |
| [`crates/plinth-app/src/app/editor/paste.rs`](../../crates/plinth-app/src/app/editor/paste.rs#L254-L291) (`paste_image`) | 粘贴截图直接落盘本地图片文件夹 | E2 在选用图床扩展时异步上传并替换临时占位链接，失败回退本地保存 |
| [`crates/plinth-app/src/updates.rs`](../../crates/plinth-app/src/updates.rs#L19)（使用 `crate::web`）与 `crates/plinth-app/src/web.rs` | 调用系统 `curl` / `wget` 发 HTTP 请求并遵守系统代理 | E2/E3 复用宿主安全 HTTP 代理（如 `kroki`），避免引入 TLS 依赖 |
| `crates/plinth-app/src/app/input/palette.rs` & [`settings.rs`](../../crates/plinth-app/src/app/settings.rs) | 命令面板与设置面板状态管理 | E1/E3 接入扩展命令、发布菜单、`configuration` 自动设置页 |
| [`crates/plinth-cli/src/main.rs`](../../crates/plinth-cli/src/main.rs) & `commands.rs` | 无 GUI 工作区 CLI | E4 新增 `ext check` / `ext init` / `ext test` / `ext list` |

---

## 4. `plinth-extension.toml` v1 清单与 L1 JSON 协议规范

### 4.1 扩展目录规范

```text
<extensions_dir>/
  <id>/
    plinth-extension.toml   # 必需：扩展清单
    themes/                 # L0：子主题目录（内含 theme.toml）
    locales/                # L0：Fluent .ftl 语言包
    templates/              # L0：纯 .md 文档模板
    snippets/               # L0：TOML 片段清单
    keymaps/                # L0：键位方案文件
    scripts/                # L1：扩展自带可读脚本源码（Python / Node / Shell 等）
    fixtures/               # 可选：供 plinth-cli ext test 使用的本地测试样例（不打包）
    README.md               # 可选：扩展说明与依赖前置条件
```

### 4.2 `plinth-extension.toml` 清单字段

- **顶层必填/可选元信息**：
  - `schema_version = 1`（必填）
  - `id`（必填，格式 `author.name`，等于文件夹名）
  - `name`、`version`（必填，SemVer）、`author`、`description`
  - `tags`（限定商店分类枚举，如 `["Diagram"]`、`["Image Uploader"]`、`["Language Pack"]`）
  - `os`（可选平台限制：`["macos"]` / `["windows"]` / `["linux"]`）
  - `min_plinth_version`（可选，SemVer）、`unlisted`（可选 `bool`）
  - `activation_events`（可选 `string[]`，仅 `daemon` 模式生效：支持 `on_fence:<lang>`、`on_command:<id>`、`on_file_ext:<ext>`、`on_workspace_contains:<glob>`）
- **`[permissions]`**（L0 必须省略）：
  - `document`：`"read"` | `"write"`
  - `workspace`：`"read"`
  - `clipboard`：`bool`
  - `network`：`string[]`（精确 `https://host[:port]` 或 `"{config.<key>}"`）
  - `process`：`string[]`（精确可执行命令名列表）
- **`[contributes]`**：
  - L0 贡献点：
    - `themes`：`string[]`（相对目录，如 `["themes/ash"]`）
    - `localizations`：`[{ locale, name, dir }]`
    - `templates`：`string`（目录路径）
    - `snippets`：`string`（TOML/JSON 文件路径，正文支持 `$1`、`${1:默认值}`、`$0` tab-stop 占位符）
    - `keymaps`：`[{ id, title, path, os, when }]`（支持可选 `os` 平台限定与 `when` 编辑/预览视图作用域过滤）
    - `tex_macros`：键值对 `{ macro = "expansion" }`
  - L1 贡献点：
    - `fence_renderers`：`[{ id, langs, title, runner, timeout_ms }]`（`runner.kind = "command" | "kroki"`，`runner.mode = "oneshot" | "daemon"` 默认 `"oneshot"`，可选 `idle_timeout_ms` 默认 `60000`）
    - `image_uploaders`：`[{ id, title, runner, timeout_ms }]`
    - `commands`：`[{ id, title, category, runner, timeout_ms }]`
    - `publish_adapters`：`[{ id, title, capabilities, runner, timeout_ms }]`（`capabilities` 子集 `["draft", "media"]`）
    - `configuration`：`{ title, properties = { <key> = { type, title, description, default, enum, enum_labels, when, format } } }`（支持 `boolean` / `string` / `number` / `secret` / `file`）

### 4.3 示例清单

**示例 A（L0 纯数据扩展 — LaTeX 宏与笔记模板包）**：

```toml
schema_version = 1
id = "plinth.academic-kit"
name = "Academic Writing Kit"
version = "1.0.0"
author = "Plinth"
description = "提供论文常用 LaTeX 宏定义与文献阅读 Markdown 模板。"
tags = ["Math", "Template"]

[contributes]
templates = "templates"

[contributes.tex_macros]
RR = "\\mathbb{R}"
NN = "\\mathbb{N}"
E = "\\mathbb{E}"
argmin = "\\operatorname*{arg\\,min}"
```

**示例 B（L1 外部命令扩展 — D2 图表渲染器）**：

```toml
schema_version = 1
id = "plinth.d2"
name = "D2 Diagrams"
version = "1.0.0"
author = "Plinth"
description = "使用本机 d2 命令或 Kroki 服务将 d2 代码块渲染为矢量图。"
tags = ["Diagram"]

[permissions]
process = ["d2"]
network = ["https://kroki.io", "{config.server}"]

[[contributes.fence_renderers]]
id = "d2"
title = "D2"
langs = ["d2"]
timeout_ms = 10000

[contributes.fence_renderers.runner]
kind = "command"
program = "scripts/render_d2.py" # 或直接指向已声明的外部适配器 / 命令映射

[contributes.configuration]
title = "D2"

[contributes.configuration.properties.backend]
type = "string"
enum = ["command", "kroki"]
enum_labels = ["本地 d2 命令", "Kroki 服务"]
default = "command"
title = "渲染后端"

[contributes.configuration.properties.server]
type = "string"
default = ""
title = "自定义 Kroki 地址"
description = "仅在选择 Kroki 后端时生效，留空使用官方 kroki.io。"
when = { backend = "kroki" }
```

### 4.4 L1 统一 stdin/stdout JSON 协议（`protocol_version = 1`）

#### 4.4.1 无状态单次模式（`oneshot`，默认）

**通用请求包裹体（宿主写入子进程 `stdin`）**：

```json
{
  "protocol_version": 1,
  "capability": "fence.render",
  "extension_id": "plinth.d2",
  "config": { "backend": "command", "dark": false },
  "payload": { }
}
```

按四种 L1 能力的 `payload` 与标准响应 `result` 约定如下：

| 能力 | 请求 `payload` 字段 | 成功响应 `result` 字段 |
| :--- | :--- | :--- |
| `fence.render` | `{ "lang": "d2", "source": "...", "dark": bool }` | `{ "format": "svg", "svg": "<svg ...>...</svg>" }` |
| `image.upload` | `{ "file_path": "/abs/tmp/img.png", "mime": "image/png", "doc_dir": "..." }` | `{ "url": "https://...", "alt": "..." }` |
| `command.run` | `{ "command_id": "...", "doc_path": "...", "text": "..." , "selection": { "start": 0, "end": 0 } }`（受 `document` 权限门控） | `{ "edits": [{ "start_char": 0, "end_char": 10, "text": "..." }], "notice": "..." }` |
| `publish.execute` | `{ "adapter_id": "...", "title": "...", "markdown": "...", "doc_path": "...", "draft": bool }` | `{ "url": "https://...", "notice": "..." }` |

失败时统一返回：

```json
{
  "ok": false,
  "error": { "code": "tool_missing", "message": "未找到 d2 可执行程序" }
}
```

> **命令写入安全约束**：`command.run` 返回 `edits` 时，宿主必须校验扩展声明了 `document = "write"` 且字符范围合法，并封装为标准单步 Undo 事务写入编辑器，用户随时可按 `Cmd+Z` / `Ctrl+Z` 整步撤销。

#### 4.4.2 常驻会话模式（`daemon`，JSON-RPC 2.0）

当 `runner.mode = "daemon"` 时，宿主按清单 `activation_events` 懒启动唯一长驻子进程，经 `stdin`/`stdout` 使用与 LSP 一致的 `Content-Length: <bytes>\r\n\r\n` 帧头收发 **JSON-RPC 2.0** 消息：

- **标准方法**：
  - `initialize`：宿主在激活后首帧发送 `{ "protocol_version": 1, "extension_id": "...", "config": {...} }`，校验扩展就绪状态与声明能力。
  - 能力调用方法：`fence.render`、`image.upload`、`command.run`、`publish.execute`，其 `params` 与返回 `result` 字段结构完全复用上表 `oneshot` 约定，零迁移成本。
  - `shutdown`：当距离上次请求超过 `idle_timeout_ms`（默认 `60000`）或停用扩展/退出应用时，宿主发送 `shutdown` 请求给子进程优雅清理（超时 3 秒未退出则强杀进程组）。
- **韧性与熔断**：单次调用仍受各自 `timeout_ms` 与 8 MB 单帧上限约束；进程意外退出时采用指数退避（如 1s / 2s / 4s）按需拉起，若 3 分钟内连续崩溃达到 3 次则自动熔断停用并保留错误日志供用户排查。

---

## 5. 四阶段实施路线（E1 → E4）

### E1 · `crates/plinth-ext` 与 L0 纯声明式扩展包

- **目标**：建立零 GUI 依赖的扩展核心包，跑通全部 L0 纯声明式能力与本地管理设置页。
- **任务清单**：
  1. **新建 `crates/plinth-ext`**：
     - 在根 [`Cargo.toml`](../../Cargo.toml) 注册 `plinth-ext`；
     - 实现清单反序列化（严格 `deny_unknown_fields`）、权限对象与风险等级推导、路径穿越/符号链接安全检查；
     - 在 [`crates/plinth-config/src/files.rs`](../../crates/plinth-config/src/files.rs#L86-L122) 新增 `extensions_dir()` 与 `extensions_state_path()`。
  2. **升级 `crates/plinth-i18n`**：
     - 支持加载已启用 L0 扩展的 Fluent `.ftl` 语言包叠加层，增加 `locale_rev` 方便界面在切语言包时刷新缓存。
  3. **实现 `ExtensionRegistry` 与 6 项 L0 接入（`crates/plinth-app`）**：
     - `themes`：把 L0 主题包自动注册进 `ThemeRegistry`；
     - `localizations`：接入设置页语言列表；
     - `templates`：接入新建笔记模板菜单（`.md` 纯文件拷贝，无额外语义）；
     - `snippets`：接入 [`slash.rs`](../../crates/plinth-app/src/app/preview/markdown/slash.rs) `/` 命令列表（支持解析 `$1` / `${1:default}` / `$0` tab-stop 光标落点与占位符）；
     - `keymaps`：接入设置页快捷键方案列表（支持 `os` 与视图作用域条件匹配）；
     - `tex_macros`：在数学公式排版前注入自定义宏展开映射。
  4. **新增设置页「扩展」基础面板**：
     - 展示已扫描的扩展（名称、ID、版本、层级 `L0`/`L1`、状态开关、`Dev` 开发挂载标记、损坏/熔断状态提示）及「打开扩展目录」按钮。
- **验收标准**：
  - 启动扫描 50 个以上未启用 L0 扩展 manifest 不出现明显启动延迟；
  - 6 类 L0 贡献点均有独立单测或快照验证；
  - `cargo clippy --workspace --all-targets --locked -- -D warnings` 与 `plinth-web`（`wasm32`）编译通过。

---

### E2 · L1 子进程沙盒运行器 + 图表渲染 + 图床上传

- **目标**：落地安全的 L1 外部进程执行与授权体系，解决图表扩展与图床上传两大刚需痛点。
- **任务清单**：
  1. **L1 子进程运行器（`crates/plinth-app`，仅非 `wasm32`）**：
     - 优先落地 `oneshot` 无状态运行器及共用的进程安全基座：校验 `permissions.process` 白名单、直连 `Command::new`（无 shell）、最小环境变量、超时强杀进程组、`stdout` 8 MB 截断、异步后台工作池与连续崩溃计数/自动熔断停用机制。
  2. **权限弹窗与变更再授权**：
     - 启用含 L1 权限的扩展前弹出权限清单确认框，记录 `permissions_hash`；
     - 重载或更新后若 `permissions_hash` 发生变化且涉及权限扩大，自动停用扩展并在界面标红提示需重新授权。
  3. **落地 `fence_renderers`**：
     - 区分直接 `command` 与声明式 `kroki`（走 `web.rs` 并强校验 `permissions.network`）；
     - SVG 结果经 `load_svg` 存入异步缓存并接管 [`Block::Code`](../../crates/plinth-typeset/src/lib.rs#L948-L953) 非 `mermaid` 且命中扩展语言的代码块渲染，支持编辑防抖、错误回退与复制源码保留。
  4. **落地 `image_uploaders`**：
     - 在 [`paste_image`](../../crates/plinth-app/src/app/editor/paste.rs#L254-L291) 挂载可选图床上传策略（本地默认 vs 指定已启用上传器）；
     - 上传期间先插入占位或本地临时引用，成功替换为远程 URL，失败或超时自动回退为本地保存并状态栏提醒；
     - `secret` 配置项写入受限权限独立凭据区，禁止落入 `config.json` 与错误日志。
- **验收标准**：
  - 新增单测（使用本地 mock 可执行脚本/CLI）覆盖：超时进程组清理、超大 `stdout` 截断、未声明命令拦截、未声明 `network` 源拦截、权限扩大自动降级禁用、SVG 渲染失败回退源码、图床上传失败保底本地落盘。

---

### E3 · `daemon` 常驻会话管理器、文档命令、`publish_adapters` 与自动生成扩展设置页

- **目标**：让插件无需自己写任何 GUI 即可拥有完整配置表单，支持高频无冷启动的常驻 JSON-RPC 会话，并提供受权限与 Undo 保护的文档级命令和发布导出能力。
- **任务清单**：
  1. **JSON Schema 驱动的原生设置表单**：
     - 根据清单中的 `contributes.configuration`，利用 `plinth-cpui` 现有控件渲染开关、单选下拉、文本输入、数字步进、隐藏明文的 `secret` 框与文件选择行，支持 `when` 条件显隐联动，值实时持久化至 `extensions-state.json`。
  2. **`daemon` JSON-RPC 2.0 会话管理器（`crates/plinth-app`，仅非 `wasm32`）**：
     - 实现 `Content-Length` 消息帧收发、`activation_events` 匹配懒启动、`idle_timeout_ms` 空闲自动 `shutdown` 回收、以及指数退避重连与连续崩溃自动熔断，优先供 `fence_renderers` 批量渲染与后续有状态扩展复用。
  3. **落地 `commands`**：
     - 注册至命令面板；根据 `permissions.document` 决定是否传入正文及是否允许应用 `edits`；所有正文写入走标准单步 Undo 事务，保证可撤销性与并发修订号保护。
  4. **落地 `publish_adapters`**：
     - 在文档菜单或导出入口提供已启用的发布适配器（如 Pandoc 导出 / 博客推送），展示草稿选项与状态栏结果链接。
- **验收标准**：
  - 同一文档包含 20+ 个启用 `daemon` 模式的扩展图表块时，只复用单个长驻子进程完成渲染，并在空闲超过 `idle_timeout_ms` 后自动退出回收；
  - `daemon` 进程被模拟连续崩溃 3 次后触发自动熔断停用并在设置页给出提示；
  - `document = "read"` 插件返回 `edits` 时被宿主硬拦截并报错；
  - `document = "write"` 插件修改正文后，按一次撤销即可完整回退；
  - `configuration` 含 `when` 条件字段与 `secret` 遮罩在设置快照测试中表现正确。

---

### E4 · CLI 校验/测试闭环、JSON Schema 与 Agent Authoring Skill

- **目标**：提供与未来商店完全同源的本地 CLI 体检与协议测试工具，并发布官方插件创作 Skill。
- **任务清单**：
  1. **扩展 `crates/plinth-cli`（保持零 GUI 依赖）**：
     - 在 `crates/plinth-cli/Cargo.toml` 添加 `plinth-ext.workspace = true`；
     - 新增命令组（全支持 `--json`）：
       - `plinth-cli ext check <DIR> [--json]`：校验清单字段、权限声明合理性、风险评级、禁止二进制/混淆源码/符号链接/`..` 逃逸、所有引用文件路径存在；
       - `plinth-cli ext init <DIR> --id <ID> --kind l0|fence|uploader|command`：生成对应能力的合规脚手架与默认 `fixtures/`；
       - `plinth-cli ext test <DIR> [--json]`：读取扩展的 `fixtures/` 样本直接跑一遍 L1 JSON 协议（覆盖 `oneshot` 与 `daemon` 两种模式），验证超时、JSON Schema 合规性与输出 SVG/URL/edits 合法性；
       - `plinth-cli ext list [--json]`：列出本地扩展目录（含 `Dev` 挂载目录）状态与权限摘要；
       - `plinth-cli ext link <DIR>` / `plinth-cli ext unlink <ID>`：原位挂载或卸载本地开发扩展目录（写入 `extensions-state.json` 的 `dev_links`）。
  2. **发布 JSON Schema**：
     - 新增 `docs/schemas/extension-v1.schema.json`，加测试保证与 `plinth-ext` Rust 结构（含 `mode`、`activation_events`、`idle_timeout_ms` 等字段）严格同步。
  3. **编写官方创作 Skill**：
     - 新增 `skills/plinth-extension-author/SKILL.md`，引导用户 Agent 遵循：优先选 L0 再选 L1、`oneshot` vs `daemon` 模式与 `activation_events` 选型、最小权限清单、`stdin`/`stdout` JSON 协议契约、`ext init / link → 编码与写 fixtures → ext check → ext test` 闭环验证。
  4. **文档收口（遵循 [`docs/README.md`](../README.md) 规范）**：
     - 沉淀稳定契约至 `docs/specs/extension-spec.md`，更新 [`docs/README.md`](../README.md)。
- **验收标准**：
  - 随仓附带 2–3 个黄金示例扩展（如 L0 宏与模板包、L1 `fence_renderer` 示例、`image_uploader` 示例）均可被 `plinth-cli ext check` 与 `ext test` 零错误通过；
  - 构造包含可执行二进制、`eval`/混淆痕迹、越界路径、`document: write` 未授权等反例均被 `ext check` 返回非 0 拦截。

---

## 6. 安全与工程红线清单

1. **命令执行零 Shell 拼接**：严禁使用 `sh -c` / `cmd /C` 执行插件程序或参数；所有外部命令必须使用 `Command::new(bin).args(...)` 并预先经过 `permissions.process` 校验。
2. **权限最小化与防提权**：不声明 `document` 则禁止读取正文，声明 `"read"` 则禁止应用 `edits`；不声明 `network` 则禁止宿主代发请求；升级扩大权限必须强制暂停并重新弹窗授权。
3. **凭据隔离**：`secret` 字段绝不写进 `config.json`、错误报告、状态栏报错或日志文件中。
4. **Workspace Lint 与依赖约束**：严格遵守根 `Cargo.toml` 的 `unsafe_code = "deny"`、`missing_docs`（全公开 API 须补中文 doc 注释，行宽 ≤ 100 列）、`default-features = false`、`wasm32` 条件编译隔离（`#[cfg(not(target_arch = "wasm32"))]`）及纯 ASCII commit/PR 标题规范；`plinth-ext` 与 `plinth-cli` 绝不引入 `plinth-render` / `winit`。

---

## 7. 统一验证命令清单

```sh
# 1. 格式与全工作区 Clippy 检查
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings

# 2. 无 GUI 核心包测试（含 plinth-ext 与 plinth-cli）
cargo test -p plinth-ext -p plinth-config -p plinth-i18n -p plinth-typeset -p plinth-preview -p plinth-cli --locked

# 3. 桌面主程序测试（含扩展加载、L1 协议沙盒与权限再确认）
cargo test -p plinth-app --locked

# 4. wasm32 构建验证
cargo check -p plinth-web --target wasm32-unknown-unknown --locked

# 5. E4 完成后验证范例扩展自检闭环
plinth-cli ext check examples/extensions/plinth.academic-kit --json
plinth-cli ext test examples/extensions/plinth.d2 --json
```
