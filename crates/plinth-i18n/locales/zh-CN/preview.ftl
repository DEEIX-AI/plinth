## 预览：图片、SVG 和 Markdown 的预览。

## 预览模式

preview-mode-unsupported = 仅支持预览 Markdown、HTML、SVG、Mermaid、JSON、Base、CSV 和 TSV 文件
preview-split-too-narrow = 窗口太窄，无法显示分栏预览
preview-markdown-large-source = 文档过大或结构过于复杂，已切换到源码模式。
preview-markdown-layout-loading = 正在排版 Markdown… { $percent }%
preview-json-loading = 正在生成 JSON 结构图…
preview-json-syntax = JSON 格式有误：第 { $line } 行，第 { $column } 列
preview-json-limit = 此 JSON 超出结构图的预览上限，请切换到源码视图查看
preview-json-fit = 适应窗口
preview-mode-source = 源码
preview-mode-split = 分栏
preview-mode-preview = 预览

## 图片无法打开或解码的原因

preview-quick-look-missing-images = 部分本地图片无法读取。访达可能只允许访问当前笔记。可在 Plinth 中打开原文查看图片。
preview-image-format-unsupported = 不支持的图片格式
preview-image-not-regular-file = 不是普通文件
preview-image-too-large = 图片过大
preview-image-decode-failed = 无法解码图片（{ $error }）
preview-image-format-unknown = 无法识别的图片格式
preview-image-empty = 图片为空
preview-image-dimensions-too-large = { $width } × { $height }，尺寸过大
preview-image-size-mismatch = 解码后的尺寸与声明不符
preview-image-palette-unexpanded = 调色板未展开
preview-image-truncated = 文件不完整
preview-image-size-unreadable = 无法读取图片尺寸
preview-image-no-frames = 图片不包含任何帧
preview-image-bitmap-header-unknown = 无法识别的位图头
preview-image-width-invalid = 宽度无效
preview-image-bmp-compressed = 不支持压缩的 BMP
preview-image-palette-incomplete = 调色板不完整
preview-image-bmp-depth-unsupported = 不支持 { $bits } 位的 BMP
preview-image-icon-empty = 图标中不包含图像

## SVG 无法打开的原因

preview-svg-nesting-too-deep = 元素嵌套超过 { $max } 层
preview-svg-entities-too-large = 实体展开后的内容过多
preview-svg-xml-error = XML 格式错误（{ $error }）
preview-svg-not-svg = 不是 SVG 文件

## SVG 中未能绘制的内容（在状态栏列出）

preview-svg-missing-selectors = 部分 CSS 选择器
preview-svg-missing-too-many-effects = 过多的裁剪、蒙版、图案和滤镜
preview-svg-missing-animation = 动画
preview-svg-missing-foreign-object = 嵌入的网页内容
preview-svg-missing-markers = 箭头标记
preview-svg-missing-remote-images = 网络图片
preview-svg-missing-image-not-found = 无法找到的图片
preview-svg-missing-nested-svg = 嵌入的 SVG 图片
preview-svg-missing-image-undecodable = 无法解码的图片
preview-svg-missing-images-too-large = 过多的内嵌图片
preview-svg-missing-filter-effects = 部分滤镜效果
preview-svg-missing-clip-text = 裁剪路径中的文字
preview-svg-missing-text = 文字
preview-svg-missing-text-path = 沿路径排列的文字

## Markdown 预览

preview-markdown-embed-loading = 查找笔记中
preview-markdown-embed-missing = 找不到笔记
preview-markdown-embed-choose = 选择同名笔记
preview-markdown-embed-root = 工作区根目录
preview-markdown-image-alt = 图片
preview-markdown-diagram-expand = 展开全部
preview-markdown-diagram-collapse = 收起
preview-markdown-toc-pin = 钉住大纲
preview-markdown-toc-unpin = 取消钉住大纲
preview-markdown-code-plain = 纯文本
preview-markdown-link-hint = 按住 { $key } 单击链接，或单击此卡片打开
preview-markdown-heading-not-found = 未在文档中找到此标题
preview-markdown-section-badge = H{ $level } · { $count } 块
preview-markdown-link-file-not-found = 未找到链接指向的文件
preview-markdown-link-ambiguous = 有多篇同名笔记，请在链接里加上文件夹
preview-markdown-link-open-failed = 无法打开链接：{ $error }
preview-markdown-cache-folder-invalid = 缓存文件夹无效
preview-markdown-download-failed = 下载失败
preview-image-preview = 预览图片
preview-mermaid-preview = 预览图表
preview-source-show = 源码
preview-source-hide = 隐藏源码
preview-source-copy = 复制源码
preview-source-split-side = 左右分栏
preview-source-split-stack = 上下分栏
preview-code-copy = 复制代码
preview-code-copied = 已复制代码

## Markdown 表格工具栏

preview-table-insert-row = 插入行
preview-table-insert-column = 插入列
preview-table-delete-row = 删除表格行
preview-table-delete-column = 删除列
preview-table-delete = 删除表格
preview-table-copied = 已复制表格
preview-table-row-copied = 已复制行
preview-table-column-copied = 已复制列
preview-table-row-cut = 已剪切行
preview-table-column-cut = 已剪切列
preview-callout-plain = 转为普通引用

## 表格预览
preview-table-invalid = 不是有效的 xlsx 文件
preview-table-unsupported = 不支持加密或 zip64 格式的 xlsx 文件
preview-office-damaged = 文件已损坏（{ $part }）
preview-table-too-large = 文件过大
preview-table-no-sheets = 工作簿中无可显示的工作表
preview-table-empty = 此工作表为空
preview-table-truncated = 表格过大，仅显示前一部分
preview-table-sheet = 工作表 { $number }

## 在浏览器中打开
preview-browser-open = 在浏览器中打开
preview-html-static = 静态 HTML 预览
preview-browser-unsaved = 已在浏览器中打开；浏览器显示上次保存的内容，不含未保存的修改
preview-browser-failed = 无法打开浏览器：{ $error }

## Word 文档预览

preview-docx-invalid = 不是有效的 docx 文件
preview-docx-unsupported = 不支持加密或 zip64 格式的 docx 文件
preview-docx-too-large = 文件过大
preview-docx-comment = 批注（{ $author }）：
preview-docx-chart = 图表
preview-docx-chart-titled = 图表：{ $title }
preview-docx-chart-series = { $count } 组数据：{ $names }
preview-docx-chart-category = 类别
preview-docx-image-unsupported = 图片「{ $name }」为 { $format } 格式，无法预览

## EPUB 电子书预览

preview-epub-invalid = 不是有效的 EPUB 文件
preview-epub-unsupported = 不支持加密或 zip64 格式的 EPUB 文件
preview-epub-drm = 无法预览受数字版权保护（DRM）的电子书
preview-epub-too-large = 文件过大
preview-epub-chapter-damaged = 无法读取「{ $name }」：文件已损坏

## PDF 预览

preview-pdf-unsupported = 当前系统不支持预览 PDF
preview-pdf-invalid = 不是有效的 PDF 文件
preview-pdf-zoom = PDF 缩放 { $zoom }%
preview-pdf-page = 第 { $page } / { $total } 页
preview-picture-zoom = 图片缩放 { $zoom }%
preview-pdf-encrypted = 不支持预览加密的 PDF
preview-pdf-empty = PDF 中无页面
preview-pdf-render-failed = 无法渲染此页
preview-pdf-render-failed-code = 无法渲染此页（错误代码 { $code }）

## 输入 / 呼出的写作命令

preview-slash-heading-1 = 一级标题
preview-slash-heading-2 = 二级标题
preview-slash-heading-3 = 三级标题
preview-slash-bullet = 无序列表
preview-slash-ordered = 有序列表
preview-slash-task = 待办列表
preview-slash-image = 插入图片…
preview-slash-file = 插入文件链接…
preview-slash-quote = 引用
preview-slash-callout = 提示块
preview-slash-details = 折叠块
preview-slash-code = 代码块
preview-slash-table = 表格
preview-slash-divider = 分隔线
preview-slash-date = 日期
preview-slash-diagram = Mermaid 图表
preview-slash-math = LaTeX 公式块

## 选中文字后的格式工具栏

preview-tool-bold = 粗体
preview-tool-italic = 斜体
preview-tool-strike = 删除线
preview-tool-code = 行内代码
preview-tool-highlight = 高亮
preview-tool-link = 链接

preview-mermaid-unsupported = 无法绘制这张 Mermaid 图
preview-mermaid-stale-notice = 上次有效预览，当前修改尚未显示
preview-mermaid-error-empty = 图表内容为空
preview-mermaid-error-unknown = 未识别的图表类型：{ $kind }
preview-mermaid-error-unsupported = 暂不支持绘制 { $kind } 图表
preview-mermaid-error-limit = 元素数量超出预览上限
preview-mermaid-error-syntax = 语法不完整或缺少有效元素


## Obsidian Bases（.base 数据库）

base-new-note = + 新建
base-filter-placeholder = 筛选记录…
base-group-by = 分组
base-group-none = 不分组
base-group-empty = （空）
base-sort-asc = 升序排列
base-sort-desc = 降序排列
base-sort-clear = 恢复默认排序
base-summary = 汇总
base-summary-none = 无
base-summary-count = 计数
base-summary-empty = 空值数
base-summary-filled = 非空数
base-summary-unique = 唯一值数
base-summary-sum = 求和
base-summary-average = 平均值
base-summary-min = 最小值
base-summary-max = 最大值
base-summary-median = 中位数
base-summary-range = 极差
base-summary-checked = 已勾选
base-summary-unchecked = 未勾选
base-item-count = { $count } 项
base-empty = 没有匹配的笔记
base-parse-error = 无法解析数据库文件
base-untitled = 未命名
base-filter = 筛选
base-filter-all = 全部条件
base-filter-any = 任一条件
base-filter-match = 满足
base-filter-add = + 添加筛选
base-filter-clear = 清空
base-filter-value-placeholder = 输入值…
base-filter-empty = 当前视图暂无筛选条件
base-op-is = 等于
base-op-is-not = 不等于
base-op-contains = 包含
base-op-not-contains = 不包含
base-op-is-empty = 为空
base-op-is-not-empty = 非空
base-op-gt = >
base-op-gte = ≥
base-op-lt = <
base-op-lte = ≤
base-op-in-folder = 属于文件夹
base-properties = 属性列
base-col-hide = 隐藏此列
base-col-move-left = 向左移动一列
base-col-move-right = 向右移动一列
base-view-table = 表格视图
base-view-cards = 卡片画廊视图
base-view-list = 紧凑列表视图
base-view-duplicate = 复制此视图
base-view-delete = 删除此视图
base-embed-open = 打开
base-embed-no-workspace = 尚未打开工作区
base-embed-open-workspace = 打开工作区
base-embed-view-missing = 找不到视图「{ $view }」
base-embed-not-found = 找不到引用的数据库文件
base-embed-more = 其余 { $count } 项未展开

## 纯净写作模式（隐藏语法）与浮层编辑

preview-syntax-hidden-on = 已隐藏 Markdown 语法标记
preview-syntax-hidden-off = 已显示光标处 Markdown 语法标记
popover-link-title = 编辑链接
popover-link-text = 文字
popover-link-url = 链接
popover-link-apply = 应用
popover-link-copied = 已复制链接
popover-link-remove = 取消链接
popover-math-title = 编辑公式
popover-math-latex = 公式
popover-math-placeholder = 输入 LaTeX 公式…
popover-math-apply = 应用
popover-cancel = 取消
preview-remote-image-off = 网络图片已关闭
preview-remote-image-loading = 正在加载图片…
preview-remote-image-address = 图片地址被拦截
preview-remote-image-proxy = 请检查代理设置
preview-remote-image-denied = 无访问权限
preview-remote-image-missing = 图片不存在
preview-remote-image-size = 图片超过 20 MB
preview-remote-image-failed = 图片加载失败
preview-remote-image-settings = 设置
preview-remote-image-retry = 重试

preview-slash-template = 模板
