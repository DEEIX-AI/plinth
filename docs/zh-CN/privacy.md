# 隐私与反馈

[English](../privacy.md)

Plinth 直接打开现有目录，笔记以普通 Markdown 文件保存在磁盘上。设置、最近打开记录、恢复副本和崩溃日志也保存在本机。Plinth 不内置任何强制遥测、使用统计或自动崩溃上报；诊断信息仅在你主动提交反馈时由你自行提供。

## 哪些操作会联网

- 配置了更新源的安装版会检查新版本。支持静默安装时，Plinth 在后台下载并验证更新包，正常退出时安装。也可以点击「更新」提前重启。Windows 机器级 MSI 安装需要用户主动选择更新。在设置中关闭自动检查，或在用户配置中设置 `"update": {"autoCheck": false}`，即可阻止后续自动检查和下载。已经开始下载或安排安装的更新会继续。
- Markdown 预览默认不加载网络图片。点击占位可定位到「加载网络图片」设置。开启后，所有笔记都可以向图片所在站点发出请求。也可在用户配置中设置 `"markdown": {"remoteImages": true}` 开启。
- 启用扩展后，浏览在线扩展目录或打开界面语言菜单时，可能会从 GitHub 刷新公共扩展目录。下载扩展或字体会访问相应的下载站点。内置语言包可离线使用。
- 在支持工作区同步的版本中，同步文件夹会向你配置的服务发送文件。
- 打开外部链接、导入文章、使用远程 Git 或 SSH 时，会联系相应服务。应用内更新日志随安装包提供，可以离线阅读。

修改时请把这些键合并到已有的 `config.json`，保留其他设置。配置通常在 macOS 的 `~/Library/Application Support/Plinth`、Windows 的 `%APPDATA%\Plinth`、Linux 的 `~/.config/plinth`（若设置了 `XDG_CONFIG_HOME`，则在它的 `plinth` 子目录）。在区分大小写的 Mac 上，若只有旧版小写目录，Plinth 会继续使用它。

## macOS 访达快速查看

在访达中预览 Markdown 时，无需启动 Plinth。快速查看扩展在沙盒中读取选中的文件（上限 2 MiB），不打开工作区。沙盒中的 WebKit 需要网络客户端权限才能启动。预览禁用网页脚本和跳转，不请求网络资源。对于独立的 `<img>` 标签，预览只提取图片来源和说明，重新生成图片，丢弃其他 HTML。

预览支持内嵌的 PNG、JPEG、GIF 和 WebP 图片。相对路径引用的图片必须位于笔记所在目录或子目录，不能经过符号链接。访达有时只允许读取笔记本身。无法读取本地图片时，预览会显示图片说明或文件名。可在 Plinth 中打开原文查看。若要分享包含图片的单文件副本，可在「设置 → 导出」中启用「HTML 内联资源」，再导出为 HTML。

在「设置 → 通用 → 操作系统 → 访达快速查看」中点「管理」，可在本机查看已注册的预览扩展。访达选择的预览扩展与默认编辑器可以不同。Plinth 不会改动其他应用的扩展设置。

## 本机存储位置

| 平台 | 恢复副本和本地历史 | 缓存 | 崩溃日志 |
| --- | --- | --- | --- |
| macOS | `~/Library/Application Support/Plinth` | `~/Library/Caches/io.github.loosand.plinth` | `~/Library/Logs/Plinth` |
| Windows | `%LOCALAPPDATA%\Plinth` | `%LOCALAPPDATA%\Plinth\Cache` | `%LOCALAPPDATA%\Plinth\Logs` |
| Linux | `$XDG_STATE_HOME/plinth` | `$XDG_CACHE_HOME/plinth` | `$XDG_STATE_HOME/plinth/logs` |

Linux 默认使用 `~/.local/state` 和 `~/.cache`。Windows 便携 ZIP 将这些文件放在可执行文件旁的 `data` 下。新便携版配置保存在 `data\config`，原先平铺安装的版本继续在 `data` 下直接保存配置和恢复副本。

搜索笔记内容时，Plinth 可能在上表缓存目录的 `quick-search-v2` 子目录中保存本地 SQLite 缓存。缓存包含文件路径的哈希值、标题、别名、摘要和从 Markdown 提取的可搜索正文。即使不打开原文件，也能从缓存中读到这些文字。工作区包含远端文件夹时，Plinth 不使用这份磁盘缓存。

如需清理，请先退出所有 Plinth 实例，再仅移除 `quick-search-v2` 子目录。这会清空各本地工作区的搜索缓存，笔记原件和恢复副本不受影响。下次搜索正文时需要重新建库，可能稍慢。

Linux 的下载字体、导入字体和自定义标签保存在 `$XDG_DATA_HOME/plinth/fonts`，默认为 `~/.local/share/plinth/fonts`。若只有旧目录 `$XDG_STATE_HOME/plinth/fonts`，Plinth 会继续使用它。

恢复副本、放弃的草稿和本地历史可能含笔记正文。工作区锁默认放在系统运行时目录或临时目录。升级时保留旧位置的文件。自定义路径见[隔离测试](CONTRIBUTING.md#隔离测试)。

## 工作区里的 .plinth 目录

打开工作区、编辑和保存普通笔记都不会创建 `.plinth/`。主动保存工作区图片设置时，Plinth 会写入 `.plinth/config.json`，并在缺少 `.plinth/.gitignore` 时补建它。只有与旧版内置模板完全相同的忽略规则才会升级。自定义规则会保留。清空最后一个设置后，已有文件会保留。项目配置读写上限均为 4 MiB。保存配置失败时不改动忽略规则。如果配置已保存但更新忽略规则失败，Plinth 会单独提示。

旧版的 `history/`、`attribution/` 和 `cache/baselines/` 可能含有笔记正文或片段。Plinth 不自动删除它们。打开历史面板时，旧日志最多读取 4 MiB、8,192 行，最多展示 30 个旧版本，预览总量上限为 8 MiB。超出上限或日志损坏时面板会提示，原件仍在磁盘上。遇到坏记录时，面板保留能直接匹配的版本，并停止跨越相关的改名记录追溯。新版本历史保存在上表所列的本机目录。

如已安装命令行工具，可在工作区根目录运行 `plinth config inspect-workspace`。它只统计文件数和字节数，不读取文件正文，也不输出文件名。统计仅在手动执行时进行。遇到链接、云端占位文件、访问失败或超过 50,000 项、32 层等限制时，命令会报告统计不完整并返回状态码 2。清理前请先备份并检查笔记引用和旧版本恢复需求，尤其是 `assets` 中可能仍在使用的旧附件和 `other` 中的自定义文件。

新图片不能保存到 `.plinth/`。导出 Markdown 或 HTML 时，仍可使用笔记直接引用的 `.plinth/assets/` 内的 PNG、JPEG、GIF 和 WebP 图片。Plinth 会核对图片格式和内容。链接别名、无法读取的旧附件或其他私有文件会让导出停止。需要打包的旧附件合计最多 64 MiB，内联 HTML 的单张图片最多 16 MiB。可将旧附件移到普通目录并更新笔记链接。

启用实验性同步时，对象存储只同步每个 `.plinth/` 下直接存放的 `config.json` 和 `.gitignore`。对象存储同步也执行 4 MiB 的项目配置上限。Git 同步只推送当前分支到其上游。如果推送目标不明确、其他元数据文件已被跟踪或未被忽略，或待推送的提交中曾加入私有文件，Git 同步会停止并提示。忽略规则不会移除已经提交的内容。使用其他同步工具时，请单独检查其设置。

## 怎样安全地反馈

在 [GitHub Issues](https://github.com/DEEIX-AI/plinth/issues/new/choose) 填写「设置 → 关于」中的版本、系统、安装包类型和复现步骤。优先用合成样本复现。公开截图或日志片段前，先移除用户名、文件路径、主机名、凭据、文档正文和含隐私的终端输出。崩溃日志保存在本机，可能包含原始错误消息。

安全漏洞请按照[私下报告说明](../../.github/SECURITY.md)提交。
