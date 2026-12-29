//! 右键菜单（文件树、标签栏和编辑区）、点击项目名弹出的最近项目菜单，以及状态栏和设置中的
//! 菜单。
//!
//! 每个菜单先用 [`MenuEntry`] 描述各项（文字、快捷键、图标、子菜单），再交给平台显示；
//! 选中后返回 [`MenuCommand`]，由 [`App::run_menu_command`] 统一执行。

use plinth_editor::encoding::CHOICES;
use std::path::{Path, PathBuf};

use plinth_core::{Indent, LineEnding};
use plinth_editor::{DocumentId, EntryKind};
use plinth_i18n::t;
#[cfg(target_os = "macos")]
use plinth_render::Image;

use super::*;
use crate::app::settings::FontFilter;
use crate::icons;
use crate::keymap::{self, Action, Context, Stroke};

mod anchors;
mod delete;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
mod labels;
mod menus;
mod popup;
mod present;
mod run;

pub use delete::DeleteEvent;
#[cfg(not(target_arch = "wasm32"))]
pub use desktop::{DesktopMenuCommand, DesktopMenuTarget};
pub use menus::*;
pub(crate) use popup::{
    CHECK_COLUMN, ICON_COLUMN, MenuIcon, POPUP_PAD, POPUP_TEXT_X, PopupHit, PopupLevel, PopupMenu,
    PopupRow, WorkspaceMenuIcon, draw_callout_menu_icon, folder_rows,
};
#[cfg(all(test, target_os = "macos"))]
pub(in crate::app) use present::Prepared;

const NOTEBOOK_MENU_WIDTH: f32 = 168.0;

/// 菜单项上显示的文字：标题、右侧对齐的附加数值、标题下方的一行小字，以及悬停提示。
#[derive(Debug, Clone, PartialEq)]
pub struct MenuLabel {
    /// 标题。
    pub title: String,
    /// 同行右侧对齐展示的数值或说明（例如设置档位对应的具体数值）。
    pub detail: Option<String>,
    /// 标题下方的小字。
    pub subtitle: Option<String>,
    /// 悬停提示。
    pub tooltip: Option<String>,
}

impl MenuLabel {
    /// 只有标题的文字。
    pub(crate) fn plain(title: &str) -> MenuLabel {
        MenuLabel {
            title: title.to_owned(),
            detail: None,
            subtitle: None,
            tooltip: None,
        }
    }

    /// 标题与同行右侧对齐数值的两栏文字。
    pub(crate) fn with_detail(title: &str, detail: String) -> MenuLabel {
        MenuLabel {
            title: title.to_owned(),
            detail: Some(detail),
            subtitle: None,
            tooltip: None,
        }
    }
}

/// 菜单项左边图标的宽和高（逻辑像素），等于 `icons::folder` 绘制的目录图标的尺寸 15×12。
const MENU_ICON: (f32, f32) = (15.0, 12.0);

/// 系统菜单在第一项上方留出的空白（逻辑像素）。
///
/// 弹出位置是第一项的左上角，因此菜单外框比内容高出此值。5 为 macOS 26 上的实测值。
const MENU_TOP_PADDING: f32 = 5.0;

/// 按钮下方弹出的菜单与按钮的间距（逻辑像素，经验值），所有按钮菜单（包括「⋯」）共用。
const MENU_GAP: f32 = 4.0;

/// 弹出系统菜单的按钮。
///
/// 菜单打开期间，按钮绘制为按下的样子。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuButton {
    /// 非 macOS 桌面端顶栏左上角的主菜单按钮（`☰`）。
    AppMenu,
    /// 侧栏顶部的项目名。
    Project,
    /// 文件树工具栏收起按钮以后的「⋯」。
    TreeMore,
    /// 标签栏无法容纳全部标签时显示在最右端的「⌄」。
    TabList,
    /// 终端面板标签栏上「+」右边选 shell 的按钮。
    TerminalShells,
    /// 状态栏路径中的第几段（从 0 起）。
    Crumb(usize),
    /// 状态栏右侧的缩进、行尾等项。
    Status(StatusItem),
    /// 文档右上角胶囊中的更多操作按钮（`⋮`）。
    DocMore,
}

/// 菜单中的一条命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand {
    NewFile,
    NewFromTemplate,
    NewBase,
    NewFolder,
    /// 把一个目录加为窗口的附加目录。
    AddFolder,
    AddNotebookWorkspace,
    /// 在应用托管目录下新建独立工作区。
    NewManagedWorkspace,
    /// 打开「设置 › 工作区管理」。
    ManageWorkspaces,
    WorkspacePinToggle,
    WorkspaceHideFromList,
    NotebookOutline,
    NotebookNameOrder(bool),
    TreeModifiedOrder,
    /// 按创建时间降序排列文件树。
    TreeCreatedOrder,
    NotebookShowHidden,
    NotebookRespectGitignore,
    NotebookHideCodeAndConfig,
    SwitchNotebookWorkspace(usize),
    /// 从窗口中移除附加的目录，不改动磁盘上的内容。
    RemoveFolder,
    /// 给窗口中的这组目录起名。
    RenameGroup,
    /// 最近列表第几项是一组目录时，其子菜单的第一项：打开这一组。
    OpenGroup(usize),
    /// 最近列表第几项这一组中的第几个目录（0 为打开的目录）：单独打开它。
    GroupFolder(usize, usize),
    /// 在文件树中导出指定路径的 Markdown 笔记。
    TreeExport(crate::app::export::ExportFormat),
    /// 合并文件树中多选的 Markdown 笔记。
    TreeMergeNotes,
    /// 在系统文件管理器中显示。
    Reveal,
    OpenInTerminal,
    /// 只在该目录中做全局搜索。
    FindInFolder,
    CopyPath,
    CopyRelativePath,
    /// 编辑区：复制 `路径:行`。
    CopyReference,
    Rename,
    Delete,
    /// 文件树里多选时：在编辑区打开选中的各个文件（目录跳过）；搜索结果里：打开这一行所在的
    /// 文件，匹配行还选中这一处。
    OpenFiles,
    /// 在新标签页中打开文件树中的选中文件。
    OpenInNewTab,
    /// 在新窗口中打开文件或目录。
    OpenInNewWindow,
    /// 将当前或选中的标签移到新窗口。
    MoveTabToWindow,
    /// 文件树里正好选中两个文件时：并排比较它们。
    CompareFiles,
    Close,
    CloseOthers,
    CloseRight,
    CloseLeft,
    /// 关闭所有没有未保存修改的标签。
    CloseSaved,
    CloseAll,
    /// 在右边、下边拆出新窗格打开这个标签。
    SplitRight,
    SplitDown,
    /// 把这个标签移到右边、下边新拆出的窗格。
    MoveToSplitRight,
    MoveToSplitDown,
    /// 把标签设为只读（`true`）或恢复为可以编辑。
    ReadOnly(bool),
    /// 把窗口里的全部标签设为只读（`true`）或恢复。
    ReadOnlyAll(bool),
    /// Pin (`true`) or unpin (`false`) an editor tab at the left of the tab strip.
    PinTab(bool),
    /// 「快捷键」页：按新键取代命令原有的快捷键。
    ShortcutChange,
    /// 「快捷键」页：移除命令的全部快捷键。
    ShortcutRemove,
    /// 「快捷键」页：恢复命令的默认快捷键。
    ShortcutReset,
    /// 在文件树中显示并选中该文件。
    RevealInTree,
    /// 标签列表：切换到指定标签，参数为 `documents` 的下标。
    ShowTab(usize),
    /// 用第几个 shell 新建终端。
    NewTerminalShell(usize),
    /// 项目名菜单：最近列表中的目录，参数为列表下标（从 0 起）。
    OpenRecent(usize),
    /// 项目名菜单（按住 `⌥`）：在新窗口中打开最近列表中的目录。
    OpenRecentInNewWindow(usize),
    /// 项目菜单：新建窗口。
    NewWindow,
    OpenFolder,
    OpenDefaultApp,
    /// Desktop-only context menu commands.
    #[cfg(not(target_arch = "wasm32"))]
    Desktop(DesktopMenuCommand),
    CloseFolder,
    Cut,
    Copy,
    Paste,
    /// 在当前行添加书签。
    AddBookmark,
    /// 删除当前行的书签。
    RemoveBookmark,
    /// 列出当前文档的全部书签。
    ListBookmarks,
    /// 拼写检查右键菜单：用第 `0..` 条建议词替换错词。
    SpellReplace(usize),
    /// 拼写检查右键菜单：暂无建议占位（禁用）。
    SpellNoSuggestions,
    /// 拼写检查右键菜单：添加到用户词典白名单。
    SpellAddToDictionary,
    /// 设置中「启动选项」菜单的一项，参数为
    /// [`StartupBehavior::ALL`](plinth_config::StartupBehavior::ALL) 中的序号（从 0 起）。
    StartupBehavior(usize),
    /// 设置中「默认文件位置」菜单的「无」。
    DefaultFileLocationNone,
    /// 设置中「默认文件位置」菜单中的预设目录（下标指向 `App::default_file_location_options`）。
    DefaultFileLocationPreset(usize),
    /// 设置中「向正文拖入普通文件」菜单的一项，参数为
    /// [`DropFileAction::ALL`](plinth_config::DropFileAction::ALL) 中的序号（从 0 起）。
    ImageHost(usize),
    MarkdownDropFileAction(usize),
    /// 设置工作区页中「文件树排序方式」菜单的一项，参数为
    /// [`FileTreeSortOrder::ALL`](plinth_config::FileTreeSortOrder::ALL) 中的序号（从 0 起）。
    FileTreeSortOrder(usize),
    /// 文件图标菜单中的序号。
    FileIconTheme(usize),
    /// Active export preset index into `App::export_presets.presets`.
    ExportPreset(usize),
    /// Preset selected for editing in the Export Presets Manager subpage.
    ExportSubpagePreset(usize),
    SettingsLanguage(plinth_i18n::LocaleChoice),
    /// 设置通用页中「界面语言」菜单的扩展语言包（下标指向 `ExtensionRegistry::localizations`）。
    SettingsExternalLocale(usize),
    OpenFolderMode(Option<bool>),
    DropFolder(usize),
    /// 设置通用页中「外部文件打开方式」菜单的一项。
    ExternalFileOpen(usize),
    /// 设置通用页中「网络代理」菜单：跟随系统。
    NetworkProxySystem,
    /// 设置通用页中「网络代理」菜单：直连（不使用代理）。
    NetworkProxyDirect,
    /// 设置通用页中「网络代理」菜单：输入自定义代理地址。
    NetworkProxyCustom,
    /// 设置中「默认 Shell」菜单的一项：`None` 为系统默认，`Some(i)` 为检测到的第 `i` 个 shell
    /// （从 0 起）。
    DefaultShell(Option<usize>),
    /// 设置中「默认 Shell」菜单的「自定义命令…」，进入输入框。
    DefaultShellCustom,
    /// 设置外观页中「浅色/深色主题」菜单的一项内置主题。
    ThemeBuiltin(usize),
    /// 设置外观页中「浅色/深色主题」菜单的一项自定义主题。
    ThemeCustom(usize),
    /// 当前主题选项，0 表示清单默认值。
    ThemeOption(plinth_theme::ThemeOption, usize),
    /// 当前主题泛化选项组中的一项。
    ThemeGroup(u8, usize),
    /// 设置外观页中「字数统计单位」菜单的一项，参数为
    /// [`WordCountUnit::ALL`](plinth_config::WordCountUnit::ALL) 中的序号。
    WordCountUnit(usize),
    /// 状态栏信息摘要只读项（字数统计明细 / 文件路径 / 编码头等，按编号路由动态文案）。
    StatusInfo(u8),
    /// 状态栏大纲弹窗：跳转到第 `usize` 个标题。
    StatusJumpHeading(usize),
    /// 状态栏保存状态弹窗：浏览本地版本历史。
    StatusOpenHistory,
    /// 状态栏保存状态弹窗：切换只读状态。
    StatusToggleReadOnly,
    /// 状态栏拼写检查弹窗：跳至首个拼写问题。
    StatusSpellJumpFirst,
    /// 状态栏拼写检查弹窗：重新检查拼写。
    StatusSpellRecheck,
    /// 状态栏拼写检查弹窗：切换输入时拼写检查。
    StatusSpellToggle,
    /// 状态栏文字方向菜单：选择 `TextDirection::ALL[usize]`。
    StatusTextDirection(usize),
    /// 设置外观页中「字体大小」菜单的一项：`None` 为自动（跟随主题），`Some(i)` 为预设序号。
    MarkdownFontSize(Option<usize>),
    /// 设置外观页中「字体大小」菜单的「自定义…」，进入输入框。
    MarkdownFontSizeCustom,
    /// 设置外观页中「行高」菜单的一项：`None` 为自动（跟随主题），`Some(i)` 为预设序号。
    LineHeight(Option<usize>),
    /// 设置外观页中「行高」菜单的「自定义…」，进入输入框。
    LineHeightCustom,
    LetterSpacing(Option<usize>),
    /// 设置外观页中「字间距」菜单的「自定义…」，进入输入框。
    LetterSpacingCustom,
    /// 设置外观页中「内容宽度」菜单的一项：`None` 为自动（跟随主题），`Some(i)` 为预设序号。
    ContentWidth(Option<usize>),
    /// 右上角更多菜单「正文宽度」命令项，与设置页「内容宽度」四档一致（macOS 原生菜单与 CPUI 均改为内联分段控件）。
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "kept for MenuEntry::offers and command tests")
    )]
    TextWidth(plinth_config::TextWidth),
    /// 设置外观页中「内容宽度」菜单的「全宽 (100%)」。
    ContentWidthFull,
    /// 设置外观页中「内容宽度」菜单的「自定义…」，进入输入框。
    ContentWidthCustom,
    /// 设置外观页中「段落间距」菜单的一项：`None` 为自动（跟随主题），`Some(i)` 为预设序号。
    ParagraphSpacing(Option<usize>),
    /// 设置外观页中「段落间距」菜单的「自定义…」，进入输入框。
    ParagraphSpacingCustom,
    /// 设置外观页中「段落首行缩进」菜单的一项，参数为 [`FIRST_LINE_INDENT_OPTIONS`] 的序号。
    FirstLineIndent(usize),
    /// 设置中「Meta 键」菜单的一项，参数为
    /// [`OptionAsMeta::ALL`](plinth_config::OptionAsMeta::ALL) 中的序号（从 0 起）。
    OptionAsMeta(usize),
    /// 设置中字体菜单的「系统默认」（终端字体为「跟随编辑器」）。
    FontDefault,
    /// 设置中字体菜单的一项，参数为 [`plinth_render::installed_fonts`] 中的序号（从 0 起）。
    Font(usize),
    /// 外观页推荐字体菜单项，携带稳定字族名与所在分组（用于试排示例与下载状态）。
    QuickFont(&'static str, FontFilter),
    IndentUsingSpaces,
    IndentUsingTabs,
    /// 缩进宽度：空格缩进时为空格数，制表符缩进时为一个 Tab 占的列数。
    IndentSize(usize),
    /// 把已有的缩进转换为空格。
    ConvertToSpaces,
    /// 把已有的缩进转换为制表符。
    ConvertToTabs,
    /// 从内容中重新检测缩进方式。
    DetectIndentation,
    /// 更换行尾。
    LineEnding(LineEnding),
    /// 通过编码重新打开，参数为编码在 `encoding::CHOICES` 中的序号（从 0 起）。
    ReopenEncoding(usize),
    /// 通过编码保存，参数为编码在 `encoding::CHOICES` 中的序号（从 0 起）。
    SaveEncoding(usize),
    /// 状态栏语言菜单：改用这种语言，参数为语言在 `plinth_syntax::languages()` 中的序号（从 0 起）。
    UseLanguage(usize),
    /// 状态栏语言菜单：改为纯文本。
    UsePlainText,
    /// 状态栏语言菜单：按文件名重新识别。
    DetectLanguage,
    /// 文件树工具栏的「⋯」：刷新目录。
    TreeRefresh,
    /// 文件树工具栏的「⋯」：折叠所有目录。
    TreeCollapseAll,
    /// 文件树工具栏的「⋯」：定位当前文件。
    TreeLocate,
    SelectAll,
    /// Markdown 预览：把光标放到右键点中的字在原文中的位置，切回文字（只看预览时改为分栏）。
    /// Markdown 预览：显示行号（显示时打勾）。
    MarkdownLineNumbers,
    /// Markdown 代码块：显示行号和分隔线（显示时打勾）。
    MarkdownCodeLineNumbers,
    /// 终端：查找。
    TerminalFind,
    /// 终端：清屏和回滚缓冲。
    TerminalClear,
    /// 终端：最大化面板（最大化时打勾）。
    TerminalMaximize,
    /// 把终端面板停靠到另一边。
    TerminalDock,
    NewTerminal,
    /// 终端：拆分标签，新终端在当前终端的目录里启动。
    SplitTerminal,
    /// 终端标签：改名字。
    RenameTerminal,
    CloseTerminal,
    /// 终端标签：关闭其他终端标签。
    CloseOtherTerminals,
    /// 终端：右键点着的命令块的命令行。
    CopyCommand,
    /// 终端：右键点着的命令块的整段输出。
    CopyOutput,
    /// 终端：再运行一次右键点着的命令。
    Rerun,
    /// 搜索结果：替换这一行，`true` 是文件行（替换这个文件里剩下的全部匹配），`false` 是匹配行
    /// （只替换这一处）。
    ///
    /// 替换输入展开时才有。
    ReplaceResult(bool),
    /// 搜索结果：把这一行从结果中移除，不改文件。
    DismissResult,
    /// 可编辑的预览中光标位于表格内时的表格操作：增删行和列、修改对齐、删除整张表。
    ///
    /// 操作名与表格工具栏共用，见 `view::preview::markdown` 的 `table_tools`。
    Table(&'static str),
    /// 把右键点击的图片的宽度改为正文宽度的百分比，0 表示去掉写明的大小。
    ImageWidth(u32),
    /// 可编辑的预览：粘贴为纯文本。
    PastePlain,
    CopyMarkdown,
    CopyRichText,
    CopyPlainText,
    CopyHtml,
    /// 界面缩放比例选项（百分比）。
    ZoomPercent(u16),
    EditProperty,
    PropertyExportYaml,
    PropertyImportYaml,
    PropertyType(plinth_preview::markdown::properties::Kind),
    PropertyAddKind(plinth_preview::markdown::properties::path::ValueKind),
    PropertyNestedType(plinth_preview::markdown::properties::path::ValueKind),
    PropertyNestedToggleFlow,
    PropertyNestedInsert(i8),
    PropertyNestedMove(i8),
    PropertyNestedDelete,
    PropertyMoveUp,
    PropertyMoveDown,
    PropertyToggleListStyle,
    PropertyCheck(bool),
    PropertyOption(usize),
    /// 在新标签中打开右键点击的本地图片。
    OpenImage,
    UploadImage,
    CopyImagePixels,
    CopyLinkText,
    CopyLinkAddress,
    /// 桌面主菜单里的编辑器/应用命令。
    DesktopAction(Action),
    /// 桌面主菜单里的「检查更新…」。
    CheckForUpdates,
    ApplyUpdate(crate::app::WindowUpdate),
    /// 桌面主菜单里的帮助链接（标题与网址）。
    OpenLink(&'static str, &'static str),
    /// 桌面主菜单里的全屏切换。
    ToggleFullscreen,
    /// 在默认收起侧栏的单文件窗口中打开文件。
    OpenInStandaloneWindow,
    /// 在右侧分栏中打开笔记。
    TreeOpenSplitRight,
    TreeOpenSplitDown,
    /// 拷贝笔记 `[[标题]]` 双链。
    TreeCopyNoteLink,
    /// Pin (`true`) or unpin (`false`) a note in the file tree and flat list.
    TreePinNote(bool),
    /// 复制为富文本。
    TreeCopyAsRichText,
    /// 复制为 HTML。
    TreeCopyAsHtml,
    /// 复制为纯文本。
    TreeCopyAsPlainText,
    /// Duplicate note or file.
    TreeDuplicateNote,
    /// Move note or file to another folder.
    TreeMoveTo,
    /// `.base` 数据库表头菜单：升序排序。
    BaseSortAsc,
    /// `.base` 数据库表头菜单：降序排序。
    BaseSortDesc,
    /// `.base` 数据库表头菜单：清除排序。
    BaseSortClear,
    /// `.base` 数据库表头菜单：按当前列分组。
    BaseGroupColumn,
    /// `.base` 数据库菜单：不分组。
    BaseGroupClear,
    /// `.base` 数据库「分组」菜单中第 `i` 个属性。
    BaseGroupProperty(usize),
    /// `.base` 数据库表头「汇总」子菜单选项。
    BaseSummary(Option<plinth_preview::base::SummaryOp>),
    /// `.base` 数据库表头「隐藏列」。
    BaseHideColumn,
    /// `.base` 数据库表头「左移一列」。
    BaseMoveColumnLeft,
    /// `.base` 数据库表头「右移一列」。
    BaseMoveColumnRight,
    /// `.base` 数据库切换视图类型（Table / Cards / List）。
    BaseViewKind(plinth_preview::base::ViewKind),
    /// `.base` 数据库新建指定类型视图。
    BaseAddView(plinth_preview::base::ViewKind),
    /// `.base` 数据库复制当前视图。
    BaseDuplicateView,
    /// `.base` 数据库删除当前视图。
    BaseDeleteView,
    /// `.base` 数据库筛选器选择第 `i` 个属性。
    BaseFilterPickProp(usize),
    /// `.base` 数据库筛选器选择比较操作符。
    BaseFilterPickOp(plinth_preview::base::FilterOp),
    /// 切换 Callout 提示块类别（点击提示块标题徽标弹出的菜单）。
    CalloutKind(plinth_preview::markdown::Alert),
}

/// 行尾菜单中可列出的行尾；CR 只在文件本来就是 CR 时才列出。
const LINE_ENDINGS: [LineEnding; 3] = [LineEnding::Lf, LineEnding::CrLf, LineEnding::Cr];

/// 缩进宽度菜单中列出的宽度范围，1 到 8（空格数，或一个 Tab 占的列数）。
pub const INDENT_SIZES: std::ops::RangeInclusive<usize> = 1..=8;

impl MenuCommand {
    fn rich_content_label(self) -> Option<&'static str> {
        let label = match self {
            MenuCommand::Table(op) => match op {
                "row-above" => t!("menu-table-insert-row-above"),
                "row" => t!("menu-table-insert-row-below"),
                "column-left" => t!("menu-table-insert-column-left"),
                "column" => t!("menu-table-insert-column-right"),
                "move-row-up" => t!("menu-table-move-row-up"),
                "move-row-down" => t!("menu-table-move-row-down"),
                "move-col-left" => t!("menu-table-move-col-left"),
                "move-col-right" => t!("menu-table-move-col-right"),
                "sort-asc" => t!("menu-table-sort-asc"),
                "sort-desc" => t!("menu-table-sort-desc"),
                "copy-row" => t!("menu-table-copy-row"),
                "copy-column" => t!("menu-table-copy-column"),
                "cut-row" => t!("menu-table-cut-row"),
                "cut-column" => t!("menu-table-cut-column"),
                "source-table" => t!("preview-source-show"),
                "copy-table" => t!("menu-table-copy-table"),
                "select-table" => t!("menu-table-select-table"),
                "delete-row" => t!("preview-table-delete-row"),
                "delete-column" => t!("preview-table-delete-column"),
                "left" => t!("menu-table-align-left"),
                "center" => t!("menu-table-align-center"),
                "right" => t!("menu-table-align-right"),
                "reset-widths" => t!("menu-table-reset-widths"),
                "delete" => t!("preview-table-delete"),
                _ => "",
            },
            MenuCommand::EditProperty => t!("properties-edit"),
            MenuCommand::PropertyType(kind) => {
                crate::app::preview::markdown::properties::kind_label(kind)
            }
            MenuCommand::PropertyExportYaml => t!("properties-copy-yaml"),
            MenuCommand::PropertyImportYaml => t!("properties-paste-yaml"),
            MenuCommand::PropertyAddKind(kind) | MenuCommand::PropertyNestedType(kind) => {
                crate::app::preview::markdown::properties::value_kind_label(kind)
            }
            MenuCommand::PropertyNestedToggleFlow => t!("properties-inline-flow"),
            MenuCommand::PropertyNestedInsert(delta) if delta < 0 => t!("properties-insert-above"),
            MenuCommand::PropertyNestedInsert(_) => t!("properties-insert-below"),
            MenuCommand::PropertyNestedMove(delta) if delta < 0 => t!("properties-move-up"),
            MenuCommand::PropertyNestedMove(_) => t!("properties-move-down"),
            MenuCommand::PropertyNestedDelete => t!("properties-delete-field"),
            MenuCommand::PropertyMoveUp => t!("properties-move-up"),
            MenuCommand::PropertyMoveDown => t!("properties-move-down"),
            MenuCommand::PropertyToggleListStyle => t!("properties-toggle-list-style"),
            MenuCommand::PropertyCheck(true) => t!("properties-check"),
            MenuCommand::PropertyCheck(false) => t!("properties-uncheck"),
            MenuCommand::PropertyOption(_) => t!("properties-options"),
            MenuCommand::CalloutKind(alert) => match alert {
                plinth_preview::markdown::Alert::Note => t!("menu-callout-note"),
                plinth_preview::markdown::Alert::Tip => t!("menu-callout-tip"),
                plinth_preview::markdown::Alert::Important => t!("menu-callout-important"),
                plinth_preview::markdown::Alert::Warning => t!("menu-callout-warning"),
                plinth_preview::markdown::Alert::Caution => t!("menu-callout-caution"),
            },
            MenuCommand::BaseSortAsc => t!("base-sort-asc"),
            MenuCommand::BaseSortDesc => t!("base-sort-desc"),
            MenuCommand::BaseSortClear => t!("base-sort-clear"),
            MenuCommand::BaseGroupColumn => t!("base-group-by"),
            MenuCommand::BaseGroupClear => t!("base-group-none"),
            MenuCommand::BaseGroupProperty(_) => "",
            MenuCommand::BaseSummary(None) => t!("base-summary-none"),
            MenuCommand::BaseSummary(Some(op)) => {
                use plinth_preview::base::SummaryOp;
                match op {
                    SummaryOp::Count => t!("base-summary-count"),
                    SummaryOp::Empty => t!("base-summary-empty"),
                    SummaryOp::Filled => t!("base-summary-filled"),
                    SummaryOp::Unique => t!("base-summary-unique"),
                    SummaryOp::Sum => t!("base-summary-sum"),
                    SummaryOp::Average => t!("base-summary-average"),
                    SummaryOp::Min => t!("base-summary-min"),
                    SummaryOp::Max => t!("base-summary-max"),
                    SummaryOp::Median => t!("base-summary-median"),
                    SummaryOp::Range => t!("base-summary-range"),
                    SummaryOp::Checked => t!("base-summary-checked"),
                    SummaryOp::Unchecked => t!("base-summary-unchecked"),
                }
            }
            MenuCommand::BaseHideColumn => t!("base-col-hide"),
            MenuCommand::BaseMoveColumnLeft => t!("base-col-move-left"),
            MenuCommand::BaseMoveColumnRight => t!("base-col-move-right"),
            MenuCommand::BaseViewKind(kind) | MenuCommand::BaseAddView(kind) => {
                use plinth_preview::base::ViewKind;
                match kind {
                    ViewKind::Table => t!("base-view-table"),
                    ViewKind::Cards => t!("base-view-cards"),
                    ViewKind::List => t!("base-view-list"),
                }
            }
            MenuCommand::BaseDuplicateView => t!("base-view-duplicate"),
            MenuCommand::BaseDeleteView => t!("base-view-delete"),
            MenuCommand::BaseFilterPickProp(_) => "",
            MenuCommand::BaseFilterPickOp(op) => crate::app::preview::base::filter_op_label(op),
            _ => return None,
        };
        Some(label)
    }

    /// 返回菜单项的标题；带数据的项（最近的目录、工作树）由调用方给出标题，这里返回空串。
    pub fn label(self) -> &'static str {
        if let Some(label) = self.rich_content_label() {
            return label;
        }
        match self {
            MenuCommand::NewFile => t!("menu-new-file"),
            MenuCommand::NewFromTemplate => t!("cmd-new-from-template"),
            MenuCommand::NewBase => t!("menu-new-base"),
            MenuCommand::NewFolder => t!("menu-new-folder"),
            MenuCommand::AddFolder => t!("cmd-add-folder"),
            MenuCommand::AddNotebookWorkspace => t!("workspace-add-notebook"),
            MenuCommand::NewManagedWorkspace => t!("workspace-new-managed"),
            MenuCommand::ManageWorkspaces => t!("workspace-manage-workspaces"),
            MenuCommand::WorkspacePinToggle => t!("workspace-pin"),
            MenuCommand::WorkspaceHideFromList => t!("workspace-hide-from-list"),
            MenuCommand::NotebookOutline => t!("workspace-outline-title"),
            MenuCommand::NotebookNameOrder(false) => t!("workspace-tree-name-ascending"),
            MenuCommand::NotebookNameOrder(true) => t!("workspace-tree-name-descending"),
            MenuCommand::TreeModifiedOrder => t!("workspace-tree-modified-order"),
            MenuCommand::TreeCreatedOrder => t!("workspace-tree-created-order"),
            MenuCommand::TreeExport(format) => {
                use crate::app::export::ExportFormat::*;
                match format {
                    Pdf => Action::ExportPdf.title(),
                    Html => Action::ExportHtml.title(),
                    Png => Action::ExportImage.title(),
                    Markdown => Action::ExportMarkdown.title(),
                    Docx => Action::ExportDocx.title(),
                    Epub => Action::ExportEpub.title(),
                    Latex => Action::ExportLatex.title(),
                    Rtf => Action::ExportRtf.title(),
                }
            }
            MenuCommand::TreeMergeNotes => t!("menu-tree-merge-notes"),
            MenuCommand::NotebookShowHidden => t!("workspace-tree-show-hidden"),
            MenuCommand::NotebookRespectGitignore => t!("workspace-tree-respect-gitignore"),
            MenuCommand::NotebookHideCodeAndConfig => t!("workspace-tree-hide-code-config"),
            MenuCommand::SwitchNotebookWorkspace(_) => "",
            MenuCommand::RemoveFolder => t!("menu-remove-folder"),
            MenuCommand::RenameGroup => t!("menu-rename-group"),
            MenuCommand::OpenGroup(_) => t!("menu-open-group"),
            MenuCommand::GroupFolder(..) => "",
            MenuCommand::Reveal => crate::system::reveal_label(),
            MenuCommand::OpenInTerminal => t!("menu-open-in-terminal"),
            MenuCommand::OpenDefaultApp => t!("menu-open-default-app"),
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::Desktop(cmd) => cmd.label(),
            MenuCommand::FindInFolder => t!("cmd-find-in-folder"),
            MenuCommand::CopyPath => t!("cmd-copy-path"),
            MenuCommand::CopyRelativePath => t!("cmd-copy-relative-path"),
            MenuCommand::CopyReference => t!("cmd-copy-reference"),
            MenuCommand::Rename => t!("cmd-rename-file"),
            MenuCommand::Delete => t!("cmd-delete-file"),
            MenuCommand::Close => t!("common-close"),
            MenuCommand::CloseOthers => t!("cmd-close-other-tabs"),
            MenuCommand::SplitRight => t!("cmd-split-right"),
            MenuCommand::SplitDown => t!("cmd-split-down"),
            MenuCommand::MoveToSplitRight => t!("cmd-move-to-split-right"),
            MenuCommand::MoveToSplitDown => t!("cmd-move-to-split-down"),
            MenuCommand::CloseRight => t!("menu-close-tabs-right"),
            MenuCommand::CloseLeft => t!("menu-close-tabs-left"),
            MenuCommand::OpenFiles => t!("cmd-open-selected"),
            MenuCommand::OpenInNewTab => t!("cmd-open-in-new-tab"),
            MenuCommand::OpenInNewWindow => t!("menu-open-in-new-window"),
            MenuCommand::MoveTabToWindow => t!("cmd-move-tab-to-window"),
            MenuCommand::CompareFiles => t!("menu-compare-selected"),
            MenuCommand::CloseSaved => t!("menu-close-saved-tabs"),
            MenuCommand::ReadOnly(true) => t!("menu-set-read-only"),
            MenuCommand::ReadOnly(false) => t!("menu-clear-read-only"),
            MenuCommand::ReadOnlyAll(true) => t!("menu-set-read-only-all"),
            MenuCommand::ReadOnlyAll(false) => t!("menu-clear-read-only-all"),
            MenuCommand::PinTab(true) => t!("menu-tab-pin"),
            MenuCommand::PinTab(false) => t!("menu-tab-unpin"),
            MenuCommand::ShortcutChange => t!("menu-shortcut-change"),
            MenuCommand::ShortcutRemove => t!("menu-shortcut-remove"),
            MenuCommand::ShortcutReset => t!("menu-shortcut-reset"),
            MenuCommand::CloseAll => t!("cmd-close-all-tabs"),
            MenuCommand::RevealInTree => t!("menu-reveal-in-tree"),
            MenuCommand::OpenRecent(_)
            | MenuCommand::ShowTab(_)
            | MenuCommand::NewTerminalShell(_)
            | MenuCommand::DefaultShell(Some(_))
            | MenuCommand::TerminalDock
            | MenuCommand::OpenRecentInNewWindow(_) => "",
            MenuCommand::DefaultShell(None) => t!("settings-terminal-shell-default"),
            MenuCommand::DefaultShellCustom => t!("settings-terminal-shell-custom"),
            MenuCommand::ExternalFileOpen(i) => plinth_config::ExternalFileOpen::ALL
                .get(i)
                .map_or("", |&choice| {
                    crate::layout::external_file_open_label(choice)
                }),
            MenuCommand::NetworkProxySystem => t!("settings-network-proxy-system"),
            MenuCommand::NetworkProxyDirect => t!("settings-network-proxy-direct"),
            MenuCommand::NetworkProxyCustom => t!("settings-network-proxy-custom"),
            MenuCommand::OptionAsMeta(i) => plinth_config::OptionAsMeta::ALL
                .get(i)
                .map_or("", |&choice| crate::layout::option_as_meta_label(choice)),
            MenuCommand::TreeRefresh => t!("workspace-tree-tool-refresh"),
            MenuCommand::TreeCollapseAll => t!("menu-tree-collapse-all"),
            MenuCommand::TreeLocate => t!("menu-tree-locate"),
            MenuCommand::SelectAll => t!("cmd-select-all"),
            MenuCommand::MarkdownLineNumbers => t!("menu-markdown-line-numbers"),
            MenuCommand::MarkdownCodeLineNumbers => t!("menu-markdown-code-line-numbers"),
            MenuCommand::TerminalFind => t!("cmd-find"),
            MenuCommand::TerminalClear => t!("menu-terminal-clear"),
            MenuCommand::TerminalMaximize => t!("menu-terminal-maximize"),
            MenuCommand::NewTerminal => t!("cmd-new-terminal"),
            MenuCommand::SplitTerminal => t!("cmd-split-terminal"),
            MenuCommand::RenameTerminal => t!("cmd-rename-file"),
            MenuCommand::CloseTerminal => t!("menu-terminal-close"),
            MenuCommand::CloseOtherTerminals => t!("cmd-close-other-tabs"),
            MenuCommand::CopyCommand => t!("menu-terminal-copy-command"),
            MenuCommand::CopyOutput => t!("menu-terminal-copy-output"),
            MenuCommand::Rerun => t!("menu-terminal-rerun"),
            MenuCommand::ReplaceResult(true) => t!("cmd-replace-all"),
            MenuCommand::ReplaceResult(false) => t!("cmd-replace"),
            MenuCommand::DismissResult => t!("menu-search-dismiss"),
            MenuCommand::SpellReplace(_) => "",
            MenuCommand::SpellNoSuggestions => t!("menu-spell-no-suggestions"),
            MenuCommand::SpellAddToDictionary => t!("menu-spell-add-dictionary"),
            MenuCommand::StartupBehavior(i) => plinth_config::StartupBehavior::ALL
                .get(i)
                .map_or("", |&choice| crate::layout::startup_behavior_label(choice)),
            MenuCommand::DefaultFileLocationNone => t!("settings-default-file-location-none"),
            MenuCommand::DefaultFileLocationPreset(_) => "",
            MenuCommand::ImageHost(_) => "",
            MenuCommand::MarkdownDropFileAction(i) => plinth_config::DropFileAction::ALL
                .get(i)
                .map_or("", |&choice| crate::layout::drop_file_action_label(choice)),
            MenuCommand::FileTreeSortOrder(i) => plinth_config::FileTreeSortOrder::ALL
                .get(i)
                .map_or("", |&choice| {
                    crate::layout::file_tree_sort_order_label(choice)
                }),
            MenuCommand::SettingsLanguage(choice) => crate::layout::language_label(choice),
            MenuCommand::SettingsExternalLocale(_) | MenuCommand::FileIconTheme(_) => "",
            MenuCommand::OpenFolderMode(choice) => crate::layout::open_folder_label(choice),
            MenuCommand::DropFolder(i) => plinth_config::FolderDrop::ALL
                .get(i)
                .map_or("", |&c| crate::layout::drop_folder_label(c)),
            MenuCommand::FontDefault => t!("settings-font-default"),
            MenuCommand::QuickFont(family, _) => family,
            MenuCommand::ThemeBuiltin(_)
            | MenuCommand::ThemeCustom(_)
            | MenuCommand::ThemeOption(..)
            | MenuCommand::ThemeGroup(..)
            | MenuCommand::ExportPreset(_)
            | MenuCommand::ExportSubpagePreset(_) => "",
            MenuCommand::MarkdownFontSize(None)
            | MenuCommand::LineHeight(None)
            | MenuCommand::LetterSpacing(None)
            | MenuCommand::ContentWidth(None)
            | MenuCommand::ParagraphSpacing(None) => t!("settings-follow-theme"),
            MenuCommand::MarkdownFontSizeCustom
            | MenuCommand::LineHeightCustom
            | MenuCommand::LetterSpacingCustom
            | MenuCommand::ContentWidthCustom
            | MenuCommand::ParagraphSpacingCustom => t!("settings-custom-value"),
            MenuCommand::WordCountUnit(_)
            | MenuCommand::StatusInfo(_)
            | MenuCommand::StatusJumpHeading(_)
            | MenuCommand::StatusOpenHistory
            | MenuCommand::StatusToggleReadOnly
            | MenuCommand::StatusSpellJumpFirst
            | MenuCommand::StatusSpellRecheck
            | MenuCommand::StatusSpellToggle
            | MenuCommand::StatusTextDirection(_)
            | MenuCommand::MarkdownFontSize(Some(_))
            | MenuCommand::LineHeight(Some(_))
            | MenuCommand::LetterSpacing(Some(_))
            | MenuCommand::ContentWidth(Some(_))
            | MenuCommand::ContentWidthFull
            | MenuCommand::ParagraphSpacing(Some(_))
            | MenuCommand::FirstLineIndent(_) => "",
            MenuCommand::Font(_) => "",
            MenuCommand::NewWindow => t!("cmd-new-window"),
            MenuCommand::PastePlain => t!("menu-paste-plain"),
            MenuCommand::CopyMarkdown => t!("cmd-markdown-copy"),
            MenuCommand::CopyRichText => t!("cmd-markdown-copy-rich"),
            MenuCommand::CopyPlainText => t!("cmd-markdown-copy-plain"),
            MenuCommand::CopyHtml => t!("cmd-markdown-copy-html"),
            MenuCommand::DesktopAction(action) => {
                crate::app::input::desktop_menu::spec::action_title(action)
            }
            MenuCommand::CheckForUpdates => t!("menu-check-updates"),
            MenuCommand::ApplyUpdate(update) => update.title(),
            MenuCommand::OpenLink(title, _) => title,
            MenuCommand::ToggleFullscreen => t!("menu-fullscreen"),
            MenuCommand::OpenInStandaloneWindow => t!("menu-open-in-standalone-window"),
            MenuCommand::TextWidth(width) => crate::layout::text_width_label(width),
            MenuCommand::TreeOpenSplitRight => t!("menu-tree-open-split-right"),
            MenuCommand::TreeOpenSplitDown => t!("menu-tree-open-split-down"),
            MenuCommand::TreeCopyNoteLink => t!("menu-tree-copy-note-link"),
            MenuCommand::TreePinNote(true) => t!("menu-tree-pin-note"),
            MenuCommand::TreePinNote(false) => t!("menu-tree-unpin-note"),
            MenuCommand::TreeCopyAsRichText => t!("menu-tree-copy-as-rich-text"),
            MenuCommand::TreeCopyAsHtml => t!("menu-tree-copy-as-html"),
            MenuCommand::TreeCopyAsPlainText => t!("menu-tree-copy-as-plain-text"),
            MenuCommand::TreeDuplicateNote => t!("menu-tree-duplicate-note"),
            MenuCommand::TreeMoveTo => t!("menu-move-to"),
            MenuCommand::OpenImage => t!("menu-open-image"),
            MenuCommand::UploadImage => t!("menu-upload-image"),
            MenuCommand::CopyImagePixels => t!("menu-copy-image-pixels"),
            MenuCommand::CopyLinkText => t!("menu-copy-link-text"),
            MenuCommand::CopyLinkAddress => t!("menu-copy-link-address"),
            MenuCommand::ImageWidth(percent) => match percent {
                25 => "25%",
                50 => "50%",
                75 => "75%",
                100 => "100%",
                _ => t!("menu-image-original-size"),
            },
            MenuCommand::OpenFolder => t!("cmd-open-folder"),
            MenuCommand::CloseFolder => t!("cmd-close-folder"),
            MenuCommand::Cut => t!("cmd-cut"),
            MenuCommand::Copy => t!("cmd-copy"),
            MenuCommand::Paste => t!("cmd-paste"),
            MenuCommand::AddBookmark => t!("menu-add-bookmark"),
            MenuCommand::RemoveBookmark => t!("menu-remove-bookmark"),
            MenuCommand::ListBookmarks => t!("cmd-list-bookmarks"),
            MenuCommand::IndentUsingSpaces => t!("cmd-indent-using-spaces"),
            MenuCommand::IndentUsingTabs => t!("cmd-indent-using-tabs"),
            MenuCommand::IndentSize(n) => ["1", "2", "3", "4", "5", "6", "7", "8"]
                .get(n.wrapping_sub(1))
                .copied()
                .unwrap_or(""),
            MenuCommand::ConvertToSpaces => t!("cmd-convert-indentation-to-spaces"),
            MenuCommand::ConvertToTabs => t!("cmd-convert-indentation-to-tabs"),
            MenuCommand::DetectIndentation => t!("cmd-detect-indentation"),
            MenuCommand::LineEnding(eol) => eol.label(),
            MenuCommand::ReopenEncoding(i) | MenuCommand::SaveEncoding(i) => {
                CHOICES.get(i).map_or("", |(_, label)| label)
            }
            MenuCommand::UseLanguage(i) => plinth_syntax::languages().get(i).map_or("", |l| l.name),
            MenuCommand::UsePlainText => plinth_syntax::detect("").name,
            MenuCommand::DetectLanguage => t!("menu-detect-language"),
            MenuCommand::ZoomPercent(_) => "",
            // Handled by `rich_content_label` above.
            MenuCommand::Table(_)
            | MenuCommand::EditProperty
            | MenuCommand::PropertyType(_)
            | MenuCommand::PropertyExportYaml
            | MenuCommand::PropertyImportYaml
            | MenuCommand::PropertyAddKind(_)
            | MenuCommand::PropertyNestedType(_)
            | MenuCommand::PropertyNestedToggleFlow
            | MenuCommand::PropertyNestedInsert(_)
            | MenuCommand::PropertyNestedMove(_)
            | MenuCommand::PropertyNestedDelete
            | MenuCommand::PropertyMoveUp
            | MenuCommand::PropertyMoveDown
            | MenuCommand::PropertyToggleListStyle
            | MenuCommand::PropertyCheck(_)
            | MenuCommand::PropertyOption(_)
            | MenuCommand::CalloutKind(_)
            | MenuCommand::BaseSortAsc
            | MenuCommand::BaseSortDesc
            | MenuCommand::BaseSortClear
            | MenuCommand::BaseGroupColumn
            | MenuCommand::BaseGroupClear
            | MenuCommand::BaseGroupProperty(_)
            | MenuCommand::BaseSummary(_)
            | MenuCommand::BaseHideColumn
            | MenuCommand::BaseMoveColumnLeft
            | MenuCommand::BaseMoveColumnRight
            | MenuCommand::BaseViewKind(_)
            | MenuCommand::BaseAddView(_)
            | MenuCommand::BaseDuplicateView
            | MenuCommand::BaseDeleteView
            | MenuCommand::BaseFilterPickProp(_)
            | MenuCommand::BaseFilterPickOp(_) => "",
        }
    }

    /// 返回键位表中对应的命令，菜单右侧据此显示该命令的快捷键；没有对应命令时返回 `None`。
    pub fn action(self) -> Option<Action> {
        Some(match self {
            MenuCommand::Reveal => Action::RevealInFinder,
            MenuCommand::OpenInTerminal => Action::OpenInTerminal,
            MenuCommand::FindInFolder => Action::FindInFolder,
            MenuCommand::CopyPath => Action::CopyPath,
            MenuCommand::CopyRelativePath => Action::CopyRelativePath,
            MenuCommand::CopyReference => Action::CopyReference,
            MenuCommand::Rename => Action::RenameFile,
            MenuCommand::CopyMarkdown => Action::MarkdownCopy,
            MenuCommand::CopyRichText => Action::MarkdownCopyRich,
            MenuCommand::CopyPlainText => Action::MarkdownCopyPlain,
            MenuCommand::CopyHtml => Action::MarkdownCopyHtml,
            MenuCommand::Delete => Action::DeleteFile,
            MenuCommand::Close => Action::CloseTab,
            MenuCommand::CloseOthers => Action::CloseOtherTabs,
            MenuCommand::SplitRight => Action::SplitRight,
            MenuCommand::SplitDown => Action::SplitDown,
            MenuCommand::MoveToSplitRight => Action::MoveToSplitRight,
            MenuCommand::MoveToSplitDown => Action::MoveToSplitDown,
            MenuCommand::MoveTabToWindow => Action::MoveTabToWindow,
            MenuCommand::ReadOnly(_) => Action::ToggleReadOnly,
            MenuCommand::ReadOnlyAll(_) => Action::ToggleReadOnlyAll,
            MenuCommand::CloseAll => Action::CloseAllTabs,
            MenuCommand::NewWindow => Action::NewWindow,
            MenuCommand::OpenFolder => Action::OpenFolder,
            MenuCommand::CloseFolder => Action::CloseFolder,
            MenuCommand::NotebookShowHidden => Action::ToggleHiddenFiles,
            MenuCommand::Cut => Action::Cut,
            MenuCommand::Copy => Action::Copy,
            MenuCommand::Paste => Action::Paste,
            MenuCommand::SelectAll => Action::SelectAll,
            MenuCommand::TerminalFind => Action::FindInTerminal,
            MenuCommand::TerminalClear => Action::ClearTerminal,
            MenuCommand::TerminalMaximize => Action::MaximizeTerminal,
            MenuCommand::TerminalDock => Action::ToggleTerminalPosition,
            MenuCommand::NewTerminal => Action::NewTerminal,
            MenuCommand::SplitTerminal => Action::SplitTerminal,
            MenuCommand::RenameTerminal => Action::RenameTerminal,
            MenuCommand::CloseTerminal => Action::CloseTerminal,
            MenuCommand::AddBookmark | MenuCommand::RemoveBookmark => Action::ToggleBookmark,
            MenuCommand::ListBookmarks => Action::ListBookmarks,
            MenuCommand::NewFile => Action::NewFile,
            MenuCommand::NewFromTemplate => Action::NewFromTemplate,
            MenuCommand::IndentUsingSpaces => Action::IndentUsingSpaces,
            MenuCommand::IndentUsingTabs => Action::IndentUsingTabs,
            MenuCommand::ConvertToSpaces => Action::ConvertIndentationToSpaces,
            MenuCommand::ConvertToTabs => Action::ConvertIndentationToTabs,
            MenuCommand::DetectIndentation => Action::DetectIndentation,
            MenuCommand::DesktopAction(action) => action,
            _ => return None,
        })
    }

    /// 返回菜单右侧显示的快捷键：在此菜单弹出位置可用的单个按键。
    ///
    /// 两步组合键无法写入系统菜单，因此不返回。同一个键在这里先给了别的命令时也不返回：
    /// 搜索面板里 `⌥⌘C` 是「区分大小写」开关，写在「复制路径」旁边时按下它不会生效。
    pub fn shortcut(self, context: Context) -> Option<Stroke> {
        // 右键菜单中的「新建文件…」是在点中的目录里新建，与 `⌘N` 新建未命名文档不同，
        // 因此不显示快捷键。
        if matches!(
            self,
            MenuCommand::NewFile | MenuCommand::NewFromTemplate | MenuCommand::NewBase
        ) {
            return None;
        }
        // 终端里的复制、粘贴与查找另有终端的命令和键。
        let action = match (self.action()?, context) {
            (Action::Copy, Context::Terminal) => Action::TerminalCopy,
            (Action::Paste, Context::Terminal) => Action::TerminalPaste,
            (Action::Find, Context::Terminal) => Action::FindInTerminal,
            (action, _) => action,
        };
        let stroke = keymap::single_stroke(action, context)?;
        match keymap::lookup(&keymap::current(), stroke, None, context) {
            keymap::Lookup::Run(actions) if actions.first() == Some(&action) => Some(stroke),
            _ => None,
        }
    }
}

/// 表格边缘悬停菜单的作用对象（整张表、某一行或某一列）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableMenuKind {
    /// 整张表（左上角按钮触发）。
    Table,
    /// 第 `row` 行（共 `rows` 个视觉行，含表头）。
    Row { row: usize, rows: usize },
    /// 第 `col` 列（共 `cols` 列，当前对齐 `align`）。
    Column {
        col: usize,
        cols: usize,
        align: plinth_preview::markdown::Align,
    },
}

/// 右键菜单与操作之间可能已经切换文档、改字或开始另一次选取。
/// 正文、额外光标、块和表格选区都可能改变粘贴或剪切的目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownMenuTarget {
    doc: DocumentId,
    revision: u64,
    point: Option<plinth_richtext::lifecycle::EditPoint<DocumentId>>,
    extra: Vec<plinth_core::Selection>,
    table: Option<plinth_richtext::TableSelection<DocumentId>>,
    blocks: Option<plinth_richtext::BlockSelection<DocumentId>>,
    reading: Option<(usize, usize)>,
}

impl App {
    fn markdown_menu_target(&self) -> Option<MarkdownMenuTarget> {
        let doc = self.editor.active()?;
        self.markdown_shown_area()?;
        Some(MarkdownMenuTarget {
            doc: doc.id,
            revision: doc.revision,
            point: self.markdown_point(),
            extra: doc.extra_selections().to_vec(),
            table: self.active_table_selection(),
            blocks: self.active_block_selection(),
            reading: self.preview.markdown.selected_offsets(),
        })
    }
}

/// 切换器的显示信息与命令目标共用同一个下标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotebookWorkspace {
    pub(crate) path: PathBuf,
    pub(crate) title: String,
    pub(crate) duplicate: bool,
    pub(crate) managed: bool,
    pub(crate) pinned: bool,
}

/// 菜单所作用的目标：右键点击的位置，或弹出菜单的按钮。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuTarget {
    /// 非 macOS 桌面端顶栏左上角的主菜单。
    AppMenu,
    /// 文件树中的一项；`None` 表示空白处，即根目录。
    Tree(Option<PathBuf>),
    /// Workspace roots captured when the folder menu opens, with pinned roots first.
    NotebookWorkspaces {
        items: Vec<NotebookWorkspace>,
    },
    /// Right-click context menu for an individual workspace row inside the switcher dropdown.
    NotebookWorkspaceItem(PathBuf),
    /// 标签栏中的一个标签。
    Tab(DocumentId),
    /// 编辑区中当前标签的文字。
    Editor(DocumentId),
    /// Markdown 预览（分栏右边，或只看预览时整个编辑区）。
    Markdown(Box<MarkdownMenuTarget>),
    /// An image opened in its own tab.
    Picture(PathBuf),
    /// 实时表格边缘控件弹出的菜单，绑定打开时的文档与版本号。
    TableHandle {
        version: crate::app::preview::markdown::MarkdownVersion,
        block: usize,
        range: std::ops::Range<usize>,
        kind: TableMenuKind,
    },
    /// The document and revision the property menu belongs to, plus the row (if any).
    NoteProperty(crate::app::preview::markdown::properties::PropertyMenu),
    /// 点击 Callout 提示块标题徽标弹出的类别切换菜单，绑定打开时的文档与版本号。
    CalloutKind {
        doc: DocumentId,
        revision: u64,
        start_char: usize,
        current: plinth_preview::markdown::Alert,
    },
    /// 差异标签里的文字：`true` 是右侧（工作区，可以编辑），`false` 是左侧。
    Diff(DocumentId, bool),
    /// 侧栏顶部的项目名。
    Project,
    /// 设置的工作区页中的「启动选项」。
    StartupBehavior,
    /// 设置的工作区页中的「默认文件位置」。
    DefaultFileLocation {
        options: Vec<(String, PathBuf)>,
        selected: Option<usize>,
    },
    /// 设置的工作区页中的「向正文拖入文件」。
    ImageHosts,
    MarkdownDropFileAction,
    /// 设置工作区页中的「文件树排序方式」。
    FileTreeSortOrder,
    /// 文件图标来源。
    FileIconThemes,
    /// Active export preset dropdown in Import & Export settings.
    ExportPreset,
    /// Preset selector dropdown inside the Export Presets Manager subpage.
    ExportSubpagePreset,
    SettingsLanguage,
    /// Desktop-only context menu targets.
    #[cfg(not(target_arch = "wasm32"))]
    Desktop(DesktopMenuTarget),
    OpenFolderMode,
    DropFolder,
    /// 设置通用页中的「外部文件打开方式」。
    ExternalFileOpen,
    /// 设置通用页中的「网络代理」。
    NetworkProxy,
    /// 设置外观页中的「浅色主题」。
    LightTheme,
    /// 设置外观页中的「深色主题」。
    DarkTheme,
    /// 主题选项菜单绑定打开时的主题版本。
    ThemeOption(plinth_theme::ThemeOption, u64),
    /// 主题泛化选项组菜单绑定打开时的主题版本。
    ThemeGroup(u8, u64),
    /// 设置外观页中的「字数统计单位」。
    WordCountUnit,
    /// 状态栏点击字数打开完整统计弹窗（含口径切换）。
    StatusWords,
    /// 状态栏点击当前标题打开大纲跳转弹窗。
    StatusHeadingOutline,
    /// 状态栏点击保存状态打开状态 / 历史 / 只读弹窗。
    StatusSaveState(DocumentId),
    /// 状态栏点击编码与行尾打开整合弹窗。
    StatusEncodingEol(DocumentId),
    /// 状态栏点击拼写状态打开拼写操作弹窗。
    StatusSpellCheck,
    /// 状态栏点击文字方向选择段落方向。
    StatusTextDirection,
    /// 状态栏中的界面缩放比例菜单。
    Zoom,
    /// 设置外观页中的「字体大小」。
    MarkdownFontSize,
    /// 设置外观页中的「行高」。
    LineHeight,
    LetterSpacing,
    /// 设置外观页中的「内容宽度」。
    ContentWidth,
    /// 设置外观页中的「段落间距」。
    ParagraphSpacing,
    /// 设置外观页中的「段落首行缩进」。
    FirstLineIndent,
    /// 设置的终端页中的「默认 Shell」。
    DefaultShell,
    /// 设置的终端页中的「Meta 键」。
    OptionAsMeta,
    /// 设置中字体一行的下拉按钮。
    Font(Setting),
    /// 状态栏中一个文档的缩进。
    Indent(DocumentId),
    /// 状态栏中一个文档的行尾。
    LineEnding(DocumentId),
    /// 状态栏中一个文档的编码。
    Encoding(DocumentId),
    /// 命令/文件菜单触发：按指定编码重新打开文档。
    ReopenEncoding(DocumentId),
    /// 命令/文件菜单触发：按指定编码保存文档。
    SaveEncoding(DocumentId),
    /// 无工作区侧栏「最近打开」的一行右键菜单。
    RecentFolder(usize),
    /// 设置页「常用文件夹与同步」的一行右键菜单。
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; not called on wasm32")
    )]
    SyncFolder(usize),
    /// 状态栏中一个文档的只读标记。
    ReadOnly(DocumentId),
    /// 「快捷键」页中一个命令的一行。
    Shortcut(Action),
    /// 状态栏中一个文档的语言。
    Language(DocumentId),
    /// 文件树工具栏的「⋯」：收起的各个工具。
    TreeTools,
    /// 写作侧栏底部「新建」按钮弹出的菜单。
    SidebarNew,
    /// 标签栏最右端「⌄」弹出的标签列表。
    TabList,
    /// 终端面板标签栏上可选的 shell。
    TerminalShells,
    /// 终端标签栏上的一个标签（编号）。
    TerminalTab(u16),
    /// 终端面板里正在看的标签，以及右键点着的命令块（编号；没点在运行过的块上时为 `None`）。
    Terminal(Option<u32>),
    /// 全局搜索结果里的一行：文件的路径和该文件中第几处匹配（`None` 是文件行），和
    /// `GlobalSearch::selected` 的记法相同。
    /// 替换还须复核弹出时的搜索版本与替换文本。
    SearchResult(PathBuf, Option<usize>, u64, String),
    /// 状态栏路径一段的目录菜单（没有系统菜单时，各行是文件和目录，见 `PopupRow::Entry`）。
    Folder,
    /// 文档右上角「⋮」更多操作下拉菜单。
    DocumentMore,
    /// Obsidian Bases (`.base`) 列标题或分组菜单。
    Base(crate::app::preview::base::BaseMenu),
}

/// 菜单中的一行：一条命令（带是否可用），分隔线，或悬停时展开的子菜单。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    /// 分组小标题（不可点击）。
    Heading(String),
    /// 可在当前分组内就地展开/收起的更多条目（支持搜索穿透，不关闭菜单）。
    More {
        label: String,
        expanded_label: String,
        items: Vec<MenuEntry>,
    },
    /// 一条命令，布尔值表示是否可用。
    Item(MenuCommand, bool),
    /// 按住 `⌥` 时代替前一项显示的命令（系统菜单的备选项），布尔值表示是否可用。
    Alternate(MenuCommand, bool),
    /// 分隔线。
    Separator,
    /// 内嵌四档正文宽度分段胶囊（布尔值表示是否可用；原生菜单与 CPUI 均就地切换）。
    TextWidth(bool),
    /// 子菜单，参数为标题、可选语义锚点图标和子项。
    Submenu(
        String,
        Option<crate::app::desktop_menu::spec::MenuAnchorIcon>,
        Vec<MenuEntry>,
    ),
}

impl MenuEntry {
    /// 菜单 `entries` 里第 `tag` 个命令：按显示顺序从 1 起数，子菜单里的也数进去，分隔线和子
    /// 菜单的标题不算；0 和超出的编号是「没有」。
    ///
    /// 系统菜单上每一项的编号（`NSMenuItem` 的 tag）就是该序号（`App::prepare_menu` 按同样
    /// 的顺序编）。选中以后按弹出时记下的这份菜单（[`ContextMenu`]）找回命令，编号只在这一个
    /// 菜单里有意义。
    pub fn command_at(entries: &[MenuEntry], tag: isize) -> Option<MenuCommand> {
        fn walk(entries: &[MenuEntry], seen: &mut isize, tag: isize) -> Option<MenuCommand> {
            for entry in entries {
                match entry {
                    MenuEntry::Item(command, _) | MenuEntry::Alternate(command, _) => {
                        *seen += 1;
                        if *seen == tag {
                            return Some(*command);
                        }
                    }
                    MenuEntry::Submenu(_, _, items) | MenuEntry::More { items, .. } => {
                        if let Some(command) = walk(items, seen, tag) {
                            return Some(command);
                        }
                    }
                    MenuEntry::Separator | MenuEntry::Heading(_) | MenuEntry::TextWidth(_) => {}
                }
            }
            None
        }
        walk(entries, &mut 0, tag)
    }

    /// `entries`（含子菜单）中是否包含可用的 `command`。
    pub(crate) fn offers(entries: &[MenuEntry], command: MenuCommand) -> bool {
        entries.iter().any(|entry| match entry {
            MenuEntry::Item(c, enabled) | MenuEntry::Alternate(c, enabled) => {
                *c == command && *enabled
            }
            MenuEntry::Submenu(_, _, items) | MenuEntry::More { items, .. } => {
                MenuEntry::offers(items, command)
            }
            MenuEntry::TextWidth(enabled) => {
                *enabled && matches!(command, MenuCommand::TextWidth(_))
            }
            MenuEntry::Separator | MenuEntry::Heading(_) => false,
        })
    }
}

/// 当前弹出的菜单：作用的目标和菜单项。
///
/// 菜单项是否打勾、显示什么文字都根据该目标计算。
#[derive(Debug, Clone)]
pub struct ContextMenu {
    /// 菜单作用的目标。
    pub target: MenuTarget,
    /// 菜单项。
    pub entries: Vec<MenuEntry>,
    /// 没有系统菜单时在窗口里画出来的菜单；用系统菜单时为 `None`。
    pub popup: Option<PopupMenu>,
}
