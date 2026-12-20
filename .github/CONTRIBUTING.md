# Plinth 仓库维护指南

开发在私有仓库 [Loosand/plinth](https://github.com/Loosand/plinth)（`origin`）进行。`dev` 用于日常集成，`main` 保留发布基线。[DEEIX-AI/plinth](https://github.com/DEEIX-AI/plinth)（`public`）负责分发，源码停留在 `v0.0.8`。

## 创建分支

从 `dev` 起分支，按任务选择前缀。用小写英文和连字符概括改动，创建工作树时也要显式指定分支名。禁止使用 `codex/` 等工具名前缀。

| 用途 | 分支示例 |
| --- | --- |
| 新功能、修复、性能优化 | `feat/font-modes`、`fix/sidebar-resume`、`perf/scroll-blit` |
| 重构、测试、文档 | `refactor/render-layer`、`test/font-fallback`、`docs/theme-guide` |
| 依赖与工具、持续集成 | `chore/update-dependencies`、`ci/windows-build` |
| 版本维护、紧急修复、原型存档 | `release/0.0.10`、`hotfix/update-check`、`archive/dotbook-pixel` |

Mac 上若 `scutil --proxy` 显示系统 HTTP 和 HTTPS 代理已启用，非登录 Shell 中运行 `git` 或 `gh` 时显式传入代理。以本机 7890 端口为例。

```bash
HTTPS_PROXY=http://127.0.0.1:7890 HTTP_PROXY=http://127.0.0.1:7890 git fetch --prune origin
```

## 开发与提交

- 修改界面文案时，同步更新 [简体中文](../crates/plinth-i18n/locales/zh-CN/) 和 [英文](../crates/plinth-i18n/locales/en-US/) 的 Fluent 文件。尽量复用已有依赖，注释说明行为和原因。
- 提交标题用 `type: subject` 或 `type(scope): subject`。用英文祈使句概括改动，只用可打印 ASCII，例如 `fix(markdown): preserve blank lines in lists`。
- 类型可用 `build`、`chore`、`ci`、`docs`、`feat`、`fix`、`perf`、`refactor`、`revert`、`style`、`test`。范围用小写字母、数字和连字符，多项用逗号分隔。合并提交和 Git 自动生成的 `Revert "`、`fixup!`、`squash!`、`amend!` 标题按[提交检查脚本](../scripts/check-commits.sh)豁免。

## 本地检查

日常运行 `cargo xtask test`，测试相对 `HEAD` 改动的包、读取改动文件的包及其下游依赖方。根目录 `testdata/` 下有未登记的输入时自动运行全量测试。

分层检查和增量测试通过 `cargo metadata --no-deps` 离线读取工作区成员，按真实包名和本地路径识别包间依赖。开发、构建、可选和平台专用依赖都遵循同一份 [`LAYERS` 白名单](../xtask/src/dev.rs)，未列出的包默认不能依赖其他成员。修改依赖识别逻辑后，运行 `cargo test -p xtask dev::tests::metadata` 和 `python3 scripts/affected-crates.py --self-test`，用[同一组清单](../xtask/tests/dependency-workspace.json)核对两个入口。

跨包引用或运行时读取的外部样本按「包名 路径」登记到 [输入清单](../xtask/embedded-inputs.txt)。在[共用用例](../xtask/tests/affected-inputs.json)中列出样本所在包和直接读者，空列表表示未知样本。改动后运行 `cargo test -p xtask dev::tests::inputs` 和 `python3 scripts/affected-crates.py --self-test` 核对两个入口。

合入 `dev` 前按改动范围运行检查，发版前执行完整检查。日常推送和 PR 不触发远程 CI，需要时手动运行 [ci.yml](workflows/ci.yml)。

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask test --all
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
node release/common/check-release.mjs
node --test release/common/*.test.mjs
```

已安装 WebAssembly 目标时可加跑 `cargo check -p plinth-web --target wasm32-unknown-unknown --locked`。涉及启动、内存或滚动性能时加跑 `cargo xtask bench`。

改动 macOS 原生接口时，核对 Apple 芯片和 Intel 两种架构。Apple 芯片 Mac 上有 Rosetta 和对应的 Rust 目标时，运行 `cargo test --locked -p plinth-app --lib --target x86_64-apple-darwin macos::`。手动 CI 在缺少 Rosetta 时会提示跳过，需另记 Intel 验证结果。

<a id="pull-request-review"></a>

## 合并与清理

小改动通过本地检查后可直接合入 `dev` 并推送到 `origin/dev`。需要审阅的改动可在 `origin` 开轻量 PR，按需合并或压缩提交，无需先建 Issue 或按行数拆分。

[PR 模板](pull_request_template.md)按需填写。涉及用户数据时说明操作失败后留下什么、如何恢复、哪些入口共享这段逻辑。附上能在旧实现上失败的用例，列明实际检查的平台、跳过项和阻塞项。跨模块约束见[安全与平台不变量](../docs/specs/safety-and-platform-invariants.md)。

1. 更新 `origin` 后，用 `git branch --merged dev` 和 `git worktree list` 核对分支与工作树。保留 `dev`、`main`、发布维护线和有意保留的存档。压缩合并需另核对差异，远端分支消失不能证明已合入。
2. 用 `git -C <工作树路径> status --short --ignored` 检查本地内容。保留未提交改动、未跟踪文件和仍在使用的数据。只移除已确认不用的干净工作树。
3. 在 `dev` 上用 `git branch -d <分支>` 删除已合并分支。清理私有远端时，先确认远端分支最新提交已进 `origin/dev`，仅删除已核对的目标。

## 发布与更新

- 版本号只写入根目录 [VERSION](../VERSION)，不要为各 crate 单独设版本。同步更新 [英文日志](../CHANGELOG.md)和[中文日志](../CHANGELOG.zh-CN.md)，按功能、优化、修复分类。[发布检查脚本](../release/common/check-release.mjs)校验两种语言的分类标题。
- 没有明确的迁移方案时，保留 macOS 包标识和 Sparkle 账户 `io.github.loosand.plinth`、iCloud 容器 `iCloud.io.github.loosand.plinth`、Windows MSI 的 `UpgradeCode` 及签名密钥 `PLINTH_UPDATE_PRIVATE_KEY`、`PLINTH_LEGACY_UPDATE_PRIVATE_KEY`。按[签名兼容方案](../release/update-migration.md)分别检查两组客户端升级和重启后的更新地址。
- 公开正式版前，先在 `origin` 对候选提交手动运行全量 CI。标签和分支指向同一个提交时共用证据。发布后用 `node release/common/verify-published.mjs --tag "v$(node release/common/version.mjs)"` 从公开入口复核。已公开版本只补同步落后的通道。
- 按[发布手册](../release/README.md)核对版本和标签。向 `origin` 推送 `vX.Y.Z` 或 `vX.Y.Z-beta.N` 标签会触发 [release.yml](workflows/release.yml)。私有仓库构建 macOS、Linux 和 Windows 安装包，[发布脚本](../release/common/publish.mjs)使用 `PUBLIC_RELEASE_TOKEN` 将安装包、校验和及 `update-channels` 更新清单发布到公开仓库，随后同步发布产物到 Cloudflare R2。
- 跨仓发布时，`target_commitish` 指向仅含双语下载说明的孤立分支 `release-stub`，避免自动生成的源码包包含旧归档。`releaseNotes()` 将中文日志内嵌到 `<details>`，无需链接私有源码。
- 官网独立维护在 [Loosand/plinth-site](https://github.com/Loosand/plinth-site)。发布后按需手动运行 [release-sync-website.yml](workflows/release-sync-website.yml)。正式版和预发布版都能同步 WASM，只有正式版更新备用发布信息。本地构建可运行 `bash scripts/build-web.sh <官网路径>/public/wasm`。

## 公开归档维护

禁止将私有 `v0.1.0+` 的源码、提交、分支或标签手动推送到 `public`。[推送钩子](../.githooks/pre-push)默认拦截所有公开推送。

仅在明确维护 `v0.0.8` 归档的 README 或 `bucket/plinth.json` 时，从 `public/main` 创建专用工作树。确认 `VERSION` 为 `0.0.8`、保留 `.github/workflows/auto-close-pr.yml` 且不含私有 `origin/dev` 历史，才可在该工作树执行 `ALLOW_PUBLIC_PUSH=1 git push public <归档分支>:main`。只允许更新公开仓库的 `main`。
