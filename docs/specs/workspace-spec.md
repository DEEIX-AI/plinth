# `.plinth/` 工作区规范

> 类型：现行规范（长期维护）
>
> 全局应用数据四层目录、全量文件清单、隐私权限、测试隔离与 `.plinth/` v2 瘦身迁出契约见 [`storage-spec.md`](./storage-spec.md)。

## 1. 共享目录与数据边界

Plinth 和外部编辑器、AI 助手直接打开同一目录。Markdown 文件是正文的唯一来源。工具用各自的文件能力读写，Plinth 监视磁盘变化，遇到未保存的并发修改时沿用编辑器的合并与冲突处理。正文、Front Matter 和剪贴板都不承担作者识别。无需安装 Skill、Agent Hooks 或独立命令行程序。

普通目录打开、保存笔记、重命名、外部重载时，默认不创建 `.plinth/`。显式保存项目设置时才需要这个目录。

```text
<workspace-root>/
├── notes/draft.md
└── .plinth/
    ├── config.json
    └── .gitignore
```

| 文件 | v2 约定 |
| --- | --- |
| `config.json` | 可共享的项目级 JSONC。保存附件目录时保留其他键，使用同目录临时文件原子替换。原文件含注释时，在本机 `local-history/<路径摘要>/config.json.bak` 留存原文。 |
| `.gitignore` | 已有目录加载项目设置或显式初始化时，缺失即补建。文件内容与 v1 默认模板逐字节一致时补上 `attribution/`，自定义规则保持原样。默认规则逐行忽略 `cache/`、`history/`、`attribution/`、`*.tmp`、`*.bak`、`.DS_Store`。 |

补建采用独占创建，遇到只读目录等错误仍可打开笔记。拒绝通过符号链接形式的 `.plinth` 或项目配置写入其他目录。项目配置读取限普通文件且不超过 4 MiB。旧工作区若有自定义忽略文件，请自行确认其中包含三个旧目录的规则。

## 2. 项目配置白名单

| 节 | 生效范围 |
| --- | --- |
| `format` | 沿用格式化设置及外部命令授权检查。打开共享目录不授予命令执行权限。 |
| `markdown` | 仅允许 `imageFolder`、`imageName`、`imageInsertAction`、`imagePathStyle`、`escapeImageUrl`、`localizeRemoteImages`、`dropFileAction`。 |
| `$schema` | 允许编辑器校验用的引用。全局设置见 [config-v1.schema.json](../schemas/config-v1.schema.json)。 |

其他用户设置如 `editor`、`ui`、`terminal` 不能由共享项目覆盖。旧的 `attribution.enabled`、`attribution.showHighlights`、`experimental.agent` 与已退役的归属快捷键不再触发功能。打开工作区不会重写原有配置。

## 3. 本机历史与兼容

- 编辑器继续将保存快照写入本机状态目录的 `local-history/`。同机 GUI 保存与命令行移动共用按规范化根路径计算的工作区锁。锁文件位于运行时目录的 `locks/<workspace-id>.lock`，可用 `PLINTH_LOCK_DIR` 单独指定最终锁目录。各平台路径和回收规则见[应用存储规范](./storage-spec.md)第 3.1、3.5 节。工作区注册表保存在本机状态目录的 `workspaces.json`。
- 停止写入旧的 `attribution/`、`history/`、`cache/baselines/`。打开工作区、移动和保存不会删除、迁移或重命名其中的旧数据。历史面板按需读取 v1 事件和内容对象，校验 SHA-256 并跳过损坏记录。新移动不追加旧事件，因此旧记录仍按旧路径查找。
- 工作区同步对任意层级的 `.plinth/` 都只传输其直接子文件 `config.json` 和 `.gitignore`。两者的冲突副本按项目相对路径保存在本机 `sync-state/<工作区摘要>.conflicts/`。既有的旧归属与历史远端条目保留，不下载到本机。统一历史对象库属于存储规范的后续工作。

## 4. 桌面命令

完整用法见 [共享文件夹与桌面命令](../AGENT_INSTALL.md)。`plinth open` 和 `plinth workspaces <ID 或唯一名称>` 使用桌面窗口转交与启动流程。列出工作区、查询版本和配置路径不启动窗口。命令同名文件可用 `plinth -- <文件名>` 打开。

从工作区根目录运行 `plinth mv [--dry-run] <源文件> <目标路径>`。当前目录是扫描和写锁边界。只移动普通文件，目标为已有目录时沿用源文件名。拒绝越界、沿符号链接移动、改动 `.git/` 或 `.plinth/`、覆盖现有文件。预演不写入。

移动前扫描当前目录树中的 UTF-8 `.md` 和 `.markdown` 普通文件，沿用桌面链接改写器及 4 MiB 扫描上限，跳过点号目录、隐藏文件、`node_modules`、`target` 和云端占位文件。命令行沿用工作区搜索的忽略规则，包括 `.gitignore` 及其例外。被忽略的笔记只按文件名参与同名判断，不读取或改写正文。

普通短双链 `[[笔记]]` 按引用笔记的原位置选择唯一最近的同名笔记。嵌入 `![[笔记]]` 要求短名在笔记索引中唯一。两者都保留移动前已有歧义的引用。如果移动后短名会指向其他笔记或产生歧义，改用明确路径。预览识别的 `.mdown`、`.mkd`、`.mkdn` 文件名也参与消歧，移动命令不改写这些文件的正文。

移动引用笔记时同步调整 `[[./相对路径]]`，保留别名、锚点与代码中的示例。移动后逐文件核对路径和版本，再写回双链、相对链接和图片引用。多个文件没有统一的原子提交保证，部分失败时命令返回非零状态并列出未更新的路径。
