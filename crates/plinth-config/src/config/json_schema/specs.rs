//! 配置文件各字段的 Schema 元数据规格表。

use super::ConfigValueKind;
use crate::config::*;

pub(super) struct Spec {
    pub(super) key: &'static str,
    pub(super) kind: ConfigValueKind,
    pub(super) description: &'static str,
    pub(super) default_value: Option<Json>,
    pub(super) enum_values: Vec<&'static str>,
    pub(super) range: Option<(f64, f64)>,
    pub(super) deprecated: bool,
}

fn motion(effect: Motion, description: &'static str) -> Spec {
    b(effect.key(), effect.default_enabled(), description)
}

fn b(key: &'static str, default: impl Into<Option<bool>>, description: &'static str) -> Spec {
    Spec {
        key,
        kind: ConfigValueKind::Boolean,
        description,
        default_value: default.into().map(Json::Bool),
        enum_values: Vec::new(),
        range: None,
        deprecated: false,
    }
}

fn s(key: &'static str, default: Option<&str>, description: &'static str) -> Spec {
    Spec {
        key,
        kind: ConfigValueKind::String,
        description,
        default_value: default.map(|d| Json::String(d.to_owned())),
        enum_values: Vec::new(),
        range: None,
        deprecated: false,
    }
}

fn n(
    key: &'static str,
    kind: ConfigValueKind,
    default: Option<f32>,
    range: std::ops::RangeInclusive<f32>,
    description: &'static str,
) -> Spec {
    Spec {
        key,
        kind,
        description,
        default_value: default.map(schema::decimal).map(Json::Number),
        enum_values: Vec::new(),
        range: Some((
            schema::decimal(*range.start()),
            schema::decimal(*range.end()),
        )),
        deprecated: false,
    }
}

fn e(
    key: &'static str,
    default: Option<&str>,
    values: Vec<&'static str>,
    description: &'static str,
) -> Spec {
    Spec {
        key,
        kind: ConfigValueKind::String,
        description,
        default_value: default.map(|d| Json::String(d.to_owned())),
        enum_values: values,
        range: None,
        deprecated: false,
    }
}

fn arr(key: &'static str, description: &'static str) -> Spec {
    Spec {
        key,
        kind: ConfigValueKind::StringArray,
        description,
        default_value: Some(Json::Array(Vec::new())),
        enum_values: Vec::new(),
        range: None,
        deprecated: false,
    }
}

fn map(key: &'static str, description: &'static str) -> Spec {
    Spec {
        key,
        kind: ConfigValueKind::StringMap,
        description,
        default_value: None,
        enum_values: Vec::new(),
        range: None,
        deprecated: false,
    }
}

fn deprecated(key: &'static str, kind: ConfigValueKind, description: &'static str) -> Spec {
    Spec {
        key,
        kind,
        description,
        default_value: None,
        enum_values: Vec::new(),
        range: None,
        deprecated: true,
    }
}

fn enum_names<T: Copy>(all: &[T], name_fn: fn(T) -> &'static str) -> Vec<&'static str> {
    all.iter().copied().map(name_fn).collect()
}

pub(super) fn section_specs() -> Vec<(&'static str, &'static str, Vec<Spec>)> {
    vec![
        (
            "editor",
            "Editor typography, viewport behavior, auto-save, and window startup preferences. 编辑器排版、视图、自动保存与窗口启动设置。",
            vec![
                s(
                    "font",
                    None,
                    "Editor monospace font family name or font file path. 编辑区等宽字体名称或字体文件路径。",
                ),
                s(
                    "latinFont",
                    None,
                    "General mode code font for Latin, Greek and Cyrillic. 通用模式的代码西文字体。",
                ),
                s(
                    "cjkFont",
                    None,
                    "General mode CJK code font. 通用模式的代码中日韩字体。",
                ),
                n(
                    "size",
                    ConfigValueKind::Number,
                    None,
                    Config::EDITOR_SIZE_RANGE,
                    "Editor font size in points (8–32). 编辑区字号（点，8–32）。",
                ),
                n(
                    "tabWidth",
                    ConfigValueKind::Integer,
                    Some(4.0),
                    Config::TAB_WIDTH_RANGE,
                    "Tab display width in spaces (integer 1–16). 制表符显示宽度（空格数，整数 1–16）。",
                ),
                Spec {
                    kind: ConfigValueKind::StringWithBooleanAlias,
                    ..e(
                        "autoSave",
                        Some(AutoSave::AfterDelay.name()),
                        enum_names(&AutoSave::ALL, AutoSave::name),
                        "Save after an idle period by default. Legacy true means onFocusChange and false means off. 默认停笔后保存。旧值 true 表示失焦保存，false 表示关闭。",
                    )
                },
                n(
                    "autoSaveDelay",
                    ConfigValueKind::Integer,
                    Some(Config::DEFAULT_AUTO_SAVE_DELAY as f32),
                    Config::AUTO_SAVE_DELAY_RANGE,
                    "Idle delay in milliseconds before saving the original file in afterDelay mode. 停止输入后自动保存到原文件的延迟（毫秒）。",
                ),
                b(
                    "saveOnSwitch",
                    None,
                    "Save when switching documents. Defaults to on only in legacy onFocusChange mode. 切换文档时保存。未设置时仅旧版失焦保存模式开启。",
                ),
                b(
                    "hotExit",
                    true,
                    "Skip the save prompt on quit only for drafts verified as recoverable. 热退出时仅对已确认可恢复的草稿跳过保存询问。",
                ),
                b(
                    "confirmClose",
                    false,
                    "Prompt for confirmation before closing a window or quitting. 关闭窗口或退出前是否确认。",
                ),
                b(
                    "restoreFolder",
                    None,
                    "Legacy setting. If startupBehavior is unset, false shows the start page. 旧版开关。未设置 startupBehavior 时，false 表示显示开始页。",
                ),
                e(
                    "startupBehavior",
                    Some(StartupBehavior::default().name()),
                    enum_names(&StartupBehavior::ALL, StartupBehavior::name),
                    "When launched without a path, show the start page (new-file), restore folders, or restore folders and files. 未指定路径时，显示开始页（new-file）、恢复文件夹或同时恢复文件和文件夹。",
                ),
                e(
                    "externalFileOpen",
                    Some(ExternalFileOpen::Standalone.name()),
                    enum_names(&ExternalFileOpen::ALL, ExternalFileOpen::name),
                    "How files opened externally outside the active workspace open: standalone, new-tab, or new-window. 外部单文件打开方式。",
                ),
                b(
                    "quitOnLastWindowClose",
                    false,
                    "Quit the app automatically on macOS when the last window closes. macOS 关闭最后一个窗口时自动退出应用。",
                ),
                s(
                    "defaultFileLocation",
                    None,
                    "Default folder for the start page and file dialogs. 开始页和文件对话框使用的默认文件夹。",
                ),
                b(
                    "openFolderInNewWindow",
                    None,
                    "Open another folder in a new window. If unset, ask which window to use. 在新窗口打开另一个文件夹。未设置时询问使用哪个窗口。",
                ),
                e(
                    "dropFolder",
                    Some(FolderDrop::Ask.name()),
                    enum_names(&FolderDrop::ALL, FolderDrop::name),
                    "Action when dropping a folder onto an open workspace window: ask, add, or open. 拖入目录处理方式。",
                ),
                b(
                    "stickyScroll",
                    true,
                    "Pin enclosing headings/functions/classes at the top while scrolling. 滚动时顶部固定标题或作用域（粘性滚动）。",
                ),
                b(
                    "wordWrap",
                    None,
                    "Wrap long lines to fit the editor. Defaults to on in source views and off in diffs. 长行按编辑区宽度折行显示。未设置时源码视图开启，差异视图关闭。",
                ),
                b(
                    "wholeLines",
                    false,
                    "Render extremely long lines completely instead of truncating previews. 超长行完整渲染。",
                ),
                b(
                    "minimap",
                    false,
                    "Show code/document minimap on the right side of the editor. 在编辑区右侧显示缩略图。",
                ),
                b(
                    "smoothScrolling",
                    true,
                    "Smoothly animate mouse wheel scrolling. 鼠标滚轮平滑滚动。",
                ),
                b(
                    "outline",
                    true,
                    "Show document outline panel in the sidebar. 在侧栏显示文档大纲。",
                ),
                e(
                    "renderWhitespace",
                    Some(RenderWhitespace::Selection.name()),
                    enum_names(&RenderWhitespace::ALL, RenderWhitespace::name),
                    "When to render whitespace dots/arrows: none, selection, trailing, or all. 空白字符显示策略。",
                ),
                b(
                    "diffInline",
                    false,
                    "Render diffs inline vertically instead of side-by-side. 差异对比采用单栏上下内联视图。",
                ),
                Spec {
                    kind: ConfigValueKind::StringWithBooleanAlias,
                    ..e(
                        "lineNumbers",
                        Some(LineNumbers::Sparse.name()),
                        enum_names(&LineNumbers::ALL, LineNumbers::name),
                        "Line numbers in the source editor gutter: sparse (default, reveals on hover in Markdown source), all, or off (booleans true/false also accepted). 源码编辑区行号显示策略：sparse（默认，Markdown 源码稀疏显示并在悬停时显影）、all（逐行）或 off（关闭），兼容布尔值。",
                    )
                },
                b(
                    "statusBar",
                    true,
                    "Show window status bar. 显示窗口状态栏。",
                ),
                b(
                    "restoreWindow",
                    true,
                    "Restore previous window position and size on launch. 启动时恢复上次窗口大小和位置。",
                ),
            ],
        ),
        (
            "ui",
            "User interface layout, tabs, icons, sidebar, accent color, and scaling. 界面布局、标签栏、图标、侧栏密度、强调色与缩放。",
            vec![
                s(
                    "font",
                    None,
                    "UI font family for sidebar, tabs, and status bar. 界面字体（侧栏、标签、状态栏）。",
                ),
                s(
                    "latinFont",
                    None,
                    "General mode interface font for Latin, Greek and Cyrillic. 通用模式的界面西文字体。",
                ),
                s(
                    "cjkFont",
                    None,
                    "General mode CJK interface font. 通用模式的界面中日韩字体。",
                ),
                b(
                    "advancedFonts",
                    false,
                    "Use advanced font lists without the general mode overrides. 使用高级字体列表，暂停通用模式的分语种字体设置。",
                ),
                b(
                    "animations",
                    true,
                    "Enable UI transition animations (follows OS reduce-motion if unset). 界面过渡动画开关。",
                ),
                motion(Motion::ScrollBounce, "Scroll bounce. 滚动回弹。"),
                motion(Motion::SmoothScroll, "Smooth scrolling. 平滑滚动。"),
                motion(Motion::CaretGlide, "Glide to click. 点击时光标滑动。"),
                motion(Motion::TableDrag, "Table dragging. 表格拖拽。"),
                motion(Motion::Reorder, "Drag to reorder. 拖拽排序。"),
                motion(Motion::Highlight, "Selection highlight. 选中高亮滑动。"),
                motion(Motion::Fold, "Expand and collapse. 展开与折叠。"),
                motion(Motion::Sidebar, "Sidebar transitions. 侧栏切换。"),
                b(
                    "sidebarVibrancy",
                    false,
                    "Enable frosted glass for the workspace sidebar, window frame, and settings sidebar on macOS (off by default; disabled in full screen or when Reduce Transparency is on). 在 macOS 上为工作区侧栏、窗口外缘和设置侧栏启用毛玻璃效果（默认关闭；全屏或开启系统「降低透明度」时自动停用）。",
                ),
                n(
                    "sidebarTransparency",
                    ConfigValueKind::Integer,
                    None,
                    Config::SIDEBAR_TRANSPARENCY_RANGE,
                    "Frosted glass transparency on macOS (0–100%, defaults to 80% in light themes and 60% in dark themes). macOS 毛玻璃透明度（0–100%，浅色主题默认 80%，深色主题默认 60%）。",
                ),
                b(
                    "persistentTabs",
                    false,
                    "Always keep the tab bar visible even for a single open document. 始终显示标签栏。",
                ),
                e(
                    "layoutPreset",
                    Some(LayoutPreset::Document.name()),
                    enum_names(&LayoutPreset::ALL, LayoutPreset::name),
                    "Workspace layout preset: minimal, document, or workbench. 界面布局预设：极简沉浸、清透文档、全面工作台。",
                ),
                e(
                    "editorSurface",
                    Some(SurfaceStyle::Theme.name()),
                    enum_names(&SurfaceStyle::ALL, SurfaceStyle::name),
                    "Editor surface in the writing workspace. 主区域外观。",
                ),
                e(
                    "sidebarSurface",
                    Some(SurfaceStyle::Theme.name()),
                    enum_names(&SurfaceStyle::ALL, SurfaceStyle::name),
                    "Docked left sidebar surface. 固定左栏外观。",
                ),
                e(
                    "rightSidebarSurface",
                    Some(SurfaceStyle::Theme.name()),
                    enum_names(&SurfaceStyle::ALL, SurfaceStyle::name),
                    "Legacy setting, ignored. The right sidebar is flat. 旧版兼容项，右侧栏固定平铺。",
                ),
                arr(
                    "rightSidebarTools",
                    "Visible right sidebar tools in order (outline, links, tags, properties, history, plugin:<extension>/<panel> or legacy plugins). Empty uses defaults. 右侧工具的显示顺序，留空使用默认顺序。",
                ),
                e(
                    "tabBarMode",
                    Some(TabBarMode::MultiOnly.name()),
                    enum_names(&TabBarMode::ALL, TabBarMode::name),
                    "Top bar tab visibility mode: multi-only (breadcrumb for single doc) or always. 顶栏标签页显示模式。",
                ),
                e(
                    "tabStyle",
                    None,
                    enum_names(&TabStyle::ALL, TabStyle::name),
                    "Tab shape. Omit to use the theme. 标签页样式，省略时跟随主题。",
                ),
                e(
                    "iconStyle",
                    Some(IconStyle::Smart.name()),
                    enum_names(&IconStyle::ALL, IconStyle::name),
                    "Legacy UI icon style retained for older versions. 仅供旧版本读取的界面图标风格。",
                ),
                e(
                    "fileIcons",
                    Some(FileIcons::default().name()),
                    enum_names(&FileIcons::ALL, FileIcons::name),
                    "Icon source. System file icons are available on macOS. 图标来源，系统文件图标仅适用于 macOS。",
                ),
                s(
                    "fileIconTheme",
                    None,
                    "Installed icon theme (plugin:theme). 已安装的图标主题。",
                ),
                b(
                    "showFileIcons",
                    true,
                    "Show file and folder icons without changing the icon theme. 显示文件和文件夹图标，不影响界面图标。",
                ),
                b(
                    "hideMarkdownExtension",
                    true,
                    "Hide .md / .markdown suffixes in the writing workspace sidebar. 在写作工作区侧栏隐藏 Markdown 扩展名。",
                ),
                e(
                    "treeMenuStyle",
                    Some(TreeMenuStyle::NoteFirst.name()),
                    enum_names(&TreeMenuStyle::ALL, TreeMenuStyle::name),
                    "Sidebar context menu layout: note-first or file-explorer. 侧栏文件树右键菜单风格。",
                ),
                e(
                    "treeDoubleClick",
                    Some(TreeDoubleClick::StandaloneWindow.name()),
                    enum_names(&TreeDoubleClick::ALL, TreeDoubleClick::name),
                    "Where a note opens when double-clicked in the sidebar: standalone-window or current-window. 侧栏双击文件打开位置。",
                ),
                b(
                    "menuBar",
                    false,
                    "Show application menus in the custom title bar on Windows and Linux. 在 Windows 和 Linux 的自绘标题栏中显示横向菜单。",
                ),
                b(
                    "menuButton",
                    true,
                    "Show top-left hamburger menu button on Windows/Linux. 在顶栏左上角显示主菜单按钮（Windows/Linux）。",
                ),
                b(
                    "nativeMenus",
                    true,
                    "Use native macOS menus for context menus and single-choice pop-ups. Disable to use themed in-window menus. 在 macOS 上使用系统原生右键与下拉菜单，关闭后使用跟随主题的窗口内菜单。",
                ),
                b(
                    "sidebarAutoPeek",
                    true,
                    "Legacy sidebar auto-peek setting. Preserved without affecting the sidebar. 旧版侧栏贴边预览设置，仅保留读写兼容性。",
                ),
                e(
                    "sidebarDensity",
                    Some(UiDensity::Comfortable.name()),
                    enum_names(&UiDensity::ALL, UiDensity::name),
                    "Sidebar & outline row density: compact or comfortable. 侧栏与大纲行距密度：紧凑或舒适。",
                ),
                e(
                    "outlineSide",
                    Some(OutlineSide::Left.name()),
                    enum_names(&OutlineSide::ALL, OutlineSide::name),
                    "Document outline dock position: left sidebar or right inspector. 文档大纲停靠位置：左侧栏或编辑区右侧。",
                ),
                s(
                    "accentColor",
                    None,
                    "Custom UI accent hex color (#RRGGBB); follows active theme if unset. 自定义界面强调色（#RRGGBB）。",
                ),
                e(
                    "wordCountUnit",
                    Some(WordCountUnit::Words.name()),
                    enum_names(&WordCountUnit::ALL, WordCountUnit::name),
                    "Word/character counting mode: words, characters, or characters-with-spaces. 字数统计口径。",
                ),
                b(
                    "statusBarShowWords",
                    true,
                    "Show word count in the status bar. 状态栏显示字数统计。",
                ),
                b(
                    "statusBarShowLines",
                    false,
                    "Show line count in the status bar. 状态栏显示行数。",
                ),
                b(
                    "statusBarShowReadTime",
                    true,
                    "Show estimated reading time in the status bar. 状态栏显示预计阅读时间。",
                ),
                b(
                    "statusBarShowModified",
                    false,
                    "Show last modified date in the status bar. 状态栏显示修改日期。",
                ),
                b(
                    "statusBarShowCreated",
                    false,
                    "Show creation date in the status bar. 状态栏显示创建日期。",
                ),
                e(
                    "statusBarDateFormat",
                    Some(StatusBarDateFormat::Relative.name()),
                    enum_names(&StatusBarDateFormat::ALL, StatusBarDateFormat::name),
                    "Date display format in status bar: relative, short, full, or date. 状态栏日期格式。",
                ),
                b(
                    "developerMode",
                    false,
                    "Show the developer performance overlay in the desktop editor. 在桌面编辑器中显示开发者性能面板。",
                ),
                b(
                    "markdownInputTrace",
                    false,
                    "Show recent Markdown actions in desktop developer mode. 桌面开发者模式下显示最近的 Markdown 操作。",
                ),
                b(
                    "markdownLayoutGuides",
                    false,
                    "Show Markdown layout guides in desktop developer mode. 桌面开发者模式下显示 Markdown 排版标尺。",
                ),
                deprecated(
                    "perfHud",
                    ConfigValueKind::Boolean,
                    "Deprecated and ignored. Use ui.developerMode. 已废弃，请使用 ui.developerMode。",
                ),
                n(
                    "size",
                    ConfigValueKind::Number,
                    None,
                    Config::UI_SIZE_RANGE,
                    "UI font size in points (8–24). 界面字号（点，8–24）。",
                ),
                n(
                    "zoom",
                    ConfigValueKind::Integer,
                    Some(100.0),
                    Config::ZOOM_RANGE,
                    "Window zoom scale percentage (70–200). 界面缩放百分比（70–200）。",
                ),
                deprecated(
                    "fontWeight",
                    ConfigValueKind::Number,
                    "Deprecated and ignored (global font weight removed). 已废弃，忽略保留。",
                ),
                e(
                    "titleBarStyle",
                    Some("custom"),
                    vec!["custom", "native"],
                    "Window title bar style on Windows/Linux: custom or native. 窗口标题栏样式：自定义或系统原生。",
                ),
            ],
        ),
        (
            "statusBar",
            "Status bar mode and per-indicator visibility switches. 状态栏显示模式、分项开关与自动淡出行为。",
            vec![
                e(
                    "mode",
                    Some(StatusBarMode::Hidden.name()),
                    enum_names(&StatusBarMode::ALL, StatusBarMode::name),
                    "Status bar display mode: hidden, bar, or floating. 状态栏显示方式：隐藏、通栏、悬浮胶囊。",
                ),
                b(
                    "showPosition",
                    false,
                    "Show cursor heading/line/column position in the status bar. 状态栏显示光标位置（标题/行列）。",
                ),
                b(
                    "showSaveState",
                    true,
                    "Show document save status indicator. 状态栏显示保存状态。",
                ),
                b(
                    "showSpellCheck",
                    false,
                    "Show spell check toggle/status in the status bar. 状态栏显示拼写检查状态。",
                ),
                b(
                    "showEncoding",
                    false,
                    "Show file encoding and line ending in the status bar. 状态栏显示字符编码与换行符。",
                ),
                b(
                    "showBacklinks",
                    false,
                    "Show backlink count badge in the status bar. 状态栏显示反向链接计数。",
                ),
                b(
                    "showFocus",
                    false,
                    "Show Focus Mode quick toggle in the status bar. 状态栏显示专注模式快捷开关。",
                ),
                b(
                    "showTypewriter",
                    false,
                    "Show Typewriter Mode quick toggle in the status bar. 状态栏显示打字机模式快捷开关。",
                ),
                b(
                    "showTextDirection",
                    false,
                    "Show text direction (LTR/RTL) toggle in the status bar. 状态栏显示文字方向切换入口。",
                ),
                b(
                    "showSelection",
                    true,
                    "Show selection/total word count when text is selected. 有选区时状态栏显示「选区 / 全文」统计。",
                ),
                b(
                    "autoFade",
                    false,
                    "Fade out floating status bar when idle until hovered. 悬浮胶囊状态栏在未悬停时低透明淡出。",
                ),
            ],
        ),
        (
            "tree",
            "Sidebar file tree interaction preferences. 侧栏文件树交互设置。",
            vec![
                b(
                    "confirmDragAndDrop",
                    true,
                    "Ask confirmation before moving files via drag-and-drop. 拖拽移动文件前确认。",
                ),
                b(
                    "compactFolders",
                    true,
                    "Compact single-child nested directories into one row. 合并单子目录显示。",
                ),
                b(
                    "previewOnClick",
                    false,
                    "Open single-clicked files in a transient preview tab. 单击文件树条目时先以预览标签打开。",
                ),
            ],
        ),
        (
            "files",
            "File filtering, line endings, deletion policy, naming, sorting, and link updates. 文件过滤、换行符、删除去向、命名、排序与双链更新。",
            vec![
                arr(
                    "exclude",
                    "Glob patterns excluded from the file tree and search. 文件树与搜索排除的 glob 模式。",
                ),
                s(
                    "templatesFolder",
                    None,
                    "Workspace-relative folder containing Markdown templates (empty auto-detects .templates/ and templates/). 工作区内的模板目录（留空自动识别 .templates/ 和 templates/）。",
                ),
                s(
                    "templateDateFormat",
                    Some("YYYY-MM-DD"),
                    "Default Moment-style date format for template {{date}} and Insert Current Date. 模板日期占位符与插入当前日期的默认格式。",
                ),
                s(
                    "templateTimeFormat",
                    Some("HH:mm"),
                    "Default Moment-style time format for template {{time}} and Insert Current Time. 模板时间占位符与插入当前时间的默认格式。",
                ),
                b(
                    "rememberRecent",
                    true,
                    "Remember recently opened files and workspaces. 记住最近打开的文件与工作区。",
                ),
                e(
                    "visibility",
                    Some(FileTreeVisibility::Custom.name()),
                    enum_names(&FileTreeVisibility::ALL, FileTreeVisibility::name),
                    "File tree visibility filter: all, supported, or custom. 文件树显示范围。",
                ),
                b(
                    "showHidden",
                    false,
                    "Show hidden files in the sidebar. With visibility set to all, include system folders such as .git. 显示隐藏文件，选择全部时也显示 .git 等系统目录。",
                ),
                b(
                    "respectGitignore",
                    false,
                    "Hide files and folders ignored by .gitignore / .ignore rules. 遵循 .gitignore / .ignore 规则隐藏被忽略的文件与目录。",
                ),
                e(
                    "filterMode",
                    Some(FileFilterMode::Blacklist.name()),
                    enum_names(&FileFilterMode::ALL, FileFilterMode::name),
                    "Format filtering mode: blacklist (hide disabled categories) or whitelist (show only enabled categories and custom extensions). 格式筛选模式：黑名单或白名单。",
                ),
                b(
                    "showNotes",
                    true,
                    "Show note documents (.md, .txt, .org, etc.). 显示笔记文档。",
                ),
                b(
                    "showAttachments",
                    true,
                    "Show images, PDFs, Office documents, and other attachments. 显示附件与办公文档。",
                ),
                b(
                    "showConfig",
                    true,
                    "Show configuration files (.json, .toml, .yaml, .xml, etc.). 显示配置文件。",
                ),
                b(
                    "showCode",
                    true,
                    "Show source code files (.rs, .ts, .py, etc.). 显示源代码文件。",
                ),
                arr(
                    "customFormats",
                    "Custom file extensions for blacklist/whitelist filtering (e.g. excalidraw, csv). 自定义文件扩展名列表。",
                ),
                e(
                    "eol",
                    Some(DefaultEol::Lf.name()),
                    enum_names(&DefaultEol::ALL, DefaultEol::name),
                    "Default line ending for new files: lf or crlf. 新建文件默认换行符。",
                ),
                b(
                    "trimTrailingWhitespace",
                    false,
                    "Trim trailing whitespace on save unless overridden by .editorconfig. 保存时清除行尾空白，优先遵循 .editorconfig。",
                ),
                b(
                    "insertFinalNewline",
                    false,
                    "Ensure files end with a trailing newline on save. 保存时确保文件末尾有换行符。",
                ),
                b(
                    "confirmDelete",
                    true,
                    "Show confirmation dialog before deleting files. 删除文件前确认。",
                ),
                e(
                    "trashDestination",
                    Some(TrashDestination::SystemTrash.name()),
                    enum_names(&TrashDestination::ALL, TrashDestination::name),
                    "Where deleted files go: system-trash, workspace-trash (.trash/), or permanent. 删除去向。",
                ),
                e(
                    "defaultExtension",
                    Some(DefaultNoteExt::Md.name()),
                    enum_names(&DefaultNoteExt::ALL, DefaultNoteExt::name),
                    "Default extension for new notes: md, markdown, or txt. 新建笔记默认扩展名。",
                ),
                e(
                    "defaultFileName",
                    Some(DefaultFileName::Untitled.name()),
                    enum_names(&DefaultFileName::ALL, DefaultFileName::name),
                    "Suggested name when first saving an untitled note: untitled or heading. 未命名笔记默认建议文件名。",
                ),
                e(
                    "sortOrder",
                    Some(FileTreeSortOrder::NameAsc.name()),
                    enum_names(&FileTreeSortOrder::ALL, FileTreeSortOrder::name),
                    "File tree sorting order: name-asc, name-desc, modified-desc, or created-desc. 文件树排序方式。",
                ),
                e(
                    "autoUpdateLinks",
                    Some(LinkUpdatePolicy::Always.name()),
                    enum_names(&LinkUpdatePolicy::ALL, LinkUpdatePolicy::name),
                    "Update internal [[WikiLinks]] and relative links when renaming/moving files: always, ask, or never. 重命名/移动文件时更新内部链接策略。",
                ),
            ],
        ),
        (
            "markdown",
            "Markdown typography, first-line indent, focus/typewriter mode, CJK helpers, syntax extensions, math/mermaid, and image/attachment rules. Markdown 正文排版、首行缩进、专注/打字机模式、中文排版辅助、扩展语法、公式图表与图片规则。",
            vec![
                s(
                    "bodyFont",
                    None,
                    "Font list for Markdown text and headings. Defaults to the theme. Markdown 正文与标题字体列表，默认跟随主题。",
                ),
                s(
                    "latinFont",
                    None,
                    "General mode font for Latin, Greek and Cyrillic in Markdown text and headings. 通用模式的正文与标题西文字体。",
                ),
                s(
                    "cjkFont",
                    None,
                    "General mode CJK font for Markdown text and headings. 通用模式的正文与标题中日韩字体。",
                ),
                s(
                    "headingFont",
                    None,
                    "Legacy heading override. Cleared when the advanced body list changes. 兼容旧版的标题字体，修改高级正文字体列表后清除。",
                ),
                b(
                    "customFontSize",
                    false,
                    "Enable custom Markdown body font size instead of theme default. 启用自定义 Markdown 正文字号。",
                ),
                n(
                    "fontSize",
                    ConfigValueKind::Number,
                    Some(Config::MARKDOWN_FONT_SIZE),
                    Config::MARKDOWN_FONT_SIZE_RANGE,
                    "Custom Markdown body font size in logical px (12–28). Markdown 自定义正文字号（12–28）。",
                ),
                n(
                    "lineHeight",
                    ConfigValueKind::Number,
                    None,
                    Config::LINE_HEIGHT_RANGE,
                    "Markdown body line-height multiplier. Markdown 正文行高倍数。",
                ),
                n(
                    "contentWidth",
                    ConfigValueKind::Integer,
                    None,
                    Config::CONTENT_WIDTH_RANGE,
                    "Custom Markdown prose max width in logical px (400–2400). Markdown 编辑区正文最大宽度（像素，400–2400）。",
                ),
                n(
                    "paragraphSpacing",
                    ConfigValueKind::Number,
                    None,
                    Config::PARAGRAPH_SPACING_RANGE,
                    "Paragraph vertical spacing in em (0.0–3.0). 段落间距（em，0.0–3.0）。",
                ),
                n(
                    "firstLineIndent",
                    ConfigValueKind::Integer,
                    Some(0.0),
                    Config::FIRST_LINE_INDENT_RANGE,
                    "Top-level paragraph first-line indent in characters/em (integer 0–8, 0 disables). 正文段落首行缩进格数/字符数（整数 0–8，0 为关闭，如设为 4 即首行缩进四格）。",
                ),
                n(
                    "fontWeight",
                    ConfigValueKind::Integer,
                    Some(400.0),
                    Config::MARKDOWN_FONT_WEIGHT_RANGE,
                    "Body font weight override (integer 300–500, e.g. 350 Light, 400 Regular, 450 Medium). 正文字重（整数 300–500，如 350 偏细、400 标准、450 稍粗）。",
                ),
                n(
                    "letterSpacing",
                    ConfigValueKind::Number,
                    None,
                    Config::LETTER_SPACING_RANGE,
                    "Extra letter spacing in em. 正文附加字间距（em）。",
                ),
                b(
                    "remoteImages",
                    false,
                    "Load remote HTTP/HTTPS images in Markdown view. 联网加载 Markdown 远程图片。",
                ),
                b(
                    "lineNumbers",
                    false,
                    "Show source line numbers in the live Markdown gutter. Markdown 实时预览左侧显示原文行号。",
                ),
                b(
                    "outline",
                    true,
                    "Show heading navigation beside the Markdown preview; hover to expand, click to jump. 在 Markdown 预览左侧显示标题目录导航，鼠标停留展开，点击跳转。",
                ),
                b(
                    "codeLineNumbers",
                    false,
                    "Show line numbers and divider inside fenced code blocks. 代码块内部显示行号。",
                ),
                b(
                    "shortcuts",
                    true,
                    "Enable writing shortcuts (headings, lists, links) in Markdown source mode. Markdown 源码模式也启用写作快捷键。",
                ),
                Spec {
                    kind: ConfigValueKind::StringWithBooleanAlias,
                    ..e(
                        "focusMode",
                        Some(FocusMode::Off.name()),
                        enum_names(&FocusMode::ALL, FocusMode::name),
                        "Highlight the current sentence or paragraph. Legacy true means paragraph and false means off. 专注模式高亮当前句或段落。旧值 true 表示段落，false 表示关闭。",
                    )
                },
                b(
                    "typewriterMode",
                    false,
                    "Keep the active cursor line vertically centered (Typewriter Mode). 打字机模式（光标行居中）。",
                ),
                b(
                    "typewriterSyncFocus",
                    false,
                    "Automatically toggle Focus Mode together with Typewriter Mode. 打字机模式联动切换专注模式。",
                ),
                b(
                    "autoSpaceCjk",
                    false,
                    "Automatically insert spaces between CJK characters and ASCII letters/digits while typing. 中英文与数字之间自动加空格。",
                ),
                b(
                    "autoPairCjk",
                    true,
                    "Auto-pair Chinese brackets and quotation marks. 自动配对中文括号与引号。",
                ),
                b(
                    "cornerQuotes",
                    false,
                    "Convert Chinese quotes to corner quotes 「」/『』 while typing. 输入中文引号自动转为直角引号「」/『』。",
                ),
                b(
                    "cjkShortcuts",
                    true,
                    "Convert full-width CJK punctuation at line start (e.g. ＃, ＞) + Space to Markdown blocks. 全角标点快捷触发块语法。",
                ),
                b(
                    "smartQuotes",
                    false,
                    "Convert straight quotes to typographic smart quotes while typing. 智能弯引号替换。",
                ),
                b(
                    "smartDashes",
                    false,
                    "Convert -- and --- to en-dash/em-dash while typing. 智能破折号转换。",
                ),
                b(
                    "textReplacements",
                    false,
                    "Enable typography text replacements (arrows, symbols, etc.). 文本符号自动替换。",
                ),
                e(
                    "linkClick",
                    Some(LinkClickBehavior::Edit.name()),
                    enum_names(&LinkClickBehavior::ALL, LinkClickBehavior::name),
                    "Click behavior on links in live Markdown: edit (Cmd/Ctrl+Click opens) or open (single click opens). 正文链接单击行为。",
                ),
                b(
                    "copyAsMarkdown",
                    true,
                    "Copy selected rich Markdown text with Markdown syntax by default. 复制正文选区时默认携带 Markdown 语法。",
                ),
                b(
                    "pasteHtmlAsMarkdown",
                    true,
                    "Convert pasted web/rich-text HTML into clean Markdown. 粘贴网页富文本自动转为 Markdown。",
                ),
                e(
                    "textDirection",
                    Some(TextDirection::Auto.name()),
                    enum_names(&TextDirection::ALL, TextDirection::name),
                    "Base text direction for bidirectional text: auto, ltr, or rtl. 基础文字方向。",
                ),
                b(
                    "spellCheck",
                    false,
                    "Enable English spell checking in live Markdown. 开启英文拼写检查。",
                ),
                b(
                    "spellAutoCorrect",
                    false,
                    "Automatically apply high-confidence spell corrections. 开启拼写自动纠正。",
                ),
                arr(
                    "spellCheckDictionary",
                    "Custom user whitelist words ignored by spell checking. 自定义拼写检查白名单单词。",
                ),
                b(
                    "preserveLineBreaks",
                    true,
                    "Render single newlines as visible line breaks. 保留普通单回车换行。",
                ),
                b(
                    "strictMode",
                    false,
                    "Strict CommonMark/GFM mode (disables highlight, super/sub, wikilinks, comments, LaTeX delimiters). 严格 CommonMark/GFM 模式。",
                ),
                e(
                    "frontMatterView",
                    Some(FrontMatterView::Properties.name()),
                    enum_names(&FrontMatterView::ALL, FrontMatterView::name),
                    "YAML Front Matter display style: properties, source, or hidden. YAML 属性头展示方式。",
                ),
                b(
                    "hideEmptyFrontMatter",
                    false,
                    "Hide the empty front matter placeholder bar at the top of notes. 没有属性时隐藏顶部添加属性入口。",
                ),
                e(
                    "bulletMarker",
                    Some(BulletMarker::Dash.name()),
                    enum_names(&BulletMarker::ALL, BulletMarker::name),
                    "Default unordered bullet list marker: -, *, or +. 默认无序列表符号。",
                ),
                Spec {
                    enum_values: vec!["2", "4"],
                    ..n(
                        "indentSize",
                        ConfigValueKind::Integer,
                        Some(2.0),
                        2.0..=4.0,
                        "Number of spaces per Markdown indentation level (2 or 4). Markdown 缩进空格数（2 或 4）。",
                    )
                },
                b(
                    "highlight",
                    true,
                    "Enable ==highlight== inline syntax. 启用 ==高亮== 语法。",
                ),
                b(
                    "superSub",
                    true,
                    "Enable ^superscript^ and ~subscript~ syntax. 启用 ^上标^ 与 ~下标~ 语法。",
                ),
                b(
                    "wikiLinks",
                    true,
                    "Enable [[WikiLinks]] and ![[embeds]] syntax. 启用 [[Wiki 双链]] 语法。",
                ),
                b(
                    "footnotes",
                    true,
                    "Enable [^id] footnotes syntax. 启用脚注语法。",
                ),
                b(
                    "callouts",
                    true,
                    "Enable > [!NOTE] callout blocks. 启用 Callout 提示块。",
                ),
                b(
                    "comments",
                    true,
                    "Hide %%inline comments%% in live Markdown preview. 隐藏 %%行内注释%%。",
                ),
                b(
                    "codeWordWrap",
                    true,
                    "Wrap long lines inside fenced code blocks. 代码块长行自动折行。",
                ),
                b(
                    "mathEnabled",
                    true,
                    "Enable LaTeX math ($...$ / $$...$$) rendering. 启用 LaTeX 数学公式渲染。",
                ),
                b(
                    "mathSingleDollar",
                    true,
                    "Allow single-$ inline math delimiters. 允许单美元符号 $...$ 行内公式。",
                ),
                b(
                    "mathLatexDelimiters",
                    true,
                    "Allow \\(...\\) and \\[...\\] LaTeX math delimiters. 允许 \\(...\\) 与 \\[...\\] 公式定界符。",
                ),
                b(
                    "taskStrikethrough",
                    true,
                    "Strike through completed task list items (- [x]). 已完成待办项文字加删除线。",
                ),
                b(
                    "emoji",
                    true,
                    "Enable :emoji: shortcode rendering. 启用 :emoji: 表情短码。",
                ),
                b(
                    "autolink",
                    true,
                    "Auto-link bare URLs in Markdown. 自动识别裸 URL 链接。",
                ),
                b(
                    "toc",
                    true,
                    "Enable [TOC] table-of-contents rendering. 启用 [TOC] 目录块渲染。",
                ),
                b(
                    "tableHorizontalScroll",
                    true,
                    "Allow horizontal scrolling on wide Markdown tables. 宽表格横向滚动。",
                ),
                e(
                    "mathAlign",
                    Some(MathAlign::Center.name()),
                    enum_names(&MathAlign::ALL, MathAlign::name),
                    "Display math block alignment: center or left. 块级数学公式对齐方式。",
                ),
                b(
                    "mermaidEnabled",
                    true,
                    "Enable Mermaid diagram rendering in code blocks. 启用 Mermaid 图表渲染。",
                ),
                b(
                    "diagramCollapseTall",
                    true,
                    "Collapse very tall Mermaid diagrams with an expand toggle. 超高 Mermaid 图表默认折叠。",
                ),
                b(
                    "selectionToolbar",
                    true,
                    "Show floating formatting toolbar when selecting text in live Markdown. 选中文字显示浮动格式工具栏。",
                ),
                b(
                    "hideSyntax",
                    false,
                    "Hide Markdown syntax tokens around unfocused inline styles. 隐藏非光标处行内语法符号。",
                ),
                b(
                    "autoPair",
                    true,
                    "Auto-pair brackets, quotes, and Markdown formatting delimiters. 自动配对括号与 Markdown 符号。",
                ),
                b(
                    "tabEscape",
                    true,
                    "Press Tab to jump out of closing pairs/delimiters. 按 Tab 跳出闭合括号与格式符。",
                ),
                b(
                    "proseTabAscii",
                    false,
                    "Insert two ASCII spaces instead of two ideographic spaces at the start of a paragraph on Tab. 正文段首按 Tab 时写入两个半角空格，默认写入两个全角空格。",
                ),
                b(
                    "newDocumentDefaultH1",
                    false,
                    "Pre-fill new notes with an H1 heading (# ). 新建笔记默认带一级标题。",
                ),
                b(
                    "collapseTallBlocks",
                    false,
                    "Collapse tall code/quote blocks until clicked. 折叠超长代码块或引用块。",
                ),
                b(
                    "collapsibleHeadings",
                    true,
                    "Enable collapsible Markdown headings (H1-H6) with per-document state. 启用可折叠 Markdown 标题（H1-H6），记住每篇文档的折叠状态。",
                ),
                b(
                    "dragHeadingSection",
                    true,
                    "Move the entire heading section when dragging a heading handle (hold Option/Alt to toggle). 拖动标题手柄时默认移动完整章节（按住 Option/Alt 可临时切换）。",
                ),
                b(
                    "typoraHeadingShortcuts",
                    false,
                    "Use Cmd/Ctrl+1..6 for heading levels. 使用 Cmd/Ctrl+1..6 设置标题级别。",
                ),
                b(
                    "askImageName",
                    false,
                    "Ask for a filename before saving a clipboard image. 粘贴剪贴板图片时询问文件名。",
                ),
                b(
                    "imageHtml",
                    false,
                    "Insert new images as HTML img elements. 插入图片时使用 HTML。",
                ),
                b(
                    "imageEmptyAlt",
                    false,
                    "Leave alternative text empty for inserted images. 新插入图片的替代文本留空。",
                ),
                s(
                    "imageFolder",
                    None,
                    "Image destination. Use ./ for the document or ${workspace}/ for the workspace. 工作区保存位置覆盖全局设置，支持 ${filename}。",
                ),
                s(
                    "imageName",
                    None,
                    "Filename template for clipboard images and downloads. 支持 ${date} 和 ${filename}，无需扩展名。",
                ),
                e(
                    "imageInsertAction",
                    Some(ImageInsertAction::CopyExternal.name()),
                    enum_names(&ImageInsertAction::ALL, ImageInsertAction::name),
                    "Action when inserting local images: copy-external, copy-always, or keep-path. 插入本地图片策略。",
                ),
                e(
                    "imagePathStyle",
                    Some(ImagePathStyle::Relative.name()),
                    enum_names(&ImagePathStyle::ALL, ImagePathStyle::name),
                    "Link path style written for inserted images: relative, dot-slash, or absolute. 图片链接路径格式。",
                ),
                b(
                    "escapeImageUrl",
                    false,
                    "Percent-encode spaces and special characters in Markdown image URLs. 对图片链接路径做百分号编码。",
                ),
                b(
                    "localizeRemoteImages",
                    false,
                    "Download pasted remote images locally into the image folder. 粘贴网络图片时自动本地化下载。",
                ),
                b(
                    "imageUpload",
                    false,
                    "Allow uploads to the selected image host. Per-profile automatic upload is off by default. 允许向选定图床上传图片，各图床默认关闭自动上传。",
                ),
                b(
                    "imageUploadKeepLocal",
                    true,
                    "Keep the local attachment copy created during paste or drop after automatic image upload succeeds. 图床自动上传成功后仍保留粘贴或拖入生成的本地附件副本。",
                ),
                n(
                    "imageUploadPort",
                    ConfigValueKind::Integer,
                    Some(36677.0),
                    1.0..=65535.0,
                    "Local PicGo or PicList HTTP port. 本机图片上传服务的 HTTP 端口。",
                ),
                e(
                    "dropFileAction",
                    Some(DropFileAction::Open.name()),
                    enum_names(&DropFileAction::ALL, DropFileAction::name),
                    "Default action when dropping non-image files into Markdown: open, insertLink, or ask. 拖入普通文件动作。",
                ),
                e(
                    "textWidth",
                    Some(TextWidth::Standard.name()),
                    enum_names(&TextWidth::ALL, TextWidth::name),
                    "Markdown reading/editing column width preset: narrow, standard, wide, or full. 正文栏宽预设（窄/标准/宽/全宽）。",
                ),
                e(
                    "defaultView",
                    Some(MarkdownDefaultView::Rich.name()),
                    enum_names(&MarkdownDefaultView::ALL, MarkdownDefaultView::name),
                    "Default initial view for Markdown notes: rich or source. Markdown 默认写作视图（富文本/源码）。",
                ),
            ],
        ),
        (
            "telemetry",
            "Desktop usage statistics. 桌面使用统计。",
            vec![b(
                "enabled",
                true,
                "Send daily usage reports. 每日发送使用统计。",
            )],
        ),
        (
            "update",
            "Automatic update checks. 自动检查更新。",
            vec![
                b(
                    "autoCheck",
                    true,
                    "Automatically check for Plinth updates. 自动检查更新。",
                ),
                deprecated(
                    "channel",
                    ConfigValueKind::String,
                    "Deprecated and ignored. Updates follow the installed build. 已废弃，更新通道跟随安装版本。",
                ),
            ],
        ),
        (
            "terminal",
            "Integrated terminal and external terminal launcher settings. 内置终端与外部终端设置。",
            vec![
                s(
                    "external",
                    None,
                    "External terminal application path/name when launching externally. 外部终端程序。",
                ),
                b(
                    "enabled",
                    false,
                    "Enable the built-in integrated terminal module. 启用内置终端模块。",
                ),
                s("font", None, "Terminal monospace font family. 终端字体。"),
                n(
                    "size",
                    ConfigValueKind::Number,
                    None,
                    Config::EDITOR_SIZE_RANGE,
                    "Terminal font size in points (8–32). 终端字号（8–32）。",
                ),
                s(
                    "shell",
                    None,
                    "Custom shell command for new terminal tabs. 新建终端运行的 Shell 命令。",
                ),
                b(
                    "shellIntegration",
                    true,
                    "Enable OSC shell integration (cwd/command status). 启用终端 Shell 集成。",
                ),
                b(
                    "confirmClose",
                    true,
                    "Confirm before closing terminal tabs with running commands. 关闭运行中终端前确认。",
                ),
                b(
                    "prompt",
                    true,
                    "Enable shell prompt integration markers. 启用提示符标记。",
                ),
                b(
                    "copyOnSelect",
                    false,
                    "Automatically copy terminal selection to clipboard. 终端选中即复制。",
                ),
                b(
                    "boldIsBright",
                    false,
                    "Render bold ANSI text with bright palette colors. 终端粗体文本使用高亮色。",
                ),
                b(
                    "verticalTabs",
                    false,
                    "Place terminal tab list vertically on the side. 终端标签页竖向排列。",
                ),
                b(
                    "applicationPriority",
                    false,
                    "Prioritize terminal app shortcuts over global app bindings. 终端应用内快捷键优先。",
                ),
                e(
                    "position",
                    Some("bottom"),
                    vec!["bottom", "right"],
                    "Integrated terminal dock position: bottom or right. 内置终端停靠位置（底部或右侧）。",
                ),
                n(
                    "scrollback",
                    ConfigValueKind::Integer,
                    Some(10000.0),
                    Config::SCROLLBACK_RANGE,
                    "Maximum terminal scrollback lines (0–1000000). 终端回滚缓冲行数。",
                ),
                n(
                    "minimumContrast",
                    ConfigValueKind::Number,
                    None,
                    Config::CONTRAST_RANGE,
                    "Minimum WCAG contrast ratio enforced for terminal text (0–21). 终端最低文字对比度。",
                ),
                e(
                    "optionAsMeta",
                    Some(OptionAsMeta::None.name()),
                    enum_names(&OptionAsMeta::ALL, OptionAsMeta::name),
                    "Which Option key acts as Meta in terminal (macOS): left, right, both, or none. 终端 Option 作为 Meta 键设置。",
                ),
            ],
        ),
        (
            "network",
            "Network proxy configuration for updates, remote images, and sync. 网络与代理设置。",
            vec![
                b(
                    "systemProxy",
                    true,
                    "Use operating system HTTP/HTTPS proxy settings. 跟随系统代理。",
                ),
                s(
                    "proxy",
                    None,
                    "Manual HTTP/SOCKS proxy URL (e.g. http://127.0.0.1:7890). 手动代理地址。",
                ),
            ],
        ),
        (
            "keyboard",
            "Custom keyboard shortcut overrides. 快捷键自定义映射。",
            vec![
                deprecated(
                    "keymap",
                    ConfigValueKind::String,
                    "Deprecated and ignored (legacy keymap preset). 已废弃，忽略保留。",
                ),
                Spec {
                    key: "shortcuts",
                    kind: ConfigValueKind::ShortcutsMap,
                    description: "Map of command IDs to shortcut key sequences (empty array unbinds). 命令 ID 到快捷键序列数组的映射。",
                    default_value: None,
                    enum_values: Vec::new(),
                    range: None,
                    deprecated: false,
                },
            ],
        ),
        (
            "format",
            "Legacy formatter and fixer settings. Plinth preserves these values without running commands on save. 保留旧版格式化与修复设置，保存时不执行命令。",
            vec![
                b(
                    "onSave",
                    false,
                    "Legacy format-on-save setting. Preserved but inactive. 旧版保存时格式化开关，仅保留读写兼容性。",
                ),
                arr(
                    "onSaveExclude",
                    "Legacy language IDs excluded from format on save. Preserved but inactive. 旧版保存时跳过格式化的语言 ID 列表，仅保留读写兼容性。",
                ),
                map(
                    "commands",
                    "Legacy formatter commands by language. Plinth preserves these commands without running them. 保留旧版各语言的格式化命令，不执行。",
                ),
                b(
                    "fixOnSave",
                    false,
                    "Legacy fix-on-save setting. Preserved but inactive. 旧版保存时自动修复开关，仅保留读写兼容性。",
                ),
                map(
                    "fixCommands",
                    "Legacy fix commands by language. Plinth preserves these commands without running them. 保留旧版各语言的修复命令，不执行。",
                ),
            ],
        ),
        (
            "attribution",
            "Legacy attribution settings are ignored. 旧版归属设置不再生效。",
            vec![
                deprecated(
                    "enabled",
                    ConfigValueKind::Boolean,
                    "Deprecated and ignored. 已废弃，仅兼容旧配置。",
                ),
                deprecated(
                    "showHighlights",
                    ConfigValueKind::Boolean,
                    "Deprecated and ignored. 已废弃，仅兼容旧配置。",
                ),
            ],
        ),
        (
            "import",
            "File import preferences. 文件导入偏好。",
            vec![
                deprecated(
                    "localizeImages",
                    ConfigValueKind::Boolean,
                    "Legacy preference only. Desktop file imports run offline and keep remote image links. 仅保留旧版偏好。桌面文件导入始终离线，保留网络图片链接。",
                ),
                b(
                    "openAfter",
                    true,
                    "Open the imported entry document. You can change this before confirming each import. 导入后打开入口文档，可在每次确认导入前调整。",
                ),
            ],
        ),
        (
            "export",
            "Individual format settings override the active export preset. 各格式的导出选项未设置时跟随当前预设。",
            vec![
                e(
                    "pdfPageSize",
                    None,
                    enum_names(&PdfPageSize::ALL, PdfPageSize::name),
                    "PDF page size. 导出 PDF 纸张尺寸。",
                ),
                b(
                    "htmlIncludeOutline",
                    None,
                    "Include a clickable table-of-contents sidebar in exported HTML. 导出 HTML 包含左侧标题目录。",
                ),
                b(
                    "htmlInlineAssets",
                    None,
                    "Inline CSS and images into exported single-file HTML. 导出 HTML 时内联样式与图片。",
                ),
                b(
                    "pdfIncludeOutline",
                    None,
                    "Include PDF bookmark outline (/Outlines). 导出 PDF 包含书签目录大纲。",
                ),
                b(
                    "pdfHeaderFooter",
                    None,
                    "Include page numbers/headers/footers in exported PDF. 导出 PDF 显示页眉页脚与页码。",
                ),
                Spec {
                    kind: ConfigValueKind::StringWithScaleAlias,
                    ..e(
                        "imageScale",
                        None,
                        enum_names(&ExportImageScale::ALL, ExportImageScale::name),
                        "PNG export scale. Numeric values are accepted and saved as strings such as 2x. 导出 PNG 的缩放倍率。兼容数值，写回时使用 2x 等字符串。",
                    )
                },
                b(
                    "markdownWikilinksToRelative",
                    None,
                    "Convert [[WikiLinks]] to standard relative Markdown links on export. 导出 Markdown 时将双链转为相对路径链接。",
                ),
                e(
                    "afterAction",
                    Some(ExportAfterAction::None.name()),
                    enum_names(&ExportAfterAction::ALL, ExportAfterAction::name),
                    "Action after export succeeds: none, reveal, or open. 导出完成后的默认动作。",
                ),
                e(
                    "markdownFrontMatter",
                    None,
                    enum_names(&FrontMatterExport::ALL, FrontMatterExport::name),
                    "How exported Markdown handles YAML front matter: keep or strip. 导出 Markdown 时 Front Matter 处理方式。",
                ),
                s(
                    "pandocPath",
                    None,
                    "Custom Pandoc executable path (auto-detected on PATH if unset). 外部 Pandoc 可执行文件路径。",
                ),
            ],
        ),
        (
            "sync",
            "External disk conflict resolution policy. 外部修改冲突处理偏好。",
            vec![e(
                "conflictPolicy",
                Some(SyncConflictPolicy::AutoMerge.name()),
                enum_names(&SyncConflictPolicy::ALL, SyncConflictPolicy::name),
                "Conflict policy when disk and editor both change: auto-merge or always-ask. 外部冲突合并策略。",
            )],
        ),
        (
            "experimental",
            "Experimental feature module gates. 实验性功能模块开关。",
            vec![
                deprecated(
                    "agent",
                    ConfigValueKind::Boolean,
                    "Deprecated and ignored. 已废弃，仅兼容旧配置。",
                ),
                b(
                    "extensions",
                    None,
                    "Resource extensions are enabled by default in desktop builds with resource-extensions. Set false to disable them. Unavailable on the web and in builds without this feature. 带有 resource-extensions 的桌面版默认开启资源扩展，可设为 false 关闭。Web 版和未编入该特性的构建不提供资源扩展。",
                ),
            ],
        ),
    ]
}

pub(super) fn top_level_specs() -> Vec<Spec> {
    vec![
        s(
            "$schema",
            None,
            "Optional JSON Schema reference URL or local path for editor validation and external agents. 可选的 JSON Schema 地址。",
        ),
        e(
            "theme",
            Some(ThemeChoice::Auto.name()),
            enum_names(&ThemeChoice::ALL, ThemeChoice::name),
            "Appearance mode: auto (follow OS), light, or dark. 配色外观模式：跟随系统、浅色、深色。",
        ),
        s(
            "lightTheme",
            Some("paper"),
            "Theme ID/name used in light appearance. 浅色外观使用的主题名称。",
        ),
        s(
            "darkTheme",
            Some("ember"),
            "Theme ID/name used in dark appearance. 深色外观使用的主题名称。",
        ),
        map(
            "themeColors",
            "Hex RGB by theme ID, mode and role, e.g. plinth.pastel.light.background. 按预设和明暗模式记忆背景、文字和强调色。",
        ),
        map(
            "themeColorways",
            "Colorway ID by theme ID. 按主题记忆的配色。",
        ),
        map(
            "themeRhythms",
            "Reading rhythm ID by theme ID. 按主题记忆的阅读节奏。",
        ),
        map(
            "themeOptions",
            "Declarative theme option values by theme ID and group ID, e.g. demo.theme.heading-style. 按主题与选项组记忆的自定义主题选项。",
        ),
        e(
            "language",
            Some("auto"),
            vec!["auto", "en-US", "zh-CN"],
            "UI language: auto, en-US, or zh-CN. 界面语言：自动、英文、简体中文。",
        ),
    ]
}
