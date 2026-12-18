# Plinth 文档导航与维护规范

为避免「长期设计/规范」与「阶段实施进度」互相耦合，仓库文档按生命周期分层存放：

---

## 根目录与公开入口

- [`../CHANGELOG.md`](../CHANGELOG.md) / [`../CHANGELOG.zh-CN.md`](../CHANGELOG.zh-CN.md) — 发行说明 / 更新日志（应用内直接打包展示）
- [主题范例](../examples/themes/) · [主题创作 Skill](../skills/plinth-theme-author/SKILL.md)
- [`../examples/workspace/`](../examples/workspace/) — 给新用户试用的示例 Markdown 工作区
- [`./AGENT_INSTALL.md`](./AGENT_INSTALL.md) — 外部 AI 助手零配置共享文件夹与桌面 `plinth` 命令指引（保留原路径以兼容已发布的客户端链接）
- [`./privacy.md`](./privacy.md) / [`./privacy.zh-CN.md`](./privacy.zh-CN.md) — 隐私设置与反馈脱敏说明

---

## `docs/` 内部分层目录

仓库内只保留面向用户、外部 Agent 或作为代码/测试事实契约的文档；内部架构蓝图与进行中的开发计划维护在仓库之外的工作笔记目录中。

| 目录 | 定位 | 内容准则 | 现存文档 |
| :--- | :--- | :--- | :--- |
| **`docs/specs/`** | 现行规范与契约（长期维护） | 代码与测试必须遵守的事实标准（格式、协议、行为矩阵）；行为变化时同步更新 | [`storage-spec.md`](./specs/storage-spec.md)、[`safety-and-platform-invariants.md`](./specs/safety-and-platform-invariants.md)、[`workspace-spec.md`](./specs/workspace-spec.md)、[`richtext-matrix.md`](./specs/richtext-matrix.md)、[`theme-spec.md`](./specs/theme-spec.md)、[`plugin-spec.md`](./specs/plugin-spec.md) |
| **`docs/schemas/`** | 机器可校验 Schema | 配置文件、主题等格式校验定义 | [`config-v1.schema.json`](./schemas/config-v1.schema.json)、[`theme-v1.schema.json`](./schemas/theme-v1.schema.json)、[`plugin.schema.json`](./schemas/plugin.schema.json) |
| **`docs/local/`** | 本地草稿区（已 gitignore） | 个人草稿、临时笔记与本机实验记录，永不提交到公开仓库 | — |

---

## 维护规则

1. **只沉淀事实契约**：仓库内 `docs/specs/` 只记录已经落地或与代码/测试强绑定的格式、协议与行为矩阵，不记录开发排期与进度。
2. **契约同步**：当代码对格式、协议或对外契约作出变更时，同步更新 `docs/specs/`、`docs/schemas/` 或 `docs/privacy*.md`。
