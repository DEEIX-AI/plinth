# Plinth 主题清单 v1

Plinth 用 `theme.toml` 声明窗口配色、Markdown 排版和字体。桌面程序与 `plinth-cli` 共用
`plinth-theme` 的清单解析和对比度校验。网页版本使用同一组内置主题。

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
`plinth.han`、`plinth.ash`。既有内置主题 ID 在旧配置中仍可用。

固定为浅色或深色时，只能打开对应的主题选择器。主题列表按自适应、浅色和深色分组，
悬停或用方向键移动时可预览。确认选中单模式主题会立即切换到相应外观。自适应主题遵循
当前外观模式，深色可选择「与浅色相同」，复用浅色主题的深色变体。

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
  分别为 16、1.5、1.0 em 和 720 逻辑像素。
- `[elements]` 配置标题、引用、行内代码、代码块、表格、列表、分割线、链接、加粗、强调、
  高亮和提示块。`[elements.headings]` 提供各级标题的共同参数（含 `align = "left" | "center"`），
  `[elements.h1]` 至 `[elements.h6]` 可覆盖 `scale`、`weight`、`line_height`、`align`、
  `rule = "none" | "below" | "double" | "left_bar"` 等。`[elements.table]` 支持
  `style = "grid" | "horizontal" | "striped" | "grid_striped"`、`header_color`、
  `stripe_bg`；`[elements.list]` 支持 `bullet = "disc" | "dash" | "square"`、`color`、
  `indent`、`gap`；`[elements.inline_code]` 支持 `scale`；`[elements.blockquote]` 支持
  `radius`。明暗变体的 `elements` 只接受颜色字段。
- 每个 `[[fonts]]` 声明 `family` 和 `src`，可另外声明 `weight`、`style`、
  `license`。`src` 是包内 `.ttf`、`.otf` 或 `.ttc`，同名字族的随包字体优先，
  缺字时继续尝试后续候选和系统字体。`em.style = "font"` 使用强调字族，缺字时回退斜体。

引擎默认值依次被主题和用户的显式设置覆盖。Markdown 的「自定义字号」开关决定用户自定义
字号是否启用。配置中只写了字号时视为启用，显式关闭时恢复主题字号。已有的正文宽度模式
也会覆盖主题宽度。

## 校验和审阅

`plinth-cli theme check DIR --json` 返回 `errors`、`warnings` 和 `contrast_ratios`。
错误使加载失败并使命令返回非零。警告指出可改善的长文对比度、近纯黑白底色、缺少简介、预览图或
字体许可证。包目录拒绝符号链接、绝对路径和路径穿越。单字体大小上限 8 MiB，包体上限 20 MiB。

| 颜色组合 | 最低对比度 |
| --- | --- |
| 正文、次要正文、链接、非注释语法色相对编辑区背景 | 4.5:1 |
| 正文相对侧栏、设置卡片底色与状态栏背景，强调按钮文字相对强调填充 | 4.5:1 |
| 注释相对编辑区背景 | 3.5:1 |
| 正文相对选区，ANSI 色相对编辑区背景 | 3:1 |

深色变体跳过 ANSI 黑，浅色变体跳过 ANSI 亮白。校验按实际背景合成半透明颜色，
建议长文正文字色达到 7:1。

`plinth-cli theme init DIR --id ID --name NAME --scheme auto` 生成可编辑清单。
`plinth-cli theme list --json` 列出内置主题和已安装包的校验状态。内置主题的配色保留各自的设计，内置预设也可提供
字族和排版默认值。列表会标出低于外部主题 v1 对比度门槛的颜色组合。
源码环境可运行 `cargo xtask theme-preview DIR --out preview.png [--sample document.md]`。
自动主题会在同一张样张中并排渲染明暗变体。
