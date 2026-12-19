# Plinth 主题清单 v1

Plinth 用 `theme.toml` 声明窗口配色、Markdown 排版和字体。桌面程序与 `cargo xtask` 共用
`plinth-theme` 的清单解析和对比度校验。网页版本使用同一组内置主题。

## 内置主题

Plinth 提供 Default 和「文人书房」系列的四个主题。五个主题都支持浅色和深色外观。用户安装的主题和扩展提供的主题另计。

| 主题名 | 中文搜索别名 | 配置 ID | 主要特征 |
| --- | --- | --- | --- |
| Default | 默认 | `plinth.default` | 沿用 Plinth 原有的文件树、编辑卡片和文稿排版 |
| [Compass](../../crates/plinth-theme/themes/github.toml) | 尺规 | `plinth.github` | 一二级标题下划线、网格与隔行底色 |
| [Type](../../crates/plinth-theme/themes/newsprint.toml) | 活字 | `plinth.newsprint` | 窄栏、暖纸色、衬线字体 |
| [Cloud](../../crates/plinth-theme/themes/pastel.toml) | 云笺 | `plinth.pastel` | 四组渐变背景，编辑区内收 |
| [Study](../../crates/plinth-theme/themes/ignorance.toml) | 书斋 | `plinth.ignorance` | 八组配色、内收文件侧栏、双圆点列表和紧凑阅读节奏 |

外观设置、主题工作室、快速选择器与命令行 `cargo xtask theme list` 统一显示英文主题名。快速选择器还支持按中文别名或配置 ID 搜索。配置 ID 沿用旧值，已有的主题选择、配色和阅读节奏无需迁移。

所有主题的工作区侧栏都在新建菜单左侧显示放大镜。点击可打开统一搜索面板，悬停可查看快捷键。侧栏变窄时，工作区名称会缩短，两个按钮仍在同一行。

工作区文件树跟随主题。设置窗口的分类栏、搜索框、图标和选中态只跟随浅色或深色外观。右侧的主题色样与控件仍可反映当前配色。

## 安装与加载

在外观设置中打开主题目录，将一个主题包放到 `themes/<id>/`。主题目录跟随 Plinth 的配置位置。

| 平台 | 目录 |
| --- | --- |
| macOS | `~/Library/Application Support/plinth/themes/` |
| Windows | `%APPDATA%\plinth\themes\` |
| Windows 便携版 | `<exe_dir>\data\themes\` |
| Linux | `$XDG_CONFIG_HOME/plinth/themes/`，默认 `~/.config/plinth/themes/` |

包内必需文件为 `theme.toml`。字体通常放在 `fonts/`，预览图为可选的 `cover.webp`，
建议 5:4。ID 由小写字母、数字、连字符和点组成，每段以字母或数字开头，至少两段，
总长不超过 64 字符，并与目录名完全一致。`plinth.*` 保留给内置主题和随仓发布的
`plinth.han`、`plinth.ash`。旧配置指向已移除的内置主题时，该明暗模式回退到默认。用户安装的主题包和另一明暗模式的选择均保留。

固定为浅色或深色时，只能打开对应的主题选择器。在「自动」模式下，可以分别指定浅色主题和深色主题。
手动选择自适应主题时，在两栏里选择同一名称即可让这款主题随系统切换明暗。

从外观设置可以安装随应用提供的示例，或选择已解包的主题清单进行安装。导入同 ID 主题包时，界面会询问是否替换现有包；取消则保留原包，确认后会先校验新包再原子替换。更新文件后，桌面应用重新检查目录。已加载的主题在清单编辑出错时继续使用最近一次有效版本，
并在状态栏提示。安装目录中缺少所选主题时使用当前外观的默认内置主题。

## 清单字段

[JSON Schema](../schemas/theme-v1.schema.json) 定义字段、枚举和数值范围。
[Han](../../examples/themes/plinth.han/theme.toml) 展示中文单模式排版，
[Ash](../../examples/themes/plinth.ash/theme.toml) 展示共享排版和明暗颜色覆盖。

- 顶层必填 `schema_version = 1`、`id`、`name`、SemVer `version` 和
  `color_scheme`。`author`、`description` 可选。
- `light` 和 `dark` 在顶层使用 `[palette]`，`auto` 使用 `[light.palette]`
  与 `[dark.palette]`。每个配色表必填 `frame`、`card`、`text`、
  `text_muted`、`accent`，其他基础色由主题引擎推导。
- `[chrome]` 配置顶栏（`top_bar_bg`）、侧栏（`sidebar_bg`）、编辑区（`editor_bg`）、
  状态栏（`status_bar_bg`）、设置卡片与控件（`group_bg`、`group_border`、`separator`、
  `control_bg`、`control_border`）、标签、悬停/选中状态、开关轨道以及光标/滚动条等细粒度窗口颜色，
  `[syntax]` 覆盖语法配色。`ansi` 是顶层或变体内的 16 色数组，顺序为黑、红、绿、黄、蓝、品红、青、白，
  再按同样顺序给出亮色。
- 颜色支持 `#RRGGBB`、`#RRGGBBAA` 和 `rgba(r, g, b, a)`。
  界面、语法和元素颜色也可引用同一变体中的 `$frame`、`$card`、`$popup`、
  `$text`、`$text_muted`、`$text_dim`、`$accent`、`$accent_fill`、`$border`。
- `[typography]` 设置界面、正文、标题、等宽和强调字体候选，以及字号、行高、字间距
  （`letter_spacing`，单位 em）、段距和最大正文宽度。除 `ui_font` / `body_font` / `heading_font` /
  `mono_font` 外，也可分别声明 `*_latin_font` 与 `*_cjk_font` 显式拆分西文和中日韩文字族；
  字族可以写成一个字符串或按优先级排列的数组。外部主题的默认字号、行高、段距和内容宽度
  分别为 16、1.5、0.5 em 和 720 逻辑像素。
- `[elements]` 配置标题、引用、行内代码、代码块、表格、列表、分割线、链接、加粗、强调、
  高亮和提示块。`[elements.headings]` 提供各级标题的共同参数（含 `align = "left" | "center"`），
  `[elements.h1]` 至 `[elements.h6]` 可覆盖 `scale`、`weight`、`line_height`、`align`、`uppercase`（仅改变 ASCII 字母的显示，保留原文和锚点）、
  `rule = "none" | "below" | "double" | "left_bar"` 等。`[elements.table]` 支持
  `style = "grid" | "horizontal" | "striped" | "grid_striped"`、`header_color`、
  `stripe_bg`；`[elements.list]` 支持 `bullet = "disc" | "dash" | "square" | "twin"`、`color`、
  `indent`、`gap`；`[elements.inline_code]` 支持 `scale`；`[elements.blockquote]` 支持
  `radius`。明暗变体的 `elements` 只接受颜色字段。
- 每个 `[[fonts]]` 声明 `family` 和 `src`，可另外声明 `weight`、`style`、
  `license`。`src` 是包内 `.ttf`、`.otf` 或 `.ttc`，同名字族的随包字体优先，
  缺字时继续尝试后续候选和系统字体。`em.style = "font"` 使用强调字族，缺字时回退斜体。

引擎默认值依次被主题和用户的显式设置覆盖。Markdown 的「自定义字号」开关决定用户自定义
字号是否启用。配置中只写了字号时视为启用，显式关闭时恢复主题字号。已有的正文宽度模式
也会覆盖主题宽度。

## 工作区、配色与阅读节奏

在「设置 → 外观」为浅色和深色分别选择主题。「主题配色」只显示当前生效主题的色样。以 [Cloud](../../crates/plinth-theme/themes/pastel.toml) 为例，点色样可切换薰衣草、薄荷、晴空和玫瑰。左侧显示当前配色，指向色样可查看名称。窗口较窄时色样自动换行。用键盘选中配色行后，左右键切换预设，回车打开自定义色盘。

点色样末尾的彩色加号，直接进入工作室的「色彩系统」。即使主题只提供一种配色，也可以基于它创建副本。自适应主题沿用当前配色的浅色和深色两套颜色，保留窗口布局。有渐变背景的主题可以分别调整起点、中点、终点及已有的光晕。「保存主题」将副本加入主题列表，原包不变。放弃未保存的编辑可返回之前的主题。

强调色在「色彩系统」中编辑。旧配置中的全局覆盖仍然生效，此时色样旁会出现「恢复主题强调色」按钮。点击可清除全局覆盖，恢复各主题自己的强调色。

### 调整窗口和文档

`[layout]` 的长度均用逻辑像素，同一主题的明暗变体共用。所有字段可省略，缺省时沿用应用布局。写作工作区采用单栏且展开侧栏时能看到完整卡片。收起侧栏后卡片贴边。独立文档、分栏和过窄的窗口使用宿主布局。

| 字段 | 可用值 | Cloud 的设置 |
| --- | --- | --- |
| `surface_inset`、`surface_radius`、`surface_gap` | 各 0–32 | 编辑卡片距窗口边缘 8，圆角 8，距侧栏 8 |
| `tabs_inside` | 布尔值 | 标签置于卡片内，用户指定的标签样式优先 |
| `sidebar_inset`、`sidebar_radius` | 各 0–32 | Cloud 的侧栏融入背景。Study 的固定文件侧栏内收 8，圆角 14 |
| `tree_icons` | 布尔值 | 工作区的文件和文件夹显示图标 |
| `tree_radius` | 0–20 | 选中行圆角 10，0 表示直角 |
| `tree_selection_inset` | 0–32 | 当前文档选中条左右各留 8，0 表示铺满行宽 |
| `tree_selection_shadow` | 布尔值 | 当前文档选中条显示阴影 |
| `tree_row_height` | 24–48 | 写作文件树行高 34，紧凑密度优先 |
| `page_padding` | 0–100 | 文稿单侧内边距 48，最大为当前宽度的 12% |

`[elements.table]` 的 `frame = true` 给横线表格加外框。上下内边距 `padding_y` 为 0–2 em，默认 0.5，按表格字号计算。`[elements.link]` 的 `external_icon = false` 去掉外链图标并释放占用的行宽，链接仍可点击。

### 按钮和标签的交互色

主题作者只需给出基色。切换主题、明暗外观、配色或用户强调色时，Plinth 会重新计算每个状态的背景与前景。鼠标经过时，组件直接读取这对颜色。未提供下列字段的旧主题同样生效。

- **主按钮**以实际的 `accent_fill` 为 OKLCH 相对色阶的 500 档。一般情况下，浅字配深底时，悬停取 550，按下取 600。深字配浅底时取 450 和 400。接近黑白端点时反向调整，超出 sRGB 色域时收缩彩度。这里的刻度表示明度变化幅度，透明度由颜色末尾的两位十六进制数控制。
- **中性按钮、图标按钮、标签和侧栏**先在各自的底板上合成悬停层。若悬停前后背景的对比度低于 1.08∶1，引擎尝试用正文和强调色调出更容易分辨的涂层。这是区分状态的经验值。标签里的关闭按钮还会考虑标签本身已经高亮。
- **状态优先级**为禁用、按下、悬停、常态。选中项保留选中底色。设置窗口的导航侧栏使用默认主题对应明暗外观的中性色。
- **文字可读性**按合成后的颜色和 8 位取整结果检查。可用控件的文字目标为 4.5∶1。必要时调整前景色，禁用态保留弱化效果。系统毛玻璃或渐变上的对比度以主题底色为参考，实际像素随背景变化。

需要保留特殊风格时，可在对应变体的 `chrome` 内覆盖以下字段。想让主按钮始终随用户强调色变化时，省略 `primary_hover` 和 `primary_pressed`。

| 可选字段 | 用途 |
| --- | --- |
| `text_on_accent` | 强调色实底上的首选字色，仍需通过基础配色校验 |
| `primary_hover`、`primary_pressed` | 分别覆盖主按钮悬停和按下的填色 |
| `hover`、`hover_text` | 通用悬停涂层和首选字色 |
| `tab_hover` | 标签悬停涂层，优先于 `hover` |
| `sidebar_hover` | 工作区侧栏行、搜索入口的悬停涂层，优先于 `hover` |

例如，下面的浅色主题只定制标签和侧栏的悬停层，保留主按钮自动推导。

```toml
[light.chrome]
tab_hover = "#316BC51C"
sidebar_hover = "#316BC525"
```

[配色计算](../../crates/plinth-theme/src/interaction.rs)和[主题校验](../../crates/plinth-theme/src/validate.rs)共用一套状态。在诊断报告中可查看 `button.primary.hover`、`tab.hover`、`tab.action.hover`、`sidebar.search.hover` 等组合。备选配色带有 `colorways.<id>.` 前缀。

### 单独设置文件树

文件树可以单独指定当前文档的底色 `tree_selected_bg` 和文字颜色 `tree_selected_text`。工作区优先采用显式指定的 `sidebar_bg`，未指定时使用写作窗口的底色。设置分类栏的配色独立，编辑卡片的 `surface_inset` 只决定卡片位置。

例如，下面的自适应主题使用直角选中条，两侧各留 8 个逻辑像素。只改 `tree_selection_inset` 就能改变行宽，切换渐变背景也不会给选中条增加阴影。

```toml
[layout]
tree_radius = 0
tree_selection_inset = 8
tree_selection_shadow = false

[light.chrome]
tree_selected_bg = "#263c57"
tree_selected_text = "#ffffff"

[dark.chrome]
tree_selected_bg = "#344965"
tree_selected_text = "#f2f6fb"
```

新清单未覆盖这些样式时，选中条默认圆角 5、左右各留 8、无阴影，底色由强调色和侧栏底色生成。仅指定 `tree_radius` 且省略上述两个布局字段与 `tree_selected_bg` 时沿用早期 v1 行为。此时选中条采用 `chrome.selected`，直角铺满行宽，有渐变时带阴影。

### 组件样式与布局的代码入口

| 需要调整的部分 | 决定样式或位置的代码 | 共用该结果的位置 |
| --- | --- | --- |
| 按钮、标签与侧栏行 | [ControlColors 和 SidebarColors](../../crates/plinth-theme/src/interaction.rs) | CPUI 组件、直接绘制、命令行对比度报告 |
| 编辑卡片与文件选中条 | [WritingSurface 与 TreeSelectionStyle](../../crates/plinth-app/src/theme/workspace.rs) | 编辑卡片展开、选中行绘制与拖动归位 |
| 文件树各列 | [TreeColumns](../../crates/plinth-app/src/layout/workspace/sidebar.rs) | 文件名、箭头点击区、图标、重命名、拖动预览与长名称浮层 |
| 正文宽度和留白 | [ReadingColumn](../../crates/plinth-app/src/layout/workspace.rs) | 正文排版、滚动复用和大纲停靠 |
| 侧栏搜索按钮 | [Navigation::place_header](../../crates/plinth-app/src/app/workspace/notebook.rs) | 切换工作区、搜索、新建按钮和下方分组 |
| 设置分类栏 | [SettingsNavStyle](../../crates/plinth-app/src/view/settings.rs) | 背景、图标、选中与悬停、搜索输入、徽标 |
| 配色选择器 | [ColorwayStrip 与 ColorwayParts](../../crates/plinth-app/src/layout/settings/themes.rs) | 色样换行、选中状态、自定义色盘入口和鼠标命中 |

### 定义渐变和联动颜色

下例摘取 Cloud 的浅色基础配色字段。主题的其余基础色仍按上文填写。

```toml
[light.palette.backdrop]
stops = ["#f1deed", "#f9e5e3", "#ffecd4"]
angle = 155
middle = 0.58
glow = "#e7dff4"
reach = 0.65

[light.palette.inks]
heading = "#34323b"
bar = "#d6bfe2"

[elements.headings]
color = "$ink.heading"

[elements.blockquote]
bar_color = "$ink.bar"
```

- `backdrop` 在侧栏与编辑卡片外沿共享窗口坐标。必填 `stops` 提供三个不透明颜色。`angle` 从正上方顺时针计 0–360°，默认 180°。`middle` 为 0.01–0.99，默认 0.5。可选 `glow` 从左上向外渐隐，`reach` 为 0.01–1，默认 1。开启系统毛玻璃后实际颜色会受背后窗口影响。
- 每套 `palette.inks` 最多定义 64 个颜色字面量，键由 1–32 个小写英文字母、数字或下划线组成。`chrome`、`syntax` 和文档元素可通过 `$ink.键名` 引用它们。每个使用该规则的明暗变体和配色都要定义对应键。
- 每个 `[[colorways]]` 都提供完整色表。自适应包使用 `[colorways.light]` 和 `[colorways.dark]`，单模式只写相应一侧。变体的背景与命名色写在 `[colorways.light.backdrop]`、`[colorways.light.inks]` 等表内。引用的语义色会重新求值，固定颜色保持不变。加载时校验全部配色。
- 顶层 `default_colorway_name` 和 `default_colorway_name_zh` 可为基础色表命名。Cloud 的默认配色为薰衣草，三个备选 ID 分别为 `mint`、`sky` 和 `rose`。

### 添加可选的阅读节奏

可在主题清单末尾追加一组排版值。下例允许用户将正文切为紧凑排版。

```toml
[[rhythms]]
id = "compact"
name = "Compact"
name_zh = "紧凑"
line_height = 1.5
paragraph_gap = 0.52
content_width = 792
```

- 每组最多 8 个备选项。组内 `id` 唯一，长度为 1–32 个字符，仅用小写英文字母、数字和连字符，以字母或数字开头。`name` 必填，`name_zh` 可选，均为非空名称，最多 48 个字符。
- 行高范围为 1.1–2.4，段距为 0.3–2.5 em。最大栏宽可选，范围为 480–1600 逻辑像素。全局显式设置逐项优先，恢复自动即可继续跟随主题。
- 配置文件的 `themeColorways` 和 `themeRhythms` 分别按主题 ID 记忆选择。例如 `"themeColorways": {"plinth.pastel": "rose"}`。同一主题明暗模式共用选项，找不到旧 ID 时仅对应组恢复默认。
- 工作室可保留随机主题的明暗变体、窗口布局、渐变和交互颜色。含命名色、备选配色或阅读节奏选项的主题仍按当前外观创建副本。如需保留这些选项，用「导入主题包」加载原清单。

## 随机主题

外观页的「随机主题」和主题工作室的整套随机共用生成器。可以先切到另一种外观检查同一份草稿。「还原」撤销预览。「保存」会安装一个 `color_scheme = "auto"` 的自定义主题包，同时将浅色和深色两栏设为这个主题，保留用户选择的自动、浅色或深色模式。用户明确指定的全局强调色在预览期间暂停，保存后恢复生效。

同一套主题共享字族、行距、内容宽度、标题层级与工作区布局。浅色和深色分别计算纸面、文字、选区、强调色、代码与提示色。交互色默认根据控件实际底板推导，工作室「界面」页可按当前明暗模式覆盖主按钮文字、悬停与按下底色、悬停文字、标签悬停及侧栏悬停。清除覆盖即可恢复自动推导。

| 生成方向 | 排版与工作区 | 配色取舍 |
| --- | --- | --- |
| 随笔 | 衬线长文、较窄正文、一体纸面 | 暖纸色，行内代码跟随正文 |
| 技术手册 | 无衬线、宽栏、独立侧栏、带边框的代码块 | 冷色或中性底，语法颜色区分更明显 |
| 田野笔记 | 衬线标题、无衬线正文、内收文件树 | 绿或青色系，图标与强调色呼应 |
| 笺纸 | 内收纸面、简洁标题 | 只在纸面外使用渐变 |
| 工作台 | 紧凑文件树、较小的卡片留白 | 强调色点缀标题或文件夹图标 |
| 刊物 | 衬线标题、分隔线、一体纸面 | 以正文墨色为主，弱化代码色彩 |

[搭配规则](../../crates/plinth-theme/src/generator/composition.rs)决定生成方向和工作区布局，[排版与配色实现](../../crates/plinth-theme/src/generator/layers.rs)负责各维度的具体取值。生成方向不占用内置主题名额。连续整套随机交替选取两组方向，每个方向再从四对纸面和强调色、两组排版组合中选择，并在有限范围内微调颜色和间距。字体优先匹配本机适合阅读的中西文字族，缺少候选时使用可用组合或系统回退。主题包只记录字体名称。

工作室可锁定八个维度，或只重摇一个维度。双模式草稿的锁同时保护两面。首次从单模式草稿做整套随机时，锁保留原有一面的值，另一面补齐配色。单项重摇保留原有模式数。要跨设备复现编辑过的配方，请保留整个主题包。

## 删除已保存的主题

在桌面端的「设置 → 外观」中展开「浅色主题」或「深色主题」。本机保存的随机主题、工作室创建的主题和导入的主题包右侧都有删除按钮。无需先切换主题。内置主题与扩展提供的主题没有删除按钮。

确认框会显示名称和包 ID。按 Esc 可取消删除。确认删除后，本机对应的主题包目录会被永久移除，同时清理它的配色和阅读节奏记录。仅使用该主题的外观恢复默认，其他主题的选择与文稿不变。尚未保存的随机预览可直接点「还原」。

## 校验和审阅

`cargo xtask theme check DIR --json` 返回 `errors`、`warnings` 和 `contrast_ratios`。
错误使加载失败并使命令返回非零。警告指出可改善的长文对比度、近纯黑白底色、缺少简介、预览图或
字体许可证。包目录拒绝符号链接、绝对路径和路径穿越。单字体大小上限 8 MiB，包体上限 20 MiB。

| 颜色组合 | 最低对比度 |
| --- | --- |
| 正文、次要正文、链接、非注释语法色相对编辑区背景 | 4.5:1 |
| 正文相对侧栏、设置卡片底色与状态栏背景，强调按钮文字相对强调填充 | 4.5:1 |
| 可操作按钮、标签、侧栏行与搜索入口的前景相对合成背景 | 4.5:1 |
| 注释相对编辑区背景 | 3.5:1 |
| 正文相对选区，ANSI 色相对编辑区背景 | 3:1 |

深色变体跳过 ANSI 黑，浅色变体跳过 ANSI 亮白。校验按实际背景合成半透明颜色，
建议长文正文字色达到 7:1。

`cargo xtask theme init DIR --id ID --name NAME --scheme auto` 生成可编辑清单。
`cargo xtask theme list --json` 列出内置主题和已安装包的校验状态。内置主题的配色保留各自的设计，内置预设也可提供
字族和排版默认值。列表会标出低于外部主题 v1 对比度门槛的颜色组合。
源码环境可运行 `cargo xtask theme-preview DIR --out preview.png [--sample document.md]`。
自适应主题会在同一张样张中并排渲染明暗变体。目录和内置主题都支持用 ID 指定配色与节奏。
省略参数使用主题默认值，传入不存在的 ID 会报错。

```sh
cargo xtask theme-preview builtin:plinth.pastel --sample testdata/theme-reading.md --out lavender.png
cargo xtask theme-preview builtin:plinth.pastel --colorway rose --sample testdata/theme-reading.md --out rose.png
```
