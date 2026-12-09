# Plinth 静态社区商店与生态分发实施计划（S1 → S4）

> 类型：实施计划（待启动）
>
> 前置依赖：[`docs/specs/theme-spec.md`](../specs/theme-spec.md)、[`docs/plans/extension-system.md`](./extension-system.md)（E1–E4）
>
> 参考规范：[`docs/README.md`](../README.md)｜目标契约落点（结项时沉淀）：`docs/specs/store-spec.md`
>
> 本文档定义 Plinth 社区主题与扩展的 **「Git 仓库即商店」零后端分发体系**、自动化反垃圾与权限 Diff 审核门禁、客户端安全安装/更新/吊销引擎，以及为远期 L2 插件预留的接入边界，按 **S1 → S4** 顺序推进。

---

## 1. 目标、非目标与整体拓扑

### 核心理念

借鉴成熟生态的静态源码仓库模式（源码审核、可信脚本构建、确定性分发、客户端本地校验），彻底省去服务器、账号库与人工逐行看简单题的运维负担：

```text
开发者 / 用户 Agent 发起 PR（单 PR 只改 1 个主题或扩展源码目录）
        │
        ▼
[GitHub Actions 可信脚本门禁]（检出 main 脚本 + STORE_ROOT 只读数据隔离）
  ├─ 结构与格式：plinth-cli theme check / ext check --json
  ├─ 协议冒烟：plinth-cli ext test --json（无网络沙盒）
  ├─ 安全拦截：禁止二进制/混淆/eval/远程代码；第三方库需登记 SHA-256
  └─ 自动发布 PR 评审评论：风险等级（low/medium/high/critical）+ 权限 Diff
        │
        ▼ （维护者聚焦高风险 Diff 审核后合入 main）
[CI 自动构建与发布]
  ├─ 打包确定性 zip（.plinth-theme / .plinth-extension，同源码恒定 SHA-256）
  ├─ 生成静态 index.json（含包元数据、SHA-256、签名、revoked 吊销名单）与 suggestions.json
  └─ 部署至 Vercel / Cloudflare 静态边缘站点（themes.* 与 extensions.*）
        │
        ▼
[Plinth 桌面客户端]
  └─ 通过系统代理拉取 index.json → 验签/比对哈希 → 原子解压安装 / 提示更新 / 自动停用吊销包
```

### 非目标

- 不建设用户注册登录、点赞评论、打分排行榜或商业支付后端数据库；
- 不托管闭源编译后的 `.dll` / `.dylib` / `.so` / `.exe`；
- 不在桌面客户端内置浏览器网页商店，所有商店列表、预览卡、详情页与安装确认均由 `plinth-cpui` 原生渲染。

---

## 2. 已拍板的架构决策（D1–D6）

- **D1 · 单仓库统一管理 + 后缀分离**：
  - 独立社区仓库（规划名 `Loosand/plinth-extensions`）内同时存放：
    - `themes/<id>/`：仅允许包含主题文件（严禁可执行代码或权限声明），构建为 `<id>-<version>.plinth-theme`；
    - `extensions/<id>/`：通用 L0/L1 扩展，构建为 `<id>-<version>.plinth-extension`；
    - 跨目录强制全局 `id` 唯一；
    - `review/owners.json`：首次合入 `author.name` 后记录 `author` 命名空间归属的 GitHub 账号，防止他人后续冒充推送破坏性更新（`plinth.*` 命名空间锁定给官方维护者）；
    - `review/waivers.json`：记录由维护者显式批准豁免的校验告警与原因；
    - `review/revoked.json`：维护已撤回/吊销的故障或恶意 `<id>@<version>` 清单，直接编译进 `index.json`，客户端拉取目录后自动停用受影响版本。
- **D2 · 防篡改 PR 门禁（`main` 可信脚本 + `STORE_ROOT` 数据隔离）**：
  - PR 触发校验工作流时，**必须从 `main` 分支检出校验脚本（`scripts/`）与预编译 `plinth-cli`**，并将 PR 分支内容作为只读数据目录（`STORE_ROOT`）扫描——绝不执行 PR 分支内的构建或校验脚本。
  - **门禁硬规则**：除维护者明确授权外，社区 PR 只允许增改**单个** `themes/<id>/` 或 `extensions/<id>/` 文件夹；禁止修改 `scripts/`、`review/`、`.github/`；任何已发布包实质内容修改必须递增 `version`（已发布分发包不可变且适合 CDN 永久缓存）。
- **D3 · 自动风险分级与权限 Diff（抵御大量 Agent 低质量 PR）**：
  - 把 `plinth-cli theme check --json` 与 `plinth-cli ext check/test --json` 作为商店 CI 核心引擎，保证**本地开发校验规则与商店审核门禁 100% 同源无漂移**；
  - CI 对每个 PR 输出唯一一条汇总评论，明确标出 **权限 Diff**（新增/放宽的权限、新增网络域名）与 4 档风险评级，帮维护者把 90% 精力集中在高风险变更：
    - `low`：L0 纯数据（主题、语言包、模板、片段、宏）且无权限；
    - `medium`：包含自写脚本源码或登记了第三方静态脚本库；
    - `high`：声明 `network` / `document` / `workspace` / `clipboard`、新作者首次提交、新命名空间、或存在告警项；
    - `critical`：声明 `process`、版本更新扩大既有权限、跨命名空间改动、或命中已豁免规则。
- **D4 · 确定性打包与完整性验证**：
  - 打包器过滤所有 dotfile/dot-folder（如 `.plinth/`、`fixtures/`、`.git/`）及仅网页展示的大图（`screenshot.webp` 不进客户端压缩包；主题保留 `cover.webp` 供设置页预览），按字节序排序文件并归零 ZIP 条目时间戳与固定权限，保证相同源码产出完全一致的 `sha256`。
  - 产出 `index.json`（`schemaVersion: 1`），可选使用 Plinth 更新器同款 Ed25519 私钥（参见 [`crates/plinth-app/src/updates.rs`](../../crates/plinth-app/src/updates.rs) 签名校验机制）随构建生成 `index.json.sig`；客户端优先校验签名与包体 `sha256`，防止 CDN 或网络劫持。
- **D5 · 客户端零新增重型依赖的安装链路**：
  - **网络请求**：复用 `crates/plinth-app/src/web.rs` 封装的系统 `curl` / `wget` 通道，天然继承系统代理配置，不往二进制里拉入重型 TLS 栈；
  - **安全解压**：基于 [`crates/plinth-preview/src/zip.rs`](../../crates/plinth-preview/src/zip.rs) 既有的轻量 ZIP 读取器抽为共享安全解压工具（校验中央目录、过滤 `..` 与绝对路径防 Zip Slip、限制单文件 ≤ 8 MB、限制解压总体积 ≤ 20 MB 防 Zip Bomb、拒绝符号链接）；
  - **原子落盘**：下载至临时路径 → 验证 `sha256` → 解压至暂存目录 → 调用 `plinth-theme` / `plinth-ext` 本地二次校验 → 原子替换进入 `themes_dir()` / `extensions_dir()`，任何一步出错均清理临时目录，保证已安装版本零损坏。
- **D6 · 策展推荐（`suggestions.json`）与发现控制**：
  - 仓库根目录由维护者维护克制的 `suggestions.json`（扩展自身无权提名），定义诸如 `fence` 语言（如 `d2`、`plantuml`）或 `/` 命令关键词到官方推荐扩展 ID 的映射；
  - 支持 `unlisted = true` 字段：包仍进入 `index.json` 供开发者直链或测试安装，但从商店首页卡片、搜索列表与站点 `sitemap.xml` 中隐藏。

---

## 3. 静态目录协议（`index.json` v1 草案）

```json
{
  "schemaVersion": 1,
  "generatedAt": "2026-12-04T09:00:00Z",
  "revoked": [
    {
      "id": "example.bad",
      "versions": ["1.0.0"],
      "reason": "Unexpected data loss in command runner"
    }
  ],
  "packages": [
    {
      "id": "plinth.han",
      "kind": "theme",
      "tier": "L0",
      "name": "Han",
      "version": "1.0.0",
      "description": "暖白底配松绿强调色，面向中文长文阅读。",
      "author": "Plinth",
      "tags": ["Theme"],
      "os": null,
      "unlisted": false,
      "permissions": null,
      "downloadUrl": "https://extensions.plinth.app/download/plinth.han-1.0.0.plinth-theme",
      "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
      "size": 14820,
      "cover": "https://themes.plinth.app/assets/covers/plinth.han.abc123.webp",
      "screenshot": "https://themes.plinth.app/assets/screenshots/plinth.han.def456.webp",
      "updatedAt": "2026-12-04T08:30:00Z"
    }
  ]
}
```

配套的 `suggestions.json` 约定只暴露精选场景映射（如 `{ "triggers": [{ "surface": "fence", "lang": "d2", "extensionId": "plinth.d2", "title": "D2 Diagrams" }] }`），客户端内置一份随版本更新的兜底副本并在联网刷新目录时同步更新。

---

## 4. 四阶段实施路线（S1 → S4）

### S1 · 搭建 `Loosand/plinth-extensions` 仓库与可信 CI 门禁

- **目标**：建立端到端自动化审核、确定性打包与静态分发基础设施。
- **任务清单**：
  1. 初始化商店仓库骨架：`themes/`、`extensions/`、`review/{owners,waivers,revoked}.json`、`suggestions.json`、`CONTRIBUTING.md`、零外部重依赖构建脚本 `scripts/`（`validate.mjs`、`permission-diff.mjs`、`build.mjs`、`serve.mjs`）。
  2. 在 CI 中拉取对应版本的 `plinth-cli`，统一调用 `plinth-cli theme check --json` 与 `plinth-cli ext check/test --json`；在仓库脚本层叠加门禁规则（单 PR 单包限制、`owners.json` 命名空间锁定、版本递增校验、禁远程拉代码与混淆源码、`.plinth/vendor.json` 第三方库 SHA-256 比对）。
  3. 配置 `pr-checks.yml`（`main` 可信脚本 + `STORE_ROOT` 隔离，产出统一风险评级与权限 Diff 评论）与 `deploy.yml`（合入 `main` 后构建确定性 zip、`index.json`、可选 `.sig` 签名与静态展示页面部署到 Cloudflare/Vercel）。
  4. 上架首批标杆包（如 `plinth.han`、`plinth.ash`、`plinth.academic-kit`、`plinth.d2`）验证构建与部署全链路。
- **验收标准**：
  - 本地运行验证与构建命令全绿，相同源码重复构建两次输出的 `.plinth-theme` / `.plinth-extension` SHA-256 严格一致；
  - 模拟跨命名空间 PR、扩大权限 PR、未升版本号 PR 均能被 `pr-checks` 精准标记或拦截。

---

### S2 · Plinth 客户端安装引擎与安全吊销（无 UI 先跑通核心链路）

- **目标**：在桌面客户端落地安全的目录拉取、完整性核验、原子安装、更新检测与远程吊销逻辑。
- **任务清单**：
  1. **抽取安全 ZIP 解压器**：把 [`crates/plinth-preview/src/zip.rs`](../../crates/plinth-preview/src/zip.rs) 抽出供多 crate 共用，补充路径穿越过滤、大小限制、禁止符号链接与校验写入接口。
  2. **实现 `StoreClient`（`crates/plinth-app`，仅非 `wasm32`）**：
     - 通过 `web.rs` 拉取商店 `index.json` 并按 `ETag` 本地缓存（支持环境变量 `PLINTH_EXTENSIONS_STORE=http://localhost:8788` 切换本地测试源，且严格校验下载 URL 同源）；
     - 执行安装 / 更新工作流：下载 → `sha256` 校验 → 安全解压至暂存目录 → 本地 `plinth-theme`/`plinth-ext` 二次校验 → 若属 L1 且首次安装或权限扩大则挂起待弹窗授权 → 原子落盘生效；
     - 每次目录同步后扫描 `revoked` 列表：若命中本机已启用的 `<id>@<version>`，立即自动停用并提示吊销原因。
  3. **支持本地归档、Git URL 与开发目录挂载**：提供「从本地 `.plinth-theme` / `.plinth-extension` / `.zip` 导入」、「从外部 Git URL 安装」以及「挂载本地开发目录（`Dev` 徽标与热重载）」入口（L0 主题预览即装，L1 扩展展示权限清单确认）；所有非官方商店来源在安装与授权确认前必须通过本地校验并显著提示「未经官方商店审核」风险横幅。
- **验收标准**：
  - 对接本地 `serve.mjs` 测试服务器跑通集成测试：正常安装、SHA-256 不匹配拒绝安装、Zip Slip 恶意压缩包拦截、升级权限扩大强制暂停再确认、命中 `revoked` 自动停用。

---

### S3 · 客户端原生商店浏览 UI 与发现体验

- **目标**：提供克制、统一原生的社区主题/扩展浏览与按需发现体验，并同步开放公开展示网页。
- **任务清单**：
  1. **客户端商店界面（`plinth-cpui` 原生绘制）**：
     - 在「设置 → 外观」接入「浏览社区主题」（5:4 `cover` 缩略图网格、深浅标签过滤、作者与简介、一键安装/应用）；
     - 在「设置 → 扩展」接入「浏览社区扩展」（搜索、分类标签过滤、风险/权限清晰展示、安装/更新/卸载状态）。
  2. **接入 `suggestions.json` 场景化发现**：
     - 当用户打开含常见未支持围栏（如 `d2`）的文档或在 `/` 菜单输入对应关键词时，给出不打断写作的单行轻量提示，支持一键安装对应推荐扩展。
  3. **静态展示站点**：
     - 在商店仓库 `build.mjs` 中完善静态主题站与扩展站模板（展示页、样张图、`README` 渲染、直接下载与拉起客户端说明），跟随 `main` 自动更新。
- **验收标准**：
  - 客户端主题/扩展商店卡片在深浅主题与界面缩放下渲染正常，`suggestions` 仅在明确匹配且未安装时轻提示，不误弹干扰常规写作。

---

### S4 · 社区投稿工作流完善与远期 L2 接入边界预留

- **目标**：把作者（及用户 Agent）从「本地创作」一路串到「一键提 PR 投稿」，并正式定稿远期 L2 扩展架构边界。
- **任务清单**：
  1. **完善创作 Skill 投稿章节**：在 `skills/plinth-theme-author/SKILL.md` 与 `skills/plinth-extension-author/SKILL.md` 补充社区提交流程指南（校验 → 准备合规截图与许可说明 → 命名空间确认 → 提交 PR 并解读自动评论）。
  2. **记录远期 L2 架构预留契约（不在本阶段实现代码）**：
     - **沙盒运行时预留**：若未来引入进程内脚本扩展，统一选型为 **`wasmtime` + Component Model（WIT）**，所有外部能力（文档读写、网络、配置读取）通过 Host Capability 注入，无缝复用既有 `[permissions]` 白名单；
     - **视图协议预留**：面向 **L1 `daemon` JSON-RPC 扩展与远期 L2 Wasm 扩展**共同预留受限声明式 `plinth-cpui` 组件视图协议（列表、卡片、指标、表格、可交互按钮，如 CSV 表格编辑器或看板视图），由宿主原生绘制，严禁绕回 HTML/WebView 破坏主题一致性和冷启动耗时。
  3. **文档收口（遵循 [`docs/README.md`](../README.md) 规范）**：
     - 沉淀稳定协议至 `docs/specs/store-spec.md`，更新 [`docs/README.md`](../README.md) 索引。
- **验收标准**：
  - 从「`plinth-cli init` → 本地校验 → 本地测试服务器安装 → 模拟 PR 门禁通过 → 吊销生效」全链路演练无阻塞点；
  - 文档体系完成归档闭环。

---

## 5. 安全防线与工程红线清单

1. **绝不信任 PR 分支脚本**：PR 检查流程必须检出受保护的 `main` 分支脚本来只读评估 `STORE_ROOT`，且受 `main` 分支规则保护。
2. **下载同源锁定与校验前置**：客户端只从官方可信商店源（或用户显式设置的调试环境变量源）拉取清单与包，必须先校验 `sha256` 与解压路径安全性，严禁将未校验文件直接解压进配置目录。
3. **防 Zip Slip / Zip Bomb**：解压器必须过滤 `..`、盘符与绝对路径，拒绝符号链接，并严格施加单文件与总解压字节上限。
4. **`wasm32` 与 Workspace Lints 合规**：客户端商店同步、文件解压与安装代码全部包裹在 `#[cfg(not(target_arch = "wasm32"))]` 内，遵守全工作区 `missing_docs`、`unsafe_code = "deny"` 与纯 ASCII commit/PR 标题规则。

---

## 6. 统一验证命令清单

```sh
# 1. 商店仓库侧校验、打包与权限 Diff（Loosand/plinth-extensions）
npm run validate
npm test
npm run build
node scripts/permission-diff.mjs origin/main

# 2. 本地模拟商店调试（搭配客户端环境变量 PLINTH_EXTENSIONS_STORE）
npm run dev

# 3. Plinth 主仓侧格式、Clippy 与全量测试
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p plinth-theme -p plinth-ext -p plinth-preview -p plinth-cli --locked
cargo test -p plinth-app --locked
cargo check -p plinth-web --target wasm32-unknown-unknown --locked
```
