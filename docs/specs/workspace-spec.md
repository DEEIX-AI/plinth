# `.plinth/` 工作区规范

> 类型：现行规范（长期维护）

本文定义工作区元数据目录 `.plinth/` 的文件布局、边界约定、安全规则、AI 归属 Schema 及外部 Agent 协作协议。

---

## 1. 设计原则

本规范借鉴 Git / Claude Code / Agent Trace / Quiet MD 的工程实践，坚持四条原则：

1. **`.md` 正文零污染**：用户的 Markdown 源文件始终保持标准、干净、可读的纯文本。不得向 `.md` 正文或末尾注入私有坐标块、HTML 注释或标注尾注。
2. **三层数据物理隔离**：
   - **共享配置（Config）**：人类可读的声明式项目配置（`.plinth/config.json`），可随工作区同步或按需纳入版本控制。
   - **可迁移伴生数据（Metadata / Sidecar）**：按文档分片存储的归属记录（`.plinth/attribution/`），跟随本地目录迁移，单文档单文件，避免云盘或 Git 同步冲突。
   - **可丢弃本机缓存（Cache）**：基线快照等派生缓存（`.plinth/cache/`），随时可删可重建，默认不进 Git、不跨设备同步。
3. **版本化、宽容解析与原子写入**：
   - 持久化元数据携带显式版本号（`version: 1`），保留或宽容未知字段，保证老版本不轻易破坏新版本数据。
   - 写入采用「同目录临时文件 + 落盘同步 + 原子替换」，避免崩溃或同步中途写坏文件。
4. **不可信工作区安全边界**：
   - 任何目录里的 `.plinth/` 都可能来自外部仓库或他人分享的文件夹。
   - 必须校验相对路径禁止越界（拒绝 `..`、跨盘符或工作区外路径、禁止指向 `.plinth/` 自身），限制单侧栏元数据文件体积上限（`4 MiB`），解析失败时静默降级、绝不阻断打开或编辑 `.md`。
   - 外部可执行命令（如格式化器）继续沿用显式授权机制；遇到其他工具的配置目录（如 `.obsidian/app.json`）仅只读兼容、绝不改写。

---

## 2. `.plinth/` 目录布局（v1）与本机写锁

### 2.1 工作区目录结构

```text
<workspace-root>/
├── notes/
│   └── draft.md                 # 唯一事实来源：100% 纯净 Markdown
└── .plinth/
    ├── .gitignore               # 首次初始化一次性生成，保护用户后续自定义修改
    ├── config.json              # 工作区配置（JSONC，支持 format、attribution 与局部 markdown）
    ├── attribution/             # [可迁移伴生数据] 按文档分片的 AI 归属记录
    │   └── <doc-id>.json        # doc-id = 归一化 POSIX 相对路径的 64 位 FNV-1a 十六进制（16 字符）
    ├── history/                 # [轻量版本历史，已默认 .gitignore] 内容寻址对象与按设备分片事件日志
    │   ├── objects/<2>/<62>.txt # 不可变文本对象（SHA-256），同步盘零冲突
    │   └── events/<device>.jsonl# 按设备分片的追加事件流（含 author / agent / model / batch_id）
    └── cache/                   # [可丢弃本机缓存] 已被 .plinth/.gitignore 忽略
        └── baselines/
            └── <doc-id>.txt     # 供 diff 重映射使用的最近基线文本快照
```

各文件规则：

- **`.plinth/.gitignore`**：首次在工作区创建 `.plinth/` 时，仅当 `.plinth/.gitignore` 不存在时写入一次默认规则（忽略 `cache/`、`history/`、`*.tmp`、`*.bak`、`.DS_Store`）。此后若用户手动修改或删除该文件，Plinth 不再覆盖或重建，尊重用户的 Git 管理意图。
- **`.plinth/config.json`**：项目级 JSONC 配置，当前支持 `format`、`attribution` 与部分 `markdown` 附件设置（以及可选顶层 `$schema`）；非项目级配置键（如 `editor`、`ui`、`terminal`）报告后忽略，防止打开陌生仓库时意外篡改用户全局界面设置。全局用户配置 `config.json` 的完整校验规则与中英文语义说明由 [`docs/schemas/config-v1.schema.json`](../schemas/config-v1.schema.json) 定义。
- **`.plinth/history/`**：**默认关闭（零写入）**，仅在用户显式开启 `attribution.enabled = true`（全局 `config.json` 或工作区 `.plinth/config.json`）后才创建并写入。开启后记录人类保存（`human`）、Hook/CLI 外部 Agent 编辑（`ai`，含 `agent`/`model`/`batch_id`）及未挂 Hook 的外部直写（`external`）。对象文件不可变，事件按设备分片追加，支持跨设备随工作区迁移且支持 `history revert --batch` 按三方合并整批撤回。
- **`.plinth/attribution/<doc-id>.json`**：同样遵循 `attribution.enabled` 开关（默认关闭，开启前零写入）。`<doc-id>` 由相对工作区根路径归一化（统一 `/` 分隔、去除 `./`、拒绝 `..` 与工作区外路径）后的 UTF-8 字节计算 64 位 FNV-1a 哈希得到（16 位小写十六进制）。按文档独立成片，互不争抢同一文件。
- **`.plinth/cache/baselines/<doc-id>.txt`**：仅对含非空归属记录的文档保存最近一次基线正文，用于在外部工具直接改写 `.md` 时配合 [`crates/plinth-core/src/diff.rs`](../../crates/plinth-core/src/diff.rs) 精确计算位置重映射。

### 2.2 本机写锁（绝不放入 `.plinth/`）

- 写锁用于同一台机器上 GUI 编辑器与独立 CLI 之间的并发写互斥，**严禁将 `.lock` 文件放在工作区 `.plinth/` 内**，否则会随 iCloud / Git 同步到其他设备造成跨机误锁。
- 本机写锁统一存放在本机用户状态目录 `locks/<workspace-id>.lock`：
  - **macOS**：`~/Library/Application Support/plinth/locks/<workspace-id>.lock`
  - **Linux**：`$XDG_STATE_HOME/plinth/locks/<workspace-id>.lock`（默认 `~/.local/state/plinth/locks/<workspace-id>.lock`）
  - **Windows**：`%LOCALAPPDATA%\plinth\locks\<workspace-id>.lock`（便携版为 `<exe_dir>/data/locks/<workspace-id>.lock`）
- `<workspace-id>` 为规范化工作区根路径的 64 位 FNV-1a 十六进制哈希（16 字符）。锁只在单次原子写入或事务提交期间短暂持有，释放后不影响其他进程读写。

---

## 3. AI 归属 Sidecar Schema（v1，对齐 Agent Trace）

字段语义对齐开放规范 [Agent Trace (`agent-trace.dev`)](https://agent-trace.dev) v0.1.0，结合纯文本字符区间与降级定位需求，定义 `.plinth/attribution/<doc-id>.json` 格式如下：

```json
{
  "version": 1,
  "file": "notes/draft.md",
  "fingerprint": "a3f09c12e4b8107d",
  "spans": [
    {
      "start": 128,
      "end": 412,
      "contributor": {
        "type": "ai",
        "agent": "claude-code",
        "model": "claude-sonnet-4-5",
        "vendor": "anthropic"
      },
      "quote": {
        "exact": "## 背景与目标\n\n随着用户...",
        "prefix": "上一节末尾的几个字符",
        "suffix": "下一段开头的几个字符"
      },
      "conversationId": "session_01abc",
      "updatedAt": "2026-12-02T14:00:00Z"
    }
  ]
}
```

关键约定：

- **默认不存储 `human` 区间**：未在 `spans` 中覆盖的字符区间即视为人类作者撰写，最大程度压缩 sidecar 体积并减少噪声。
- **`contributor.type`**：取值收敛为 `"ai"`（AI 生成/改写）、`"quote"`（外部摘录）与 `"mixed"`（混合改写，预留）。`agent`、`model`、`vendor` 为开放字符串，不设死枚举。
- **`start` / `end`**：对应 `.md` 正文的 Unicode 标量值（`char`）左闭右开区间 `[start, end)`，与 `plinth-core` 文本内核保持一致。
- **双保险重映射**：
  1. 优先使用 `.plinth/cache/baselines/<doc-id>.txt` 与当前正文通过 `diff.rs` 计算精确行/词映射；
  2. 若跨设备同步或缓存被清理导致基线缺失，则利用 `quote`（`exact` + `prefix` + `suffix`）做 TextQuote 锚点对齐降级，保证跨设备不轻易丢标。

---

## 4. 外部 Agent 身份识别与剪贴板边界

### 4.1 外部 CLI / Agent 身份识别优先级（4 级）

当外部工具通过 CLI 或 Hook 记录 AI 归属时，按以下优先级确定 `agent`、`model` 与 `vendor`：

1. **显式 CLI 参数**：`--agent`、`--model`、`--vendor`（最高优先级）。
2. **原生 Agent Hook `stdin` JSON**：对接 Claude Code（`PreToolUse` / `PostToolUse`）、OpenAI Codex（`hooks.json`）、Cursor（`.cursor/hooks.json`），直接从 Agent 传入的 JSON 载荷读取 `model`、`session_id` 与目标路径，让 Agent 使用自身内置写文件工具时也能无感记账。
3. **环境变量自动嗅探**：
   - `PLINTH_AGENT`、`PLINTH_MODEL`、`PLINTH_VENDOR`（通用显式覆盖）；
   - `CLAUDECODE=1`（`agent = "claude-code"`，可参考 `ANTHROPIC_MODEL`）；
   - `CODEX_*`（如 `CODEX_MODEL` / `CODEX_THREAD_ID` → `agent = "codex"`）；
   - `CURSOR_AGENT` / `CURSOR_TRACE_ID`（→ `agent = "cursor"`）。
4. **兜底值**：均未命中时诚实记为 `agent = "external-cli"`、`model = null`，不做黑箱猜测。
- **厂商（`vendor`）推导**：未显式指定时，可依据 `model` 常见前缀自动归一化（如 `claude-*` → `anthropic`、`gpt-*`/`o1*`/`o3*`/`o4*`/`codex*` → `openai`、`gemini-*` → `google`、`deepseek-*` → `deepseek`），未知模型保留原名、`vendor` 留空。

### 4.2 外部剪贴板识别边界

- 操作系统与浏览器不会为普通文本复制提供通用的“来自 AI”标记（网页端“复制”按钮通常只调用 `navigator.clipboard.writeText()` 写入纯文本）。
- **不做后台剪贴板轮询，不做统计学黑箱 AI 文本检测器**。
- 粘贴链路策略：
  - **显式主路径**：提供 `Paste as AI`、`Paste Edits From AI`（利用 `diff::inline_changes` 仅将改写/新增词标为 AI）及「粘贴后即时切换为 AI / 摘录」的快捷动作；
  - **被动弱提示（可选）**：仅在用户执行粘贴动作的瞬间，被动读取剪贴板自带来源元数据（如 macOS `org.nspasteboard.source`、HTML `SourceURL` 或高置信度对话结构）给出可忽略的轻提示，由用户一键确认。
