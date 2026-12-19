# Plinth 协作约定

- **分支按任务分类。** 从 `dev` 创建分支，显式指定 `<类别>/<英文短名>`，例如 `feat/font-modes`、`fix/sidebar-resume`。用小写字母和连字符，禁止使用 `codex/` 前缀。独立工作树同样适用。
- 提交标题遵循 Conventional Commits，用可打印 ASCII 和英文祈使句。合入 `dev` 前完成与改动相关的本地检查。
- 界面文案同步更新 `crates/plinth-i18n/locales/` 下的 `zh-CN` 和 `en-US`。版本号只改根目录 `VERSION`。没有迁移方案时，保持平台标识和更新密钥不变。
- 私有源码、分支和版本标签只推到 `origin`。禁止手动推到公开分发仓库 `public`。

分支清理、本地检查、发布和公开归档维护见[仓库维护指南](.github/CONTRIBUTING.md)。
