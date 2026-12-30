## 0.1.4 · 2026-12-30

### 🐛 问题修复

- 修复了部分 Windows 电脑因缺少 `VCRUNTIME140.dll` 而无法启动 Plinth 的问题。现在无需单独安装 Visual C++ 运行库。

## 0.1.3 · 2026-12-27

这一版可以按章节重排长文、从模板创建笔记，在源码视图里编辑表格、勾选任务和预览公式。自动合并外部修改后，也可以回看合并前的草稿。

使用 0.1.0 至 0.1.2 正式版的用户可在稳定通道检查更新。从 0.0.x 或 0.1.0 测试版升级时，请先保存文档并退出 Plinth，再按原有架构和安装方式手动覆盖安装一次，保留原有配置和工作区。

### ✨ 新功能

#### 章节与模板

- 拖动标题左侧的手柄，连同正文和下级章节一起移动。按住 Alt 或 Option 可临时切换为只移动标题。
- 折叠的章节会在重新打开笔记后保持折叠。通过大纲、页内链接或查找跳转时，目标章节会自动展开。
- 把常用笔记另存为工作区模板，之后可以从模板新建笔记，也可以输入 /template 插入到当前文档。
- 模板可以自动填入标题、日期和时间，指定插入后的光标位置，还能把文档属性合并到现有笔记中。

#### Markdown 源码视图

- 在表格中用 Tab 和 Shift+Tab 切换单元格，在最后一格按 Tab 会自动添加一行。长表格滚动时，表头和当前列名保持可见。
- 一键按中英文字符的显示宽度对齐表格，保留每一列的对齐方式。
- 直接点击任务框即可勾选或取消，操作可以撤销。
- 可就地预览公式、本地图片、笔记链接和页内锚点，按 Esc 收起预览。
- 可折叠YAML 或 TOML 文档头和代码块，悬停时可复制代码或全屏查看 Mermaid 图。

#### 查找与整理

- 按 ⌘P 或 Ctrl+P 即可在同一窗口查找文件和正文，展开文件夹缩小范围，并在右侧预览笔记、代码或本地图片。
- 单独打开文件时也可以从搜索窗口预览最近的文档，无需先打开工作区。
- 侧栏和搜索结果共用文件筛选条件，可按笔记、附件、代码或自定义格式筛选，也可以遵循 .gitignore。
- 跨窗口拖动标签页时可以预览落点，直接拖入目标分栏。

#### 图片、外观与恢复

- 在「设置 → 图像与附件 → 图片上传」配置图床后，可右键上传一张图片，或从「格式 → 图像」批量上传。支持 PicGo、PicList、GitHub、R2、S3 等服务。
- 自动上传需要为每个图床单独开启，只处理新插入的本地图片。打开已有笔记或粘贴 Markdown 链接不会触发上传。
- 在「设置 → 外观」中，点击「去官网定制」可带着当前配色和样式继续编辑，也可以导出 TOML 文件来备份或分享主题。
- 主题作者可定制窗口边框、阴影和内容块样式，还可为背景添加点阵、网格或横线。
- 自动合并外部修改后，点击通知可对比合并前后的草稿。在保存或继续编辑之前，还可以撤销这次合并。
- 从保存状态菜单可直接查看版本历史、最近关闭的文档和恢复文件夹。

### ⚡ 优化与性能

#### 长文与大文件

- 可编辑预览的文件大小上限从 16 MiB 提高到 32 MiB，适用于通过复杂度检查的本地 UTF-8 Markdown 文件。
- 编辑含脚注、公式、长列表或大量链接的笔记时，Plinth 会尽量只重新排版改动附近的内容，减少逐字输入时的停顿。
- 在 128 KiB 及以上的 Markdown 文档里连续输入时，状态栏会合并相邻的字数统计请求，停笔后补齐最终计数。
- 大文件的自动换行、选区绘制和缩略图会复用已处理的文本，减少滚动和调整窗口大小时的重复计算。

#### 阅读与排版

- Markdown 源码默认居中并自动换行，续行保留缩进。行号可选稀疏、逐行或关闭，对比视图仍默认关闭换行。
- 首次打开 SVG、CSV、TSV、JSON 和 HTML 文件时默认显示预览。改用源码或分栏后，Plinth 会记住你的选择。
- 双向链接和本地文件链接显示为可点击的按钮，网页链接和页内锚点使用下划线，便于区分目标。
- 中英文混排时，标点间距和不同字体的字形大小更协调。字体提供斜体或粗斜体时优先使用对应字形。
- 源码编辑器支持等宽字体的编程连字，Windows 上的文字显示跟随系统 ClearType 和字体平滑设置。
- 字体列表可就地展开和搜索，预览在后台加载。排版设置增加了正文字重选项，可细调字距、行高和段间距。
- 用 ⌘ 或 Ctrl 配合加减键或滚轮，可分别调整 Markdown 预览、源码和终端的字号。

#### 图表、文件与系统

- 深色和浅色外观下，设置中已选项的边框和搜索无结果时的图标都更清晰。
- 将鼠标移到编辑区滚动条上或拖动滑块时，滑块会向内加宽，正文位置保持不变。
- Mermaid 图表统一显示 YAML 中的标题。饼图可在图外标注小扇区的百分比，跨天甘特图会在午夜标出日期。
- 拖入多个文件时，整批只需选择一次处理方式。同一工作区内的复制任务按顺序执行，等待时可以取消。
- Windows 启动时复用字体目录，减少每次打开应用前的字体扫描。
- 官方语言包按当前 Plinth 版本匹配。macOS 切换语言后，应用菜单、窗口菜单和程序坞菜单会立即更新。
- Linux 上选择自动外观时，Plinth 会跟随桌面的浅色或深色偏好。

### 🐛 问题修复

#### 文档与草稿

- 按其他编码重新打开文件时，如果在确认期间又编辑了文档或移动了文件，Plinth 会取消这次操作并保留新草稿。
- 只成功备份草稿时，保存菜单会明确提示原文件尚未保存，并提供恢复入口。
- 编辑过的标签页在保存或撤销后仍保持打开，点击侧栏中的其他笔记不会替换它。另存为的文件也会出现在最近文档中。
- 剪切时如果写入剪贴板失败，选中的文字、整块内容、表格行列和单元格都保留在原处。
- 导出失败时保留目标位置已有的文件。图片高度超过 16,384 像素时，PNG 导出会提示超限，避免生成被截断的图片。
- 插入模板时保留原有 YAML 注释和换行符。调整 Bases 列宽也会保留手写注释和属性名。

#### 输入、列表与折叠

- 用输入法跨折行替换文字时，光标跟随正在编辑的文字，光标上方的行也更稳定。
- 输入标题标记时文字保持在原位，离开段落后再确认标题样式，减少输入、退格和撤销时的跳动。
- 在多层列表里回车、退格或调整缩进时，标题、续写段落和子列表会跟随所属列表项。
- 在引用段落末尾连续按两次回车可退出一层引用，并保留原本手动插入的空行。
- 在正文上方粘贴代码块的开始标记时，Plinth 会补齐缺失的结束标记，避免把后续段落一起变成代码。
- 在行内代码末尾或尚未写完的文档属性中输入时，按原样保留键入的符号。
- 修复了编辑含多字节字符、脚注或特殊换行符的文档时，局部预览可能错位或导致应用退出的问题。
- 折叠章节会清除被隐藏的表格选区，防止按退格键时误删看不见的单元格。

#### 源码、表格与图表

- 对齐 Markdown 表格会保留换行符，正确处理转义竖线和行内代码。嵌套在引用或列表里的表格也能在当前单元格内移动光标和粘贴。
- 在源码视图复制长代码块时，复制范围止于结束标记，后面的段落不会进入剪贴板。
- 编辑 Mermaid 源码出现语法错误时，会保留上一次有效的图并标明预览尚未更新。修正后可继续查看展开的图。
- 缩放 Mermaid 图时文字换行更稳定。全屏查看图表或图片时，页面大纲会暂时隐藏，关闭后恢复。

#### 工作区与系统

- 单击侧栏空白处时保留当前页面。写作工作区还没有文件时，双击侧栏空白处即可新建文件。
- 文件夹监听不可用时，切回窗口会刷新文件树和快速打开列表。后台刷新设置时也会保留尚未处理的保存错误提示。
- 复制图片到附件目录时会应用设定的文件名和日期格式，遇到同名文件会保留原文件。
- 批量编辑笔记时会跳过 .plinth 工作区数据。旧工作区中受支持的图片引用仍可使用。
- 将多个文件拖入终端时，如果需要粘贴确认，整批路径会在确认后才发往目标分栏。取消时不会发送任何路径。
- 旧版官方语言包可继续加载，沿用早期德语、法语、日语和韩语包的用户也能收到匹配当前版本的更新。

## 0.1.2 · 2026-12-23

使用 0.1.0 或 0.1.1 正式版的用户可在稳定通道检查更新。从 0.0.x 或 0.1.0 测试版升级时，请先保存文档并退出 Plinth，再用相同架构和安装方式的安装包手动覆盖安装一次，保留原有配置和工作区。

### ✨ 新功能

- 在工作区搜索时优先匹配笔记标题，直接行内预览正文片段，并点击跳转到对应位置。
- 全新树形导航设置页，提供独立的外观、排版与扩展管理视图，支持分类筛选、快速应用主题、编辑扩展清单与更清晰的测试版标识。
- 支持分别设置西文与中文字体覆盖、快速选字，以及扩展的主题清单、样式叠加与 HTML 导出效果。
- 遇到外部修改冲突时，可在对比视图中并排查看差异并直接完成冲突处理。
- 正文未填满一页时在底部预留书写留白，优化提示块类型菜单与代码块复制，支持点击已渲染图片直接选中并展开源码抽屉。

### ⚡ 优化与性能

- macOS 下自动将空闲备用渲染表面标记为可回收，空载内存降低约 20%，并修复静置时文件监听重复唤醒导致的空载 CPU 占用。
- 打开超过 64 MiB 的大文件时改为后台异步计算全文完整性哈希，不再阻塞首屏呈现。
- 减少重排、高亮扫描及包含大量失效链接的 Markdown 长文增量布局开销，输入更流畅。
- 额外语言包改为从在线目录按需下载以精简安装包体积，并统一独立窗口与工作区的侧边栏体验。

### 🐛 问题修复

- 加强保存与同步过程中的草稿和光标保护：输入法组字期间推迟自动保存，冲突与恢复时完整保留原始字节和外部改动，保存或补齐末尾换行时光标保持稳定。
- 修复 Markdown 表格价格单元格、引用行、粘贴公式、硬换行及退出块级结构或撤销时可写行异常的问题。
- 修复重新打开窗口时侧边栏意外播放滑入动画的问题；在 Windows 上定位文件时尊重第三方默认文件管理器。
- 移除未使用的本地图片清理命令，精简附件管理入口。

## 0.1.1 · 2026-12-22

使用 0.1.0 正式版的用户可在稳定通道检查更新。从 0.0.x 或 0.1.0 测试版升级时，请先保存文档并退出 Plinth，再用相同架构和安装方式的安装包手动覆盖安装一次，保留原有配置和工作区。

### ✨ 新功能

- 在 macOS 访达中选中 Markdown 文件，按空格键即可快速预览。安装了多个预览扩展时，可在「设置 → 通用 → 访达快速查看」中管理。
- 单独打开一篇笔记后，展开侧栏即可浏览同一目录下的文件，无需把目录添加到工作区。
- 在「图像与附件」中，可用系统文件夹选择器指定图片保存位置，在「命名与链接」中预览粘贴后生成的 Markdown 或 HTML。

### ⚡ 优化与性能

- 滚动包含大量标题或链接的 Markdown 长文时更流畅。在 macOS 上，滚动会跟随当前屏幕的刷新率。
- 网络图片默认不加载，已明确设置的偏好保持不变。点击占位图可直达设置，加载失败时可直接重试。
- 新用户粘贴的图片默认保存到文档旁的 `assets/` 子目录。已有用户沿用原设置，原有图片不会移动。
- 有新版本时，主窗口会显示更新入口。支持静默更新的平台可在后台准备更新，重启前会检查未保存的更改和文件冲突。

### 🐛 问题修复

- 修复空白笔记首次按回车时光标位置偏移的问题。自定义字号和行距后，光标也会按实际段落间距移动。
- 在实时预览中，连按两次回车退出列表后，光标所在的空行会保留，下方段落不再上跳。移动光标时，段落间距保持不变。
- 修复继续输入时光标跳动的问题。勾选任务、撤销或重做时会保留选区和阅读位置。
- 从源码模式或分栏视图返回后可直接继续输入。在嵌套列表中按回车时，子项会保持原有层级。
- 分别记住单文件窗口和工作区窗口的位置，修复重新打开文件夹时窗口偏移的问题。
- Mermaid 流程图中，指向嵌套子图边框和内部节点的连线及箭头更容易区分。

## 0.1.0 · 2026-12-20

从旧版升级时，请保存文档、退出 Plinth，下载相同架构和安装方式的安装包，手动覆盖安装一次。请保留原有工作区和配置。0.1.0 启用新的更新签名密钥。macOS 版使用临时签名，未经 Apple 公证。Windows 安装包未附带发布者证书。

### ✨ 新功能

- Plinth 以 GPL-3.0-or-later 重新开源。现在可以查阅开发历史、从源码构建并提交改进。
- 可直接预览本地 HTML 文件，将笔记拖到编辑区边缘即可分栏阅读。Windows 和 Linux 现已提供原生 ARM64 安装包。

### ⚡ 优化与性能

- 大型工作区首次搜索更快返回结果。macOS 版在启动期间并行初始化图形资源，缩短等待时间。

### 🐛 问题修复

- 移动文件时遇到新出现的同名目标会保留原件。批量修改前会明确提示未完成的工作区扫描。
- 修复指针划过顶栏时窗口按钮和侧栏操作偶尔失去响应的问题。
- 从设置页安装更新并重启时，应用会按正常退出流程关闭。

## 0.1.0-beta.7 · 2026-12-19

### ✨ 新功能

- 把文件夹拖入窗口任意位置，都能选择并列加入当前工作区，或直接替换打开。从侧栏或访达、资源管理器把笔记拖向编辑区四边，可直接拆出分栏对比阅读。
- 新增内置静态 `.html` 文件预览，以及 `plinth` 命令行中的工作区大纲、检索与属性读写子命令。
- 新增 Linux ARM64 和 Windows ARM64 原生安装包，并将 Linux 运行基线降至 `glibc 2.28`（支持 Ubuntu 20.04、Debian 10、RHEL 8 及更新发行版）。

### ⚡ 优化与性能

- 笔记顶部的 YAML 属性默认折叠收起。右上角「更多」菜单中的正文宽度选项与设置页保持一致，侧栏与首个标签页衔接更利落，常用确认框支持勾选「不再询问」，原生系统文件图标仅在 macOS 上开放以精简其他平台安装包。
- 冷启动与首帧呈现更快，跨笔记引用图片扫描移至后台执行，打开多图工作区不再阻塞界面。

### 🐛 问题修复

- 修复安装包缺少 `plinth-pty` 辅助组件导致内置终端无法启动的问题。
- 修复切换稳定版与测试版更新通道时的跨版本退回引导、跨通道待装包清理及单通道构建开关展示问题。
- 修复中文输入法组字期间按标点快捷键偶发异常、行内代码后接中文标点的避头尾折行、光标处缩放偏移以及窄气泡尖角对齐问题。
- 加固崩溃草稿恢复、导出外部资源路径校验、跨工作区「移动到…」与多目录统一笔记搜索，并修复窄窗浮动侧栏与右键菜单收起时的交互边界。

**Mac 升级提示**　在 beta.4、beta.5 或 beta.6 上，请于「测试版」通道检查更新。若从更早版本升级遇到签名错误，请先保存文档并退出 Plinth，再下载对应芯片的 DMG 核对 SHA256SUMS 后覆盖安装。

## 0.1.0-beta.6 · 2026-12-17

### ✨ 新功能

- 打开工作区，在起始页就能找到最近写过的笔记。窗口也能收得更窄，方便把资料和正文并排放。
- 可以先预览主题自带的配色，再选用喜欢的方案。

### ⚡ 优化与性能

- 窗口切到后台时，云盘上传和下载图标会暂停动画，减少空闲时的处理器占用。
- 同时打开多篇笔记时，输入只需重绘受影响的标签区域。Apple 芯片 Mac 打开文件时的内容校验也更快了。

### 🐛 问题修复

- 清理未使用图片时，会跳过扫描目录以外的附件，避免把其他工作区仍在使用的图片移到废纸篓。
- 修复了点击侧栏文件、展开和折叠文件夹时，选中背景偶尔偏离文件名的问题。

**Mac 升级提示**　从较早版本更新时，若提示无法验证签名，请先保存文档并退出 Plinth，再从本页下载对应芯片的 DMG，核对 SHA256SUMS 后覆盖安装。如果使用 beta.4 或 beta.5，请在「测试版」通道检查更新。

## 0.1.0-beta.5 · 2026-12-16

### ✨ 新功能

- 字体试排 — 用同一段样文对比本机字体，勾选「样文无缺字」就能筛掉缺字的字体。也可以从「在线字体」下载，或直接导入 TTF、OTF 和 ZIP 字体包。导入的字体仅供 Plinth 使用。
- 写作设置预览 — 把鼠标停在设置项的名称上，就能看到中英文自动空格、标点配对或打字机模式的实际效果。
- 四款新主题 — 试试 Compass、Type、Cloud 和 Study。喜欢某个配色，可以点选色块微调，再存成自己的主题。
- 文档大纲 — 鼠标移到正文左侧就能展开大纲，点击标题跳到对应段落。写长文时，也可以把大纲固定在旁边。

### ⚡ 优化与性能

- 侧栏现在默认使用系统文件图标，还能再收窄一些，给正文多留点空间。Mac 上可以单独调节侧栏的毛玻璃透明度。
- 在包含大量失效链接的长文里，输入更流畅。搜索整个工作区时，也会跳过已忽略的文件夹。
- 无论在源码还是实时排版里，点击正文或按方向键，光标都会立即跟上。

### 🐛 问题修复

- 恢复草稿后，如果原文件已被其他应用改过，保存前会提醒你。即使文件大小和修改时间没变，也能识别冲突。
- 移动笔记或给文件夹改名时，引用式链接和本地版本历史会跟着走。在原位置新建同名笔记，不会再看到旧笔记的历史。
- 清理图片时，Plinth 会检查未保存的笔记。确认清理前，如果图片已被替换或笔记有了新改动，旧的清理结果会失效。
- 有序列表从第 9 项排到第 10 项时，子项和任务会保持原来的层级。
- 编辑表格里的空单元格时，内容会落在正确的列。
- `x^2^` 和 `H~2~O` 这样的写法现在能正确显示为 x² 和 H₂O。
- 编辑 LaTeX 公式后，原来的定界符会保留。Mermaid 流程图里，同一行的多条连线和它们的标签也能正确显示。
- 修复了在 Windows 上用 MSI 安装或升级 Plinth 时可能误卸载 Winc 的问题（[#312](https://github.com/DEEIX-AI/plinth/issues/312)）。

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.1.0-beta.5)

## 0.1.0-beta.4 · 2026-12-14

### ✨ 新功能

- 重设计工作区窗口外壳：加入悬浮编辑卡片、顶部工作区切换下拉菜单、正文左侧可收起页内目录抽屉、窄窗侧栏浮动抽屉与单栏居中统一 `⌘P` 搜索命令面板
- 将 Winc 风格胶囊标签页嵌入编辑卡片内部，优化折叠侧边栏顶栏及右侧悬停显示工具按钮，并对齐紧贴左侧的连体标签页
- 全工作区与侧边栏全面采用 MingCute 图标库，支持智能模式、线性与填充多风格切换
- 新增可视化主题定制与同步 TOML 源码编辑器、悬浮取色器、多层和谐随机配色及更多内置预设；升级本地字体发现与筛选（全部 / 推荐 / 系统 / 衬线 / 等宽）、首行缩进与带一键恢复默认的精确数字排版控件
- 新增双向文本（BiDi）与 RTL 从右到左排版镜像支持，并重设计双模式状态栏（通栏与悬浮胶囊，支持可定制指示芯片与日期格式）（[#294](https://github.com/DEEIX-AI/plinth/issues/294)）
- 统一文件树、表格与标签页的弹簧拖拽动画及高亮放置槽视觉反馈

### ⚡ 优化与性能

- 显著降低 Beta 版本在实时 Markdown 编辑与工作区视图下的物理内存驻留及逐帧扫描开销
- 在 Markdown 实时排版预览中启用滚动像素搬移（scroll blitting）与局部脏区裁剪，消除图片空白闪烁并稳定滚动帧率
- 引入三阶段零悬停 CPUI 交互管线，并将搜索面板、快捷键徽章、筛选胶囊与设置页迁移至可复用统一组件

### 🐛 问题修复

- 修复主题包导入报错本地化问题，并在覆盖已有同名主题包前弹出确认提示
- 修复编辑卡片外阴影角部叠加偏暗、页内目录点击跳转、标题符号保留与 HTML 标题边距，并移除主页标签前置图标
- 修复 Linux 与 Windows 平台下侧栏开关的相对坐标定位，并完善 `wasm32` 目标下的原生辅助函数隔离

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.1.0-beta.4)

## 0.1.0-beta.3 · 2026-12-13

### ✨ 新功能

- 新增隐藏 Markdown 原始语法的无缝写作模式（[#260](https://github.com/DEEIX-AI/plinth/issues/260)）
- 新增从模板新建、页面设置与打印支持，以及智能引号、智能破折号、文本替换、拼写自动纠正和源码模式当前句专注高亮（[#275](https://github.com/DEEIX-AI/plinth/issues/275)）
- 支持测试版用户在切回稳定版通道后直接应用内退回最新正式版（[#283](https://github.com/DEEIX-AI/plinth/issues/283)）

### ⚡ 优化与性能

- 现代化重构渲染引擎，引入并行字形池、局部脏区与滚动像素搬移、HarfRust/Skrifa 文本塑形与 LCD 次像素抗锯齿及矢量渐变基元（[#264](https://github.com/DEEIX-AI/plinth/issues/264), [#265](https://github.com/DEEIX-AI/plinth/issues/265), [#267](https://github.com/DEEIX-AI/plinth/issues/267), [#270](https://github.com/DEEIX-AI/plinth/issues/270)）
- 将测试版滚动更新源迁至专用 `update-channels` 分支，并统一为先全平台打包验证后再打版本标签（[#281](https://github.com/DEEIX-AI/plinth/issues/281)）

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.1.0-beta.3)

## 0.1.0-beta.2 · 2026-12-13

### ✨ 新功能

- 全面重构设置中心为 13 个以写作为核心的设置域与 4 个专属二级子页面（字体与回退链、状态栏自定义、导出预设管理、同步配置），新增分段胶囊控件与实时交互预览（[#246](https://github.com/DEEIX-AI/plinth/issues/246)）
- 重设计整体窗口布局，提供极简沉浸、清透文档、全面工作台三种布局预设，以及紧凑线框侧边栏、底部工作区切换器与文件树原地重命名（[#246](https://github.com/DEEIX-AI/plinth/issues/246)）
- 新增中文写作排版套件（中英文自动空格与两步撤销、中文标点配对与直角引号、全角前缀快捷键、一键整理中英文空格）、实时预览三档专注模式（关 / 当前句 / 当前段）与离线英文拼写检查（[#246](https://github.com/DEEIX-AI/plinth/issues/246)）
- 重设计桌面菜单栏与窗口内主菜单，扩展写作、排版、文档与视图命令，并新增已安装主题快速切换面板、多选合并笔记与悬浮微胶囊状态栏（[#246](https://github.com/DEEIX-AI/plinth/issues/246)）
- 新增侧栏笔记本地置顶与标签页固定功能（切换与关闭时自动保护），并支持通过快捷键 `Cmd+/` / `Ctrl+/` 快速切换源码模式（[#246](https://github.com/DEEIX-AI/plinth/issues/246)）
- 新增 Obsidian Bases（`.base`）可视化配置 YAML 写回与 Markdown 嵌入块支持，并为图片灯箱新增底部缩略图条（[#247](https://github.com/DEEIX-AI/plinth/pull/247)）

### ⚡ 优化与性能

- 优化 Obsidian Bases 嵌入排版、异步读取与查询性能（[#247](https://github.com/DEEIX-AI/plinth/pull/247)）

### 🐛 问题修复

- 修复离线英文拼写检查中否定缩写的识别问题（[#272](https://github.com/DEEIX-AI/plinth/issues/272)）

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.1.0-beta.2)

## 0.0.11 · 2026-12-19

### ✨ 新功能

- 把文件夹拖入窗口任意位置，都能选择并列加入当前工作区，或直接替换打开。从侧栏或访达、资源管理器把笔记拖向编辑区四边，可直接拆出分栏对比阅读。
- 新增内置静态 `.html` 文件预览，以及 `plinth` 命令行中的工作区大纲、检索与属性读写子命令。
- 新增 Linux ARM64 和 Windows ARM64 原生安装包，并将 Linux 运行基线降至 `glibc 2.28`（支持 Ubuntu 20.04、Debian 10、RHEL 8 及更新发行版）。

### ⚡ 优化与性能

- 笔记顶部的 YAML 属性默认折叠收起。右上角「更多」菜单中的正文宽度选项与设置页保持一致，侧栏与首个标签页衔接更利落，常用确认框支持勾选「不再询问」，原生系统文件图标仅在 macOS 上开放以精简其他平台安装包。
- 冷启动与首帧呈现更快，跨笔记引用图片扫描移至后台执行，打开多图工作区不再阻塞界面。

### 🐛 问题修复

- 修复安装包缺少 `plinth-pty` 辅助组件导致内置终端无法启动的问题。
- 修复切换稳定版与测试版更新通道时的跨版本退回引导、跨通道待装包清理及单通道构建开关展示问题。
- 修复中文输入法组字期间按标点快捷键偶发异常、行内代码后接中文标点的避头尾折行、光标处缩放偏移以及窄气泡尖角对齐问题。
- 加固崩溃草稿恢复、导出外部资源路径校验、跨工作区「移动到…」与多目录统一笔记搜索，并修复窄窗浮动侧栏与右键菜单收起时的交互边界。

## 0.0.10 · 2026-12-16

### ✨ 新功能

- 打开工作区，在起始页就能找到最近写过的笔记。窗口也能收得更窄，方便把资料和正文并排放。
- 可以先预览主题自带的配色，再选用喜欢的方案。

### ⚡ 优化与性能

- 窗口切到后台时，云盘上传和下载图标会暂停动画，减少空闲时的处理器占用。
- 同时打开多篇笔记时，输入只需重绘受影响的标签区域。Apple 芯片 Mac 打开文件时的内容校验也更快了。

### 🐛 问题修复

- 清理未使用图片时，会跳过扫描目录以外的附件，避免把其他工作区仍在使用的图片移到废纸篓。
- 修复了点击侧栏文件、展开和折叠文件夹时，选中背景偶尔偏离文件名的问题。

## 0.0.9 · 2026-12-16

### 🐛 问题修复

- 清理未使用图片时，只会列出扫描目录内的图片。如果有笔记无法完整读取，或确认前扫描结果已变化，Plinth 会停止本次清理。
- 切到其他应用时会暂停 iCloud 传输图标的动画。在目录切换途中打开笔记，也不会继续绘制已离开的目录，减少后台 CPU 占用。

## 0.0.8 · 2026-12-12

### ✨ 新功能

- 新增应用内稳定版 / 测试版更新通道切换（设置 › 通用 › 更新），支持按需抢先体验 Beta 版本（[#266](https://github.com/DEEIX-AI/plinth/issues/266)）
- 新增原生 Obsidian Bases（`.base`）数据库视图预览与双向属性编辑（[#256](https://github.com/DEEIX-AI/plinth/issues/256)）
- 新增本地版本历史快照、「视图」菜单窗口置顶切换以及清空最近打开记录命令（[#223](https://github.com/DEEIX-AI/plinth/issues/223)）
- 支持跨窗口拖出与合并标签页，并支持重新打开已关闭的未保存草稿（[#217](https://github.com/DEEIX-AI/plinth/issues/217)）
- 快速打开面板新增标题检索，写作时支持行内格式按 Tab 跳出、下划线式标题大纲识别，并完善文件打开行为设置（[#222](https://github.com/DEEIX-AI/plinth/issues/222)）
- 跨文档复制粘贴时自动修正图片与链接的相对路径，支持将文件拖入正文插入相对路径链接，并新增未引用图片清理功能（[#220](https://github.com/DEEIX-AI/plinth/issues/220), [#221](https://github.com/DEEIX-AI/plinth/issues/221)）
- 已关闭丢弃的未保存草稿自动归档保留 30 天，方便误删找回（[#218](https://github.com/DEEIX-AI/plinth/issues/218)）
- 新增启动行为与默认新建文件夹设置、记住草稿侧边栏状态，统一新建窗口与编码菜单入口，并保留无工作区窗口的会话（[#195](https://github.com/DEEIX-AI/plinth/issues/195), [#213](https://github.com/DEEIX-AI/plinth/issues/213)）
- 支持独立开启或关闭 Markdown 代码块行号（[#203](https://github.com/DEEIX-AI/plinth/issues/203)）
- 新打开的设置窗口相对来源窗口居中显示（[#224](https://github.com/DEEIX-AI/plinth/issues/224)）
- 新增 Word（`.docx`）XML 文档原生阅读与导入支持，并统一资料库文件卡片样式（[#182](https://github.com/DEEIX-AI/plinth/issues/182)）
- 文件树新增目录悬停快捷图标、拖拽排序与卡片拖拽；正文块级拖拽引入弹簧动画、延迟手柄与边缘自动滚动（[#181](https://github.com/DEEIX-AI/plinth/issues/181), [#185](https://github.com/DEEIX-AI/plinth/issues/185), [#202](https://github.com/DEEIX-AI/plinth/issues/202)）

### ⚡ 优化与性能

- 将同步、导入、导出与移入废纸篓操作迁出界面主线程，提升日常编辑流畅度（[#49](https://github.com/DEEIX-AI/plinth/issues/49)）
- 统一 Markdown 正文排版对齐基线与纵向段落节奏间距，阅读层次更清晰（[#184](https://github.com/DEEIX-AI/plinth/issues/184)）
- 精简发布安装包体积，移除未使用的依赖项与暂缓发布的实验模块（[#176](https://github.com/DEEIX-AI/plinth/issues/176), [#178](https://github.com/DEEIX-AI/plinth/issues/178)）

### 🐛 问题修复

- 修复 `plinth-cli` 在子命令前传入 `--workspace` 参数报错，以及大纲命令误解析文档属性头的问题（[#262](https://github.com/DEEIX-AI/plinth/issues/262)）
- 修复 Windows 单实例唤醒通信在异常情况下可能阻塞的问题，改用带超时的异步命名管道通信（[#51](https://github.com/DEEIX-AI/plinth/issues/51)）
- 修复纯文本粘贴转义、HTML 表格粘贴、行内符号配对、剪贴板文件路径解码与尾行换行清理，并补齐多种复制格式（[#196](https://github.com/DEEIX-AI/plinth/issues/196), [#215](https://github.com/DEEIX-AI/plinth/issues/215)）
- 修复外部打开文件误覆盖当前工作区、新建窗口按路径打开文件异常、跨窗口嵌套同一工作区、关闭目录残留草稿备份以及移入废纸篓的边界问题（[#193](https://github.com/DEEIX-AI/plinth/issues/193), [#209](https://github.com/DEEIX-AI/plinth/issues/209), [#210](https://github.com/DEEIX-AI/plinth/issues/210), [#219](https://github.com/DEEIX-AI/plinth/issues/219)）
- 修复仅修改文件名大小写时缓存与双链不同步、外部删除文件缺少重建提示、失效符号链接标签未关闭，以及文件冲突处理中「保留双方」原编码保存、「采用磁盘版本」刷新、「保留本地版本」基准错乱、关闭抢焦与只读恢复问题（[#208](https://github.com/DEEIX-AI/plinth/issues/208), [#211](https://github.com/DEEIX-AI/plinth/issues/211), [#212](https://github.com/DEEIX-AI/plinth/issues/212), [#214](https://github.com/DEEIX-AI/plinth/issues/214)）
- 修复无属性头笔记点击「添加属性」时输入框位置偏移的问题（[#189](https://github.com/DEEIX-AI/plinth/issues/189)）
- 修复编辑带行内格式的列表项时列表前缀消失，以及跨区块编辑时增量解析遗漏前置内容的问题（[#180](https://github.com/DEEIX-AI/plinth/issues/180), [#183](https://github.com/DEEIX-AI/plinth/issues/183)）
- 修复选择字体族时未优先匹配常规（Regular）字重导致正文意外加粗或倾斜的问题（[#201](https://github.com/DEEIX-AI/plinth/issues/201)）

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.8)

## 0.0.7 · 2026-12-09

### ✨ 新功能

- 新增 Tailwind 风格排版档位预设（字体大小、行高、字间距、内容宽度、段落间距），默认跟随主题并支持行内自定义数值；设置窗口界面缩放固定隔离为 100%（[#146](https://github.com/DEEIX-AI/plinth/pull/146)）
- 重设计标签栏为贴边文件夹式连通活动标签，支持 Obsidian 风格空白新建标签（`+`）、活动标签原地切换文件及写作工作区完整分屏（[#138](https://github.com/DEEIX-AI/plinth/pull/138), [#140](https://github.com/DEEIX-AI/plinth/pull/140), [#146](https://github.com/DEEIX-AI/plinth/pull/146)）
- 打开工作区默认以顶栏「主页」标签呈现主页视图，关闭最后一个文档标签时自动回到主页标签（[#156](https://github.com/DEEIX-AI/plinth/issues/156)）
- 直接打开或拖入 Markdown 文件时自动展开侧边栏并切至大纲模式，若文件属于已记录的工作区则自动定位到该工作区（[#64](https://github.com/DEEIX-AI/plinth/issues/64)）
- 在 macOS 上新增原生桌面应用菜单栏（[#81](https://github.com/DEEIX-AI/plinth/pull/81)）
- 文件与文件夹重命名改用模态弹窗，并按工作区持久化侧边栏大纲状态（[#74](https://github.com/DEEIX-AI/plinth/pull/74), [#132](https://github.com/DEEIX-AI/plinth/pull/132)）
- 状态栏直接展示实时 Markdown 字数与字符统计并移除通知历史面板（[#142](https://github.com/DEEIX-AI/plinth/pull/142)）

### ⚡ 优化与性能

- 聚焦默认核心写作界面，将延期至 0.1.0 之后的模块（终端、AI Agent/归因、扩展、外部导入/Pandoc 与同步配置）收拢至 `experimental-modules` 编译开关之后（[#161](https://github.com/DEEIX-AI/plinth/issues/161)）
- 移除遗留的 IDE 跳转定义、查找引用、外部代码格式化/修复模块以及文件树悬停预览卡片（[#144](https://github.com/DEEIX-AI/plinth/pull/144), [#163](https://github.com/DEEIX-AI/plinth/issues/163)）
- 优化文本塑形与字体回退缓存、装饰层渲染以及 Markdown 图片尺寸探测与批处理性能（[#75](https://github.com/DEEIX-AI/plinth/pull/75), [#83](https://github.com/DEEIX-AI/plinth/pull/83), [#88](https://github.com/DEEIX-AI/plinth/pull/88)）
- 大纲标题跳转支持平滑滚动并保留顶部留白，侧边栏底部工作区触发器悬停改为贴边直角（[#150](https://github.com/DEEIX-AI/plinth/issues/150), [#151](https://github.com/DEEIX-AI/plinth/issues/151)）
- 规范 Issue-First 协作流程、分类更新日志格式以及稳定版发布时的官网自动同步流程（[#141](https://github.com/DEEIX-AI/plinth/pull/141), [#148](https://github.com/DEEIX-AI/plinth/issues/148)）

### 🐛 问题修复

- 修复超宽 Markdown 表格列宽撑爆截断问题，并支持表格全宽横向滚动（[#54](https://github.com/DEEIX-AI/plinth/issues/54)）
- 修复 Linux Wayland 下已打开或最小化的设置窗口无法置顶激活恢复的问题（[#137](https://github.com/DEEIX-AI/plinth/issues/137)）
- 移除启动页与无标签主页顶部的多余分割线，并在底部空间不足时将右键菜单向上翻转弹出（[#139](https://github.com/DEEIX-AI/plinth/pull/139), [#153](https://github.com/DEEIX-AI/plinth/issues/153)）
- 修复空白笔记抢占侧栏新建文件及其他非编辑区控件焦点的问题（[#133](https://github.com/DEEIX-AI/plinth/issues/133), [#136](https://github.com/DEEIX-AI/plinth/pull/136)）
- Markdown 预览默认保留单行换行，并修复实时编辑中的选区、光标同步、列表/任务前缀、提示框/引用/标题空行、行内代码围栏、`[TOC]` 刷新、脚注及正文锚点点击问题（[#78](https://github.com/DEEIX-AI/plinth/pull/78), [#94](https://github.com/DEEIX-AI/plinth/pull/94), [#95](https://github.com/DEEIX-AI/plinth/pull/95), [#102](https://github.com/DEEIX-AI/plinth/pull/102), [#111](https://github.com/DEEIX-AI/plinth/pull/111), [#117](https://github.com/DEEIX-AI/plinth/pull/117), [#121](https://github.com/DEEIX-AI/plinth/pull/121), [#126](https://github.com/DEEIX-AI/plinth/pull/126), [#129](https://github.com/DEEIX-AI/plinth/pull/129), [#131](https://github.com/DEEIX-AI/plinth/pull/131), [#145](https://github.com/DEEIX-AI/plinth/pull/145)）
- 修复行内 `data:image/` 渲染、外部图片文件更新刷新、未命名文档链接解析及会话生命周期实时更新（[#87](https://github.com/DEEIX-AI/plinth/pull/87), [#105](https://github.com/DEEIX-AI/plinth/issues/105), [#106](https://github.com/DEEIX-AI/plinth/issues/106), [#107](https://github.com/DEEIX-AI/plinth/issues/107)）
- 修复 Windows 专注模式命中测试、图片查看器上拖拽侧边栏及浮层命令路由问题（[#77](https://github.com/DEEIX-AI/plinth/pull/77), [#84](https://github.com/DEEIX-AI/plinth/pull/84), [#85](https://github.com/DEEIX-AI/plinth/pull/85)）
- 加固自定义主题与 HTML 导出转义边界、导入 SSRF/curl 安全校验以及端到端加密 CSPRNG 随机数生成（[#79](https://github.com/DEEIX-AI/plinth/pull/79), [#82](https://github.com/DEEIX-AI/plinth/pull/82), [#147](https://github.com/DEEIX-AI/plinth/pull/147)）

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.7)

## 0.0.6 · 2026-12-08

### ✨ 新功能

- Markdown 表格默认按全宽排版并支持拖拽调整列宽（[#38](https://github.com/DEEIX-AI/plinth/pull/38)）
- 实时 Markdown 写作新增可点击且不标脏原文的文末虚拟空行，并在专注模式下淡化空行（[#71](https://github.com/DEEIX-AI/plinth/pull/71)）
- 在 Markdown 解析中支持 LaTeX 定界符（`\(...\)`、`\[...\]`）与表格公式保护（[#59](https://github.com/DEEIX-AI/plinth/pull/59)）
- 新增侧栏文件悬停预览卡片（正文摘要、修改时间与字数），重设计写作状态栏并新增顶栏常驻设置按钮（[#68](https://github.com/DEEIX-AI/plinth/pull/68), [#70](https://github.com/DEEIX-AI/plinth/pull/70), [#71](https://github.com/DEEIX-AI/plinth/pull/71)）
- 默认开启自动保存与持久标签页，在当前活跃目录内新建笔记，拖入图片自动归档至工作区附件目录，并支持自定义主题字间距
- 新增最近项目、全部保存/重载，以及将带未保存修改与撤销历史的标签页移入新窗口的工作流命令（[#53](https://github.com/DEEIX-AI/plinth/pull/53)）
- 新增 Windows Scoop 安装支持与清单文件（[#28](https://github.com/DEEIX-AI/plinth/issues/28)）
- Windows 安装包默认关联 `.md` 与 `.markdown` 文件并注册文档图标（[#31](https://github.com/DEEIX-AI/plinth/issues/31)）
- 新增 L0 扩展系统（`plinth-ext`）与独立的 `plinth-richtext` 宿主示例（[#60](https://github.com/DEEIX-AI/plinth/pull/60)）

### ⚡ 优化与性能

- 优化 CJK 与网格文本的滚动绘制路径，提升滚动性能（[#12](https://github.com/DEEIX-AI/plinth/issues/12)）
- 取消侧栏文件树横向滚动以固定宽度显示，并更新专注模式图标（[#71](https://github.com/DEEIX-AI/plinth/pull/71)）
- 右侧停靠终端在窗口较窄时自动回退至底部显示（[#70](https://github.com/DEEIX-AI/plinth/pull/70)）
- 拆分独立的 `plinth-markdown` crate，解耦 Markdown 与排版层的依赖（[#57](https://github.com/DEEIX-AI/plinth/pull/57), [#58](https://github.com/DEEIX-AI/plinth/pull/58)）

### 🐛 问题修复

- 修复 Linux Wayland 窗口圆角与外边框绘制协调问题（[#62](https://github.com/DEEIX-AI/plinth/issues/62)）
- 从外观设置中移除无效的状态栏开关（[#63](https://github.com/DEEIX-AI/plinth/issues/63)）
- 修复实时 Markdown 输入法组字与越界滚动导致的排版抖动（[#70](https://github.com/DEEIX-AI/plinth/pull/70)）
- 保留 Markdown 列表中的空行并修复列表空行删除行为（[#38](https://github.com/DEEIX-AI/plinth/pull/38)）
- 在 `plinth-cli` 中保留 CRLF/LF 行尾、UTF-8 BOM 与只读文件权限校验（[#6](https://github.com/DEEIX-AI/plinth/issues/6), [#17](https://github.com/DEEIX-AI/plinth/issues/17)）
- 加固 `plinth-cli` 工作区边界校验，防御相对软链接绕过、Unix 反斜杠文件名以及非常规文件/命名管道阻塞（[#18](https://github.com/DEEIX-AI/plinth/issues/18), [#19](https://github.com/DEEIX-AI/plinth/issues/19), [#20](https://github.com/DEEIX-AI/plinth/issues/20)）
- 修复 `plinth-cli` 大纲行内代码围栏、参数解析与文件锁超时问题（[#45](https://github.com/DEEIX-AI/plinth/pull/45)）
- 加固 ZIP、EPUB、PDF、SVG、图表与代码围栏预览解析器的边界与安全性（[#39](https://github.com/DEEIX-AI/plinth/pull/39)）
- 加固 ConPTY 缓冲写入、OSC 转义校验与 `SIGCHLD` 信号处理（[#44](https://github.com/DEEIX-AI/plinth/pull/44)）
- 加固同步与工作区路径校验、光标/路径安全性及后端 VFS 处理（[#40](https://github.com/DEEIX-AI/plinth/pull/40)）
- 修复备份退出丢失、Windows 终端注入、Pandoc 死锁及文档预览崩溃问题（[#46](https://github.com/DEEIX-AI/plinth/pull/46)）
- 后台保存大型 GB18030 文件时保留外部修改，并修复批量保存锁与正则替换边界问题（[#53](https://github.com/DEEIX-AI/plinth/pull/53)）

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.6)

## 0.0.5 · 2026-12-06

### ✨ 新功能

- 通过左侧手柄选择、拖拽重排并转换 Markdown 块，移动时保留原文行尾和未触及的代码块
- 属性面板支持嵌套列表与对象，并可通过 YAML 代码块导入和导出字段
- 表格支持行列手柄操作，正文支持双链与斜杠补全、实时公式预览与图片灯箱查看
- 在「文件与同步」中管理云盘文件夹（索引时跳过仅在线文件、自动合并互不重叠的修改），支持 Git、GitHub、S3 兼容存储或 WebDAV 作为可选同步后端
- 通过桌面端或 CLI 导入 Notion、飞书导出包、Word 文档与 Markdown；支持导出 PDF、HTML、图片或 Markdown 包并保存常用导出预设

### ⚡ 优化与性能

- 加快长列表实时预览的响应与渲染速度
- 改善编辑器与预览中多语言字形排版和双向文字显示

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.5)

## 0.0.4 · 2026-12-05

### ✨ 新功能

- 重设计主题设置：可分别选择浅色与深色主题，随机生成并预览主题后保存为自定义主题，并内置三浅三深共六套主题

### ⚡ 优化与性能

- 首页文件夹卡片过长标题改为末尾省略，保留开头名称（[#7](https://github.com/DEEIX-AI/plinth/issues/7)）
- 改善「快速打开」次要文本对比度（[#8](https://github.com/DEEIX-AI/plinth/issues/8)）以及 `Plinth Day` 主题链接对比度（[#10](https://github.com/DEEIX-AI/plinth/issues/10)）
- 更新应用图标与官网域名

### 🐛 问题修复

- 分离 Mermaid 流程图中的双向箭头并对齐回边节点（[#9](https://github.com/DEEIX-AI/plinth/issues/9)）
- 恢复 macOS IDEA 键位方案下用 `Command-P` 打开快速打开面板（[#11](https://github.com/DEEIX-AI/plinth/issues/11)）
- 将行编辑命令限制在 Markdown 代码围栏内，不跨越围栏边界（[#13](https://github.com/DEEIX-AI/plinth/issues/13)）
- 保留 `$5–$10` 等货币金额中的美元符号，不再误解析为行内公式（[#14](https://github.com/DEEIX-AI/plinth/issues/14)）
- 向 Markdown 表格单元格粘贴多行纯文本时保留在同一单元格内（[#15](https://github.com/DEEIX-AI/plinth/issues/15)）
- 优化任务列表逐级退出缩进（子项保留在原父项下）、空行及引用内空行的光标与输入法跟随，以及聚焦单元格时按字面显示标题和任务标记（[#21](https://github.com/DEEIX-AI/plinth/pull/21)）
- 为 macOS 红绿灯窗口按钮与侧栏切换按钮之间增加外边距

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.4)

## 0.0.3 · 2026-12-04

### ✨ 新功能

- 在正文中直接编辑 Markdown 表格，支持增删行列、按列排序、复制或清空选中单元格区域，以及大表格键盘导航按需读取行
- 支持通过代码块语言徽章或输入起始围栏选择代码语言（[#4](https://github.com/DEEIX-AI/plinth/pull/4)）
- 新增 macOS 原生菜单栏（显示当前生效快捷键）、重新组织桌面设置，并支持调整 Markdown 字间距
- 桌面端与 CLI 保存共用工作区写入锁，且归属记录保存失败时 CLI 会报告正文最新修订号
- 官网更新「声音与声学工作台」示例（英文版位于 `/`，简体中文版位于 `/zh`），支持按屏幕像素密度渲染

### ⚡ 优化与性能

- 笔记卡片和搜索预览显示表头与列对齐，更快恢复最近访问的目录，并保持附件预览加载时的文件名稳定
- 优化启动主页布局、图标与标题分隔线
- 将「连接 Agent」移至实验性功能，并移除 Telegram 连接器（[#1](https://github.com/DEEIX-AI/plinth/pull/1)）

### 🐛 问题修复

- 允许为单独打开的 Markdown 文件展示大纲视图（[#5](https://github.com/DEEIX-AI/plinth/pull/5)）
- 修复 Markdown 表格列内图片的缩放显示（[#3](https://github.com/DEEIX-AI/plinth/pull/3)）
- 搜索索引更新期间保留新近编辑的笔记，避免从搜索结果中漏掉

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.3)

## 0.0.2 · 2026-12-03

### ✨ 新功能

- 扩展 Markdown 实时排版输入规则，并支持含引用链接文档的局部增量解析
- 新增 7 种 Mermaid 图表原生渲染及 Markdown 代码块完整语法高亮
- 新增 `.plinth/` 工作区规范、字级 AI 内容归属界面与 Agent 设置，并在 macOS 应用及 DMG 包中内置 `plinth-cli`
- 新增性能 HUD、macOS 默认 `.md` 文件关联、侧栏工作区底栏、扁平视图/大纲切换以及工作区菜单中的「设置」入口
- 新增 `plinth-web` WebAssembly 实时画布展示

### ⚡ 优化与性能

- 新增 macOS `CALayer` 硬件光标叠加层以提升光标渲染流畅度
- 移除旧版 Git 界面、SSH/WSL、Vim 与十六进制编辑模块，进一步聚焦本地优先的 Markdown 写作体验

### 🐛 问题修复

- 修复实时 Markdown 编辑中空行方向键跳转与列表插入连行问题
- 修复 macOS 硬件光标 Y 轴翻转以及 `wasm32` 线程/VFS 兼容性问题

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.2)

## 0.0.1 · 2026-12-02

Plinth 首个公开版本面向 macOS、Linux 和 Windows，提供本地优先的 Markdown 写作工作区。

### ✨ 新功能

- 打开现有目录并在笔记库中浏览文件，笔记以普通 Markdown 文件形式保存在原处
- 支持实时排版、YAML 属性、双链、公式与图表写作
- 支持搜索笔记标题与正文，并在工作区内预览参考文件

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.1)
