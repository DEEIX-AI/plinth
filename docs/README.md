# Plinth 文档导航与维护规范

为避免「长期设计/规范」与「阶段实施进度」互相耦合，仓库文档按生命周期分层存放：

---

## 根目录与公开入口

- [`../PRODUCT.md`](../PRODUCT.md) / [`../PRODUCT.zh-CN.md`](../PRODUCT.zh-CN.md) — 产品总蓝图（顶层定位与边界，常青）
- [`../CHANGELOG.md`](../CHANGELOG.md) / [`../CHANGELOG.zh-CN.md`](../CHANGELOG.zh-CN.md) — 发行说明 / 更新日志（应用内直接打包展示）
- [主题范例](../examples/themes/) · [主题创作 Skill](../skills/plinth-theme-author/SKILL.md)
- [`../examples/workspace/`](../examples/workspace/) — 给新用户试用的示例 Markdown 工作区
- [`./AGENT_INSTALL.md`](./AGENT_INSTALL.md) — 供外部 AI Agent 安装 `plinth-cli` 与技能的指引（保留原路径以兼容已发布的客户端链接）
- [`./privacy.md`](./privacy.md) / [`./privacy.zh-CN.md`](./privacy.zh-CN.md) — 隐私设置与反馈脱敏说明

---

## `docs/` 内部分层目录

| 目录 | 定位 | 内容准则 | 现存文档 |
| :--- | :--- | :--- | :--- |
| **`docs/architecture/`** | 架构蓝图（长期维护） | 只写目标形态、核心原则与架构边界；**不写排期与完成进度** | [`plinth-ai-attribution.md`](./architecture/plinth-ai-attribution.md)、[`plinth-desktop-menus-and-settings.md`](./architecture/plinth-desktop-menus-and-settings.md)、[`plinth-extension-system.md`](./architecture/plinth-extension-system.md)、[`plinth-sync-import-export.md`](./architecture/plinth-sync-import-export.md)、[`plinth-system-guide.md`](./architecture/plinth-system-guide.md)、[`plinth-theme-system.md`](./architecture/plinth-theme-system.md) |
| **`docs/specs/`** | 现行规范与契约（长期维护） | 代码与测试必须遵守的事实标准（格式、协议、行为矩阵）；行为变化时同步更新 | [`workspace-spec.md`](./specs/workspace-spec.md)、[`richtext-matrix.md`](./specs/richtext-matrix.md)、[`theme-spec.md`](./specs/theme-spec.md) |
| **`docs/plans/`** | 进行中的实施计划 | 阶段拆分、改造步骤、验收标准与产品待拍板项；会随推进动态修改 | [`settings-roadmap.md`](./plans/settings-roadmap.md)、[`extension-system.md`](./plans/extension-system.md)、[`extension-store.md`](./plans/extension-store.md)、[`richtext-architecture-refinement.md`](./plans/richtext-architecture-refinement.md)、[`sync-import-export.md`](./plans/sync-import-export.md) |
| **`docs/local/`** | 本地草稿区（已 gitignore） | 个人草稿、临时笔记与本机实验记录，永不提交到公开仓库 | — |

---

## 三条防耦合规则

1. **蓝图/规范与实施物理隔离**：修改某阶段的排期或进度只改 `plans/` 或 `docs/local/`，不要污染 `architecture/` 与 `specs/`。
2. **单向依赖**：`plans/` 引用 `architecture/` 与 `specs/`；蓝图不反向绑定具体某份实施计划。
3. **契约同步**：当阶段改造落地后，将新增或变更的行为契约沉淀进 `specs/`，过时的阶段计划直接清理。
