# 参与 Plinth 开发

[English](CONTRIBUTING.md) · 简体中文 · [工程文档](../docs/README.md) · [行为准则](CODE_OF_CONDUCT.md)

一个最小复现、一处翻译改进、一套主题，都可以成为对 Plinth 的贡献。编辑器里许多回归测试，最初只有几个字和一串按键。

## 报告问题

先搜索[已有 Issue](https://github.com/DEEIX-AI/plinth/issues)。如果同一问题已有人反馈，可以补充能揭示新条件的样本。新问题可以选择[缺陷](https://github.com/DEEIX-AI/plinth/issues/new?template=bug_report.yml)、[文档](https://github.com/DEEIX-AI/plinth/issues/new?template=documentation.yml)或[功能建议](https://github.com/DEEIX-AI/plinth/issues/new?template=feature_request.yml)模板。安全问题按[安全说明](SECURITY.md)私下联系维护者。

请带上 Plinth 版本、操作系统和使用的视图。涉及输入时，补充输入法、换行格式和选区方向。尽量用临时目录和虚构内容复现，避免上传个人笔记。

> **示例　段首第二次回车多插入了空行**
>
> 初始文档为 `甲|乙`，其中 `|` 表示光标，`¶` 表示换行。按两次 Enter，预期得到 `甲¶¶¶|乙`。再按一次 Backspace，应回到 `甲¶¶|乙`。撤销后，刚删掉的换行应恢复。

这组操作已经写进[富文本命令测试](../crates/plinth-richtext/src/commands/tests.rs)。用这样的方式报告问题，维护者可以直接对照文本和光标位置写断言。

## 创建分支

新功能和较大的交互改动，请先开 Issue 讨论，等方向和范围明确后再动手。说清楚你想完成什么、现有流程在哪一步遇到了问题。涉及文件格式、渲染机制或落盘结构时，附上一个小样本和期望结果。小修复和文档改动可以直接发 PR。详见 [#317 贡献说明](https://github.com/DEEIX-AI/plinth/issues/317)。

1. 从默认分支 `dev` 的最新提交开始。维护者在签名发布并核验成功后才将 `main` 快进到版本标签对应的提交。无写权限时，把开发分支推到自己的 fork。
2. 运行 `git switch -c fix/paragraph-breaks` 创建任务分支。主题用小写英文和连字符，按用途选择 `feat/`、`fix/`、`perf/`、`refactor/`、`docs/` 或 `chore/` 等前缀。
3. 阅读根目录的 [AGENTS.md](../AGENTS.md) 和改动模块下的协作说明。一个 PR 聚焦一项可验证的行为。

<a id="build"></a>

## 构建开发版

先安装 rustup。Cargo 在仓库内使用[指定的工具链](../rust-toolchain.toml)。macOS 需要 Xcode Command Line Tools，Windows 需要 MSVC C++ 构建工具和 Windows SDK，Linux 需要 C/C++ 工具链和链接器。Ubuntu 上的 CI 还会安装 `zsh`、`fish`、`fonts-dejavu-core`、`fonts-noto-cjk` 和 `lld`，用于终端与字体相关测试。

```sh
cargo build --locked -p plinth -p plinth-pty
cargo run --locked -p plinth -- --version
cargo run --locked -p plinth -- --new-instance examples/workspace
```

最后一条命令打开包含双链的示例目录。测试移动、覆盖和删除时，先复制一份示例。`--new-instance` 只负责另开进程。要隔离配置与备份，请将 `PLINTH_DATA_ROOT` 指向空的临时目录，并检查[优先级更高的目录变量](../docs/specs/storage-spec.md)。在 macOS 上，`python3 scripts/dev.py --once` 启动隔离的开发版。省略 `--once` 可监听改动并重新构建。

## 复现与回归

修复前先让旧实现暴露问题。上面的段首换行示例可以单独运行。

```sh
cargo test --locked -p plinth-richtext --lib m1_11_repeated_enter_and_backspace_at_paragraph_start_lf_and_crlf
```

先确认输出中确实运行了一项测试，再按改动范围补充检查。

| 改动 | 重点核对 | 入口 |
| --- | --- | --- |
| Markdown 与输入 | 分别用 LF、CRLF 核对文本、光标、选区和撤销。输入法还要覆盖组字、提交和取消。 | 在 Bash 中执行 `scripts/check-markdown-editor.sh --quick` · [行为矩阵](../docs/specs/richtext-matrix.md) |
| 文件操作 | 模拟写入失败、并发修改和扫描中断，检查原件与恢复副本。涉及多个入口时同时走 GUI 和 CLI。 | [文件安全](../docs/specs/safety-and-platform-invariants.md) · [工作区](../docs/specs/workspace-spec.md) |
| 界面文案 | 同步更新[简体中文](../crates/plinth-i18n/locales/zh-CN)和[英文](../crates/plinth-i18n/locales/en-US) Fluent 词条，检查两种语言下的窄窗口。 | `python3 scripts/language-packs.py check` · `python3 -B scripts/test-language-packs.py` |
| 主题与插件 | 验证浅色和深色外观、缺字回退以及无效安装包。 | [主题创作指南](../skills/plinth-theme-author/SKILL.md) · [插件示例](../docs/examples/plugins) |
| Web 编辑器 | 改动共用模块或编译时嵌入的样文后，检查浏览器目标。 | 先运行 `rustup target add wasm32-unknown-unknown`，再运行 `cargo check --locked -p plinth-web --target wasm32-unknown-unknown` |
| 性能 | 固定设备和样本，记录刷新率、构建方式与操作顺序，在同一台机器上复测。 | `cargo xtask bench` · [测量方法](../docs/specs/writing-performance.md) |

在 macOS 和 Linux 上，`cargo xtask test` 根据相对 HEAD 的改动选择相关包和下游依赖。提交后可用 `cargo xtask test --base HEAD^` 检查最近一次提交。Unix 本地套接字有路径长度限制，测试时尽量使用较短的临时目录。

<details>
<summary><strong>修改工作区依赖或跨包测试样本</strong></summary>

[xtask](../xtask/src/dev.rs) 检查工作区的依赖方向。跨包读取的样本需要登记到[输入清单](../xtask/embedded-inputs.txt)，并在[共用用例](../xtask/tests/affected-inputs.json)里标明直接读者。调整包识别逻辑时，用[依赖工作区清单](../xtask/tests/dependency-workspace.json)核对两个检查入口。

```sh
cargo test --locked -p xtask dev::tests::metadata
cargo test --locked -p xtask dev::tests::inputs
python3 -B scripts/affected-crates.py --self-test
```

两个 Rust 测试模块在 Unix 上运行。`testdata/` 下出现未登记的输入时，增量检查会退回全量测试。

</details>

## 提交前检查

根据变更范围运行相关检查。各平台任务见 [CI](workflows/ci.yml)。macOS 和 Linux 的完整本地检查如下。

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo xtask test --all
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
node release/common/check-release.mjs
node --test release/common/*.test.mjs
```

Windows 测试使用 `cargo test --locked --workspace --no-fail-fast`。PowerShell 下先单独设置 `$env:RUSTDOCFLAGS = "-D warnings"`，再运行 Cargo 文档命令。修改 macOS 原生接口时，说明 Apple 芯片与 Intel 两种架构各自的验证情况。实验模块另跑 `cargo test --locked -p plinth-app --features experimental-modules --lib`。

<a id="pull-request-review"></a>

## 提交与评审

标题遵循 Conventional Commits，使用可打印 ASCII 和英文祈使句，例如 `fix(markdown): preserve blank lines when splitting a paragraph`。PR 以 `dev` 为目标，在 **Change** 一栏链接讨论过范围的 Issue。小修复和文档改动如已有相关 Issue，也请附上链接。

按照 [PR 模板](pull_request_template.md)写明原来的表现、期望结果和验证方式。界面变化附前后截图。涉及用户文件时，说明操作中断后各文件的位置、用户能看到什么，以及如何恢复。分别列出已验证、跳过和受阻的平台。

合并后先检查 `git status` 和 `git worktree list`，确认工作已合入，再清理任务分支。工作树中有未提交文件时，先保留工作树。

版本号只在发布时修改根目录的 [VERSION](../VERSION)。格式或行为变化时同步更新相应的[规范](../docs/specs)、[Schema](../docs/schemas)或[隐私说明](../docs/privacy.zh-CN.md)。第三方署名维护在 [NOTICE](../NOTICE)，项目许可见 [LICENSE](../LICENSE)。

## 协作与发布

在新克隆的仓库中，可用 `git config core.hooksPath .githooks` 启用本地检查。提交前检查格式和版本声明，推送前检查待推送分支的提交标题。PR 使用只读权限。标记为「可供评审」后运行相关测试，维护者可加 `ci: full` 标签运行完整矩阵。

Plinth 采用 [GPL-3.0-or-later](../LICENSE)。提交前确认你有权按该许可贡献改动，并在 [NOTICE](../NOTICE) 中保留第三方署名和原始许可。发布工作流、更新签名迁移与验证及历史版本恢复见[发布手册](../release/README.md)。请勿手工推送版本标签或改动更新清单。
