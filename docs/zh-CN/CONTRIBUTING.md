# 参与 Plinth 开发

[English](../../.github/CONTRIBUTING.md) · 简体中文 · [中文文档](README.md) · [行为准则](../../.github/CODE_OF_CONDUCT.md)

一个最小复现、一处翻译改进、一套主题，都可以成为对 Plinth 的贡献。编辑器里许多回归测试，最初只有几个字和一串按键。

## 报告问题

先搜索[已有 Issue](https://github.com/DEEIX-AI/plinth/issues)。如果同一问题已有人反馈，可以补充能揭示新条件的样本。新问题可以选择[缺陷](https://github.com/DEEIX-AI/plinth/issues/new?template=bug_report.yml)、[文档](https://github.com/DEEIX-AI/plinth/issues/new?template=documentation.yml)或[功能建议](https://github.com/DEEIX-AI/plinth/issues/new?template=feature_request.yml)模板。安全问题按[安全说明](../../.github/SECURITY.md)私下联系维护者。

请带上 Plinth 版本、操作系统和使用的视图。涉及输入时，补充输入法、换行格式和选区方向。尽量用临时目录和虚构内容复现，避免上传个人笔记。

> **示例　段首第二次回车多插入了空行**
>
> 初始文档为 `甲 |乙`，其中 `|` 表示光标，`¶` 表示换行。按两次 Enter，预期得到 `甲 ¶¶¶|乙`。再按一次 Backspace，应回到 `甲 ¶¶|乙`。撤销后，刚删掉的换行应恢复。

这组操作已经写进[富文本命令测试](../../crates/plinth-richtext/src/commands/tests.rs)。用这样的方式报告问题，维护者可以直接对照文本和光标位置写断言。

## 创建分支

新功能和较大的交互改动，请先开 Issue 讨论，等方向和范围明确后再动手。说清楚你想完成什么、现有流程在哪一步遇到了问题。涉及文件格式、渲染机制或落盘结构时，附上一个小样本和期望结果。小修复和文档改动可以直接发 PR。详见 [#317 贡献说明](https://github.com/DEEIX-AI/plinth/issues/317)。

1. 从默认分支 `dev` 的最新提交开始。维护者把 `main` 快进到 `dev` 上已通过测试的提交来发版，版本标签标记实际发布的提交。无写权限时，把开发分支推到自己的 fork。
2. 运行 `git switch -c fix/paragraph-breaks` 创建任务分支。主题用小写英文和连字符，按用途选择 `feat/`、`fix/`、`perf/`、`refactor/`、`docs/` 或 `chore/` 等前缀。
3. 分支和独立工作树都使用上述命名方式，不使用 `codex/` 前缀。将 PR 提交到 `dev`。根目录 [AGENTS.md](../../AGENTS.md) 列出英文协作规则。

## 目录分工

| 内容 | 位置 |
| --- | --- |
| 产品代码与测试素材 | 样本放在所属 crate 的 `testdata/` 下。其他 crate 也会读取的样本按下文登记。 |
| 主题、插件和品牌 | 在[扩展仓库](https://github.com/DEEIX-AI/plinth-extensions)维护官方包和翻译，在[目录仓库](https://github.com/DEEIX-AI/plinth-registry)维护开发指南、提交社区扩展登记。主仓库保留 [Schema](../schemas)和[品牌素材](../../.github/assets/brand)。 |
| 开发工具 | 日常使用 `cargo xtask`。CI 在编译 Rust 前也可以直接调用[辅助脚本](../../xtask/scripts)。 |
| 打包与分发 | 参见[发布手册](../../release/README.md)、[发布测试](../../release/tests)和 [Scoop 清单](../../bucket/plinth.json)。 |

### 源码索引

| 模块 | Crates |
| --- | --- |
| 文本、选区与撤销 | [core](../../crates/plinth-core) · [editor](../../crates/plinth-editor) |
| 解析、源码映射与输入 | [markdown](../../crates/plinth-markdown) · [richtext](../../crates/plinth-richtext) |
| 排版、绘制与命中 | [typeset](../../crates/plinth-typeset) · [render](../../crates/plinth-render) · [cpui](../../crates/plinth-cpui) · [emoji](../../crates/plinth-emoji) |
| 文件预览与检索 | [preview](../../crates/plinth-preview) · [syntax](../../crates/plinth-syntax) · [search](../../crates/plinth-search) |
| 保存、监听与远端访问 | [backend](../../crates/plinth-backend) · [watch](../../crates/plinth-watch) · [server](../../crates/plinth-server) · [pty](../../crates/plinth-pty) |
| 配置、翻译与扩展 | [config](../../crates/plinth-config) · [theme](../../crates/plinth-theme) · [i18n](../../crates/plinth-i18n) · [ext](../../crates/plinth-ext) · [plugin](../../crates/plinth-plugin) |
| 桌面和浏览器入口 | [plinth](../../crates/plinth) · [app](../../crates/plinth-app) · [web](../../crates/plinth-web) |
| 构建、版本与更新 | [xtask](../../xtask) · [version](../../crates/plinth-version) · [update](../../crates/plinth-update) |

<a id="build"></a>

## 构建开发版

先安装 rustup。Cargo 在仓库内使用[指定的工具链](../../rust-toolchain.toml)。macOS 需要 Xcode Command Line Tools，Windows 需要 MSVC C++ 构建工具和 Windows SDK，Linux 需要 C/C++ 工具链和链接器。Ubuntu 上的 CI 还会安装 `zsh`、`fish`、`fonts-dejavu-core`、`fonts-noto-cjk` 和 `lld`，用于终端与字体相关测试。

```sh
cargo build --locked -p plinth -p plinth-pty
cargo run --locked -p plinth -- --version
cargo run --locked -p plinth -- --new-instance crates/plinth-web/assets/zh-CN
```

最后一条命令打开浏览器演示使用的中文笔记。测试改写或删除时请使用临时副本。`--new-instance` 只负责另开进程。macOS 可用 `cargo xtask dev --once` 启动隔离的开发版，省略 `--once` 会在代码变更后重新构建。

### 隔离测试

用 `plinth config path` 核对实际路径。手动测试先清空继承的 `PLINTH_CONFIG_PATH`、`PLINTH_LOCK_DIR` 和 `PLINTH_{CONFIG,STATE,CACHE,LOGS,RUNTIME}_DIR`，再把 `PLINTH_DATA_ROOT` 指向专用空目录。各层覆盖优先于总根目录，Data 与 State 共用 `state/`。Windows 便携版与系统默认路径的优先级更低。详见[目录解析](../../crates/plinth-config/src/files.rs)。

### 用户数据与外部访问

- 通过 `plinth_backend::fs` 访问文件，远端失败不能回退到同名本机路径。用 `fs::save` 在写入前复核版本，测试硬链接、并发写入和断电恢复。扫描遵守忽略规则，跳过云盘占位文件，限制单篇大小，保留非 UTF-8 解码并报告截断。
- 用 `plinth_config::files::canonicalize` 核对本地资源位于授权范围内，覆盖符号链接逃逸。共享配置和笔记不能授权执行命令、读写其他目录或联网。Unix 私有目录和文件分别用 `0700` 和 `0600`，临时文件独占创建。
- 复用 `web::curl` 的代理和平台设置。文档 URL 和每次重定向均须校验目标，限制大小和超时，编码请求参数。安装包要求 HTTPS 和完整性校验，提权前复核。Windows 覆盖 `USERPROFILE`、盘符和无窗口子进程。
- 协议使用规定时区，界面使用本地时间。用官方测试向量和非 UTC 时区验证外部协议，记录真机结果。明确处理非有限数值，浮点排序用 `total_cmp`。在例外处说明原因并补回归测试。

## 复现与回归

先确认谁发起操作、允许的范围和失败时保留的数据。应用异步结果前重新核对对象、版本、范围与权限。

区分原件、恢复副本和缓存。无法兑现恢复承诺时保留原件，永久删除须单独确认。移动不能覆盖后来出现的目标。批量写入按工作区持锁，重新检查文件版本，逐项说明扫描不完整、成功和跳过的原因。测试用临时配置、状态、锁和工作区，失败后检查原始字节、恢复路径和用户提示。可重复的检查优先写进测试、Clippy 或 xtask。

修复前先让旧实现暴露问题。上面的段首换行示例可以单独运行。

```sh
cargo test --locked -p plinth-richtext --lib m1_11_repeated_enter_and_backspace_at_paragraph_start_lf_and_crlf
```

先确认输出中确实运行了一项测试，再按改动范围补充检查。

如果已有测试能复现问题，修复后直接重跑。否则，优先把能复现的输入加进相邻用例。跨层测试应当各自验证不同的行为。例如，[解析测试](../../crates/plinth-markdown/src/from_html/tests.rs)可以核对保留哪段剪贴板文字。[编辑器测试](../../crates/plinth-app/src/app/snapshot/preview/paste.rs)可以核对一次撤销能否恢复原文和选区。

保留防止数据丢失、写错文档和绘制延迟导致编辑出错的用例。纯外观调整在应用里查看效果。布局影响点击选中哪个对象或光标是否可见时，验证这些行为。临时排查代码不随修复提交。

调试 Markdown 时，用 `cargo xtask markdown --topics` 查看主题，例如用 `cargo xtask markdown --topic HR HRKEY` 单跑分隔线相关用例。生成的操作序列出错时，保留[回放命令](markdown-editing-regressions.md)，修复后重跑原序列。提交前再按下表完成相关检查。

| 改动 | 重点核对 | 入口 |
| --- | --- | --- |
| Markdown 与输入 | 分别用 LF、CRLF 核对文本、光标、选区和撤销。输入法还要覆盖组字、提交和取消。 | 在 Bash 中执行 `cargo xtask markdown --quick` · [内核测试](../../crates/plinth-richtext/tests/coverage_matrix) · [按键回放](../../crates/plinth-app/src/app/snapshot/preview/replay.rs) · [交互图谱](markdown-interactions.md) · [可执行样稿](markdown-editing-regressions.md) |
| 文件操作 | 模拟写入失败、并发修改和扫描中断，检查原件与恢复副本。涉及多个入口时同时走 GUI 和 CLI。 | [保存](../../crates/plinth-backend/src/fs/save.rs) · [工作区锁](../../crates/plinth-config/src/workspace.rs) |
| 界面文案 | 同步更新[简体中文](../../crates/plinth-i18n/locales/zh-CN)和[英文](../../crates/plinth-i18n/locales/en-US) Fluent 词条，检查两种语言下的窄窗口。 | `cargo test --locked -p plinth-i18n` |
| 主题与插件 | 验证浅色和深色外观、缺字回退以及无效安装包。 | [主题开发指南](https://github.com/DEEIX-AI/plinth-registry/blob/main/docs/zh-CN/themes.md) · [创建插件](https://github.com/DEEIX-AI/plinth-registry/blob/main/docs/quickstart.md) |
| Web 编辑器 | 改动共用模块或编译时嵌入的样文后，检查浏览器目标。 | 先运行 `rustup target add wasm32-unknown-unknown`，再运行 `cargo check --locked -p plinth-web --target wasm32-unknown-unknown` |
| 性能 | 固定设备和样本，记录刷新率、构建方式与操作顺序，在同一台机器上复测。 | `cargo xtask bench` · [测量方法](../../release/README.md#writing-performance) |

写作模板按[作者指南](https://github.com/DEEIX-AI/plinth-registry/blob/main/docs/zh-CN/quickstart.md)打包，用兼容的桌面构建试装 ZIP。分别从 F1 和可选的右侧栏验证插入与撤销。切换笔记后，旧命令不应误写新笔记。停用扩展后，命令应消失，已插入的内容应保留。发行包不得包含示例 ID、测试目录或其他 ZIP。

在 macOS 和 Linux 上，`cargo xtask test` 根据相对 HEAD 的改动选择相关包和下游依赖。提交后可用 `cargo xtask test --base HEAD^` 检查最近一次提交。Unix 本地套接字有路径长度限制，测试时尽量使用较短的临时目录。

<details>
<summary><strong>修改工作区依赖或跨包测试样本</strong></summary>

[xtask](../../xtask/src/dev.rs) 检查工作区的依赖方向。跨包读取的样本需要登记到[输入清单](../../xtask/embedded-inputs.txt)，并在[共用用例](../../xtask/tests/affected-inputs.json)里标明直接读者。调整包识别逻辑时，用[依赖工作区清单](../../xtask/tests/dependency-workspace.json)核对两个检查入口。

```sh
cargo test --locked -p xtask dev::tests::metadata
cargo test --locked -p xtask dev::tests::inputs
python3 -B xtask/scripts/affected-crates.py --self-test
```

两个 Rust 测试模块在 Unix 上运行。增量检查会覆盖样本所属 crate、登记的读取方和下游依赖。遇到已移除的 crate 或失效的读取方时会退回全量测试。

Unix 上可用 `cargo xtask check-save-failures` 在临时目录验证写入中断。默认的 `cargo xtask check-data-compat` 验证 `v0.0.8` → 已提交的 `HEAD` → `v0.0.8`。若要在提交前用 CI 的两个基线版本验证暂存区，请先确认本地已有对应标签，再运行以下命令。

```sh
cargo xtask check-data-compat --staged --from v0.0.8 v0.1.2
```

每个标签使用独立的临时数据，检查草稿、笔记原文、本机历史和配置。命令输出的候选目录树编号可与 `git write-tree` 核对。未暂存的修改不参与验证。

</details>

## 提交前检查

根据变更范围运行相关检查。各平台任务见 [CI](../../.github/workflows/ci.yml)。macOS 和 Linux 的完整本地检查如下。

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo xtask test --all
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
node release/common/check-release.mjs
node --test release/tests/*.test.mjs
```

修改 macOS 快速查看功能时，运行 `bash xtask/scripts/check-quick-look.sh` 联测 Swift 控制器和 Rust 渲染器。有 Rosetta 时加上参数 `x86_64` 验证 Intel 架构。在打包版中打开「设置 → 通用 → 访达快速查看 → 管理 → 在访达中显示示例」。按空格确认标题上方是否显示「Plinth」，用方向键在 `.md` 和 `.markdown` 之间切换。记录访达实际使用的扩展，保留第三方扩展设置。

Windows 测试使用 `cargo test --locked --workspace --no-fail-fast`。PowerShell 下先单独设置 `$env:RUSTDOCFLAGS = "-D warnings"`，再运行 Cargo 文档命令。修改 macOS 原生接口时，说明 Apple 芯片与 Intel 两种架构各自的验证情况。实验模块另跑 `cargo test --locked -p plinth-app --features experimental-modules --lib`。

<a id="pull-request-review"></a>

## 提交与评审

每次推送到 `dev`，[Development build](../../.github/workflows/dev-build.yml) 都会记录构建号和完整提交标识。构建号按 `git rev-list --first-parent --count HEAD` 计算。合并提交和压缩合并各增加一次，直接提交也计数。同一提交重跑时编号不变。

开发版可在「设置 → 关于」查看构建号和短提交标识。复制版本信息或运行 `plinth --version` 可获取完整提交标识。浅克隆不显示构建号，源码归档和发布构建只显示产品版本号。

标题遵循 Conventional Commits，使用可打印 ASCII 和英文祈使句，例如 `fix(markdown): preserve blank lines when splitting a paragraph`。PR 以 `dev` 为目标，在 **Change** 一栏链接讨论过范围的 Issue。小修复和文档改动如已有相关 Issue，也请附上链接。

按照 [PR 模板](../../.github/pull_request_template.md)写明原来的表现、期望结果和验证方式。界面变化附前后截图。涉及用户文件时，说明操作中断后各文件的位置、用户能看到什么，以及如何恢复。分别列出已验证、跳过和受阻的平台。

合并后先检查 `git status` 和 `git worktree list`，确认工作已合入，再清理任务分支。工作树中有未提交文件时，先保留工作树。

版本号只在发布时修改根目录的 [VERSION](../../VERSION)。格式或行为变化时同步更新相应的行为测试、[Schema](../schemas)或[隐私说明](privacy.md)。第三方署名维护在 [NOTICE](../../NOTICE)，项目许可见 [LICENSE](../../LICENSE)。

## 协作与发布

在新克隆的仓库中，可用 `git config core.hooksPath .githooks` 启用本地检查。提交前检查格式和版本声明，推送前检查待推送分支的提交标题。PR 使用只读权限。标记为「可供评审」后运行相关测试，维护者可加 `ci: full` 标签运行完整矩阵。

Plinth 采用 [GPL-3.0-or-later](../../LICENSE)。提交前确认你有权按该许可贡献改动，并在 [NOTICE](../../NOTICE) 中保留第三方署名和原始许可。发布工作流、更新验签、历史入口和故障恢复见[发布手册](../../release/README.md)。保留平台标识和签名历史。发布流程负责版本标签与 `update-channels-c`，旧 `update-channels` 保持只读。请勿手工推送标签、镜像推送或覆盖已发布的版本。发布时分别记录源码、构建、公开分发和实际升级的结果，包括跳过和受阻项。
