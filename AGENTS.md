# Plinth 协作约定

- **分支按任务分类。** 从默认分支 `dev` 的最新提交创建任务分支，显式指定 `<类别>/<英文短名>`，例如 `feat/font-modes`、`fix/sidebar-resume`。用小写字母和连字符，禁止使用 `codex/` 前缀。独立工作树同样适用。
- 提交标题遵循 Conventional Commits，用可打印 ASCII 和英文祈使句。合入 `dev` 前完成与改动相关的本地检查。
- 界面文案同步更新 `crates/plinth-i18n/locales/` 下的 `zh-CN` 和 `en-US`。版本号只改根目录 `VERSION`。没有迁移方案时，保持平台标识和更新密钥不变。
- 向 `dev` 提交 PR。`main` 仅在签名发布并核验成功后快进到版本标签对应的提交。公开示例使用虚构数据。不要提交个人目录、访问令牌、签名私钥或开发证书。安全问题走[私密报告](.github/SECURITY.md)。
- 标签和 `update-channels`、`update-channels-c` 由发布工作流维护。保留历史版本、签名组和现有分发记录。禁止镜像推送、批量迁移旧标签或覆盖已发布的版本。

开发、检查和评审见[贡献指南](.github/CONTRIBUTING.zh-CN.md)。发布和故障恢复见[发布手册](release/README.md)。

## 改动前先看

涉及用户文件、联网、外部命令或更新时，先读[安全与平台不变量](docs/specs/safety-and-platform-invariants.md)对应条目。按模块查阅[存储与恢复](docs/specs/storage-spec.md)、[工作区与 CLI](docs/specs/workspace-spec.md)、[扩展](docs/specs/plugin-spec.md)、[富文本](docs/specs/richtext-matrix.md)、[写作性能](docs/specs/writing-performance.md)和[发布手册](release/README.md)。

- 分清用户原件、恢复副本和可重建缓存。删除前确定真实去向，永久删除单独确认。承诺可恢复的操作无法兑现时保留原件。
- 移动不得覆盖后来出现的目标。批量改写按所属工作区持锁，复核文件版本和恢复能力。明确报告未完成的扫描、成功项、跳过项及原因。
- 文档和工作区配置不能自行扩大读写、执行或联网权限。应用异步结果前复核对象、版本、范围与授权。
- 修复缺陷先让旧实现暴露问题，再验证修复和同类入口。测试隔离工作区、配置、状态与锁目录，核对失败后的字节、恢复路径和提示。
- 重复规则优先交给 Clippy、xtask 或行为测试。例外就地说明原因。发布时分别记录源码、构建、公开分发和实际升级的结果，区分通过、跳过、受阻和未验证。
