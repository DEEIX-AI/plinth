//! 配置项使用的枚举与结构体类型，不包含 [`super::Config`] 的读写逻辑。

use std::path::PathBuf;

/// 可独立设置的动效。文件只保存各项的键名，不依赖枚举顺序。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Motion {
    /// 滚动回弹。
    ScrollBounce,
    /// 平滑滚动。
    SmoothScroll,
    /// 点击时光标滑动。
    CaretGlide,
    /// 表格拖拽。
    TableDrag,
    /// 拖拽排序。
    Reorder,
    /// 选中高亮滑动。
    Highlight,
    /// 展开与折叠。
    Fold,
    /// 侧栏切换。
    Sidebar,
}

impl Motion {
    /// 外观设置中的显示顺序。
    pub const ALL: [Self; 8] = [
        Self::ScrollBounce,
        Self::SmoothScroll,
        Self::CaretGlide,
        Self::TableDrag,
        Self::Reorder,
        Self::Highlight,
        Self::Fold,
        Self::Sidebar,
    ];

    pub(super) const fn key(self) -> &'static str {
        match self {
            Self::ScrollBounce => "scrollBounce",
            Self::SmoothScroll => "smoothScroll",
            Self::CaretGlide => "caretGlide",
            Self::TableDrag => "tableDragAnimation",
            Self::Reorder => "reorderAnimation",
            Self::Highlight => "highlightAnimation",
            Self::Fold => "foldAnimation",
            Self::Sidebar => "sidebarAnimation",
        }
    }

    /// 未单独配置时的偏好，仍受界面动效总开关控制。
    pub const fn default_enabled(self) -> bool {
        !matches!(self, Self::ScrollBounce | Self::CaretGlide)
    }
}

/// 只保存显式设置的动效开关。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MotionPreferences([Option<bool>; Motion::ALL.len()]);

impl MotionPreferences {
    /// 返回单项选择，不受总开关临时关闭的影响。
    pub fn enabled(&self, effect: Motion) -> bool {
        self.get(effect).unwrap_or_else(|| effect.default_enabled())
    }

    pub(super) fn get(&self, effect: Motion) -> Option<bool> {
        self.0[effect as usize]
    }

    /// 更新单项选择，传入 None 恢复默认。
    pub fn set(&mut self, effect: Motion, value: Option<bool>) {
        self.0[effect as usize] = value;
    }
}

/// 终端里哪一边的 ⌥ 当 Meta 用；另一边仍然输入 `å`、`∑` 这类字符。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionAsMeta {
    /// 左边的 ⌥。
    Left,
    /// 右边的 ⌥。
    Right,
    /// 两边都是。
    Both,
    /// 两边都不当 Meta 用。
    None,
}

impl OptionAsMeta {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [OptionAsMeta; 4] = [
        OptionAsMeta::Left,
        OptionAsMeta::Right,
        OptionAsMeta::Both,
        OptionAsMeta::None,
    ];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            OptionAsMeta::Left => "left",
            OptionAsMeta::Right => "right",
            OptionAsMeta::Both => "both",
            OptionAsMeta::None => "none",
        }
    }
}

/// 什么时候自动保存有修改的文档。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutoSave {
    /// 不自动保存。
    #[default]
    Off,
    /// 切换标签、编辑区失去焦点（例如切到终端）或窗口失去焦点时保存。
    OnFocusChange,
    /// 停止输入一段时间后保存。
    AfterDelay,
}

impl AutoSave {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Off, Self::OnFocusChange, Self::AfterDelay];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::OnFocusChange => "onFocusChange",
            Self::AfterDelay => "afterDelay",
        }
    }
}

/// 把目录拖进已打开目录的窗口时怎样处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FolderDrop {
    /// 每次询问。
    #[default]
    Ask,
    /// 加为窗口的附加目录。
    Add,
    /// 不添加，按落点处理：落在编辑区时打开该目录，落在文件树上时复制进目标目录。
    Open,
}

impl FolderDrop {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Ask, Self::Add, Self::Open];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Add => "add",
            Self::Open => "open",
        }
    }
}

/// 将非图片文件拖入 Markdown 正文编辑区时的默认动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DropFileAction {
    /// 直接打开该文件。
    #[default]
    Open,
    /// 作为相对路径 Markdown 链接插入到当前文档光标处。
    InsertLink,
    /// 每次弹出提示框询问是插入链接还是打开。
    Ask,
}

impl DropFileAction {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Open, Self::InsertLink, Self::Ask];

    /// 返回写入配置文件的值。
    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::InsertLink => "insertLink",
            Self::Ask => "ask",
        }
    }
}

/// 启动时加载的工作区或文件行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartupBehavior {
    /// 启动时显示开始页，并在侧栏打开配置的默认文件夹。
    StartPage,
    /// 只恢复上次打开的文件夹（及未保存草稿），不自动打开已保存文件标签。
    RestoreFolders,
    /// 恢复上次打开的文件夹和文件标签。
    #[default]
    RestoreFilesAndFolders,
}

/// 外部传入单个文档（不属于当前已打开工作区）时的打开方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExternalFileOpen {
    /// 单文件窗口，默认收起侧栏，展开时浏览文件所在目录（默认）。
    #[default]
    Standalone,
    /// 在当前活动窗口的新标签页中打开。
    NewTab,
    /// 在新建的完整工作区窗口中打开。
    NewWindow,
}

impl ExternalFileOpen {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Standalone, Self::NewTab, Self::NewWindow];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Standalone => "standalone",
            Self::NewTab => "new-tab",
            Self::NewWindow => "new-window",
        }
    }
}

/// 状态栏与文档统计的字数计算口径（`ui.wordCountUnit`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WordCountUnit {
    /// 中日韩按字、西文按词统计（默认）。
    #[default]
    Words,
    /// 统计正文可见非空白字符数。
    Characters,
    /// 统计正文字符数（含行内空格，不含换行）。
    CharactersWithSpaces,
}

impl WordCountUnit {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Words, Self::Characters, Self::CharactersWithSpaces];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Words => "words",
            Self::Characters => "characters",
            Self::CharactersWithSpaces => "characters-with-spaces",
        }
    }
}

impl StartupBehavior {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [
        Self::StartPage,
        Self::RestoreFolders,
        Self::RestoreFilesAndFolders,
    ];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            // 继续读取和写入已有配置值。
            Self::StartPage => "new-file",
            Self::RestoreFolders => "restore-folders",
            Self::RestoreFilesAndFolders => "restore-files-and-folders",
        }
    }
}

/// 何时显示空格和制表符。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderWhitespace {
    /// 不显示。
    None,
    /// 只显示选中文字里的。
    #[default]
    Selection,
    /// 只显示行尾的。
    Trailing,
    /// 全部显示。
    All,
}

impl RenderWhitespace {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [RenderWhitespace; 4] = [
        RenderWhitespace::None,
        RenderWhitespace::Selection,
        RenderWhitespace::Trailing,
        RenderWhitespace::All,
    ];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Selection => "selection",
            Self::Trailing => "trailing",
            Self::All => "all",
        }
    }
}

/// 源码编辑区行号显示模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineNumbers {
    /// 写作模式 Markdown 源码稀疏显示（当前行与每 10 行，悬停行号栏时逐行显影）；代码文件始终逐行。
    #[default]
    Sparse,
    /// 始终逐行显示。
    All,
    /// 不显示行号（差异视图除外）。
    Off,
}

impl LineNumbers {
    /// 全部选项，顺序与设置中分段控件的顺序一致。
    pub const ALL: [LineNumbers; 3] = [LineNumbers::Sparse, LineNumbers::All, LineNumbers::Off];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Sparse => "sparse",
            Self::All => "all",
            Self::Off => "off",
        }
    }

    /// 是否显示行号栏数字。
    pub fn is_shown(self) -> bool {
        self != Self::Off
    }
}

/// Markdown 预览正文的最大宽度：更宽的预览中正文居中、两侧留白。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextWidth {
    /// 适合沉浸聚焦长文阅读的较窄宽度。
    Narrow,
    /// 适合连续阅读的宽度。
    #[default]
    Standard,
    /// 比标准宽，适合宽表格和代码较多的文档。
    Wide,
    /// 铺满预览区域。
    Full,
}

impl TextWidth {
    /// 从窄到全宽的顺序，供设置滑杆和文档菜单使用。
    pub const ALL: [TextWidth; 4] = [
        TextWidth::Narrow,
        TextWidth::Standard,
        TextWidth::Wide,
        TextWidth::Full,
    ];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Narrow => "narrow",
            Self::Standard => "standard",
            Self::Wide => "wide",
            Self::Full => "full",
        }
    }
}

/// 配色方案的选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    /// 跟随系统的浅色或深色外观。
    Auto,
    /// 强制使用深色配色。
    Dark,
    /// 强制使用浅色配色。
    Light,
}

impl ThemeChoice {
    /// 全部选项。
    pub const ALL: [Self; 3] = [Self::Auto, Self::Dark, Self::Light];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

/// 导出 PDF 的默认纸张尺寸。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PdfPageSize {
    /// ISO A4（210×297 mm）。
    #[default]
    A4,
    /// 美标 Letter（8.5×11 in）。
    Letter,
    /// ISO A5（148×210 mm）。
    A5,
}

impl PdfPageSize {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [Self; 3] = [Self::A4, Self::Letter, Self::A5];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::A4 => "a4",
            Self::Letter => "letter",
            Self::A5 => "a5",
        }
    }
}

/// 导出洁净 Markdown 时对 YAML Front Matter 的处理方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FrontMatterExport {
    /// 保留文档顶部的 YAML Front Matter。
    #[default]
    Keep,
    /// 导出时剥离 YAML Front Matter。
    Strip,
}

impl FrontMatterExport {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [Self; 2] = [Self::Keep, Self::Strip];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Strip => "strip",
        }
    }
}

/// 同步或外部磁盘冲突时的默认处理策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyncConflictPolicy {
    /// 非重叠修改基于最近基线自动三方合并，仅交叉修改同一段落时弹出冲突提示。
    #[default]
    AutoMerge,
    /// 一旦出现双端同时修改，总是弹窗/冲突条提示确认。
    AlwaysAsk,
}

impl SyncConflictPolicy {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [Self; 2] = [Self::AutoMerge, Self::AlwaysAsk];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::AutoMerge => "auto-merge",
            Self::AlwaysAsk => "always-ask",
        }
    }
}

/// 新建或统一行尾时的默认换行符风格。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DefaultEol {
    /// Unix / macOS 行尾（`\n`）。
    #[default]
    Lf,
    /// Windows 行尾（`\r\n`）。
    CrLf,
}

impl DefaultEol {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [Self; 2] = [Self::Lf, Self::CrLf];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Lf => "lf",
            Self::CrLf => "crlf",
        }
    }

    /// 转换为核心文本模块使用的行尾枚举。
    pub fn to_line_ending(self) -> plinth_core::text::LineEnding {
        match self {
            Self::Lf => plinth_core::text::LineEnding::Lf,
            Self::CrLf => plinth_core::text::LineEnding::CrLf,
        }
    }
}

/// 文件树默认展示的文件范围。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileTreeVisibility {
    /// 展示工作区中的全部文件（忽略 `files.exclude`）。
    All,
    /// 只展示受支持（可编辑/可预览）的文件，并结合 `files.exclude` 过滤。
    SupportedOnly,
    /// 按 `files.exclude` 自定义 glob 规则过滤。
    #[default]
    Custom,
}

impl FileTreeVisibility {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [Self; 3] = [Self::All, Self::SupportedOnly, Self::Custom];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::SupportedOnly => "supported",
            Self::Custom => "custom",
        }
    }
}

/// 按格式筛选时的匹配模式：黑名单隐藏勾选的类别，白名单仅显示勾选的类别与扩展名。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileFilterMode {
    /// 黑名单（排除模式）：关闭某个类别开关后隐藏该类文件（默认）。
    #[default]
    Blacklist,
    /// 白名单（仅包含模式）：仅显示已开启的类别和自定义扩展名。
    Whitelist,
}

impl FileFilterMode {
    /// 全部选项，顺序与设置中分段控件一致。
    pub const ALL: [Self; 2] = [Self::Blacklist, Self::Whitelist];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Blacklist => "blacklist",
            Self::Whitelist => "whitelist",
        }
    }
}

/// 整体界面布局预设：按使用场景切换顶栏、侧栏与状态栏组合。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutPreset {
    /// 极简沉浸：隐藏杂项，单文件面包屑，专注正文。
    Minimal,
    /// 清透文档（默认）：单文件面包屑，多文件自动切换标签栏，隐藏 `.md` 扩展名。
    #[default]
    Document,
    /// 全面工作台：常驻多标签与完整底部状态栏。
    Workbench,
}

impl LayoutPreset {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [Self; 3] = [Self::Minimal, Self::Document, Self::Workbench];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Document => "document",
            Self::Workbench => "workbench",
        }
    }
}

/// 顶栏标签页的展示策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabBarMode {
    /// 仅在打开多个标签或分栏时显示标签栏；单文件时展示简洁路径面包屑。
    #[default]
    MultiOnly,
    /// 始终显示标签栏，并在点击侧栏文档时以新标签打开。
    Always,
}

impl TabBarMode {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [Self; 2] = [Self::MultiOnly, Self::Always];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::MultiOnly => "multi-only",
            Self::Always => "always",
        }
    }
}

/// 主区域和左侧栏各自的外观。固定右栏始终平铺。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SurfaceStyle {
    /// 保留主题设计。
    #[default]
    Theme,
    /// 铺满区域。
    Flat,
    /// 内嵌卡片，保留主题声明的圆角。
    Card,
}

impl SurfaceStyle {
    /// 设置中显示的顺序。
    pub const ALL: [Self; 3] = [Self::Theme, Self::Flat, Self::Card];

    /// 配置文件中的名称。
    pub fn name(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Flat => "flat",
            Self::Card => "card",
        }
    }
}

/// 写作工作区多标签的绘制样式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabStyle {
    /// 连体标签：当前标签与下方浮起的编辑卡片连成一体。
    #[default]
    Joined,
    /// 胶囊标签：独立的小胶囊排在编辑卡片上方。
    Pill,
}

impl TabStyle {
    /// 标签页样式。
    pub const ALL: [Self; 2] = [Self::Joined, Self::Pill];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Joined => "joined",
            Self::Pill => "pill",
        }
    }
}

/// 兼容旧配置的界面图标风格。新版本统一使用线性图标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconStyle {
    /// 智能混合：常态使用线性图标，激活态、置顶及状态指示自动切换为填充图标。
    #[default]
    Smart,
    /// 全线性图标。
    Regular,
    /// 全填充图标。
    Filled,
}

impl IconStyle {
    /// 旧版本可读写的选项。
    pub const ALL: [Self; 3] = [Self::Smart, Self::Regular, Self::Filled];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Smart => "smart",
            Self::Regular => "regular",
            Self::Filled => "filled",
        }
    }
}

/// 文件和文件夹的图标偏好。只有跟随主题时才读取主题的图标设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileIcons {
    /// 跟随主题，未指定时使用内置图标。
    #[default]
    Theme,
    /// 使用内置图标，或由 `fileIconTheme` 指定图标包。
    Plinth,
    /// 使用 macOS 系统图标。
    System,
    /// 隐藏文件和文件夹图标，保留展开箭头与状态标记。
    Hidden,
}

impl FileIcons {
    /// 选项顺序与 macOS 菜单一致。
    pub const ALL: [Self; 4] = [Self::Theme, Self::Plinth, Self::System, Self::Hidden];

    /// 返回配置文件中的取值。
    pub const fn name(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Plinth => "plinth",
            Self::System => "system",
            Self::Hidden => "none",
        }
    }
}

/// 侧栏文件树右键菜单风格。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TreeMenuStyle {
    /// 笔记优先：笔记操作置顶，文件管理操作折叠到「文件与路径」子菜单。
    #[default]
    NoteFirst,
    /// 传统文件树：直接展开文件与路径管理操作。
    FileExplorer,
}

impl TreeMenuStyle {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [Self; 2] = [Self::NoteFirst, Self::FileExplorer];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::NoteFirst => "note-first",
            Self::FileExplorer => "file-explorer",
        }
    }
}

/// 写作工作区侧栏双击文件时的打开位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TreeDoubleClick {
    /// 在默认收起侧栏的独立窗口中打开（默认）。
    #[default]
    StandaloneWindow,
    /// 在当前窗口打开并固定标签。
    CurrentWindow,
}

impl TreeDoubleClick {
    /// 全部选项，顺序与设置中分段控件一致。
    pub const ALL: [Self; 2] = [Self::StandaloneWindow, Self::CurrentWindow];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::StandaloneWindow => "standalone-window",
            Self::CurrentWindow => "current-window",
        }
    }
}

/// Markdown 文档新建或打开时的默认写作视图。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarkdownDefaultView {
    /// 富文本实时排版视图。
    #[default]
    Rich,
    /// 原始 Markdown 源码视图。
    Source,
}

impl MarkdownDefaultView {
    /// 全部选项，顺序与设置中分段控件一致。
    pub const ALL: [Self; 2] = [Self::Rich, Self::Source];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Rich => "rich",
            Self::Source => "source",
        }
    }
}

/// 写作专注模式范围：关闭、高亮当前句或当前段（淡化周围内容）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FocusMode {
    /// 关闭专注模式。
    #[default]
    Off,
    /// 仅高亮光标所在句。
    Sentence,
    /// 仅高亮光标所在段。
    Paragraph,
}

impl FocusMode {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 3] = [Self::Off, Self::Sentence, Self::Paragraph];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Sentence => "sentence",
            Self::Paragraph => "paragraph",
        }
    }

    /// 是否开启了任一粒度的专注模式。
    pub fn is_on(self) -> bool {
        self != Self::Off
    }
}

/// 实时排版视图中单击正文链接时的行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkClickBehavior {
    /// 单击进入编辑文字，按住 `⌘`/`Ctrl` 单击打开链接（默认）。
    #[default]
    Edit,
    /// 直接单击打开链接。
    Open,
}

impl LinkClickBehavior {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 2] = [Self::Edit, Self::Open];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::Open => "open",
        }
    }
}

/// YAML Front Matter 属性头展示模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FrontMatterView {
    /// 结构化可编辑属性卡片（默认）。
    #[default]
    Properties,
    /// 保留并渲染为高亮 YAML 源码代码块。
    Source,
    /// 在写作与预览视图中隐藏文档首部的 YAML 属性块。
    Hidden,
}

impl FrontMatterView {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 3] = [Self::Properties, Self::Source, Self::Hidden];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Properties => "properties",
            Self::Source => "source",
            Self::Hidden => "hidden",
        }
    }
}

/// 快捷键或工具栏新建无序列表时默认使用的项目符号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BulletMarker {
    /// 连字符 `-`（默认）。
    #[default]
    Dash,
    /// 星号 `*`。
    Asterisk,
    /// 加号 `+`。
    Plus,
}

impl BulletMarker {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 3] = [Self::Dash, Self::Asterisk, Self::Plus];

    /// 返回实际写入 Markdown 正文的 ASCII 标记字符。
    pub const fn as_char(self) -> char {
        match self {
            Self::Dash => '-',
            Self::Asterisk => '*',
            Self::Plus => '+',
        }
    }

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Dash => "-",
            Self::Asterisk => "*",
            Self::Plus => "+",
        }
    }
}

/// Markdown indentation width in spaces (2 or 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarkdownIndentSize {
    /// Two spaces (default).
    #[default]
    Two,
    /// Four spaces.
    Four,
}

impl MarkdownIndentSize {
    /// All supported indentation widths in segmented-control order.
    pub const ALL: [Self; 2] = [Self::Two, Self::Four];

    /// Width as `u8` (2 or 4).
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Two => 2,
            Self::Four => 4,
        }
    }

    /// Width as `usize` (2 or 4).
    pub const fn spaces(self) -> usize {
        self.as_u8() as usize
    }
}

/// 块级数学公式的默认水平对齐方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MathAlign {
    /// 居中对齐（默认）。
    #[default]
    Center,
    /// 左对齐。
    Left,
}

impl MathAlign {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 2] = [Self::Center, Self::Left];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::Left => "left",
        }
    }
}

/// 删除文件树条目时的处理去向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrashDestination {
    /// 移至系统废纸篓 / 回收站（默认）。
    #[default]
    SystemTrash,
    /// 移至当前工作区根目录下的 `.trash/` 目录。
    WorkspaceTrash,
    /// 直接从磁盘永久删除。
    Permanent,
}

impl TrashDestination {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 3] = [Self::SystemTrash, Self::WorkspaceTrash, Self::Permanent];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::SystemTrash => "system-trash",
            Self::WorkspaceTrash => "workspace-trash",
            Self::Permanent => "permanent",
        }
    }
}

/// 新建纯文本或 Markdown 笔记时默认使用的文件扩展名。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DefaultNoteExt {
    /// `.md`（默认）。
    #[default]
    Md,
    /// `.markdown`。
    Markdown,
    /// `.txt`。
    Txt,
}

impl DefaultNoteExt {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 3] = [Self::Md, Self::Markdown, Self::Txt];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Md => "md",
            Self::Markdown => "markdown",
            Self::Txt => "txt",
        }
    }

    /// 返回带前缀点号的扩展名字符串。
    pub const fn dot_ext(self) -> &'static str {
        match self {
            Self::Md => ".md",
            Self::Markdown => ".markdown",
            Self::Txt => ".txt",
        }
    }
}

/// 未命名笔记首次保存时默认建议的文件名来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DefaultFileName {
    /// 始终使用默认名（`untitled`，默认）。
    #[default]
    Untitled,
    /// 优先提取文档 YAML `title:`、首个一级/多级标题或首行文字作为建议文件名。
    FirstHeading,
}

impl DefaultFileName {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 2] = [Self::Untitled, Self::FirstHeading];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Untitled => "untitled",
            Self::FirstHeading => "heading",
        }
    }
}

/// 工作区文件树默认排序规则。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileTreeSortOrder {
    /// 按名称升序 A → Z（默认）。
    #[default]
    NameAsc,
    /// 按名称降序 Z → A。
    NameDesc,
    /// 按最近修改时间由新到旧。
    ModifiedDesc,
    /// 按最近创建时间由新到旧。
    CreatedDesc,
}

impl FileTreeSortOrder {
    /// 全部选项，顺序与设置下拉菜单一致。
    pub const ALL: [Self; 4] = [
        Self::NameAsc,
        Self::NameDesc,
        Self::ModifiedDesc,
        Self::CreatedDesc,
    ];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::NameAsc => "name-asc",
            Self::NameDesc => "name-desc",
            Self::ModifiedDesc => "modified-desc",
            Self::CreatedDesc => "created-desc",
        }
    }
}

/// 重命名或移动文档时是否同步更新工作区内指向该文档的内部链接。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkUpdatePolicy {
    /// 自动静默更新所有双链与相对 Markdown 链接（默认）。
    #[default]
    Always,
    /// 检测到引用时弹窗询问用户是否更新。
    Ask,
    /// 不修改其他文档中的链接。
    Never,
}

impl LinkUpdatePolicy {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 3] = [Self::Always, Self::Ask, Self::Never];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::Ask => "ask",
            Self::Never => "never",
        }
    }
}

/// 拖入或粘贴本地图片时的默认处理策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageInsertAction {
    /// 仅把工作区外图片复制到附件目录，工作区内图片直接引用（默认）。
    #[default]
    CopyExternal,
    /// 无论原图位置在哪，统一复制到当前附件目录。
    CopyAlways,
    /// 不复制文件，直接写入指向原路径的链接。
    KeepPath,
}

impl ImageInsertAction {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 3] = [Self::CopyExternal, Self::CopyAlways, Self::KeepPath];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::CopyExternal => "copy-external",
            Self::CopyAlways => "copy-always",
            Self::KeepPath => "keep-path",
        }
    }
}

/// 插入图片时写入 Markdown 的路径格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImagePathStyle {
    /// 相对当前文档目录的紧凑相对路径（如 `assets/pic.png`，默认）。
    #[default]
    Relative,
    /// 强制附带 `./` 前缀的相对路径（如 `./assets/pic.png`）。
    DotSlash,
    /// 规范化后的绝对路径（如 `/Users/.../assets/pic.png`）。
    Absolute,
}

impl ImagePathStyle {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 3] = [Self::Relative, Self::DotSlash, Self::Absolute];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Relative => "relative",
            Self::DotSlash => "dot-slash",
            Self::Absolute => "absolute",
        }
    }
}

/// 导出 PNG 长图时使用的像素缩放倍率。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportImageScale {
    /// 1x 标准分辨率。
    OneX,
    /// 2x 高清视网膜分辨率（默认）。
    #[default]
    TwoX,
    /// 3x 超清打印倍率。
    ThreeX,
}

impl ExportImageScale {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 3] = [Self::OneX, Self::TwoX, Self::ThreeX];

    /// 返回数值倍率（`1.0` / `2.0` / `3.0`）。
    pub const fn as_f32(self) -> f32 {
        match self {
            Self::OneX => 1.0,
            Self::TwoX => 2.0,
            Self::ThreeX => 3.0,
        }
    }

    /// 把浮点倍率对齐到最近的标准档位。
    pub fn from_f32(scale: f32) -> Self {
        if scale < 1.5 {
            Self::OneX
        } else if scale < 2.5 {
            Self::TwoX
        } else {
            Self::ThreeX
        }
    }

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::OneX => "1x",
            Self::TwoX => "2x",
            Self::ThreeX => "3x",
        }
    }
}

/// 导出成功完成后的默认后置动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportAfterAction {
    /// 仅在状态栏提示导出完成（默认）。
    #[default]
    None,
    /// 在系统文件管理器（访达 / 资源管理器）中显示导出文件。
    RevealInFolder,
    /// 使用系统默认应用直接打开导出文件。
    OpenFile,
}

impl ExportAfterAction {
    /// 全部选项，顺序与设置中分段胶囊一致。
    pub const ALL: [Self; 3] = [Self::None, Self::RevealInFolder, Self::OpenFile];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::RevealInFolder => "reveal",
            Self::OpenFile => "open",
        }
    }
}

/// 状态栏创建日期 / 编辑日期的显示格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusBarDateFormat {
    /// 相对时间（`刚刚`、`3 分钟前`、`今天 14:18`、`昨天 09:30`，默认）。
    #[default]
    Relative,
    /// 简洁日期时间（`MM-DD HH:MM`）。
    ShortDateTime,
    /// 完整日期时间（`YYYY-MM-DD HH:MM`）。
    FullDateTime,
    /// 仅日期（`YYYY-MM-DD`）。
    DateOnly,
}

impl StatusBarDateFormat {
    /// 全部选项，顺序与设置中分段控件一致。
    pub const ALL: [Self; 4] = [
        Self::Relative,
        Self::ShortDateTime,
        Self::FullDateTime,
        Self::DateOnly,
    ];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Relative => "relative",
            Self::ShortDateTime => "short",
            Self::FullDateTime => "full",
            Self::DateOnly => "date",
        }
    }
}

/// 窗口底部状态栏的显示方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusBarMode {
    /// 隐藏状态栏（默认在清透文档与极简预设下生效）。
    #[default]
    Hidden,
    /// 窗口底部整行通栏（占据独立底栏高度，与侧栏底条齐平）。
    Bar,
    /// 画布右下角悬浮栏（不占独立底栏高度）。
    Floating,
}

impl StatusBarMode {
    /// 全部选项，顺序与设置中分段控件一致。
    pub const ALL: [Self; 3] = [Self::Hidden, Self::Bar, Self::Floating];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Bar => "bar",
            Self::Floating => "floating",
        }
    }
}

/// Markdown 正文排版与双向文本基准方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextDirection {
    /// 自动按段落首强方向字符判定（默认）。
    #[default]
    Auto,
    /// 强制从左到右（LTR）。
    Ltr,
    /// 强制从右到左（RTL），并镜像块级缩进与引用/列表标线。
    Rtl,
}

impl TextDirection {
    /// 全部选项，顺序与设置中分段控件一致。
    pub const ALL: [Self; 3] = [Self::Auto, Self::Ltr, Self::Rtl];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Ltr => "ltr",
            Self::Rtl => "rtl",
        }
    }
}

/// 应用内更新检查使用的版本通道。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdateChannel {
    /// 稳定版通道（跟随 GitHub `latest` 正式版）。
    #[default]
    Stable,
    /// 测试版通道（跟随滚动 `beta` 预发布通道；正式版发布后自动衔接升级）。
    Beta,
}

impl UpdateChannel {
    /// 全部选项，顺序与设置中分段控件一致。
    pub const ALL: [Self; 2] = [Self::Stable, Self::Beta];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }

    /// 根据版本号判断默认通道。
    pub fn for_version(version: &str) -> Self {
        if version.contains('-') {
            Self::Beta
        } else {
            Self::Stable
        }
    }
}

/// 侧栏与大纲行距密度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiDensity {
    /// 紧凑行距（`22 px`）。
    Compact,
    /// 舒适行距（`26 px`，默认）。
    #[default]
    Comfortable,
}

impl UiDensity {
    /// 全部选项，顺序与设置中分段控件一致。
    pub const ALL: [Self; 2] = [Self::Compact, Self::Comfortable];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Comfortable => "comfortable",
        }
    }
}

/// 文档大纲面板停靠位置（左侧栏或编辑区右侧）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutlineSide {
    /// 停靠在左侧栏内（默认）。
    #[default]
    Left,
    /// 停靠在编辑区右侧。
    Right,
}

impl OutlineSide {
    /// 全部选项，顺序与设置中分段控件一致。
    pub const ALL: [Self; 2] = [Self::Left, Self::Right];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// 写回之前另存的原文件（同目录下的 `config.json.bak`）。
#[derive(Debug, PartialEq)]
pub struct Backup {
    /// 另存的位置。
    pub path: PathBuf,
    /// 原文件可以解析但含有注释（写出的文件不保留注释）时为真；原文件无法解析时为假。
    pub comments: bool,
}
