# Plinth 应用存储与数据布局规范

> 类型：现行规范与目标架构契约（长期维护）
>
> 与 [`workspace-spec.md`](./workspace-spec.md) 分工：本文定义 Plinth 跨平台本机应用数据四层目录、全量文件清单、工作区 `.plinth/` 瘦身边界、隐私权限、GC 配额、迁移兼容及测试隔离契约；[`workspace-spec.md`](./workspace-spec.md) 负责 `.plinth/` 内部配置与 sidecar schema 细节。

---

## 1. 核心设计原则

1. **`.md` 正文零污染**：用户的 Markdown 源文件始终保持标准纯文本。不得向正文或 Frontmatter 注入私有 ID、HTML 注释或位置标记。
2. **工作区与本机物理分离**：工作区内的 `.plinth/` 只放极轻、低频变更、适合团队共享的配置；重资产（历史对象库、审阅基线、缓存、高频窗口状态）一律存放在本机应用数据目录，避免污染 iCloud Drive、Dropbox 或 Git 仓库。
3. **四层系统目录规范**：按主流桌面应用（Zed / Typora / VS Code）与操作系统惯例，严格拆分为 **配置（Config）**、**持久数据与状态（Data / State）**、**可重建缓存（Cache）** 与 **日志和运行时锁（Logs / Runtime）**；Cache 与 Runtime 目录绝不进入 Time Machine 或系统同步备份，Windows 便携版继续收拢于 `<exe_dir>\data\` 单目录。
4. **隐私目录最小权限**：包含用户笔记正文或工作区路径的目录（历史、基线、热退出备份、已放弃草稿）在 Unix 平台上强制使用 `0700` 权限，文件尽量使用 `0600`；脱敏诊断包绝不采集其中任何内容。
5. **原子写盘与可重建性**：配置文件与持久化索引采用「同目录临时文件 + `sync_file` + 原子替换」；任何缓存删除后都可无损重建，不应因为缓存损坏而阻断打开笔记。
6. **测试与开发绝对隔离**：任何单元测试、集成测试或离屏快照测试严禁读写真实用户的配置、状态、历史、备份或锁目录。

---

## 2. 当前实现与范围（v2 存储底座）

### 2.1 本机应用数据

[目录解析入口](../../crates/plinth-config/src/files.rs) 供 GUI 和 CLI 共用。下表中的文件名相对各层根目录，分平台路径见 §3.1，环境变量优先级见 §5。

| 分层 | 当前文件与目录 | 解析及写入 |
| :--- | :--- | :--- |
| Config | `config.json`、`config.json.bak`、`export-presets.json`、`sync-profiles.json`、`themes/`、`extensions/`、`extensions-state.json`、`shell/` | `config_dir()`。插件授权状态由 `extensions_state_path()` 定位。 |
| State | `state.json`、`state.lock`、`workspaces.json`、`workspaces/`、`device-id` | `state_dir()`。状态文件锁仍在状态文件旁。 |
| State | `backups/`、`discarded-drafts/`、`local-history/<16-hex>/<ts>.snap` | `backups_dir()`、`discarded_drafts_dir()`、`local_history_dir()`。保留原有快照散列及读写格式。 |
| Data | `fonts/` | `fonts_dir()`。Linux 新安装使用 XDG 数据目录，旧库兼容见 §4。 |
| Cache | `plinth-markdown-images/` | `cache_dir()`。图片缓存可重建。 |
| Logs | `crash.log`、`crash.log.old` | `logs_dir()`。旧日志留在原处。 |
| Runtime | `locks/<workspace-id>.lock`、单实例锁和本机套接字 | `locks_dir()`、`runtime_dir()`。备份槽位锁仍在 `backups/` 内。 |

Unix 上，创建敏感目录时设置 `0700`，桌面启动维护时也收紧已有的备份、放弃草稿、本机历史、日志和工作区锁目录。维护不创建尚未使用的目录。

### 2.2 工作区与后续规划

[`WorkspaceLayout::ensure_initialized()`](../../crates/plinth-config/src/workspace.rs) 在初始化或再次写入元数据时补齐缺失的 `.gitignore`，已有文件保持原样。仅打开普通目录不会触发初始化。

现有 `.plinth/attribution/`、`.plinth/history/` 和 `.plinth/cache/baselines/` 继续按 [工作区规范](./workspace-spec.md) 运行。§3.2 的权限、配额矩阵是目标契约，§3.3 的重资产迁出、§3.4 的统一历史对象库及审阅能力尚未实现。

---

## 3. 目标四层架构（v2 · 重构契约）

### 3.1 跨平台四层根目录映射

| 分层 | 语义与备份属性 | macOS | Windows（安装版） | Linux（XDG） |
| :--- | :--- | :--- | :--- | :--- |
| **Config（配置）** | 人类可编辑声明式设置与扩展；随系统迁移 | `~/Library/Application Support/Plinth/` | `%APPDATA%\Plinth\` | `$XDG_CONFIG_HOME/plinth/`（默认 `~/.config/plinth/`） |
| **Data / State（持久数据）** | 本机历史对象库、热退出备份、草稿、应用状态与安装资产；进本机备份 | `~/Library/Application Support/Plinth/` | `%LOCALAPPDATA%\Plinth\`（沿用原位置） | `$XDG_DATA_HOME/plinth/` 与 `$XDG_STATE_HOME/plinth/` |
| **Cache（可重建缓存）** | 图片解码、搜索索引、渲染缓存；随时可删，**不进备份** | `~/Library/Caches/io.github.loosand.plinth/` | `%LOCALAPPDATA%\Plinth\Cache\` | `$XDG_CACHE_HOME/plinth/`（默认 `~/.cache/plinth/`） |
| **Logs / Runtime（日志与临时锁）** | 运行日志、崩溃报告、短生命周期文件锁；随系统临时目录回收 | 日志 `~/Library/Logs/Plinth/`<br>锁 `$TMPDIR/plinth-<uid>/locks/` | 日志 `%LOCALAPPDATA%\Plinth\Logs\`<br>锁 `%TEMP%\Plinth\locks\` | 日志 `$XDG_STATE_HOME/plinth/logs/`<br>锁 `$XDG_RUNTIME_DIR/plinth/locks/`（回退 `/tmp/plinth-<uid>/locks/`） |

> **Windows 便携版**：在可执行文件旁检测到 `data\` 时，新布局使用 `data\config\`、`data\state\`、`data\cache\`、`data\logs\` 和 `data\locks\`。若存在平铺版配置、历史、备份或其他旧数据，Config 和 Data / State 继续共用 `data\`。显式指定总根、配置或状态目录时，跳过从安装版导入配置与状态。
>
> **macOS 大小写**：新建和大小写不敏感卷统一使用 `Plinth`。大小写敏感卷上仅有旧目录 `plinth` 时，配置和状态共同沿用该目录。

### 3.2 全量文件与权限矩阵

| 路径（相对所属分层根） | 分层 | Unix 权限 | 写入方 | 系统备份 | 可安全删除 | 保留与 GC 策略 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `config.json`、`config.json.bak` | Config | `0644` | GUI / CLI / 用户手改 | 是 | 否（删即重置设置） | 永久；写回前发现注释或坏 JSON 先备份 `.bak` |
| `export-presets.json`、`sync-profiles.json` | Config | `0644` / `0600` | GUI / 用户手改 | 是 | 否 | 永久；若含凭据应尽量收敛至最小权限或系统钥匙串 |
| `themes/`、`extensions/`、`extensions-state.json`、`shell/` | Config | `0755` / `0644` | 插件管理 / GUI | 是 | 按需重装 | 永久 |
| `state.json`、`state.lock`、`workspaces.json`、`device-id` | Data / State | `0700` / `0600` | GUI 启动与关闭 | 是 | 是（重置最近打开列表） | 永久，记录规范化工作区路径与最近会话 |
| `history/`（含 `objects/` 与 `workspaces/<ws-id>/`） | Data / State | **`0700` / `0600`** | GUI 历史与审阅引擎 | 仅本机 | 仅在放弃历史与审阅时删 | 全局配额 + 对象引用计数 GC（见 3.4） |
| `backups/` | Data / State | **`0700` / `0600`** | 热退出后台线程 | 仅本机 | 否（未保存草稿恢复前） | 会话正常关闭且已存盘后清理对应备份；启动回收陈旧 `.lock` |
| `discarded-drafts/` | Data / State | **`0700` / `0600`** | 关闭文档选「不保存」 | 仅本机 | 是 | 默认保留 30 天后自动清理 |
| `fonts/` | Data | `0755` | 字体库下载/导入 | 是 | 否（含用户导入字体和标签） | 永久 |
| `plinth-markdown-images/` 等渲染与索引缓存 | Cache | `0755` | 预览/搜索/渲染层 | **否** | **随时可删** | 按 LRU / 体积上限自动淘汰 |
| `crash.log`、`crash.log.old` | Logs | `0700` / `0600` | 日志/崩溃处理 | 否 | **随时可删** | 单文件超限轮转（`.old`），保留近期日志 |
| `locks/<workspace-id>.lock` | Runtime | `0700` / `0600` | GUI 保存 / CLI | 否 | **仅当未持有锁时可删** | 启动期非阻塞 `try_lock` 探测回收 |

### 3.3 工作区 `.plinth/` 瘦身规范（v2）

工作区 `<workspace-root>/.plinth/` 严格收敛为「**极轻、低频、可进 Git**」：

```text
<workspace-root>/.plinth/
├── .gitignore    # 凡存在 .plinth/ 且未存在 .gitignore 时确保写入（排除 *.tmp / *.bak / .DS_Store 与历史遗留目录）
└── config.json   # 仅包含项目白名单覆盖项（format / markdown 附件 7 项 / 追踪开关等）
```

- **默认不自动创建**：打开普通文件夹且无工作区自定义配置时，不在用户目录生成 `.plinth/`；
- **修复 `.gitignore` 漏写**：无论 `.plinth/` 是否新建，只要 `ensure_initialized()` 检测到 `.plinth/.gitignore` 缺失，均应安全补写默认忽略规则（含对旧版遗留 `cache/`、`history/`、`attribution/` 的忽略，防止旧工作区误提交）；
- **重资产全部外迁**：v1 原型中的 `attribution/`、`history/`、`cache/baselines/` 迁出到本机 `Data / State` 层的 `history/workspaces/<ws-id>/`，用户工作区不再产生高并发读写文件或二进制碎片。

### 3.4 统一历史与审阅对象库布局（`history/`，`0700`）

将当前分散在 `local-history/<16-hex>/<ts>.snap` 的无去重全量快照与 `.plinth/history/` 原型整合为单一两级内容寻址仓库（参考 Git 与 Resomark `PrivateHistory`、VS Code `workspaceStorage` 反向索引）：

```text
<Data>/history/                          # Unix 权限 0700
├── objects/
│   └── <2-hex>/<62-hex>                 # 不可变 SHA-256 文本对象（0600，仅存 UTF-8 文本，可按阈值压缩）
└── workspaces/
    └── <workspace-id>/                  # 规范化根路径的摘要（16-hex）
        ├── workspace.json               # 反向元数据：root_path、folder_name、inode/birthtime、created_at、last_opened_at（参考 VS Code）
        ├── baseline.json                # 审阅基线索引：已确认相对路径 -> blob sha256 + mtime + size + 人机编辑区间
        ├── milestones/                  # 工作空间级里程碑存档（manifest -> 各文件 sha256）
        └── checkpoints/                 # 单文件保存检查点索引（按 doc-id 分片，引用 objects/，零重复存储）
```

**大小边界与 GC 契约**：
- 文本内容追踪上限：**单文件 ≤ 64 MB**；行内词级 Diff 上限：**≤ 1 MB**（超出仅做整文件替换提示）；二进制文件不写入对象库。
- 单文件检查点折叠与全局配额：按时间与次数分层裁剪（近端高频、远端稀疏），全局历史仓库到达配额上限时按 LRU + 对象引用计数统一清理无引用 `objects/<2>/<62>`。
- 目录搬家重绑：通过 `workspace.json` 记录的旧路径与目录指纹识别同一工作区搬家/改名，避免旧基线与历史变为孤儿。

### 3.5 运行时写锁契约（`locks/`）

- 写锁仅用于同机 GUI 与外部 CLI 并发写入保护，禁止放入工作区 `.plinth/`，并从持久 `Application Support` 移至操作系统运行时临时目录（`Runtime/locks/`）。
- 桌面应用启动时扫描当前 `locks/` 和 `backups/` 第一层。只处理 16 位十六进制哈希、`empty` 或 `empty-<数字>` 命名的普通 `.lock` 文件。无法立即取得独占锁、非空、符号链接及其他名称一律跳过。正常释放备份锁时清空进程号，异常退出残留的非空文件留待下次使用该槽位。
- 回收备份锁前和取得锁后都检查对应目录。目录有内容、不可读或为符号链接时，保留锁。若任一编号槽位仍有草稿，同时保留恢复所有无目录窗口所需的 `empty.lock`。恢复时遇到回收中的空锁或已删除的锁路径会重试，所有槽位共用 5 秒等待上限。已由其他 Plinth 实例持有并写入进程号的槽位直接跳过。
- 回收者持锁核实路径和长度，仍持锁时删除。Unix 上所有等待者获得锁后比对文件描述符与当前路径的设备号、inode，不匹配时重新打开。Windows 上持有者打开文件时禁止共享删除。实现见 [锁协议](../../crates/plinth-config/src/files/locks.rs)。
- Windows 单实例锁和命名管道共同使用解析后的 Runtime 目录。管道名包含该目录规范路径的散列，无法确定路径时不转交文件。显式共用同一 `PLINTH_RUNTIME_DIR` 的进程也会共用实例通道。

---

## 4. 跨平台迁移与向后兼容契约

1. **macOS 大小写兼容**：仅有旧小写目录时沿用。若两目录已各自存在，优先使用 `Plinth/`，不自动合并或删除另一份数据。
2. **旧历史**：保留 `local-history/` 及已有 `.plinth/history/`。本轮不导入新对象库，不删除旧桶。
3. **缓存、日志和锁**：新写入按 §3.1 分层。旧位置的图片缓存、日志及状态目录下的旧工作区锁原样保留。升级时请同时更新 GUI 与 CLI，以便二者使用相同的锁目录。
4. **不可变平台标识**：迁移不得改变已发布的 `io.github.loosand.plinth`（macOS Bundle ID / Sparkle key account）、`iCloud.io.github.loosand.plinth`、Windows MSI `UpgradeCode` 或 `PLINTH_UPDATE_PRIVATE_KEY`。
5. **Linux 字体库**：若 `$XDG_DATA_HOME/plinth/fonts/` 尚不存在且旧的 `$XDG_STATE_HOME/plinth/fonts/` 已存在，下载字体、导入字体和 `font-tags.json` 均沿用旧库读写。两个目录并存时只使用新库，保留旧库原样。显式指定总根或 State 时只使用该覆盖路径内的字体库。

---

## 5. 测试与开发隔离契约

[`crates/plinth-config/src/files.rs`](../../crates/plinth-config/src/files.rs) 必须提供统一的环境变量覆盖入口，优先级从高到低为：

1. **分层环境变量覆盖**（用于精细控制或便携化）：
   - `PLINTH_CONFIG_DIR`
   - `PLINTH_STATE_DIR`
   - `PLINTH_CACHE_DIR`
   - `PLINTH_LOGS_DIR`
   - `PLINTH_RUNTIME_DIR` / `PLINTH_LOCK_DIR`（保留 `PLINTH_LOCK_DIR` 向后兼容）
2. **总根一键隔离**：`PLINTH_DATA_ROOT`（设置后自动将未单独覆盖的四层全部映射到 `<PLINTH_DATA_ROOT>/{config,state,cache,logs,runtime}`）。
3. **便携版目录**（Windows `<exe_dir>\data\`）。
4. **操作系统默认目录**。

空变量按未设置处理。`PLINTH_STATE_DIR` 同时覆盖 Data 与 State，总根模式下两者都映射到 `state/`。`PLINTH_LOCK_DIR` 是最终的锁目录，优先于 `PLINTH_RUNTIME_DIR/locks/`，不影响其他运行时文件。覆盖项应指向 Plinth 专用目录，Unix 下敏感目录的权限会收紧。

**已实现的隔离措施**

- `cargo xtask test` 给子进程设置临时总根并移除继承的分层覆盖和 CLI 配置路径。命令结束后清理临时目录。
- `plinth-config` 单元测试及 `plinth-app` 测试程序在解析路径时优先使用线程独享的临时总根，忽略外部覆盖。独立运行也生效，不在多线程进程中改写环境。CLI 集成测试按用例给子进程注入临时总根。插件测试使用显式临时路径。

**强制要求**：
- [`xtask/src/dev.rs`](../../xtask/src/dev.rs) 中的 `cargo xtask test`、[`crates/plinth-app/src/app/snapshot/mod.rs`](../../crates/plinth-app/src/app/snapshot/mod.rs) 及所有配置/历史/备份单元测试，必须在进程/用例启动前将上述根目录重定向到独立临时目录（并在清理时移除），任何自动化测试禁止在默认用户家目录创建或修改文件。
- 所有写入磁盘的模块（如 `local_history_dir`、`discarded-drafts`、`backups`、`crash.log`、`device-id`、`plinth-markdown-images`）必须统一经由 `files.rs` 的分层函数解析路径，禁止再私自拼接 `parent()` 绕过隔离。

---

## 6. 隐私与脱敏边界

- **含用户私密内容的目录**（`history/`、`backups/`、`discarded-drafts/`、`state.json`、`workspaces.json`、`crash.log` 堆栈之外上下文）：
  1. 在 Unix 下目录权限必须为 `0700`，敏感数据文件为 `0600`；
  2. 遵循 [`docs/privacy.zh-CN.md`](../privacy.zh-CN.md) 规约，「复制脱敏诊断信息」严禁读取或附带以上目录中的正文、文件名或本机用户名/绝对路径。
