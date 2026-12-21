# 隐私与反馈

[English](../privacy.md)

Plinth 直接打开现有目录，笔记以普通 Markdown 文件保存在磁盘上。设置、最近打开记录、恢复副本和崩溃日志也保存在本机。Plinth 不内置任何强制遥测、使用统计或自动崩溃上报；诊断信息仅在你主动提交反馈时由你自行提供。

## 哪些操作会联网

- 配置了更新源的安装版会检查新版本。支持静默安装时，Plinth 在后台下载并验证更新包，正常退出时安装。也可以点击「更新」提前重启。Windows 机器级 MSI 安装需要用户主动选择更新。在设置中关闭自动检查，或在用户配置中设置 `"update": {"autoCheck": false}`，即可阻止后续自动检查和下载。已经开始下载或安排安装的更新会继续。
- Markdown 预览默认加载外链图片。下载图片时会向图片所在站点发出请求。在用户配置中设置 `"markdown": {"remoteImages": false}` 可关闭外链图片下载。
- 浏览扩展商店、下载扩展或字体时，会访问相应的目录或下载站点。内置语言包可离线使用。
- 在支持工作区同步的版本中，同步文件夹会向你配置的服务发送文件。
- 打开外部链接、导入文章、使用远程 Git 或 SSH 时，会联系相应服务。应用内更新日志随安装包提供，可以离线阅读。

修改时请把这些键合并到已有的 `config.json`，保留其他设置。配置通常在 macOS 的 `~/Library/Application Support/Plinth`、Windows 的 `%APPDATA%\Plinth`、Linux 的 `~/.config/plinth`（若设置了 `XDG_CONFIG_HOME`，则在它的 `plinth` 子目录）。在区分大小写的 Mac 上，若只有旧版小写目录，Plinth 会继续使用它。

## 本机存储位置

| 平台 | 恢复副本和本地历史 | 图片缓存 | 崩溃日志 |
| --- | --- | --- | --- |
| macOS | `~/Library/Application Support/Plinth` | `~/Library/Caches/io.github.loosand.plinth` | `~/Library/Logs/Plinth` |
| Windows | `%LOCALAPPDATA%\Plinth` | `%LOCALAPPDATA%\Plinth\Cache` | `%LOCALAPPDATA%\Plinth\Logs` |
| Linux | `$XDG_STATE_HOME/plinth` | `$XDG_CACHE_HOME/plinth` | `$XDG_STATE_HOME/plinth/logs` |

Linux 默认使用 `~/.local/state` 和 `~/.cache`。Windows 便携 ZIP 将这些文件放在可执行文件旁的 `data` 下。新便携版配置保存在 `data\config`，原先平铺安装的版本继续在 `data` 下直接保存配置和恢复副本。

Linux 的下载字体、导入字体和自定义标签保存在 `$XDG_DATA_HOME/plinth/fonts`，默认为 `~/.local/share/plinth/fonts`。若只有旧目录 `$XDG_STATE_HOME/plinth/fonts`，Plinth 会继续使用它。

恢复副本、放弃的草稿和本地历史可能含笔记正文。工作区锁默认放在系统运行时目录或临时目录。升级时保留旧位置的文件。自定义路径见[隔离测试](CONTRIBUTING.md#隔离测试)。

## 怎样安全地反馈

在 [GitHub Issues](https://github.com/DEEIX-AI/plinth/issues/new/choose) 填写「设置 → 关于」中的版本、系统、安装包类型和复现步骤。优先用合成样本复现。公开截图或日志片段前，先移除用户名、文件路径、主机名、凭据、文档正文和含隐私的终端输出。崩溃日志保存在本机，可能包含原始错误消息。

安全漏洞请按照[私下报告说明](../../.github/SECURITY.md)提交。
