## 0.1.0-beta.1 · 2026-12-12

### ✨ 新功能

- 重构设置为 13 个以写作为核心的设置域与 4 个专属二级子页面（字体与回退链、状态栏微调、导出预设管理、同步通道配置），配备分段胶囊控件、内联交互演示动画及丰富的 Markdown/中文/文件/图像/导出偏好（[#246](https://github.com/DEEIX-AI/plinth/issues/246)）
- 重设计桌面菜单栏与窗口内主菜单，集成 45+ 项写作、排版、文档与视图命令，并新增已安装主题快速切换面板与 Bear 风格文档统计浮层（[#246](https://github.com/DEEIX-AI/plinth/issues/246)）
- 重构整体窗口布局，提供极简/文档/工作台三种布局预设、Obsidian 风格极简线框侧边栏、目录悬停快捷操作、行内重命名、多选合并笔记及可定制状态栏指标（[#246](https://github.com/DEEIX-AI/plinth/issues/246)）
- 文件树与平铺列表支持本地笔记置顶，标签栏支持固定标签页并在切换与关闭时自动保护，状态持久化至本机 `state.json`（[#246](https://github.com/DEEIX-AI/plinth/issues/246)）

### ⚡ 优化与性能

- 优化 Obsidian Bases 嵌入排版、异步 I/O 与查询计算性能，并补充明暗双模式下的表面层及控件对比度色彩校验基准（[#247](https://github.com/DEEIX-AI/plinth/pull/247)）

[下载与安装说明](https://github.com/DEEIX-AI/plinth/releases/tag/v0.1.0-beta.1)

## 0.0.8 · 2026-12-12

### ✨ 新功能

- 新增应用内稳定版 / 测试版更新通道切换（`update.channel`），并在 macOS、Windows 与 Linux 发布包中嵌入双通道更新源（[#266](https://github.com/DEEIX-AI/plinth/issues/266)）
- 新增原生 Obsidian Bases（`.base`）数据库视图预览与编辑能力（[#256](https://github.com/DEEIX-AI/plinth/issues/256)）
- 新增本地版本历史快照、「视图」菜单窗口置顶切换以及清空最近打开记录命令（[#223](https://github.com/DEEIX-AI/plinth/issues/223)）
- 支持跨窗口拆离与合并标签页，并支持重新打开已关闭的草稿文档（[#217](https://github.com/DEEIX-AI/plinth/issues/217)）
- 快速打开面板支持标题检索、支持行内 Tab 跳出与 Setext 标题大纲识别，并完善文件打开行为设置（[#222](https://github.com/DEEIX-AI/plinth/issues/222)）
- 跨文档复制粘贴时自动重算相对路径，支持将文件拖入正文插为相对路径链接，并新增未使用图片清理（[#220](https://github.com/DEEIX-AI/plinth/issues/220), [#221](https://github.com/DEEIX-AI/plinth/issues/221)）
- 已丢弃的未保存草稿自动归档保留 30 天以便误删找回（[#218](https://github.com/DEEIX-AI/plinth/issues/218)）
- 新增启动行为选项、默认新建文件夹与草稿侧边栏记忆，统一新建窗口与编码菜单入口，并持久化无文件夹窗口会话（[#195](https://github.com/DEEIX-AI/plinth/issues/195), [#213](https://github.com/DEEIX-AI/plinth/issues/213)）
- 支持独立的 Markdown 代码块行号开关，新打开的设置窗口相对来源窗口居中显示（[#203](https://github.com/DEEIX-AI/plinth/issues/203), [#224](https://github.com/DEEIX-AI/plinth/issues/224)）
- 新增原生 DocxXML 阅读与导入能力，并统一资料库文件卡片样式（[#182](https://github.com/DEEIX-AI/plinth/issues/182)）
- 文件树支持目录悬停操作图标、拖拽重排与卡片拖拽，正文块级拖拽引入弹簧动画、延迟手柄与边缘自动滚动（[#181](https://github.com/DEEIX-AI/plinth/issues/181), [#185](https://github.com/DEEIX-AI/plinth/issues/185), [#202](https://github.com/DEEIX-AI/plinth/issues/202)）

### ⚡ 优化与性能

- 将同步、导入、导出与移入废纸篓操作迁出 UI 主线程，提升日常编辑流畅度（[#49](https://github.com/DEEIX-AI/plinth/issues/49)）
- 将 Markdown 排版边距对齐至三条纵向参考线并统一纵向节奏间距（[#184](https://github.com/DEEIX-AI/plinth/issues/184)）
- 精简发布安装包体积、移除未使用的依赖项，并将暂缓的实验性二进制与 `plinth-ext` 移出默认构建（[#176](https://github.com/DEEIX-AI/plinth/issues/176), [#178](https://github.com/DEEIX-AI/plinth/issues/178)）

### 🐛 问题修复

- 修复 `plinth-cli` 在 `theme` / `import` 子命令前传 `--workspace` 报错及 `outline` 误解析 YAML/TOML 属性头的问题（[#262](https://github.com/DEEIX-AI/plinth/issues/262)）
- Windows 单实例 IPC 改用带超时的重叠命名管道 I/O（[#51](https://github.com/DEEIX-AI/plinth/issues/51)）
- 纯文本粘贴自动转义、支持粘贴 HTML 表格、补全行内符号配对、去除剪贴板文件尾行换行与 URI 解码，并补齐多种复制格式（[#196](https://github.com/DEEIX-AI/plinth/issues/196), [#215](https://github.com/DEEIX-AI/plinth/issues/215)）
- 修复外部打开覆盖当前工作区、新建窗口按路径打开文件、跨窗口嵌套同一工作区、关闭目录残留备份及回收站标志位错误（[#193](https://github.com/DEEIX-AI/plinth/issues/193), [#209](https://github.com/DEEIX-AI/plinth/issues/209), [#210](https://github.com/DEEIX-AI/plinth/issues/210), [#219](https://github.com/DEEIX-AI/plinth/issues/219)）
- 大小写改名同步保留缓存/归属/双链路径、外部删除时提示重建确认、关闭失效符号链接标签、按原编码流式保存双留冲突副本，并修复冲突关闭抢焦、TakeDisk 刷新、KeepMine 基准与只读恢复问题（[#208](https://github.com/DEEIX-AI/plinth/issues/208), [#211](https://github.com/DEEIX-AI/plinth/issues/211), [#212](https://github.com/DEEIX-AI/plinth/issues/212), [#214](https://github.com/DEEIX-AI/plinth/issues/214)）
- 修复无属性头时「添加属性」输入框位置偏移、聚焦行内格式列表项保留列表前缀、跨编辑区增量解析遗漏前置块与字体族优先匹配常规字重的问题（[#180](https://github.com/DEEIX-AI/plinth/issues/180), [#183](https://github.com/DEEIX-AI/plinth/issues/183), [#189](https://github.com/DEEIX-AI/plinth/issues/189), [#201](https://github.com/DEEIX-AI/plinth/issues/201)）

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
