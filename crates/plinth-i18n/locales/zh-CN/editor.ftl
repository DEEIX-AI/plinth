## 编辑区的占位页和欢迎页。

editor-preview-failed = 无法显示预览：{ $reason }
editor-show-source = 显示源码
editor-no-comment = { $language } 没有注释写法
editor-reading = 正在读取「{ $name }」…
editor-reading-progress = 正在读取「{ $name }」… { $percent }%
editor-reading-failed = 无法读取「{ $name }」
editor-open-in-browser = 在浏览器中查看
editor-open-anyway = 以文本打开
editor-open-with-default-app = 用默认应用打开
editor-retry = 重试
editor-welcome-open = 打开文件或文件夹
editor-welcome-open-file = 打开文件
editor-welcome-open-folder = 打开文件夹
editor-welcome-new-file = 新建笔记
editor-welcome-go-to-file = 转到文件
editor-welcome-find-in-files = 在文件中查找
editor-welcome-toggle-sidebar = 显示或隐藏侧栏
editor-welcome-settings = 设置
editor-line-truncated = … 此行过长，仅显示前 { $count } 个字符
editor-line-show-whole = 显示整行

## 查找、替换和多光标。

editor-no-other-match = 无其他匹配项
editor-no-match = 无匹配项
editor-too-many-matches = 匹配项过多，仅选中前 { $count } 处
editor-too-many-cursors = 光标过多，仅保留 { $count } 个
editor-find-large-filter = 文件过大，无法只显示匹配的行
editor-replace-none = 无可替换的匹配项
editor-replaced = 已替换 { $count } 处
editor-find-large-multiline = 大文件不支持跨行查找
editor-replace-all-pending = 查找尚未完成，请稍后再全部替换
editor-replace-all-too-many = 匹配超过 10000 处，无法全部替换
editor-replace-all-gave-up = 正则表达式在部分行上回溯过多，查找结果不完整，无法全部替换
editor-replace-too-long = 匹配的文本过长，无法替换
editor-large-no-multi-cursor = 文件过大，不支持多光标查找

## 换行与折叠。

editor-word-wrap-on-large = 文件过大，无法自动换行
editor-word-wrap-on-pending = 已开启自动换行（大文件模式）
editor-word-wrap-on-table = 按列对齐的表格不支持自动换行
editor-word-wrap-on = 已开启自动换行
editor-word-wrap-off = 已关闭自动换行
editor-cjk-spacing-formatted = 已整理中英文与数字间空格
editor-cjk-spacing-clean = 当前中英文空格已规范
spell-check-clean = 未发现拼写问题
spell-check-found = 发现 { $count } 处拼写问题
editor-fold-large = 文件过大，无法折叠
editor-large-whole-file = 文件过大，无法对整个文件执行此操作

## 书签、符号、定义和用法。

editor-bookmark-added = 已添加书签
editor-bookmark-removed = 已移除书签
editor-bookmark-none = 此文件中暂无书签
editor-bookmark-cleared = 已清除 { $count } 个书签
editor-no-open-file = 未打开文件
editor-symbol-function = 函数
editor-symbol-method = 方法
editor-symbol-type = 类型
editor-symbol-module = 模块
editor-symbol-variable = 变量
editor-symbol-heading = 标题
editor-symbol-section = 章节
editor-places-bookmarks-count = { $count } 个书签
editor-places-no-match = 无匹配的位置
editor-places-bookmarks = 书签

## 差异视图。

editor-diff-identical = 无差异
editor-diff-unchanged-lines = { $count } 行未更改
editor-diff-empty-file = 空文件

## 编码。

editor-encoding-gb18030 = 简体中文 (GB18030)
editor-encoding-gbk = 简体中文 (GBK)
editor-encoding-big5 = 繁体中文 (Big5)
editor-encoding-shift-jis = 日文 (Shift JIS)
editor-encoding-euc-jp = 日文 (EUC-JP)
editor-encoding-euc-kr = 韩文 (EUC-KR)
editor-encoding-windows-1252 = 西欧 (Windows 1252)
editor-encoding-mac-roman = 西欧 (Mac Roman)
editor-encoding-windows-1250 = 中欧 (Windows 1250)
editor-encoding-windows-1251 = 西里尔文 (Windows 1251)
editor-encoding-koi8-r = 西里尔文 (KOI8-R)
editor-encoding-windows-1253 = 希腊文 (Windows 1253)
editor-encoding-windows-1254 = 土耳其文 (Windows 1254)
editor-encoding-windows-1255 = 希伯来文 (Windows 1255)
editor-encoding-windows-1256 = 阿拉伯文 (Windows 1256)
editor-encoding-windows-1257 = 波罗的海文 (Windows 1257)
editor-encoding-windows-1258 = 越南文 (Windows 1258)
editor-encoding-windows-874 = 泰文 (Windows 874)
editor-encoding-lossy = 非 UTF-8
editor-encoding-binary = 二进制
editor-encoding-unencodable = 「{ $char }」无法以 { $encoding } 编码保存。文件未修改，请使用「用指定编码保存」保存为 UTF-8。

## 读写文件。

editor-file-no-path = 文件尚无路径
editor-remote-save-unconfirmed = 远端保存结果尚未确认。请先核对远端文件再重试，或另存副本。
editor-remote-save-unsupported = 远端服务不支持文件版本复核。请更新服务后重新连接，或另存副本。
editor-original-changed = 磁盘上的文件在打开后已被其他程序修改
editor-disk-not-file = 路径已变成目录、链接或其他特殊文件
editor-disk-offline = 文件尚未从云端下载，请先下载再重试
editor-disk-lossy = 无法无损解码磁盘内容，已保留编辑器中的正文
editor-large-identity = 文件有多个硬链接或属于其他用户，保存大文件需替换原文件，会断开链接或改变属主
editor-large-handed-save = 大文件不能以管理员身份保存
editor-moved-while-saving = 文件在保存期间被移走
editor-large-cannot-compare = 文件过大，无法比较
editor-large-utf8-only = 文件过大，只能按 UTF-8 打开
editor-file-read-only = 文件为只读
editor-in-place-recovery = { $error }。未能自动恢复原文，恢复副本保存在 { $path }。
editor-temp-file-failed = 无法创建临时文件
editor-large-original-truncated = 原文件读取失败或已被截短，内容不完整
editor-paste-cannot-copy = 无法复制此项
editor-paste-into-itself = 无法复制到其自身内部
editor-open-binary = 此文件为二进制文件，无法打开
editor-open-too-large = 文件过大（{ $size } MB），超过 { $limit } GB 的上限
editor-unreadable-not-found = 文件不存在
editor-unreadable-permission = 无读取权限
editor-unreadable-failed = 读取失败（{ $error }）
editor-unsupported-image = 图片
editor-unsupported-workbook = 工作簿
editor-unsupported-docx = Word 文档
editor-unsupported-docxml = DocxXML 文档
editor-unsupported-epub = EPUB 电子书
editor-unsupported-pdf = PDF 文档
editor-unsupported-binary = 二进制文件或不支持的文本编码（{ $size }），无法显示预览
editor-unsupported-too-large = 文件过大（{ $size } GB，上限 { $limit } GB），无法显示预览
editor-unsupported-unreadable = { $reason }，无法显示预览
editor-size-bytes = { $count } 字节

## 外部程序。

editor-process-timeout = 超时
editor-process-too-large = 输出过多
editor-process-cancelled = 已取消

## 只读和不能编辑的原因。

editor-readonly-pending = 文件尚未读取
editor-readonly-unsupported = 无法预览或编辑此文件
editor-readonly-previewing = 正在预览，切换到源代码后才能编辑
editor-readonly-tab = 此标签页为只读
editor-readonly-all = 所有文件已设为只读
editor-readonly-locked = 文件已设为只读
editor-readonly-binary = 二进制文件，已以只读方式打开
editor-readonly-long-lines = 文件中有超过 16 MB 的行，已以只读方式打开
editor-readonly-not-utf8 = 文件不是 UTF-8 编码，已以只读方式打开
editor-selection-too-large-to-edit = 选区超过 16 MB，无法编辑

## 复制和粘贴。

editor-selection-copied = 已复制所选内容
editor-selection-too-large-to-copy = 选区超过 { $size } MB，无法复制
editor-paste-copied-item = 已复制「{ $name }」
editor-paste-copied-items = 已复制 { $count } 项
editor-paste-cut-item = 已剪切「{ $name }」
editor-paste-cut-items = 已剪切 { $count } 项
editor-paste-copy-failed = 无法复制「{ $name }」：{ $error }
editor-paste-failed = 无法粘贴「{ $name }」：{ $error }
editor-image-prompt-title = 图片名称
editor-image-prompt-hint = ↵ 保存 · Esc 取消
editor-image-prompt-invalid = 请输入有效文件名，不含路径
editor-image-prompt-stale = 文档或保存位置已变化，请重新粘贴图片
editor-image-folder-unsafe = 无法在此文件夹保存图片，请检查图片保存位置和工作区范围
editor-paste-image-save-first = 请先保存文档，再粘贴图片
editor-paste-image-markdown-only = 图片只能粘贴到 Markdown 文件或文件树中
editor-paste-image-save-failed = 无法保存图片：{ $error }
editor-paste-clipboard-empty = 剪贴板为空
editor-paste-clipboard-unavailable = 无法写入系统剪贴板
editor-paste-copy-name = { $stem } 副本{ $ext }
editor-paste-copy-name-numbered = { $stem } 副本 { $number }{ $ext }

## 磁盘冲突与差异导航。

editor-read-file-failed = 无法读取「{ $name }」：{ $error }
editor-disk-conflict-compare = 比较
editor-disk-conflict-take-disk = 使用磁盘版本
editor-disk-conflict-keep-mine = 保留当前修改
editor-disk-conflict-keep-both = 保留两份
editor-disk-review-disk-short = 磁盘
editor-disk-review-draft-short = 我的草稿
editor-disk-review-later = 稍后处理
editor-disk-review-mine = 保留当前修改
editor-disk-review-use-hint = 替换当前草稿，可撤销
editor-disk-review-backup-hint = 先备份草稿，再只读打开
editor-disk-review-both-hint = 保留磁盘版本，将草稿另存为副本
editor-disk-review-mine-hint = 下次保存时覆盖磁盘版本（会保留恢复副本）
editor-disk-review-stale = 磁盘文件又有改动
editor-disk-review-draft-changed = 本地草稿又有改动
editor-disk-review-deleted = 原文件已从磁盘删除，草稿仍在原标签中
editor-disk-review-refresh = 重新比较
editor-disk-review-busy = 正在处理，请稍候…
editor-disk-review-finished = 原文件已关闭或冲突已结束
editor-disk-review-close = 关闭比较
editor-disk-conflict-review-again = 无法确认磁盘文件仍是刚才的版本。已暂停保存，请重新比较。
editor-disk-conflict-kept-mine = 已保留当前修改，下次保存时将覆盖磁盘上的版本
editor-disk-conflict-kept-both = 已将当前修改另存为「{ $name }」，并重新加载磁盘版本
editor-disk-copy-pending = 已保存副本「{ $path }」。当前稿或磁盘版本已变化，未重新加载
editor-disk-copy-reload-failed = 已写入副本「{ $path }」，未重新加载。{ $error }
editor-disk-copy-invalid = 无法核实副本「{ $path }」，已保留当前稿。{ $error }
editor-disk-recovered-original = 已保存当前稿，覆盖前的磁盘原件保存在「{ $path }」
editor-disk-recovered-draft = 已使用磁盘版本。本次无法撤销，当前稿已另存到「{ $path }」
editor-disk-open-copy = 打开副本
editor-disk-conflict-keep-both-failed = 无法保存冲突副本：{ $error }
editor-disk-conflict-side-disk = 磁盘上的版本
editor-disk-conflict-side-unsaved = 未保存的修改
editor-disk-conflict-identical = 「{ $name }」与磁盘上的版本内容相同，冲突已解除
editor-disk-conflict-compare-title = 比较：{ $name }
editor-disk-conflict-took-disk-key = 「{ $name }」已改用磁盘上的版本，按 { $key } 可恢复未保存的修改
editor-disk-conflict-took-disk = 「{ $name }」已改用磁盘上的版本，撤销可恢复未保存的修改
editor-disk-conflict-reloaded = 已重新加载「{ $name }」，未保存的修改已放弃
editor-disk-conflict-overwrite = 覆盖磁盘版本
editor-disk-conflict-modified = 「{ $name }」已被其他程序修改
editor-disk-conflict-modified-detail = 保存将用当前草稿覆盖磁盘上的版本，覆盖前会为原文件保留恢复副本。
editor-disk-conflict-choose-first = 「{ $name }」已被其他程序修改，请先在冲突提示中选择要保留的版本，再保存。
editor-merge-review = 查看变化
editor-merge-undo = 撤销合并
editor-merge-before = 合并前的草稿
editor-merge-after = 合并后的草稿
editor-merge-title = { $name } · 外部修改
editor-merge-undo-detail = 撤销会恢复合并前的草稿，保留磁盘上的版本。
editor-merge-stale = 文档或比较页已变化，操作已取消。
editor-disk-conflict-auto-merged = 已将外部修改合并到 { $names }
editor-diff-no-next = 已是最后一处更改
editor-diff-no-previous = 已是第一处更改
editor-diff-identical-sides = 两侧内容相同

editor-table-formatted = 已对齐表格
source-table-col = 第 { $col } 列
source-table-col-named = 第 { $col } 列 · { $name }
source-table-align-tip = 格式化并对齐表格
source-fence-preview = 全屏预览 Mermaid
source-preview-math = 公式预览
source-preview-mermaid = Mermaid 预览
source-preview-image = 图片预览
source-preview-link = 链接预览
source-preview-esc-hint = Esc 收起
source-folded-lines = { $count } 行
source-fold-tip-heading = 本节 { $lines } 行 · { $words } 字
source-fold-tip-frontmatter = 文档属性 · { $lines } 行
source-fold-tip-fence = 代码块 · { $lines } 行
source-fold-tip-fence-lang = { $lang } 代码块 · { $lines } 行

## PicGo / PicList
upload-image-send = 上传
upload-image-select = 逐张选择…
upload-image-include = 包含「{ $name }」吗？
upload-image-keep = 包含
upload-image-skip = 跳过
upload-image-cancel-all = 取消上传
upload-image-scan = 正在检查当前文档的图片…
upload-image-confirm = 上传 { $files } 张图片（{ $size }），更新 { $refs } 处引用？
upload-image-policy = { $names }。将发送图片副本至 { $destination }。原件保留，撤销只恢复文档。{ $skipped }
upload-image-none = 没有可上传的本地图片。仅支持 Markdown 内联图片和单一来源的 HTML 图片。{ $skipped }
upload-image-skipped = 已跳过的图片引用中，{ $outside } 处超出范围，{ $ignored } 处被排除，{ $unavailable } 处不可读，{ $unsupported } 处格式不支持，{ $oversized } 处超过 20 MiB。
upload-image-document = 请打开已保存在本机、可编辑且不超过 8 MiB 的 Markdown 文档。
upload-image-limit = 请检查文档文件夹。单次最多上传 100 张、合计 128 MiB，最多检查 1000 处本地引用。
upload-image-stale = 文件或引用已变化，未更新链接。
upload-image-cleanup-kept = 已保留本地副本（可能仍有其他引用、撤销历史已变化或文件无法确认）。
upload-image-cleanup-failed = 上传已完成，但未能删除本地副本：{ $error }
upload-image-insert-rejected = 图床拒绝上传
upload-image-insert-unavailable = 上传服务未连接
upload-image-insert-transport = 图片上传失败，请检查网络
upload-image-insert-credential = 无法读取图床凭证
upload-image-progress = 上传中…
upload-image-busy = 图片上传任务正在进行…
upload-image-sending = 正在上传 { $name }（{ $index }/{ $total }）…
upload-image-cancelled = 已停止后续上传。已发出的请求仍可能完成。
upload-image-summary = 已上传 { $sent }/{ $total } 张图片，已更新 { $count }/{ $refs } 处引用。
upload-image-preview-off = 网络图片预览已关闭。
upload-image-stopped = 任务已停止，未写回链接。
upload-image-retry = 重试失败项
upload-image-details = 查看结果
upload-image-copy = 复制链接
upload-image-copy-failed = 无法复制图片链接。
upload-image-source = 请检查文件是否有变化，以及图片格式和读取权限。
upload-image-unavailable = 无法连接本机上传服务，请检查应用和端口。
upload-image-rejected = 图床拒绝上传，请检查图床配置。
upload-image-unknown = 上传结果未知，请先检查图床，避免重复上传。
upload-image-invalid = 上传服务未返回有效的 HTTPS 图片链接。
upload-image-finalization = 图片已送达，请在 PicList 中检查后续处理。
upload-image-test-title = 上传一张示例图？
upload-image-test-confirm = 将内置示例图发送至 { $destination }。图床可能永久保留它。
upload-image-testing = 正在测试上传…
upload-image-tested = 已获得 { $host } 的图片链接
upload-image-not-verified = 图床已返回链接。Plinth 没有访问该链接，尚未验证公开可读性。
spell-check-failed = 无法加载词典，请用「立即检查文档」重试
spell-check-truncated = 仅显示前 8,192 处拼写问题
spell-check-pending = 正在检查拼写…
