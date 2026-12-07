# 隐私与反馈

[English](privacy.md)

Plinth 直接打开现有目录，笔记以普通 Markdown 文件保存在磁盘上。设置、最近打开记录、恢复副本和崩溃日志也保存在本机。

## 哪些操作会联网

- 配置了更新源的安装版会检查新版本。可在设置里关闭自动检查，也可在用户配置中设置 `"update": {"autoCheck": false}`。
- Markdown 预览默认加载外链图片。下载图片时会向图片所在站点发出请求。在用户配置中设置 `"markdown": {"remoteImages": false}` 可关闭外链图片下载。
- 打开外部链接、导入文章、使用远程 Git 或 SSH 时，会联系相应服务。应用内更新日志随安装包提供，可以离线阅读。

修改时请把这些键合并到已有的 `config.json`，保留其他设置。配置通常在 macOS 的 `~/Library/Application Support/plinth`、Windows 的 `%APPDATA%\plinth`、Linux 的 `~/.config/plinth`（若设置了 `XDG_CONFIG_HOME`，则在它的 `plinth` 子目录）。Windows 便携 ZIP 的配置在可执行文件旁的 `data` 文件夹。

## 怎样安全地反馈

在 [GitHub Issues](https://github.com/DEEIX-AI/plinth/issues/new/choose) 填写「设置 → 关于」中的版本、系统、安装包类型和复现步骤。优先用合成样本复现。公开截图或日志片段前，先移除用户名、文件路径、主机名、凭据、文档正文和含隐私的终端输出。崩溃日志保存在本机，可能包含原始错误消息。

安全漏洞请按照[私下报告说明](../.github/SECURITY.md)提交。
