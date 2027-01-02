## 多个领域共用的文案：通用按钮和选项。

common-cancel = 取消
common-dont-ask = 不再询问
common-open = 打开
common-save = 保存
common-save-as-label = 存储为：
common-list-separator = 、
common-reveal-in-finder = 在访达中显示
common-reveal-in-folder = { $platform ->
    [windows] 在文件资源管理器中显示
   *[other] 在文件夹中显示
}
common-key-enter = { $platform ->
    [macos] ↩
   *[other] Enter
}
common-close = 关闭
common-close-dialog-first = 请先关闭当前对话框

## 移到废纸篓

common-trash = { $platform ->
    [macos] 废纸篓
   *[other] 回收站
}
common-trash-confirm-folder = 要将文件夹「{ $name }」及其内容移到{ common-trash }吗？
common-trash-confirm-item = 要将「{ $name }」移到{ common-trash }吗？
common-trash-confirm-items = 要将这 { $count } 项移到{ common-trash }吗？
common-trash-confirm-detail = 可从{ common-trash }中恢复。
common-trash-move = 移到{ common-trash }
common-trash-workspace-confirm-folder = 要将文件夹「{ $name }」及其内容移到工作区 .trash/ 吗？
common-trash-workspace-confirm-item = 要将「{ $name }」移到工作区 .trash/ 吗？
common-trash-workspace-confirm-items = 要将这 { $count } 项移到工作区 .trash/ 吗？
common-trash-workspace-confirm-detail = 条目会保留在当前工作区根目录的 .trash/ 文件夹中。
common-trash-mixed = 请分别选择 .trash/ 内外的条目。.trash/ 中的条目经确认后会永久删除。
common-trash-workspace-changed = 工作区已更改，请重新选择要删除的条目。
common-trash-unsaved = 此位置有尚未保存的已打开文档。请先保存、另存到别处，或关闭相关标签页后再删除。
common-trash-item-changed = 条目已变化，请重新确认删除。
common-trash-workspace-moved = 已将 { $count } 项移到工作区 .trash/
common-trash-workspace-move = 移到 .trash/
workspace-links-confirm-title = 更新指向「{ $name }」的链接吗？
workspace-links-confirm-detail = 在 { $files } 篇笔记中检测到 { $links } 处旧路径链接。未打开的笔记会直接保存并留存本地版本历史快照；跳过不会撤销移动或重命名。
workspace-links-confirm-button = 更新链接
workspace-links-skip-button = 暂不更新
common-trash-moved-item = 已移到{ common-trash }：{ $name }
common-trash-moved-items = 已将 { $count } 项移到{ common-trash }
common-delete-confirm-folder = 要永久删除文件夹「{ $name }」及其内容吗？
common-delete-confirm-item = 要永久删除「{ $name }」吗？
common-delete-confirm-items = 要永久删除这 { $count } 项吗？
common-delete-confirm-detail = 不经过{ common-trash }，删除后无法恢复。
common-delete-button = 永久删除
common-deleted-item = 已删除：{ $name }
common-deleted-items = 已删除 { $count } 项
common-trash-delete-failed = 无法删除「{ $name }」：{ $error }
common-trash-invalid-path = 路径无效
common-trash-no-file-manager = 系统文件管理服务不可用
common-trash-failed = 无法移到{ common-trash }
common-trash-failed-code = 无法移到{ common-trash }（错误代码 { $code }）
common-trash-cancelled = 已取消，未移到{ common-trash }
common-trash-unsupported = 此平台不支持移到{ common-trash }
common-trash-in-progress = 正在删除文件，请稍候

## 打开链接（终端、Markdown 预览）
common-link-scheme-not-allowed = 仅支持 http、https 和 mailto 链接

## 新建工作树、新建分支对话框

## 移到「应用程序」文件夹

app-move-title = 要将 Plinth 移到「应用程序」文件夹吗？
app-move-detail = Plinth 当前在「{ $folder }」中运行，无法自动更新。移动后会将 Plinth 复制到「应用程序」文件夹（已有副本与原件会移到废纸篓），并重新启动。
app-move-detail-image = Plinth 当前从磁盘映像运行，无法自动更新。移动后会将 Plinth 复制到「应用程序」文件夹（已有副本会移到废纸篓）、推出磁盘映像，并重新启动。
app-move-button = 移到「应用程序」文件夹
app-move-stay = 不移动
app-move-failed = 无法移到「应用程序」文件夹：{ $error }
app-move-target-running = 「应用程序」文件夹中的 Plinth 正在运行，请先将其退出
app-move-trash-failed = 无法将「{ $path }」移到废纸篓
app-move-copy-failed = 复制失败（{ $status }）
app-move-relaunch-failed = 无法重新启动 Plinth：{ $error }
app-move-unknown-location = 无法确定 Plinth 的位置
close-confirm-quit = 要退出吗？
close-confirm-window = 要关闭此窗口吗？
net-proxy = 连不上代理服务器
net-proxy-auth = 代理服务器要求认证
net-tls = TLS 握手失败（curl 35）
net-tool-exit = { $tool } 请求失败（错误码 { $code }）
net-tool-start = 无法运行下载工具（系统错误 { $code }）
net-certificate = 无法验证服务器的证书
net-timeout = 连接超时
net-network = 连不上服务器
net-server = 服务器返回了错误
net-invalid = 收到的内容无效
