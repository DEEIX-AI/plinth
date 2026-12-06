# Plinth 文件与同步、导入与导出实施计划（S1 → S4）

> 类型：实施计划（待启动）
>
> 上位蓝图：[`docs/architecture/plinth-sync-import-export.md`](../architecture/plinth-sync-import-export.md)｜[`docs/architecture/plinth-desktop-menus-and-settings.md`](../architecture/plinth-desktop-menus-and-settings.md)
>
> 参考规范：[`docs/specs/workspace-spec.md`](../specs/workspace-spec.md)｜[`docs/README.md`](../README.md)
>
> 本文档围绕已拍板的 **设置页方案 A**（将「文件与工作区」演进为 **「文件与同步」**，新增 **「导入与导出」**，单次动作归属菜单栏「文件」与命令面板）与 **当前无 Apple 签名条件下的务实 iCloud 落地策略**，给出分阶段工程方案（**S1 → S4**）、现有源码锚点与验收标准。

---

## 1. 目标、非目标与签名约束说明

### 核心目标

1. **设置信息架构平滑落地（方案 A）**：在不破坏既有 `config.json` / `state.json` 兼容性的前提下，将设置「文件与工作区」升级为「文件与同步」，并新增独立的「导入与导出」分页；单次导入、导出与打印动作归入桌面菜单栏「文件」菜单及命令面板。
2. **先打通系统云盘零配置闭环**：在无 Apple Developer 签名、无官方云服务的前提下，让用户通过「常用文件夹与同步」一键接入 iCloud 云盘普通目录或既有云盘目录（Obsidian iCloud 库、OneDrive、Dropbox 等），并补全防全库回源、防双重同步与冲突安全兜底。
3. **建立对标 Typora 的原生导出体验**：依托 Plinth 原生排版与光栅/SVG 管线输出 PDF、单文件 HTML/静态页、高清长图与洁净 Markdown 包，并持久化常用导出预设；外部专业格式通过 Pandoc 显式扩展承接。
4. **以无损导入平替第三方私有同步**：覆盖 Notion 导出压缩包、飞书（Markdown 包与 `.docx`）及通用 Markdown / `.docx` 文档迁入，给出结构化迁移报告。
5. **稳步推进 BYOS 自托管与签名升级**：在安全底座完备后扩展 Git / 无 `.git` GitHub 与 E2EE S3 / WebDAV 同步，并预留未来拿到自有 Apple Developer 账号后的 iCloud 专属图标容器平滑升级路径。

### 非目标

- **不做官方中心化账号托管云**：不代管用户笔记，不建设中心化同步账号服务。
- **不做 CRDT 与多人实时协同**：不引入重型协同状态机，保持 `.md` 纯文本为唯一事实来源。
- **不做闭源平台私有 API 双向同步**：不绑定 Notion / 飞书等的私有接口与频控规则。
- **不用 Apple 签名阻塞 S1 落地**：不在没有 Developer ID 与 Provisioning Profile 的情况下强求 Finder 带 Plinth 图标的专属容器，确保 S1 在未签名与 ad-hoc 构建上开箱即用。

### iCloud 无签名降级与未来签名升级策略

| 阶段 / 条件 | iCloud 快捷目录路径 | Finder 图标样式 | 实现依赖与界面表现 |
| :--- | :--- | :--- | :--- |
| **当前阶段（无 Apple Developer 签名）** | `~/Library/Mobile Documents/com~apple~CloudDocs/Plinth`（标准 iCloud Drive 下级目录） | 系统标准蓝色文件夹 | 无需 Entitlements 与 Provisioning Profile；点击「添加 iCloud 文件夹」检测系统已登录 iCloud 云盘根存在后创建并置顶；同时支持「添加文件夹…」原位接入用户已有的 iCloud 目录（如 Obsidian 库）并自动识别为「由 iCloud 同步」。 |
| **未来阶段（自有 Apple 账号签名与公证）** | `~/Library/Mobile Documents/iCloud~<bundle-id>/Documents`（iCloud Ubiquity Container） | Finder 中自动显示 **Plinth 应用图标** | 需在 [`release/macos/package.sh`](../../release/macos/package.sh) 使用 `SIGNING_MODE=apple`，打包匹配的 Developer ID Provisioning Profile（`Contents/embedded.provisionprofile`）、Entitlements 与 `Info.plist` `NSUbiquitousContainers`；界面自动升级新创建的快捷目录，既有 `com~apple~CloudDocs/Plinth` 与其他目录**原地保留兼容，不强制迁移**。 |

---

## 2. 已拍板的架构决策（D1–D7）

- **D1 · 设置页方案 A 与配置兼容**：
  - [`crates/plinth-app/src/layout/settings.rs`](../../crates/plinth-app/src/layout/settings.rs) 中将 `SettingsPage::Workspace` 的展示文案演进为 **「文件与同步」**（内部枚举名可保留或同步调整但保持旧搜索别名），并在其后新增 **`SettingsPage::ImportExport`**（**「导入与导出」**）。
  - 既有 `config.json` 与 `state.json` 字段键名保持向后兼容，不因设置页面调整而导致已有用户配置失效。
- **D2 · 常用文件夹模型与「系统云盘 vs 内置同步」互斥防呆**：
  - 常用文件夹列表持久化于本机 `state.json`（扩展现有 `notebook_workspaces` / `recent` 模型，增加置顶标识与最近绑定通道元数据），不写入同步目录本身，避免不同设备路径差异引发同步冲突。
  - **托管来源识别规则**：
    - macOS：路径位于 `~/Library/Mobile Documents/`（`com~apple~CloudDocs` 或第三方容器 `iCloud~*`）及 [`crates/plinth-app/src/macos/icloud.rs`](../../crates/plinth-app/src/macos/icloud.rs) 判定为 iCloud 项，以及常见 OneDrive / Dropbox / Google Drive 挂载路径。
    - Windows：通过 Cloud Files / 常见云盘根目录识别为系统托管。
  - **硬性防呆约束**：一旦某目录被识别为受系统云盘客户端托管，该目录的「远端自托管同步（S3 / WebDAV / GitHub）」配置开关禁用并明确提示「已被系统云盘托管，禁止叠加内置同步以免产生冲突」。
- **D3 · 本地同步安全底座增强**：
  - 复用已有的 [`watch.rs`](../../crates/plinth-app/src/app/workspace/watch.rs) 变更防抖与后台重读管线，以及 [`conflict.rs`](../../crates/plinth-app/src/app/editor/conflict.rs) 冲突检测骨架。
  - **防全库回源下载**：在工作区全局搜索、正文预览索引与符号扫描阶段，遍历文件前先检查占位符元数据（macOS 使用 `is_dataless`，Windows 接入 Cloud Files 占位符属性），对仅在线占位符跳过内容读取，仅在用户显式打开文档时才触发系统按需拉取，并沿用 [`cloud.rs`](../../crates/plinth-app/src/app/workspace/cloud.rs) 的状态徽章提示进度。
  - **三方合并与冲突解决**：在 `ConflictAction`（目前为 `Compare` / `TakeDisk` / `KeepMine`）基础上补齐「保留两份（另存冲突副本）」能力，并接入基于最近本机基线的块级/行级三方自动合并——非同一段落改动自动合入并保留撤销栈，仅当同一段落存在交叉修改时弹出冲突条。
  - **跨平台路径与伴生数据防护**：统一 Unicode NFC/NFD 比较、显式检测仅大小写不同的同名路径冲突、扫描跳过临时文件与系统占位符；`.plinth/` 元数据遵循 [`workspace-spec.md`](../specs/workspace-spec.md) 的三层隔离原则，不把本机缓存与写锁写入同步目录。
- **D4 · iCloud 快捷目录抽象与无签名降级**：
  - 新增平台提供器抽象：在 macOS 下优先探测系统 Ubiquity Container（未来签名启用后自然命中）；当返回空（当前未签名 / ad-hoc 构建 / 无 Provisioning Profile）时，自动回退检查 `~/Library/Mobile Documents/com~apple~CloudDocs`，存在即在「常用文件夹与同步」展示「添加 iCloud 文件夹」按钮，一键创建并使用 `Plinth/` 子目录；若系统未开启 iCloud 云盘，则提示用户先在系统设置中开启 iCloud Drive。
- **D5 · 无损导入中间层（纯数据优先、兼容 CLI）**：
  - 导入解析与重写逻辑下沉为纯数据模块/独立零 GUI 依赖包，不依赖渲染与窗口系统，确保可同时服务桌面端与 `plinth-cli` 批量迁移。
  - 所有导入器（Markdown 包、`.docx`、Notion、飞书、剪贴板 HTML）统一输出至「Markdown 语义树 + 资源清单（图片/附件映射）」中间层，统一完成相对路径规范化、外链图片本地化、中文路径解码与链接重写，**非破坏性写入用户指定的新目标目录**，并生成结构化导入报告。
- **D6 · 原生导出管线与预设持久化**：
  - 直接复用 `plinth-preview`、`plinth-typeset`、`plinth-render` 现有排版与光栅/SVG 渲染能力，确保导出 PDF、单文件 HTML、高清长图（PNG/SVG）与当前生效主题（含字体、字号、配色、数学公式、Mermaid 图表与代码高亮）保持一致。
  - **导出预设独立存放**：将 PDF 纸张/边距/页眉页脚/目录大纲开关、HTML 内联策略、Markdown 打包时双链与 Front Matter 处理规则等保存为独立的 `export-presets.json`，避免膨胀主 `config.json`。
  - **Pandoc 按需联动**：仅作为可选外部工具扩展专业格式（`.docx` / EPUB / LaTeX / RTF），必须在「导入与导出」设置页经过显式路径确认与用户授权后调用，且遵守无 `sh -c` 注入、强超时与大小上限守卫。
- **D7 · BYOS / 自托管同步与凭据安全边界**：
  - 定义统一同步后端契约：本地目录快照（内容哈希 + 相对路径） ↔ 远端对象树 / Git 仓库，所有正文、目录树与文件名在客户端经用户主密钥端到端加密（E2EE）后再上传。
  - S3 兼容存储与 WebDAV 使用条件写实现无服务端计算节点的原子提交；无 `.git` GitHub 模式通过授权令牌直接读写私有仓库对象树；Cloudflare 一键自托管作为同一套端到端加密对象协议的可选服务端扩展，并明确标注大陆直连域名提示。
  - Token、WebDAV 密码、S3 Secret 与 E2EE 主密钥统一存放于系统钥匙串或收紧权限（Unix `0600`）的独立凭据文件，绝不进入 `config.json`、`state.json` 或诊断日志。

---

## 3. 现有代码锚点地图

| 现状文件与符号 | 当前能力 | 本计划改造接入点 |
| :--- | :--- | :--- |
| [`crates/plinth-app/src/layout/settings.rs`](../../crates/plinth-app/src/layout/settings.rs) (`SettingsPage`, `Setting`, `SettingsLayout`) | 定义了 7 个设置分页（`General` ~ `Agent`）及 `Workspace` 下的 5 个区块 | **S1**：将 `Workspace` 演进为「文件与同步」（新增常用文件夹与同步、冲突处理区块），新增 `SettingsPage::ImportExport`（「导入与导出」） |
| [`crates/plinth-app/src/app/settings.rs`](../../crates/plinth-app/src/app/settings.rs) & [`formatters.rs`](../../crates/plinth-app/src/app/settings/formatters.rs) | 分发设置项点击、下拉菜单标签格式化与动作执行 | **S1–S4**：承接新设置项交互、常用文件夹列表动作、预设下拉与连接测试入口 |
| [`crates/plinth-app/src/macos/desktop_menu.rs`](../../crates/plinth-app/src/macos/desktop_menu.rs) | 组织桌面菜单栏与工作区菜单命令分发 | **S2/S3**：在「文件」菜单「存储与关闭」后新增「导入… / 导出… / 打印…」区块及快捷键动作 |
| [`crates/plinth-app/src/macos/icloud.rs`](../../crates/plinth-app/src/macos/icloud.rs) (`is_dataless`, `is_icloud_item`, `icloud_file_status`) | 已完整探测 `SF_DATALESS` 与 iCloud 传输/错误元数据 | **S1**：补充 iCloud Drive 根目录与快捷文件夹探测，并将 `is_dataless` 接入搜索与索引跳过逻辑 |
| [`crates/plinth-app/src/app/workspace/cloud.rs`](../../crates/plinth-app/src/app/workspace/cloud.rs) (`CloudStatus`, `CloudRows`) | 文件树后台轮询与 `OnlineOnly` / `Downloading` / `Uploading` / `Failed` 徽章 | **S1**：扩展至设置「常用文件夹与同步」列表与 Windows Cloud Files 状态来源 |
| [`crates/plinth-app/src/app/workspace/watch.rs`](../../crates/plinth-app/src/app/workspace/watch.rs) (`SETTLE`, `Rereads`, `TreeScans`) | 文件系统监听 100ms 防抖、后台检查元数据与增量重载 | **S1/S4**：补充云盘占位符过滤、系统冲突副本识别与基线版本留存（供三方合并） |
| [`crates/plinth-app/src/app/editor/conflict.rs`](../../crates/plinth-app/src/app/editor/conflict.rs) (`ConflictAction`, `OverwriteChoice`) | 编辑区右上角冲突卡片（「比较 / 使用磁盘版本 / 保留当前修改」）与覆盖确认 | **S1/S4**：增加「保留两份」、块/行级三方自动合并及同步冲突偏好联动 |
| [`crates/plinth-app/src/app/workspace/folders.rs`](../../crates/plinth-app/src/app/workspace/folders.rs) (`ask_add_folder`, `add_folder`) | 管理工作区打开目录与附加目录 | **S1**：复用目录选择器与切换逻辑服务常用文件夹快速打开与添加 |
| [`crates/plinth-config/src/config.rs`](../../crates/plinth-config/src/config.rs) & [`state.rs`](../../crates/plinth-config/src/state.rs) (`Config`, `State`) | 持久化全局偏好（`auto_save`、`markdown_image_folder` 等）与运行状态（`recent`、`notebook_workspaces`） | **S1–S4**：扩展常用文件夹/置顶字段、冲突偏好、导入默认规则、外部工具路径，以及导出预设引用 |
| [`release/macos/package.sh`](../../release/macos/package.sh) (`SIGNING_MODE`) | 支持 `adhoc`、`external` 与 `apple` 三种 macOS 打包模式 | **S4**：预留自有 Apple Developer 账号下的 Provisioning Profile 嵌入与 iCloud Entitlements 签名位 |

---

## 4. 方案 A 界面与入口详细规划

### 4.1 设置 → 文件与同步（由「文件与工作区」演进）

| 区块 | 设置项 / 控件 | 状态 | 说明 |
| :--- | :--- | :--- | :--- |
| **保存与恢复** | 自动保存、热退出、关闭确认、恢复上次文件夹 | 已实现 | 保留现有全部行为与配置键 |
| **目录与标签** | 打开另一文件夹方式、拖入目录处理、预览标签页 | 已实现 | 保留现有全部行为与配置键 |
| **文件树与大纲** | 紧凑目录、在文件视图中显示大纲 | 已实现 | 保留现有全部行为与配置键 |
| **图片与附件** | 粘贴和拖入图片的目录、图片命名规则 | 已实现 | 继续作为导入、导出与多端同步的共用资源规则 |
| **常用文件夹与同步** | **常用文件夹列表**（名称、路径、置顶图钉、同步方式徽章、单目录操作菜单） | **新增（S1）** | 自动标注「由 iCloud 同步 / 由 OneDrive 同步 / 仅本机 / Git / S3 / WebDAV」 |
| | **添加 iCloud 文件夹** 按钮 + **添加文件夹…** 按钮 | **新增（S1）** | 优先检测专属容器，无签名回退 `com~apple~CloudDocs/Plinth`；已加入时切换为状态展示 |
| | **外部冲突处理偏好**（自动合并不冲突段落 / 总是弹窗确认）与 **同步渠道管理** | **新增（S1/S4）** | 系统云盘目录禁用内置同步，明确解释互斥规则；S4 接入 GitHub / S3 / WebDAV 配置弹窗 |
| **工作区配置** | 打开当前工作区配置 | 已实现 | 保留项目级覆盖查看入口 |

### 4.2 设置 → 导入与导出（新增分页）

| 区块 | 设置项 / 控件 | 状态 | 说明 |
| :--- | :--- | :--- | :--- |
| **导入默认策略** | 默认导入目标根目录、外链图片本地化开关、附件与相对路径规整默认选项、导入完成后自动打开目录 | **新增（S3）** | 为单次导入弹窗提供默认预填值；不覆盖现有笔记目录 |
| **导出预设** | 常用预设管理（新增 / 编辑 / 复制 / 设为默认）：PDF 纸张尺寸与边距、页眉页脚、生成目录大纲；HTML 单文件内联与主题跟随；长图缩放与留白；Markdown 打包（双链转换、YAML Front Matter 保留或剥离） | **新增（S2）** | 预设保存在独立 `export-presets.json` 中，不污染主配置 |
| **外部工具** | Pandoc 可执行文件路径、自动探测按钮、外部转换器授权状态说明 | **新增（S2）** | 用于按需扩展 `.docx`、EPUB、LaTeX、RTF；不内置庞大外部二进制 |

### 4.3 菜单栏「文件」与命令面板（单次执行动作）

| 区块 | 命令 | 交互形态 |
| :--- | :--- | :--- |
| **导入与导出** | **导入…**（子项或类型选择：Notion 压缩包、飞书导出包、Word `.docx`、Markdown 文件夹/压缩包） | 选择源文件/目录与新目标目录，预览转换选项后执行，完成后展示结构化导入报告 |
| | **导出…**（PDF、单文件 HTML / 静态网页、PNG / SVG 长图、洁净 Markdown 归档、外部格式） | 选用已保存预设或临时微调页边距/主题/打包选项后输出；另在「编辑 → 复制为」延续富文本一键复制 |
| | **打印…** | 复用 PDF/打印排版视图调用系统打印面板 |

---

## 5. 四阶段实施路线（S1 → S4）与验收标准

### S1 · 设置页方案 A 架构与系统云盘闭环（首选起步）

**核心交付**：
1. **设置页重构与拆分**：
   - 将设置侧栏「文件与工作区」演进为 **「文件与同步」**，并预留/启用 **「导入与导出」** 骨架分页与搜索条目（`en-US` / `zh-CN` 双语 `.ftl` 同步补全）。
2. **常用文件夹与无签名 iCloud 体验闭环**：
   - 实现 `IcloudFolderProvider`（支持未来容器优先探测 + 无签名回退 `~/Library/Mobile Documents/com~apple~CloudDocs/Plinth`）；
   - 在「文件与同步」落地「常用文件夹与同步」区块：展示常用与置顶目录、系统托管来源识别徽章（「由 iCloud 同步」「由 OneDrive 同步」等）、快捷置顶与点击直达打开；
   - 实现「已被系统云盘托管目录禁止叠加内置同步」的状态约束模型。
3. **本地安全底座加固（防回源 + 冲突兜底）**：
   - 将 [`macos/icloud.rs`](../../crates/plinth-app/src/macos/icloud.rs) 的 `is_dataless` 接入工作区搜索、符号/标题索引与后台预扫描，确保仅在线占位符不被误读取触发全库下载；
   - Windows 补齐基础 Cloud Files 占位符属性识别与 `CloudStatus` 映射、传输锁短退避重试；
   - 在 [`conflict.rs`](../../crates/plinth-app/src/app/editor/conflict.rs) 中补全「保留两份（另存冲突副本）」动作与块/行级三方合并基础能力；
   - 增加跨平台路径大小写冲突提示与 Unicode 归一化索引。

**验收标准**：
- 未签名的本地构建与 DMG 包点击「添加 iCloud 文件夹」时，若系统已开启 iCloud 云盘，可一键创建并打开 `~/Library/Mobile Documents/com~apple~CloudDocs/Plinth` 并出现在常用文件夹列表；若系统未开启 iCloud，给出清晰引导不崩溃；
- 手动添加 Obsidian 的 `~/Library/Mobile Documents/iCloud~md~obsidian/Documents/...` 目录后，列表中正确识别为「由 iCloud 同步」，且「内置远端同步」控件处于禁用解释态；
- 工作区存在 `SF_DATALESS` 占位符文件时执行全库搜索与快速打开索引，不触发占位文件回源下载，仅在编辑器显式打开该文档时下载并显示进度；
- 模拟文档同时存在未保存编辑与磁盘修改时，冲突卡片支持「比较」「使用磁盘版本」「保留当前修改」「保留两份」全部四种处理路径且不丢数据。

### S2 · 原生高颜值导出体系与导出预设

**核心交付**：
1. **原生导出核心管线**：
   - **出版级 PDF**：基于 `plinth-typeset` 分页排版输出（继承主题/字体/公式/Mermaid/代码高亮、标题不孤立、代码块防截断、页眉页脚、PDF 书签大纲）；
   - **单文件 HTML 与静态页**：导出独立离线 HTML（样式与图片自动内联或写入同级资源目录）；
   - **高清长图与卡片（PNG / SVG）**：利用现有渲染器导出多倍清晰度长图或分页卡片；
   - **洁净标准 Markdown 打包**：按导出规则收集引用图片至资源目录、可选转换 `[[WikiLink]]` 为标准相对链接、可选保留或剥离 YAML Front Matter；
   - **富文本一键复制强化**：完善便携内联 HTML 输出适配微信公众号、飞书与邮件客户端。
2. **设置「导入与导出」与预设落地**：
   - 完善「导出预设」管理与 `export-presets.json` 持久化；
   - 完成 Pandoc 外部工具探测、显式授权与 `.docx` / EPUB / LaTeX / RTF 按需导出联动；
   - 打通菜单栏「文件 → 导出… / 打印…」与命令面板入口。

**验收标准**：
- 同一篇包含标题目录、表格、LaTeX 公式、Mermaid 图表与本地图片的 Markdown，导出为 PDF、单文件 HTML 与 PNG 长图后视觉风格与当前生效主题一致，中文与公式渲染清晰、不截断代码块；
- 洁净 Markdown 打包导出包在独立空目录打开时所有相对图片与内部链接完整有效；
- 菜单栏导出弹窗能读取和保存「导入与导出」设置页中定义的预设，Pandoc 未配置或未授权时不报错崩溃并给出清晰配置入口。

### S3 · 高保真导入与跨平台迁移工作流

**核心交付**：
1. **纯数据中间层与通用输入**：
   - 构建不依赖 GUI 的导入内核（支持 `plinth-cli` 复用），建立「Markdown 语义树 + 资源清单」中间模型；
   - 实现通用 Markdown 文件夹/Zip 清洗（编码规范化、路径解码、相对资源归整）与剪贴板富文本 HTML 智能转 Markdown；
   - 实现高保真 `.docx` 解析与自动抽图。
2. **主流平台专项适配**：
   - **Notion 迁移**：剥离文件名与目录尾部随机 32 位 ID 并重写内部相对链接与图片路径；URL 解码中文路径；将 Database CSV 元数据写回对应 `.md` 的 YAML Front Matter；还原 Callout 提示块与 Toggle 折叠块；
   - **飞书迁移**：同时支持飞书导出的 Markdown 包与 `.docx` 混合包，归整散落图片附件、剥离冗余导出 HTML/非标准标签、保住复杂表格结构；
   - **Obsidian 原位与整理工具**：保持零导入原位打开兼容，按需提供非破坏性的图片目录统一与双链/相对路径互转工具。
3. **迁移反馈与设置联动**：
   - 接入设置「导入与导出 → 导入默认策略」与菜单栏「文件 → 导入…」；
   - 每次导入结束后输出结构化导入报告（导入篇数、重写链接数、本地化图片数、降级或待人工核对项列表）。

**验收标准**：
- 导入真实 Notion 导出压缩包后，目录和文件名不再含随机 ID，相互引用链接与中文路径图片全部可正常解析打开，Database 属性正确进入 YAML Front Matter；
- 导入包含复杂表格与内嵌图片的飞书 `.docx` 后，图片自动落入配置的图片附件目录且正文引用无断链，原文件保持零修改；
- 导入结束展示完整导入报告，明确列出任何无法无损转换的降级区块文件路径。

### S4 · BYOS 自托管同步、Git/GitHub 与 Apple 签名升级

**核心交付**：
1. **本机 Git 与无 `.git` GitHub 同步**：
   - 自动探测当前工作区已有 `.git` 仓库，提供低打扰提交/拉取/推送/历史回滚能力；
   - 为不愿装命令行的用户提供 OAuth 授权的无 `.git` GitHub 私有仓库直连同步（按内容哈希同步树对象，目录内不生成 `.git`）。
2. **BYOS 通用对象存储与 WebDAV（全量 E2EE）**：
   - 实现统一客户端端到端加密对象与目录树协议（正文、目录结构与文件名均客户端加密后再上传）；
   - 对接 S3 兼容存储（Cloudflare R2、阿里云 OSS、腾讯云 COS、MinIO 等）与 WebDAV（坚果云、NAS）；按需扩展 Cloudflare 一键自托管部署脚本；
   - 系统钥匙串 / Unix `0600` 凭据存储隔离，严格执行防双重同步校验。
3. **自有 Apple Developer 账号就绪后的签名与 iCloud 图标容器升级**：
   - 补齐 Apple Developer App ID / iCloud Container (`iCloud.<bundle-id>`)、Entitlements、`Info.plist` `NSUbiquitousContainers`、Developer ID Provisioning Profile，并在 [`release/macos/package.sh`](../../release/macos/package.sh) 通过 `SIGNING_MODE=apple` 签发公证；
   - `IcloudFolderProvider` 自动检测到容器可用时，新用户点击「添加 iCloud 文件夹」直接创建带 Plinth 图标的专属 `Documents` 容器目录；老用户的普通 `iCloud Drive/Plinth` 目录无感保留并继续正常识别。

**验收标准**：
- 两台设备配置同一 S3 / WebDAV 存储与相同主密钥完成同步后，远端存储桶/服务器中不可见任何明文 Markdown 内容与明文文件路径，双端同时编辑不同文件或同一文件不同段落均可安全合并；
- 尝试对已处于 iCloud / OneDrive 中的文件夹启用 S3 / WebDAV / GitHub 同步时被系统硬拦截并给出清晰原因；
- 在启用 `SIGNING_MODE=apple` 且包含匹配 Provisioning Profile 的公证构建中，macOS Finder「iCloud 云盘」根目录成功呈现带 Plinth 图标的专属文件夹。

---

## 6. 避坑清单与工程守卫

1. **严防双重同步互咬**：任何本地路径只要已被判定为系统云盘托管（或本身已是另一个云盘挂载点），UI 与底层校验必须同时阻止绑定后台 S3 / WebDAV / GitHub 同步。
2. **绝对禁止无意触发云端占位符回源**：工作区打开、全文搜索、文件计数与状态轮询一律仅读取文件名与扩展元数据（`symlink_metadata` / `NSURL` resource keys / Windows Cloud Files attributes），不得对 `OnlineOnly` 文件调用 `fs::read`。
3. **无签名构建下的 iCloud 边界保护**：macOS 未签名或缺少匹配 Provisioning Profile 时调用系统容器 URL API 会返回 `nil` 或触发沙盒错误；禁止将其当成致命错误弹窗，必须平滑回退至 `~/Library/Mobile Documents/com~apple~CloudDocs/Plinth` 探测。
4. **`.plinth/` 元数据与写锁隔离**：同步上传白名单与文件监听器必须忽略 `.DS_Store`、系统冲突副本临时文件及本机并发写锁，并按 [`workspace-spec.md`](../specs/workspace-spec.md) 隔离仅本机有效的工作区缓存，避免产生无意义的多端 `.plinth/` 同步风暴。
5. **保持 `wasm32`（`plinth-web`）可编译性**：设置布局与纯数据导入模型需与原生进程调用、文件系统监听、钥匙串凭据存储解耦；Web 端编译目标通过条件编译禁用本地同步后台任务与外部命令执行，防止破坏官网互动预览构建。
6. **凭据零泄漏**：GitHub Token、S3 Secret、WebDAV 密码与 E2EE 主密钥绝不写入 `config.json`、`state.json`、`export-presets.json` 或任何性能/反馈脱敏日志。
7. **字体与大图导出稳定性**：PDF 与高清长图导出须在大文档、中英混排和连续 Mermaid 图表场景下验证内存占用与分页边界，防止主线程卡死或跨页元素截断。
