//! 用户配置和项目配置：读入、校验、写回，以及配置文件的位置。
//!
//! 每一项设置的键名和读写规则由 [`Config::SECTIONS`] 和 [`Config::TOP_LEVEL`] 表给出。

mod codec;
mod json_schema;
mod parse;
mod schema;
mod types;

pub use json_schema::{
    ConfigFieldMeta, ConfigValueKind, config_json_schema, config_schema_entries,
};
pub use types::*;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::files::{config_dir, write_atomic, write_atomic_bytes};
use crate::json::{self, Json};
use parse::*;
use plinth_i18n::{LocaleChoice, t};

/// 用户配置。
///
/// 每一项都是可选的，`None`（集合类型为空）表示用户没写过，使用默认值。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    /// 编辑区等宽字体，可以是字体名（如 `Menlo`），也可以是字体文件路径。
    pub editor_font: Option<String>,
    /// 编辑区字号（点）。
    ///
    /// 可用范围见 [`Config::EDITOR_SIZE_RANGE`]。
    pub editor_size: Option<f32>,
    /// 显示高级字体链，暂停通用模式的单字体覆盖。缺省为通用模式。
    pub ui_advanced_fonts: Option<bool>,
    /// 通用模式的界面西文字体。
    pub ui_latin_font: Option<String>,
    /// 通用模式的界面中日韩字体。
    pub ui_cjk_font: Option<String>,
    /// 通用模式的代码西文字体（拉丁、希腊、西里尔）。
    pub editor_latin_font: Option<String>,
    /// 通用模式的代码中日韩字体。
    pub editor_cjk_font: Option<String>,
    /// 通用模式的正文与标题西文字体（拉丁、希腊、西里尔）。
    pub markdown_latin_font: Option<String>,
    /// 通用模式的正文与标题中日韩字体。
    pub markdown_cjk_font: Option<String>,
    /// 界面字体（文件树、标签、状态栏）。
    pub ui_font: Option<String>,
    /// 界面字号（点）。
    ///
    /// 可用范围见 [`Config::UI_SIZE_RANGE`]。
    pub ui_size: Option<f32>,
    /// 界面缩放（百分比）：整个窗口（界面、编辑区和终端）按此比例放大或缩小，叠加在系统的
    /// 显示缩放之上。
    ///
    /// 可用范围见 [`Config::ZOOM_RANGE`]。
    pub ui_zoom: Option<u16>,
    /// 是否用系统的标题栏（配置中的 `"titleBarStyle": "native"`）。
    ///
    /// 写成 `"custom"` 或没写时，窗口按钮在 plinth 的顶栏中绘制。只影响 macOS 以外的平台。
    pub ui_native_title_bar: Option<bool>,
    /// 是否在顶栏左上角显示主菜单按钮（`☰`，默认显示；仅影响 macOS 以外的桌面平台）。
    ///
    /// 隐藏后仍可单按 `Alt` 键临时呼出主菜单。
    pub ui_menu_button: Option<bool>,
    /// 在 Windows 和 Linux 的自绘标题栏中展开主菜单。
    pub ui_menu_bar: Option<bool>,
    /// macOS 上右键菜单与单选下拉框是否使用系统原生菜单（默认启用）。
    ///
    /// 设为 `false` 时改用跟随当前主题配色的窗口内自绘菜单；不影响非 macOS 平台与带搜索的选择器。
    pub ui_native_menus: Option<bool>,
    /// 是否播放界面的过渡动画（面板、弹出层、列表的变化）。
    ///
    /// 没写时跟随系统的「减弱动态效果」设置；系统没有该设置或未读取时为是。
    pub ui_animations: Option<bool>,
    /// 各类动效的独立偏好。关闭总开关时保留，重新开启后继续使用。
    pub ui_motion: MotionPreferences,
    /// macOS 上是否为工作区侧栏、窗口外缘和设置侧栏启用原生毛玻璃效果。
    ///
    /// 默认关闭。开启后，全屏或系统开启「降低透明度」时自动停用，退出后恢复原有偏好。
    pub ui_sidebar_vibrancy: Option<bool>,
    /// macOS 毛玻璃透明度（百分比），未指定时跟随主题，浅色 80%，深色 60%。
    pub ui_sidebar_transparency: Option<u8>,
    /// 是否始终显示标签栏（开启后即使只打开一篇文档也显示标签栏，并在新标签页打开侧栏文档）。
    pub ui_persistent_tabs: Option<bool>,
    /// 界面布局预设（minimal / document / workbench），控制顶栏、状态栏与检查器默认组合。
    pub ui_layout_preset: Option<LayoutPreset>,
    /// 右侧工具显示顺序，空列表使用内置顺序。
    pub ui_right_sidebar_tools: Vec<String>,
    /// 主区域外观。
    pub ui_editor_surface: Option<SurfaceStyle>,
    /// 左侧栏外观。
    pub ui_sidebar_surface: Option<SurfaceStyle>,
    /// 兼容旧配置的读写。固定右栏始终平铺。
    pub ui_right_sidebar_surface: Option<SurfaceStyle>,
    /// 顶栏标签页显示模式：多文档时显示（单文件显示面包屑）或始终显示。
    pub ui_tab_bar_mode: Option<TabBarMode>,
    /// 标签页样式。未指定时使用主题样式。
    pub ui_tab_style: Option<TabStyle>,
    /// 保留旧版界面图标风格，供旧版本回读。
    pub ui_icon_style: Option<IconStyle>,
    /// 图标来源，默认跟随主题，找不到图标包时使用内置图标。
    pub ui_file_icons: Option<FileIcons>,
    /// 用户选择的图标包，格式为“插件 ID:主题 ID”。
    pub ui_file_icon_theme: Option<String>,
    /// 文件和目录的独立显示开关，未设置时兼容旧配置和主题。
    pub ui_show_file_icons: Option<bool>,
    /// 是否在写作工作区侧栏隐藏 `.md` / `.markdown` 扩展名。
    pub ui_hide_markdown_extension: Option<bool>,
    /// 侧栏文件树右键菜单风格：笔记优先或传统文件树。
    pub ui_tree_menu_style: Option<TreeMenuStyle>,
    /// 写作工作区侧栏双击文件时的打开位置，默认为 [`TreeDoubleClick::StandaloneWindow`]。
    pub ui_tree_double_click: Option<TreeDoubleClick>,
    /// 自定义界面强调色（十六进制 `#RRGGBB`）；未设置时跟随当前主题强调色。
    pub ui_accent_color: Option<String>,
    /// 旧版侧栏贴边预览开关。仅保留读写兼容性，不影响当前侧栏交互。
    pub ui_sidebar_auto_peek: Option<bool>,
    /// 侧栏与大纲行距密度（紧凑 / 舒适），默认为舒适。
    pub ui_sidebar_density: Option<UiDensity>,
    /// 文档大纲面板停靠位置（左侧栏 / 编辑区右侧），默认为左侧栏。
    pub ui_outline_side: Option<OutlineSide>,
    /// 状态栏与文档统计的字数计算口径，默认为按字/词统计。
    pub ui_word_count_unit: Option<WordCountUnit>,
    /// 在桌面编辑区显示本地性能面板，默认关闭。
    pub ui_developer_mode: Option<bool>,
    /// 开发者模式下，在 Markdown 预览中显示实际排版尺寸。
    pub ui_markdown_layout_guides: Option<bool>,
    /// 桌面开发者模式下在编辑区显示最近几次操作的类别和结果。默认关闭。
    pub ui_markdown_input_trace: Option<bool>,
    /// 状态栏是否显示字数统计，默认为是。
    pub status_bar_show_words: Option<bool>,
    /// 状态栏是否显示行数，默认为否。
    pub status_bar_show_lines: Option<bool>,
    /// 状态栏是否显示预计阅读时间，默认为是。
    pub status_bar_show_read_time: Option<bool>,
    /// 状态栏是否显示编辑日期，默认为否。
    pub status_bar_show_modified: Option<bool>,
    /// 状态栏是否显示创建日期，默认为否。
    pub status_bar_show_created: Option<bool>,
    /// 状态栏创建和编辑日期的显示格式，默认为相对时间。
    pub status_bar_date_format: Option<StatusBarDateFormat>,
    /// 状态栏显示方式：隐藏 / 通栏 / 悬浮胶囊。
    pub status_bar_mode: Option<StatusBarMode>,
    /// 写作时是否常驻当前标题或行列信息，默认为否。
    pub status_bar_show_position: Option<bool>,
    /// 状态栏是否显示保存状态，默认为是。
    pub status_bar_show_save_state: Option<bool>,
    /// 状态栏是否显示拼写检查状态，默认为否。
    pub status_bar_show_spell_check: Option<bool>,
    /// 状态栏是否显示字符编码与换行符，默认为否（源码与纯文本始终按需显示）。
    pub status_bar_show_encoding: Option<bool>,
    /// 状态栏是否显示反向链接计数，默认为否。
    pub status_bar_show_backlinks: Option<bool>,
    /// 状态栏是否显示专注模式快捷开关，默认为否。
    pub status_bar_show_focus: Option<bool>,
    /// 状态栏是否显示打字机模式快捷开关，默认为否。
    pub status_bar_show_typewriter: Option<bool>,
    /// 状态栏是否显示文字方向切换入口，默认为否。
    pub status_bar_show_text_direction: Option<bool>,
    /// 状态栏字数统计在有选区时是否显示「选区 / 全文」，默认为是。
    pub status_bar_show_selection: Option<bool>,
    /// 悬浮胶囊状态栏在鼠标移入前是否保持低透明淡出，默认为否。
    pub status_bar_auto_fade: Option<bool>,
    /// 制表符的显示宽度（空格数）；文件用制表符缩进时，也是每级缩进的宽度。
    ///
    /// 空格缩进的宽度不取此值，按文件内容判断，判断不出时用语言的默认缩进。
    ///
    /// 可用范围见 [`Config::TAB_WIDTH_RANGE`]。
    pub tab_width: Option<usize>,
    /// 未设置时，停止输入后自动保存符合条件的文档。
    pub auto_save: Option<AutoSave>,
    /// 停止修改后写回原文件的等待时间（毫秒）。独立于切换时保存和草稿恢复。
    pub auto_save_delay: Option<u32>,
    /// 切换文档时是否保存。未设置时仅旧版失焦保存模式开启。
    pub save_on_switch: Option<bool>,
    /// 热退出默认开启。退出时仅对已确认可恢复的草稿跳过保存询问。
    pub hot_exit: Option<bool>,
    /// 关闭窗口或退出前是否先确认，默认为否。
    pub confirm_close: Option<bool>,
    /// 兼容旧版配置：`startup_behavior` 未设置且本项为 `false` 时，等同于 [`StartupBehavior::StartPage`]。
    ///
    /// 启动行为现在由 [`Config::startup_behavior`] 控制；命令行指定了目录或文件时仍然直接打开目标。
    pub restore_folder: Option<bool>,
    /// 未指定启动目标时，显示开始页、恢复上次的文件夹，或同时恢复文件和文件夹。
    pub startup_behavior: Option<StartupBehavior>,
    /// 外部传入单个文档（不属于当前已打开工作区）时的打开方式。
    pub external_file_open: Option<ExternalFileOpen>,
    /// macOS 上关闭最后一个窗口时是否自动退出应用（默认为否）。
    pub quit_on_last_window_close: Option<bool>,
    /// 默认文件位置：在「显示开始页」启动或对话框无当前工作目录时用作默认文件夹，未设置时为空。
    pub default_file_location: Option<String>,
    /// 把目录拖进已打开目录的窗口时怎样处理，默认每次询问。
    pub drop_folder: Option<FolderDrop>,
    /// 已经打开了目录的窗口里再打开另一个目录时，`true` 在新窗口打开，`false` 在此窗口打开
    /// （替换当前目录）；没写时每次询问。
    ///
    /// 提示框上勾选「不再询问」后写入当时的选择。
    pub open_folder_in_new_window: Option<bool>,
    /// 滚动时，把已滚出可视区域的函数、类、标题的开头行固定在编辑区顶部，默认为开。
    pub sticky_scroll: Option<bool>,
    /// 长行按编辑区宽度折行显示，不修改文件。未设置时源码视图开启，差异视图关闭。
    pub word_wrap: Option<bool>,
    /// 超长行显示全部内容，而不是只显示开头的一部分，默认为否。
    pub whole_lines: Option<bool>,
    /// 在编辑区右侧显示缩略图，默认为否。
    pub minimap: Option<bool>,
    /// 鼠标滚轮每滚一格平滑地滑到位，而不是立即跳到，默认为是。
    pub smooth_scrolling: Option<bool>,
    /// 在侧栏文件视图的底部显示大纲（当前文件的函数、类型、标题），默认为是。
    pub outline: Option<bool>,
    /// 何时显示空格和制表符，默认为选中时。
    pub render_whitespace: Option<RenderWhitespace>,
    /// 差异单栏显示：新旧内容上下排列，默认为否（左右并排）。
    pub diff_inline: Option<bool>,
    /// 源码编辑区行号显示模式，默认为稀疏（Markdown 源码悬停显影，代码文件始终逐行）；
    /// 兼容旧版布尔值（`true` 视为 `all`，`false` 视为 `off`）。
    pub line_numbers: Option<LineNumbers>,
    /// 显示窗口底部的状态栏，默认为是。
    pub status_bar: Option<bool>,
    /// 新窗口沿用上次关闭时的大小和位置，默认为是。
    pub restore_window: Option<bool>,
    /// 配色：`auto` 跟随系统，`dark` 或 `light` 强制指定。
    pub theme: Option<ThemeChoice>,
    /// 浅色外观时用的主题（主题的名字，如 `paper`）；没写时用默认的。
    pub light_theme: Option<String>,
    /// 深色外观时用的主题（主题的名字，如 `ember`）；没写时用默认的。
    pub dark_theme: Option<String>,
    /// 每套预设分别记忆浅色、深色下的背景、文字和强调色。
    pub theme_colors: BTreeMap<String, String>,
    /// 按主题 ID 记忆配色选项，浅深色共用。
    pub theme_colorways: BTreeMap<String, String>,
    /// 按主题 ID 记忆阅读节奏。
    pub theme_rhythms: BTreeMap<String, String>,
    /// 按主题与选项组记忆的自定义声明式主题选项（键为 `<theme_id>.<group_id>`）。
    pub theme_options: BTreeMap<String, String>,
    /// 界面语言：`auto` 跟随系统的首选语言，或语言标签（如 `en-US`）指定一种语言。
    pub language: Option<LocaleChoice>,
    /// Markdown 预览是否联网加载网址的图片（README 里的徽章、截图），默认关闭。
    pub markdown_remote_images: Option<bool>,
    /// Markdown 预览正文的最大宽度，默认为 [`TextWidth::Standard`]。
    pub markdown_text_width: Option<TextWidth>,
    /// Markdown 文档新建或打开时的默认写作视图，默认为 [`MarkdownDefaultView::Rich`]。
    pub markdown_default_view: Option<MarkdownDefaultView>,
    /// Markdown 正文字体；未设置时跟随主题默认字体。
    pub markdown_body_font: Option<String>,
    /// Markdown 标题字体；未设置时跟随主题或正文字体。
    pub markdown_heading_font: Option<String>,
    /// Markdown 编辑区是否启用自定义字体大小，默认为否（跟随主题默认字号）。
    pub markdown_custom_font_size: Option<bool>,
    /// Markdown 编辑区自定义字体大小（逻辑像素），默认为 16。
    pub markdown_font_size: Option<f32>,
    /// Markdown 正文行高倍数；未设置时跟随主题默认。
    pub markdown_line_height: Option<f32>,
    /// Markdown 编辑窗口正文最大宽度（逻辑像素）；未设置时跟随主题默认。
    pub markdown_content_width: Option<u16>,
    /// Markdown 段落间距（em）；未设置时跟随主题默认。
    pub markdown_paragraph_spacing: Option<f32>,
    /// Markdown 顶层纯文本段落首行缩进（字符 / `em`，0–8，默认 0 关闭）。
    pub markdown_first_line_indent: Option<u8>,
    /// Markdown 正文字重覆盖（`300..=500`，常规 `400`；未设置时跟随主题/默认 `400`）。
    pub markdown_font_weight: Option<u16>,
    /// Markdown 双向文本基础文字方向（自动 / LTR / RTL），默认为自动。
    pub markdown_text_direction: Option<TextDirection>,
    /// Markdown 正文的附加字间距（em）。
    pub markdown_letter_spacing: Option<f32>,
    /// Markdown 可编辑预览是否在左侧显示原文行号，默认为否。
    pub markdown_line_numbers: Option<bool>,
    /// 在 Markdown 预览左侧显示标题目录指示条，默认为是。
    pub markdown_outline: Option<bool>,
    /// Markdown 代码块是否显示行号与分隔竖线，默认为否。
    pub markdown_code_line_numbers: Option<bool>,
    /// Markdown 文件的源代码是否也使用写作快捷键（标题、列表、链接等），默认为是；可编辑的
    /// 预览总是使用。
    pub markdown_shortcuts: Option<bool>,
    /// 编辑 Markdown 时专注模式范围（关闭 / 当前句 / 当前段），默认为关闭。
    pub markdown_focus: Option<FocusMode>,
    /// 编辑 Markdown 时是否让光标所在的行停在编辑区中间（打字机模式），默认为否。
    pub markdown_typewriter: Option<bool>,
    /// 开启或关闭打字机模式时是否同步切换专注模式，默认为否。
    pub markdown_typewriter_sync_focus: Option<bool>,
    /// 实时编辑 Markdown 时是否在中英文与数字之间自动插入空格，默认为否。
    pub markdown_auto_space_cjk: Option<bool>,
    /// 实时编辑 Markdown 时是否自动配对中文括号与引号，默认为是。
    pub markdown_auto_pair_cjk: Option<bool>,
    /// 输入中文双/单引号时是否自动转换为直角引号「」/『』，默认为否。
    pub markdown_corner_quotes: Option<bool>,
    /// 行首输入中文全角标点（如 `＃`、`＞`、`1、`）按空格是否转为 Markdown 块语法，默认为是。
    pub markdown_cjk_shortcuts: Option<bool>,
    /// 实时编辑 Markdown 时单击正文链接的行为，默认为单击进入编辑（`⌘`/`Ctrl` 单击打开）。
    pub markdown_link_click: Option<LinkClickBehavior>,
    /// 实时编辑 Markdown 复制选区时是否默认带 Markdown 语法，默认为是。
    pub markdown_copy_as_markdown: Option<bool>,
    /// 从网页或富文本粘贴 HTML 到 Markdown 正文时是否自动转为 Markdown，默认为是。
    pub markdown_paste_html_as_markdown: Option<bool>,
    /// 是否在 Markdown 实时排版中检查英文拼写，默认为否。
    pub markdown_spell_check: Option<bool>,
    /// 用户自定义的拼写检查白名单词条。
    pub markdown_spell_check_dictionary: Option<Vec<String>>,
    /// Render ordinary single newlines as visible breaks in Markdown (defaults to `true`).
    pub markdown_preserve_line_breaks: Option<bool>,
    /// 是否严格遵循 `CommonMark` / GFM（关闭高亮、上下标、Wiki 双链、`%%` 注释与 LaTeX `\(..\)`），默认为否。
    pub markdown_strict_mode: Option<bool>,
    /// YAML Front Matter 属性头的展示方式（属性面板 / YAML 源码 / 隐藏），默认为属性面板。
    pub markdown_front_matter_view: Option<FrontMatterView>,
    /// 当笔记没有任何 YAML 属性时是否在预览顶部隐藏「添加笔记属性」占位入口，默认为否。
    pub markdown_hide_empty_front_matter: Option<bool>,
    /// 插入无序列表或任务项时默认使用的列表符号（`-` / `*` / `+`），默认为 `-`。
    pub markdown_bullet_marker: Option<BulletMarker>,
    /// Markdown 缩进空格数（2 或 4），默认为 2。
    pub markdown_indent_size: Option<MarkdownIndentSize>,
    /// 是否启用 `==高亮==` 扩展行内语法，默认为是。
    pub markdown_ext_highlight: Option<bool>,
    /// 是否启用 `^上标^` 与 `~下标~` 扩展行内语法，默认为是。
    pub markdown_ext_super_sub: Option<bool>,
    /// 是否启用 `[[Wiki 链接]]` 扩展语法，默认为是。
    pub markdown_ext_wiki_links: Option<bool>,
    /// 是否启用 Markdown 脚注（`[^id]`）语法，默认为是。
    pub markdown_ext_footnotes: Option<bool>,
    /// 是否启用 `> [!NOTE]` 风格 Callout 提示块，默认为是。
    pub markdown_ext_callouts: Option<bool>,
    /// 是否隐藏 `%%行内注释%%` 语法，默认为是。
    pub markdown_ext_comments: Option<bool>,
    /// Markdown 代码块长行是否自动折行，默认为是。
    pub markdown_code_word_wrap: Option<bool>,
    /// 是否启用数学公式（`$...$`、`$$...$$`、`\(..\)`、`\[..\]`）渲染，默认为是。
    pub markdown_math_enabled: Option<bool>,
    /// 是否启用单美元符 `$...$` 行内数学公式，默认为是。
    pub markdown_math_single_dollar: Option<bool>,
    /// 是否支持 `\(...\)` 与 `\[...\]` LaTeX 公式定界符，默认为是。
    pub markdown_math_latex_delimiters: Option<bool>,
    /// 已勾选任务项 `- [x]` 是否附带删除线样式，默认为是。
    pub markdown_task_strikethrough: Option<bool>,
    /// 是否将 `:emoji:` 短码解析为 Unicode 表情符号，默认为是。
    pub markdown_ext_emoji: Option<bool>,
    /// 是否自动识别正文中的裸网址与邮箱为可点击链接，默认为是。
    pub markdown_ext_autolink: Option<bool>,
    /// 是否将独占一行的 `[TOC]` 展开为文档目录树，默认为是。
    pub markdown_ext_toc: Option<bool>,
    /// 宽表格超过正文栏宽时是否允许横向滚动（关闭后压缩并折行），默认为是。
    pub markdown_table_horizontal_scroll: Option<bool>,
    /// 块级数学公式的对齐方式（居中 / 左对齐），默认为居中。
    pub markdown_math_align: Option<MathAlign>,
    /// 是否将 ```` ```mermaid ```` 围栏代码块渲染为矢量图表，默认为是。
    pub markdown_mermaid_enabled: Option<bool>,
    /// 过高的 Mermaid 图表是否按视口比例自动折叠并提供点击展开，默认为是。
    pub markdown_diagram_collapse_tall: Option<bool>,
    /// 可编辑的预览中用鼠标选中文字后是否显示格式工具栏，默认为是。
    pub markdown_selection_toolbar: Option<bool>,
    /// 富文本写作时是否隐藏 Markdown 原始语法符号（`*`、`#`、链接地址等），改为纯所见即所得与浮层编辑，默认为否。
    pub markdown_hide_syntax: Option<bool>,
    /// 实时编辑 Markdown 时是否自动配对行内成对符号（`*`、`_`、`` ` ``、`~`、`$`），默认为是。
    pub markdown_auto_pair: Option<bool>,
    /// 在 Markdown 实时排版中是否支持按 Tab / Shift+Tab 跳出行内格式或配对符号，默认为是。
    pub markdown_tab_escape: Option<bool>,
    /// 正文段首 Tab 写入两个半角空格，默认写入两个全角空格。
    pub markdown_prose_tab_ascii: Option<bool>,
    /// 新建空白 `.md` 文档时是否默认插入一级标题 `# `，默认为否。
    pub markdown_new_doc_default_h1: Option<bool>,
    /// 过高的代码块、图片或图表是否启用视口最大高度限制并支持点击展开，默认为否。
    pub markdown_collapse_tall_blocks: Option<bool>,
    /// 是否启用 `⌘1`–`⌘6` 标题级别快捷键（源码视图下同样生效），默认为否。
    pub markdown_heading_shortcuts_typora: Option<bool>,
    /// 是否启用可折叠 Markdown 标题（H1–H6 嵌套折叠并记住每篇文档的折叠状态），默认为是。
    pub markdown_collapsible_headings: Option<bool>,
    /// 拖动 Markdown 标题手柄时是否默认移动完整章节（所属正文与子章节），默认为是。
    pub markdown_drag_heading_section: Option<bool>,
    /// Whether typing straight quotes (`"`, `'`) converts to typographic curly quotes, default off.
    pub markdown_smart_quotes: Option<bool>,
    /// Whether `--` and `–-` convert to typographic en/em dashes (`–`, `—`), default off.
    pub markdown_smart_dashes: Option<bool>,
    /// Whether typing short sequences (`...`, `->`, `!=`, `(c)`, etc.) replaces them with symbols, default off.
    pub markdown_text_replacements: Option<bool>,
    /// Whether common English spelling typos are automatically corrected on word boundaries, default off.
    pub markdown_spell_auto_correct: Option<bool>,
    /// Image destination relative to the document or the workspace. A project value overrides the global setting.
    pub markdown_image_folder: Option<String>,
    /// 粘贴图片的文件名（不含扩展名），`${filename}` 表示文档主名，`${date}` 表示粘贴时刻，
    /// 未设置时为 `image`。
    pub markdown_image_name: Option<String>,
    /// 拖入或粘贴本地图片时的默认复制与引用策略，默认为仅复制工作区外图片。
    pub markdown_image_insert_action: Option<ImageInsertAction>,
    /// 插入图片链接时使用的路径风格（相对路径 / `./` 前缀 / 绝对路径），默认为紧凑相对路径。
    pub markdown_image_path_style: Option<ImagePathStyle>,
    /// Ask for a filename before saving a clipboard image. 粘贴剪贴板图片时询问文件名。
    pub markdown_ask_image_name: Option<bool>,
    /// Insert new images as HTML img elements. 插入图片时使用 HTML。
    pub markdown_image_html: Option<bool>,
    /// Leave alternative text empty for inserted images. 新插入图片的替代文本留空。
    pub markdown_image_empty_alt: Option<bool>,
    /// 插入图片或附件链接时，是否对空格、`%`、`#`、`()` 等 URL 敏感字符进行百分号编码，默认为否。
    pub markdown_escape_image_url: Option<bool>,
    /// 粘贴含网络图片的网页或 Markdown 时是否自动下载到附件目录并改写为本地链接，默认为否。
    pub markdown_image_localize_remote: Option<bool>,
    /// Permit explicit image uploads via PicGo/PicList on this machine. User configuration only.
    pub markdown_image_upload: Option<bool>,
    /// Keep newly created paste/drop attachment copies after automatic image upload succeeds.
    /// Defaults to `true`. User configuration only.
    pub markdown_image_upload_keep_local: Option<bool>,
    /// Loopback upload service port. Defaults to 36677.
    pub markdown_image_upload_port: Option<u16>,
    /// 向 Markdown 正文拖入非图片文件时的处理方式，默认为直接打开。
    pub markdown_drop_file_action: Option<DropFileAction>,
    /// 是否定时检查更新（启动后 5 秒、之后每天一次），默认为是。
    ///
    /// 关闭后仍可从菜单「检查更新…」手动检查。
    pub update_auto_check: Option<bool>,
    /// Daily desktop usage reports. Only user settings may change this.
    pub telemetry_enabled: Option<bool>,
    /// 在文件树里拖动文件或目录时是否先确认，默认为是。
    ///
    /// 提示框上勾选「不再询问」后写成 `false`。
    pub confirm_drag_and_drop: Option<bool>,
    /// 文件树、Git 改动列表和历史提交的文件列表是否把连续的单子目录合并显示为一行；未设置时
    /// 合并。
    pub compact_folders: Option<bool>,
    /// 在文件树中单击文件时是否在预览标签中打开；未设置时为否。
    pub preview_on_click: Option<bool>,
    /// 「在外部终端中打开」使用的终端程序；未设置时使用系统默认的终端程序。
    pub external_terminal: Option<String>,
    /// 是否启用终端模块（编辑区下方的终端面板），默认为否。
    pub terminal_enabled: Option<bool>,
    /// 终端的等宽字体，写法同 [`Config::editor_font`]；未设置时与编辑区相同。
    pub terminal_font: Option<String>,
    /// 终端的字号（点）；未设置时用编辑区的默认字号，不随编辑区字号变化。
    ///
    /// 可用范围同 [`Config::EDITOR_SIZE_RANGE`]。
    pub terminal_size: Option<f32>,
    /// 终端回滚缓冲的行数。
    ///
    /// 可用范围见 [`Config::SCROLLBACK_RANGE`]，默认 10000 行。
    pub terminal_scrollback: Option<u32>,
    /// 终端中视为 Meta（按键前加 `ESC`）的 ⌥ 键，默认为左侧；只在 macOS 上生效。
    pub option_as_meta: Option<OptionAsMeta>,
    /// 终端的对比度保护：字与底色的对比度低于设定值时把字调亮或调暗，0 表示关闭。
    ///
    /// 可用范围见 [`Config::CONTRAST_RANGE`]，默认 3。
    pub terminal_minimum_contrast: Option<f32>,
    /// 终端运行的程序和参数，以空白分隔（如 `wsl.exe -d Ubuntu`）。未设置时运行系统默认的 shell；
    /// 打开的目录位于 WSL 发行版中时进入对应的发行版。
    pub terminal_shell: Option<String>,
    /// 终端是否自动注入 shell 集成（命令块与项目内 Python 环境），默认为是。
    pub terminal_shell_integration: Option<bool>,
    /// 关闭还有程序在运行的终端标签前是否先确认，默认为是。
    pub terminal_confirm_close: Option<bool>,
    /// 用户自己没设提示符时，终端里换成 plinth 的提示符（目录、Git 分支、上一条命令的成败），ls 带
    /// 颜色，zsh 的补全用菜单；默认为是。
    pub terminal_prompt: Option<bool>,
    /// 终端里选中文字（拖选、双击、三击）松开时自动复制，默认为否。
    pub terminal_copy_on_select: Option<bool>,
    /// 终端里把粗体的前 8 种颜色画成对应的亮色，供依赖粗体表示亮色的程序使用，默认为否。
    pub terminal_bold_is_bright: Option<bool>,
    /// 终端面板是否放在编辑区右边（配置里的 `"position": "right"`）；否则（`"bottom"` 或
    /// 没写）放在下面。
    pub terminal_right: Option<bool>,
    /// 是否在面板右侧使用竖向列表管理终端，默认为否。
    pub terminal_vertical_tabs: Option<bool>,
    /// 暂停终端内容增强的快捷键，保留终端管理和复制、粘贴；默认关闭。
    pub terminal_application_priority: Option<bool>,
    /// 改过的快捷键：命令名 → 按键写法的数组，空数组表示不设快捷键。
    pub shortcuts: BTreeMap<String, Vec<String>>,
    /// 联网的命令（检查更新、网络图片）是否跟随系统的代理设置，默认为是；环境里已有代理变量
    /// 时以它们为准。
    pub system_proxy: Option<bool>,
    /// 自定义网络代理地址（如 `127.0.0.1:7890` 或 `socks5h://127.0.0.1:1080`）；设置后优先使用。
    pub network_proxy: Option<String>,
    /// 旧版保存时格式化开关。保留该设置，不触发格式化。
    pub format_on_save: Option<bool>,
    /// 旧版保存时跳过格式化的语言 ID 列表，仅用于兼容旧配置。
    pub format_on_save_exclude: Vec<String>,
    /// Glob patterns excluded from workspace browsing and search.
    pub files_exclude: Vec<String>,
    /// Workspace-relative directory holding Markdown document templates (empty = auto-detect `.templates/` and `templates/`).
    pub templates_folder: Option<String>,
    /// Default Moment-style date format for template `{{date}}` and Insert Current Date (`YYYY-MM-DD`).
    pub template_date_format: Option<String>,
    /// Default Moment-style time format for template `{{time}}` and Insert Current Time (`HH:mm`).
    pub template_time_format: Option<String>,
    /// 是否将打开过的文件夹与外部文件记入最近列表，默认为是。
    pub remember_recent_files: Option<bool>,
    /// 文件树可见性预设（全部文件 / 仅受支持格式 / 自定义排除规则）。
    pub files_visibility: Option<FileTreeVisibility>,
    /// 文件树是否显示隐藏项。与格式筛选独立，默认关闭。
    pub files_show_hidden: Option<bool>,
    /// 是否遵循 `.gitignore` / `.ignore` 规则隐藏被忽略的文件与目录，默认关闭。
    pub files_respect_gitignore: Option<bool>,
    /// 文件格式筛选模式（黑名单排除 / 白名单仅包含），默认黑名单。
    pub files_filter_mode: Option<FileFilterMode>,
    /// 文件可见性筛选：是否包含笔记文档（`.md`、`.txt` 等），默认开启。
    pub files_show_notes: Option<bool>,
    /// 文件可见性筛选：是否包含附件与办公文档（图片、PDF、Office 等），默认开启。
    pub files_show_attachments: Option<bool>,
    /// 文件可见性筛选：是否包含配置文件（`.json`、`.toml`、`.yaml` 等），默认开启。
    pub files_show_config: Option<bool>,
    /// 文件可见性筛选：是否包含源代码文件（`.rs`、`.ts`、`.py` 等），默认开启。
    pub files_show_code: Option<bool>,
    /// 文件可见性筛选：自定义扩展名列表（如 `["csv", "excalidraw"]`）。
    pub files_custom_formats: Vec<String>,
    /// 新建文档与默认保存使用的行尾风格（LF 或 CRLF）。
    pub default_line_ending: Option<DefaultEol>,
    /// 保存时是否在文件末尾补充换行（`.editorconfig` 优先级更高）。
    pub insert_final_newline: Option<bool>,
    /// 保存时清除行尾空白，优先遵循 .editorconfig。
    pub trim_trailing_whitespace: Option<bool>,
    /// 删除文件或目录前是否弹出确认提示，默认为是。
    pub confirm_delete: Option<bool>,
    /// 删除文件时的处理去向（系统废纸篓 / 工作区 `.trash` / 永久删除），默认为系统废纸篓。
    pub trash_destination: Option<TrashDestination>,
    /// 新建未命名笔记保存时默认使用的扩展名（`.md` / `.markdown` / `.txt`），默认为 `.md`。
    pub default_file_extension: Option<DefaultNoteExt>,
    /// 未命名 Markdown 笔记首次保存时的默认文件名策略（`untitled` 或优先取文档标题）。
    pub default_file_name: Option<DefaultFileName>,
    /// 工作区文件树默认排序方式，默认为名称升序。
    pub file_tree_sort_order: Option<FileTreeSortOrder>,
    /// 重命名或移动笔记时是否更新工作区内的内部链接（始终 / 询问 / 从不），默认为始终。
    pub auto_update_links_on_rename: Option<LinkUpdatePolicy>,
    /// 旧版按语言 ID 保存的格式化命令。保留配置，不执行命令。
    pub format_commands: BTreeMap<String, String>,
    /// 旧版保存时自动修复开关。保留该设置，不触发修复。
    pub fix_on_save: Option<bool>,
    /// 旧版按语言 ID 保存的修复命令。保留配置，不执行命令。
    pub fix_commands: BTreeMap<String, String>,
    /// 是否启用资源扩展。带有 `resource-extensions` 的桌面版默认开启，可显式关闭。
    /// Web 版和未编入该特性的构建不提供资源扩展。
    pub experimental_extensions: Option<bool>,
    /// 仅保留旧版图片下载偏好。桌面文件导入始终离线，保留网络图片链接。
    pub import_localize_images: Option<bool>,
    /// 导入后默认打开入口文档，可在每次确认导入前调整。
    pub import_open_after: Option<bool>,
    /// 导出 PDF 的纸张尺寸，未设置时跟随当前预设。
    pub export_pdf_page_size: Option<PdfPageSize>,
    /// 导出 PDF 时是否写入书签目录大纲（`/Outlines`），未设置时跟随当前预设。
    pub export_pdf_include_outline: Option<bool>,
    /// 导出 PDF 时是否在页脚展示页码与页眉页脚，未设置时跟随当前预设。
    pub export_pdf_header_footer: Option<bool>,
    /// 导出 PNG 长图时的像素缩放倍率，未设置时跟随当前预设。
    pub export_image_scale: Option<ExportImageScale>,
    /// 导出 HTML 时是否内联样式与图片资源，未设置时跟随当前预设。
    pub export_html_inline_assets: Option<bool>,
    /// 导出 HTML 时是否在左侧生成可跳转的标题目录，未设置时跟随当前预设。
    pub export_html_include_outline: Option<bool>,
    /// 导出标准 Markdown 时如何处理 YAML Front Matter，未设置时跟随当前预设。
    pub export_markdown_front_matter: Option<FrontMatterExport>,
    /// 导出标准 Markdown 时是否将 `[[WikiLink]]` 转为标准相对链接，未设置时跟随当前预设。
    pub export_markdown_wikilinks_to_relative: Option<bool>,
    /// 文档导出成功完成后的默认动作（仅提示 / 在文件管理器中显示 / 打开导出文件），默认为仅提示。
    pub export_after_action: Option<ExportAfterAction>,
    /// 外部 Pandoc 可执行文件路径（为空时由系统按 PATH 探测）。
    pub export_pandoc_path: Option<String>,
    /// 外部或云端同步发生并发修改时的默认冲突处理策略，默认自动合并非冲突段落。
    pub sync_conflict_policy: Option<SyncConflictPolicy>,
}

impl Config {
    /// Save a named document after the user stops typing.
    pub fn save_after_idle(&self) -> bool {
        self.auto_save.unwrap_or(AutoSave::AfterDelay) == AutoSave::AfterDelay
    }

    /// Idle delay in milliseconds for named documents.
    pub fn auto_save_delay_ms(&self) -> u32 {
        self.auto_save_delay
            .unwrap_or(Self::DEFAULT_AUTO_SAVE_DELAY)
    }

    /// Save the previous document when navigating to a different one.
    pub fn save_on_switch(&self) -> bool {
        self.save_on_switch
            .unwrap_or(self.auto_save == Some(AutoSave::OnFocusChange))
    }

    /// Retain the legacy focus trigger until the user chooses the independent switches.
    pub fn legacy_focus_save(&self) -> bool {
        self.auto_save == Some(AutoSave::OnFocusChange) && self.save_on_switch.is_none()
    }

    /// Remote Markdown images require an explicit user opt-in.
    pub fn remote_images_enabled(&self) -> bool {
        self.markdown_remote_images == Some(true)
    }

    /// 编辑区字号的合法范围（点）。
    ///
    /// 超出范围的值在读入时忽略并报告；上下限为经验值。
    pub const EDITOR_SIZE_RANGE: std::ops::RangeInclusive<f32> = 8.0..=32.0;
    /// 界面字号的合法范围（点）。
    ///
    /// 超出范围的值在读入时忽略并报告；上下限为经验值。
    pub const UI_SIZE_RANGE: std::ops::RangeInclusive<f32> = 8.0..=24.0;
    /// 毛玻璃透明度的合法范围（百分比）。
    pub const SIDEBAR_TRANSPARENCY_RANGE: std::ops::RangeInclusive<f32> = 0.0..=100.0;
    /// 界面缩放的合法范围（百分比）。
    ///
    /// 下限时 13 点的界面文字约为 9 点，仍可辨认；上限时 4K 屏幕在系统缩放为 100% 的情况下，
    /// 界面与 1080p 屏幕上的原始大小相同。超出范围的值在读入时忽略并报告，小数取整。
    pub const ZOOM_RANGE: std::ops::RangeInclusive<f32> = 70.0..=200.0;
    /// 默认的字重。
    pub const FONT_WEIGHT: u16 = 400;
    /// 制表符长度的合法范围（空格数）。
    ///
    /// 超出范围的值在读入时忽略并报告；上下限为经验值。
    pub const TAB_WIDTH_RANGE: std::ops::RangeInclusive<f32> = 1.0..=16.0;
    /// Default idle time before writing the original file, in milliseconds.
    pub const DEFAULT_AUTO_SAVE_DELAY: u32 = Self::IMMEDIATE_AUTO_SAVE_DELAY;
    /// Coalesce edits within a short burst even in immediate mode.
    pub const IMMEDIATE_AUTO_SAVE_DELAY: u32 = 10;
    /// Accepted idle delays in milliseconds.
    pub const AUTO_SAVE_DELAY_RANGE: std::ops::RangeInclusive<f32> =
        Self::IMMEDIATE_AUTO_SAVE_DELAY as f32..=600_000.0;
    /// 终端回滚缓冲行数的合法范围。
    ///
    /// 超出范围的值在读入时忽略并报告；上限 1000000 行为经验值，避免回滚缓冲占用过多内存。
    pub const SCROLLBACK_RANGE: std::ops::RangeInclusive<f32> = 0.0..=1_000_000.0;
    /// 终端最低对比度的合法范围（WCAG 对比度，1 和 0 都表示不保护）。
    ///
    /// 上限 21 是 WCAG 对比度的最大值，即黑底白字之比。
    pub const CONTRAST_RANGE: std::ops::RangeInclusive<f32> = 0.0..=21.0;
    /// Markdown 编辑器字体大小的合法范围（逻辑像素）。
    pub const MARKDOWN_FONT_SIZE_RANGE: std::ops::RangeInclusive<f32> = 12.0..=28.0;
    /// Markdown 编辑器默认字号（逻辑像素）。
    pub const MARKDOWN_FONT_SIZE: f32 = 16.0;
    /// Markdown 正文行高倍数的合法范围。
    pub const LINE_HEIGHT_RANGE: std::ops::RangeInclusive<f32> = 1.0..=2.8;
    /// Markdown 内容宽度的合法范围（逻辑像素）。
    pub const CONTENT_WIDTH_RANGE: std::ops::RangeInclusive<f32> = 400.0..=2400.0;
    /// Markdown 段落间距的合法范围（em）。
    pub const PARAGRAPH_SPACING_RANGE: std::ops::RangeInclusive<f32> = 0.0..=3.0;
    /// Markdown 正文段落首行缩进字符数合法范围（`0` 表示关闭）。
    pub const FIRST_LINE_INDENT_RANGE: std::ops::RangeInclusive<f32> = 0.0..=8.0;
    /// Markdown 正文字重的合法范围。
    pub const MARKDOWN_FONT_WEIGHT_RANGE: std::ops::RangeInclusive<f32> = 300.0..=500.0;
    /// Markdown 正文字间距的合法范围（em）。
    pub const LETTER_SPACING_RANGE: std::ops::RangeInclusive<f32> = -0.05..=0.20;

    /// 返回生效的 Markdown 专注模式（默认 [`FocusMode::Off`]）。
    pub fn markdown_focus_mode(&self) -> FocusMode {
        self.markdown_focus.unwrap_or_default()
    }

    /// 返回生效的启动行为：优先读取 [`Config::startup_behavior`]；若未设置且存在旧版
    /// `restoreFolder: false`，映射为 [`StartupBehavior::StartPage`]；否则默认为
    /// [`StartupBehavior::RestoreFilesAndFolders`]。
    pub fn effective_startup_behavior(&self) -> StartupBehavior {
        if let Some(behavior) = self.startup_behavior {
            return behavior;
        }
        if self.restore_folder == Some(false) {
            return StartupBehavior::StartPage;
        }
        StartupBehavior::default()
    }

    /// 读取用户级配置，返回配置和读取过程中发现的问题（可能有多条）。
    ///
    /// 配置文件不存在或无法确定配置路径时返回默认值；内容无法理解的部分同样退回默认值，
    /// 原因写入问题列表，由调用方提示用户。
    pub fn load() -> (Config, Vec<String>) {
        match config_path() {
            Some(path) => Config::load_from(&path),
            None => (Config::default(), Vec::new()),
        }
    }

    /// 读取指定文件中的配置，返回值含义同 [`Config::load`]。
    ///
    /// 文件不存在时返回默认值，不报告问题。
    pub fn load_from(path: &Path) -> (Config, Vec<String>) {
        match plinth_backend::fs::read_to_string(path) {
            Ok(text) => Config::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Config::default(), Vec::new()),
            Err(e) => (
                Config::default(),
                vec![t!("config-read-failed", error = e.to_string())],
            ),
        }
    }

    /// Read shared settings without creating metadata or editing Git rules.
    /// Missing settings return None. Rejected files and malformed values return diagnostics.
    pub fn load_project(root: &Path) -> Option<(Config, Vec<String>)> {
        match crate::WorkspaceLayout::new(root).read_config() {
            Ok(text) => Some(Config::parse_project(&text?)),
            Err(e) => {
                let problem = t!("config-project-read-failed", error = e.to_string());
                Some((Config::default(), vec![problem]))
            }
        }
    }

    /// Compatibility alias. All project reads are side-effect free.
    pub fn load_project_readonly(root: &Path) -> Option<(Config, Vec<String>)> {
        Self::load_project(root)
    }

    /// 解析项目配置的内容，规则见 [`Config::load_project`]。
    pub(crate) fn parse_project(text: &str) -> (Config, Vec<String>) {
        let mut config = Config::default();
        let mut problems = Vec::new();
        let root = Json::parse_jsonc(text);
        let Some(object) = root.as_ref().and_then(|(root, _)| root.as_object()) else {
            problems.push(t!("config-project-invalid-json").to_owned());
            return (config, problems);
        };
        for (key, value) in object {
            match key.as_str() {
                "format" => {
                    Self::read_section(&mut config, "format", Self::FORMAT, value, &mut problems);
                }
                "attribution" => {}
                "experimental"
                    if value
                        .as_object()
                        .is_some_and(|fields| fields.keys().all(|key| key == "agent")) => {}
                "markdown" => {
                    Self::read_section(
                        &mut config,
                        "markdown",
                        Self::PROJECT_MARKDOWN,
                        value,
                        &mut problems,
                    );
                }
                "$schema" => {}
                _ => {
                    problems.push(t!("config-project-unsupported-key", key = key.as_str()));
                }
            }
        }
        (config, problems)
    }

    /// 把相对 `base`（上次读入或写出该文件时的配置）修改过的项写入指定文件，目录不存在时先创建。
    ///
    /// 其余内容按文件当前的内容保留，其他位置在程序运行期间手动修改的设置不会被覆盖。原文件无法
    /// 解析或含有注释时，先原样另存为同目录下的 `config.json.bak`，再写出 `self` 的全部设置。
    ///
    /// # Errors
    ///
    /// 原文件无法读取、备份失败、目录创建失败、没有写权限或磁盘错误时返回 `std::io::Error`。
    pub fn save_to(&self, path: &Path, base: &Config) -> std::io::Result<Saved> {
        let old = match plinth_backend::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let root = if old.trim_ascii().is_empty() {
            Some((Json::Object(BTreeMap::new()), false))
        } else {
            std::str::from_utf8(&old).ok().and_then(Json::parse_jsonc)
        };
        let original = root.as_ref().and_then(|(root, _)| root.as_object());
        let comments = root.as_ref().is_some_and(|&(_, comments)| comments);

        let mut backup = None;
        if original.is_none() || comments {
            let path = path.with_extension("json.bak");
            // 备份写到一半失败时，上次可用的 .bak 也必须保留。不要跟随备份路径的链接。
            match plinth_backend::fs::symlink_metadata(&path) {
                Ok(meta) if !meta.is_file() => return Err(std::io::ErrorKind::InvalidInput.into()),
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            write_atomic_bytes(&path, &old)?;
            backup = Some(Backup { path, comments });
        }
        let text = self.render(original.map(|root| (root, base)));
        write_atomic(path, &text)?;
        Ok(Saved {
            config: Config::parse(&text).0,
            backup,
        })
    }

    /// 把工作区 `.plinth/config.json` 中的 `markdown.imageFolder` 设为 `folder`（`None` 或空串时移除），
    /// 同时保留其他配置节与键值。
    ///
    /// # Errors
    ///
    /// 路径包含保留目录 `.plinth`、初始化目录或读写配置失败时返回 `std::io::Error`。
    pub fn save_project_image_folder(root: &Path, folder: Option<&str>) -> std::io::Result<()> {
        Self::save_project_image_folder_at(
            root,
            folder,
            crate::files::local_history_dir().as_deref(),
        )
    }

    fn save_project_image_folder_at(
        root: &Path,
        folder: Option<&str>,
        history: Option<&Path>,
    ) -> std::io::Result<()> {
        // A shared setting may later be opened on a platform with different separators.
        if folder.is_some_and(|path| {
            path.trim()
                .split('\\')
                .any(|part| plinth_backend::is_workspace_metadata(Path::new(part)))
        }) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        Self::save_project_image_value(root, "imageFolder", folder, history)
    }

    /// Update an existing workspace filename override without rewriting unrelated settings.
    ///
    /// # Errors
    /// Returns the read, backup or write error if the project config could not be safely updated.
    pub fn save_project_image_name(root: &Path, name: Option<&str>) -> std::io::Result<()> {
        Self::save_project_image_value(
            root,
            "imageName",
            name,
            crate::files::local_history_dir().as_deref(),
        )
    }

    fn save_project_image_value(
        root: &Path,
        key: &str,
        value: Option<&str>,
        history: Option<&Path>,
    ) -> std::io::Result<()> {
        let layout = crate::WorkspaceLayout::new(root);
        let clean = value.map(str::trim).filter(|s| !s.is_empty());
        layout.update_config(|old| {
            let parsed = if old.trim_ascii().is_empty() {
                Some((Json::Object(BTreeMap::new()), false))
            } else {
                std::str::from_utf8(old).ok().and_then(Json::parse_jsonc)
            };
            let Some((Json::Object(mut root_map), comments)) = parsed else {
                return Err(std::io::ErrorKind::InvalidData.into());
            };
            let mut markdown = match root_map.remove("markdown") {
                None => BTreeMap::new(),
                Some(Json::Object(map)) => map,
                Some(_) => return Err(std::io::ErrorKind::InvalidData.into()),
            };
            match clean {
                Some(value) if markdown.get(key).and_then(Json::as_str) == Some(value) => {
                    return Ok(None);
                }
                Some(value) => {
                    if value.len() > crate::workspace::CONFIG_LIMIT {
                        return Err(std::io::ErrorKind::FileTooLarge.into());
                    }
                    markdown.insert(key.to_owned(), Json::String(value.to_owned()));
                }
                None if markdown.remove(key).is_none() => return Ok(None),
                None => {}
            }
            if !markdown.is_empty() {
                root_map.insert("markdown".to_owned(), Json::Object(markdown));
            }

            let mut text = String::new();
            Json::Object(root_map)
                .write_limited(&mut text, 0, crate::workspace::CONFIG_LIMIT - 1)
                .ok_or(std::io::ErrorKind::FileTooLarge)?;
            text.push('\n');
            if comments {
                let history = history.ok_or(std::io::ErrorKind::NotFound)?;
                let dir = crate::local_history::snapshot_dir(history, &layout.config_path());
                crate::files::ensure_private_dir(&dir)?;
                let backup = dir.join("config.json.bak");
                match plinth_backend::fs::symlink_metadata(&backup) {
                    Ok(meta) if !meta.is_file() => {
                        return Err(std::io::ErrorKind::InvalidInput.into());
                    }
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                    _ => {}
                }
                crate::files::write_atomic_bytes(&backup, old)?;
            }
            Ok(Some(text))
        })
    }
}

/// [`Config::save_to`] 的结果。
#[derive(Debug, PartialEq)]
pub struct Saved {
    /// 写入后文件中的配置：修改过的项是新值，其余项取自文件，可能刚在其他位置被手动修改过。
    ///
    /// 调用方改用写入后的配置，并以它作为下次写回时的 `base`。
    pub config: Config,
    /// 写入前另存的原文件：位置和原因；没有另存时为 `None`。
    pub backup: Option<Backup>,
}

/// 返回用户级配置文件的路径；无法确定用户目录时返回 `None`。
///
/// - macOS：`~/Library/Application Support/Plinth/config.json`
/// - Linux：`$XDG_CONFIG_HOME/plinth/config.json`，未设置时为 `~/.config/plinth/config.json`
/// - Windows：`%APPDATA%\Plinth\config.json`，未设置时使用 `HOME` 环境变量指向的目录；便携版放在
///   便携数据目录中（见 [`crate::files::portable_dir`]）
///
/// 不读取系统级配置（如 `/etc/plinth/config.json`）：只支持用户级配置。
pub fn config_path() -> Option<PathBuf> {
    let dir = config_dir()?;
    Some(dir.join("config.json"))
}

/// 返回项目配置文件的路径：`root`（打开的目录）下的 `.plinth/config.json`。
#[cfg(test)]
pub(crate) fn project_config_path(root: &Path) -> PathBuf {
    crate::workspace::WorkspaceLayout::new(root).config_path()
}

#[cfg(test)]
mod tests;
