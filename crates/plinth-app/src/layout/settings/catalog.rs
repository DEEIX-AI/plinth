//! 设置项枚举、控件类型、预设选项表与显示标签格式化函数。

use std::collections::HashMap;
use std::sync::LazyLock;

use super::*;
use plinth_i18n::t;

pub(crate) fn language_label(choice: plinth_i18n::LocaleChoice) -> &'static str {
    use plinth_i18n::{Locale, LocaleChoice};
    match choice {
        LocaleChoice::Auto => t!("settings-language-auto"),
        LocaleChoice::Fixed(Locale::ZhCn) => "简体中文",
        LocaleChoice::Fixed(Locale::EnUs) => "English",
    }
}

pub(crate) const OPEN_FOLDER_OPTIONS: [Option<bool>; 3] = [None, Some(false), Some(true)];

pub(crate) fn open_folder_label(choice: Option<bool>) -> &'static str {
    match choice {
        None => t!("settings-open-folder-ask"),
        Some(false) => t!("settings-open-folder-current"),
        Some(true) => t!("settings-open-folder-new"),
    }
}

pub(crate) fn drop_folder_label(choice: plinth_config::FolderDrop) -> &'static str {
    use plinth_config::FolderDrop;
    match choice {
        FolderDrop::Ask => t!("settings-drop-folder-ask"),
        FolderDrop::Add => t!("settings-drop-folder-add"),
        FolderDrop::Open => t!("settings-drop-folder-open"),
    }
}

/// 主题与排版页「字体大小」的可选预设值（Tailwind v3 档位，逻辑像素）。
pub const FONT_SIZE_OPTIONS: [f32; 6] = [12.0, 14.0, 16.0, 18.0, 20.0, 24.0];
/// 主题与排版页「行高」的可选预设值（Tailwind v3 `leading-*` 档位倍数）。
pub const LINE_HEIGHT_OPTIONS: [f32; 6] = [1.0, 1.25, 1.375, 1.5, 1.625, 2.0];
/// Markdown 正文的附加字间距（Tailwind v3 `tracking-*` 档位，em）。
pub const LETTER_SPACING_OPTIONS: [f32; 6] = [-0.05, -0.025, 0.0, 0.025, 0.05, 0.1];
/// 主题与排版页「内容宽度」的可选预设值（Tailwind v3 `container` 档位，逻辑像素）。
pub const CONTENT_WIDTH_OPTIONS: [u16; 5] = [640, 768, 1024, 1280, 1536];
/// 主题与排版页「段落间距」的可选预设值（Tailwind v3 间距比例，em）。
pub const PARAGRAPH_SPACING_OPTIONS: [f32; 6] = [0.0, 0.5, 0.75, 1.0, 1.25, 1.5];
/// 主题与排版页「段落首行缩进」的可选预设值（字符 / `em`，`0` 表示关闭，`2` 表示 2 字符）。
pub const FIRST_LINE_INDENT_OPTIONS: [u8; 2] = [0, 2];

const FONT_SIZE_TIER_LABELS: [Label; 6] = [
    || t!("settings-font-size-xs"),
    || t!("settings-font-size-sm"),
    || t!("settings-font-size-base"),
    || t!("settings-font-size-lg"),
    || t!("settings-font-size-xl"),
    || t!("settings-font-size-2xl"),
];
const LINE_HEIGHT_TIER_LABELS: [Label; 6] = [
    || t!("settings-line-height-none"),
    || t!("settings-line-height-tight"),
    || t!("settings-line-height-snug"),
    || t!("settings-line-height-normal"),
    || t!("settings-line-height-relaxed"),
    || t!("settings-line-height-loose"),
];
const LETTER_SPACING_TIER_LABELS: [Label; 6] = [
    || t!("settings-letter-spacing-tighter"),
    || t!("settings-letter-spacing-tight"),
    || t!("settings-letter-spacing-normal"),
    || t!("settings-letter-spacing-wide"),
    || t!("settings-letter-spacing-wider"),
    || t!("settings-letter-spacing-widest"),
];
const CONTENT_WIDTH_TIER_LABELS: [Label; 5] = [
    || t!("settings-content-width-sm"),
    || t!("settings-content-width-md"),
    || t!("settings-content-width-lg"),
    || t!("settings-content-width-xl"),
    || t!("settings-content-width-2xl"),
];
const PARAGRAPH_SPACING_TIER_LABELS: [Label; 6] = [
    || t!("settings-paragraph-spacing-none"),
    || t!("settings-paragraph-spacing-tight"),
    || t!("settings-paragraph-spacing-snug"),
    || t!("settings-paragraph-spacing-normal"),
    || t!("settings-paragraph-spacing-relaxed"),
    || t!("settings-paragraph-spacing-loose"),
];

fn match_f32_preset(options: &[f32], value: f32, eps: f32) -> Option<usize> {
    options.iter().position(|&opt| (opt - value).abs() < eps)
}

fn format_font_size_value(px: f32) -> String {
    format!("{} px", format_number(px))
}

fn format_letter_spacing_value(value: f32) -> String {
    if value.abs() < 0.0005 {
        "0 em".to_owned()
    } else {
        let sign = if value > 0.0 { "+" } else { "" };
        format!("{sign}{} em", format_number(value))
    }
}

fn format_content_width_value(px: u16) -> String {
    format!("{px} px")
}

fn format_paragraph_spacing_value(em: f32) -> String {
    format!("{} em", format_number(em))
}

/// 返回「字体大小」第 `index` 档预设的（档位名, 数值）文本对，用于菜单对齐分列显示。
pub fn font_size_option_parts(index: usize) -> Option<(&'static str, String)> {
    let &px = FONT_SIZE_OPTIONS.get(index)?;
    Some((FONT_SIZE_TIER_LABELS[index](), format_font_size_value(px)))
}

/// 返回「行高」第 `index` 档预设的（档位名, 数值）文本对，用于菜单对齐分列显示。
pub fn line_height_option_parts(index: usize) -> Option<(&'static str, String)> {
    let &v = LINE_HEIGHT_OPTIONS.get(index)?;
    Some((LINE_HEIGHT_TIER_LABELS[index](), format_number(v)))
}

/// 返回「字间距」第 `index` 档预设的（档位名, 数值）文本对，用于菜单对齐分列显示。
pub fn letter_spacing_option_parts(index: usize) -> Option<(&'static str, String)> {
    let &value = LETTER_SPACING_OPTIONS.get(index)?;
    Some((
        LETTER_SPACING_TIER_LABELS[index](),
        format_letter_spacing_value(value),
    ))
}

/// 返回「内容宽度」第 `index` 档预设的（档位名, 数值）文本对，用于菜单对齐分列显示。
pub fn content_width_option_parts(index: usize) -> Option<(&'static str, String)> {
    let &px = CONTENT_WIDTH_OPTIONS.get(index)?;
    Some((
        CONTENT_WIDTH_TIER_LABELS[index](),
        format_content_width_value(px),
    ))
}

/// 返回「内容宽度」全宽档位的（档位名, 数值）文本对，用于菜单对齐分列显示。
pub fn content_width_full_parts() -> (&'static str, String) {
    (t!("settings-content-width-full"), "100%".to_owned())
}

/// 返回「段落间距」第 `index` 档预设的（档位名, 数值）文本对，用于菜单对齐分列显示。
pub fn paragraph_spacing_option_parts(index: usize) -> Option<(&'static str, String)> {
    let &em = PARAGRAPH_SPACING_OPTIONS.get(index)?;
    Some((
        PARAGRAPH_SPACING_TIER_LABELS[index](),
        format_paragraph_spacing_value(em),
    ))
}

/// 格式化字体大小选项的显示文本。
pub fn font_size_label(value: Option<f32>) -> String {
    match value {
        None => t!("settings-follow-theme").to_owned(),
        Some(px) => {
            let formatted = format_font_size_value(px);
            match match_f32_preset(&FONT_SIZE_OPTIONS, px, 0.05) {
                Some(i) => format!("{} ({formatted})", FONT_SIZE_TIER_LABELS[i]()),
                None => formatted,
            }
        }
    }
}

/// 格式化字间距选项的显示文本。
pub fn letter_spacing_label(value: Option<f32>) -> String {
    match value {
        None => t!("settings-follow-theme").to_owned(),
        Some(value) => {
            let formatted = format_letter_spacing_value(value);
            match match_f32_preset(&LETTER_SPACING_OPTIONS, value, 0.0005) {
                Some(i) => format!("{} ({formatted})", LETTER_SPACING_TIER_LABELS[i]()),
                None => formatted,
            }
        }
    }
}

/// 格式化行高选项的显示文本。
pub fn line_height_label(value: Option<f32>) -> String {
    match value {
        None => t!("settings-follow-theme").to_owned(),
        Some(v) => {
            let formatted = format_number(v);
            match match_f32_preset(&LINE_HEIGHT_OPTIONS, v, 0.0005) {
                Some(i) => format!("{} ({formatted})", LINE_HEIGHT_TIER_LABELS[i]()),
                None => formatted,
            }
        }
    }
}

/// 返回「内容宽度」全宽档位的显示文本。
pub fn content_width_full_label() -> String {
    let (tier, value) = content_width_full_parts();
    format!("{tier} ({value})")
}

/// 格式化内容宽度选项的显示文本。
pub fn content_width_label(
    px: Option<u16>,
    text_width: Option<plinth_config::TextWidth>,
) -> String {
    match px {
        Some(px) => {
            let formatted = format_content_width_value(px);
            match CONTENT_WIDTH_OPTIONS.iter().position(|&opt| opt == px) {
                Some(i) => format!("{} ({formatted})", CONTENT_WIDTH_TIER_LABELS[i]()),
                None => formatted,
            }
        }
        None => match text_width {
            Some(plinth_config::TextWidth::Full) => content_width_full_label(),
            Some(choice) => text_width_label(choice).to_owned(),
            None => t!("settings-follow-theme").to_owned(),
        },
    }
}

/// 格式化段落间距选项的显示文本。
pub fn paragraph_spacing_label(value: Option<f32>) -> String {
    match value {
        None => t!("settings-follow-theme").to_owned(),
        Some(em) => {
            let formatted = format_paragraph_spacing_value(em);
            match match_f32_preset(&PARAGRAPH_SPACING_OPTIONS, em, 0.0005) {
                Some(i) => format!("{} ({formatted})", PARAGRAPH_SPACING_TIER_LABELS[i]()),
                None => formatted,
            }
        }
    }
}

/// 格式化段落首行缩进选项的显示文本。
pub fn first_line_indent_label(chars: u8) -> String {
    if chars == 0 {
        t!("settings-first-line-indent-off").to_owned()
    } else {
        t!("settings-first-line-indent-chars", count = chars)
    }
}

fn format_number(value: f32) -> String {
    let text = format!("{value:.3}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// 通用字体选择器按排版用途和书写系统区分。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuickFont {
    UiLatin,
    UiCjk,
    BodyLatin,
    BodyCjk,
    CodeLatin,
    CodeCjk,
}

impl QuickFont {
    pub const ALL: [Self; 6] = [
        Self::UiLatin,
        Self::UiCjk,
        Self::BodyLatin,
        Self::BodyCjk,
        Self::CodeLatin,
        Self::CodeCjk,
    ];

    pub fn code(self) -> bool {
        matches!(self, Self::CodeLatin | Self::CodeCjk)
    }

    pub fn cjk(self) -> bool {
        matches!(self, Self::UiCjk | Self::BodyCjk | Self::CodeCjk)
    }

    pub fn base(self) -> Setting {
        match self {
            Self::UiLatin | Self::UiCjk => Setting::UiFont,
            Self::BodyLatin | Self::BodyCjk => Setting::BodyFont,
            Self::CodeLatin | Self::CodeCjk => Setting::CodeFont,
        }
    }
}

/// Desktop-only setting entries grouped under [`Setting::Desktop`].
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    not(feature = "experimental-modules"),
    allow(
        dead_code,
        reason = "called only when experimental-modules or resource-extensions is enabled"
    )
)]
pub enum DesktopSetting {
    /// Create a managed workspace under the Plinth data directory with `Welcome.md`.
    WorkspaceNewManaged,
    /// Create or open the Plinth folder in iCloud Drive.
    SyncAddICloudFolder,
    /// Pick a local or cloud-drive folder to add to the recent list.
    SyncAddFolder,
    /// Sync the active workspace now (Git or E2EE object storage).
    SyncNow,
    /// Open the configuration file for Git/S3/WebDAV/GitHub E2EE sync profiles.
    SyncProfilesFile,
    /// Open or edit the export presets file (`export-presets.json`).
    ExportPresetsFile,
    /// Explicit, local `PicGo` / `PicList` integration.
    ImageUpload,
    /// Local upload server port.
    ImageUploadPort,
    /// Upload the built-in test image.
    TestImageUpload,
    /// External Pandoc executable path.
    ExportPandocPath,
    /// Open the user themes directory.
    ThemesDirectory,
    /// Open local theme management detail subpage.
    ThemeFiles,
    /// Open the official theme builder in the browser.
    ThemeBuilder,
    /// Save the active palette and styles as a standalone manifest.
    ExportTheme,
    /// Return both appearances to the built-in default.
    ResetTheme,
    /// Install a theme package from disk.
    InstallTheme,
    /// Open the discarded-drafts recovery folder.
    DiscardedDraftsFolder,
    /// Open recovery copies management subpage.
    RecoveryCopies,
    /// Open the local file recovery folder.
    FileRecoveryFolder,
    /// Open the local sync recovery folder.
    SyncRecoveryFolder,
    /// Review and clean stale recovery copies.
    CleanRecoveryCopies,
    /// Install or uninstall the `plinth` CLI command on `PATH`.
    ShellCommand,
}

#[cfg(not(target_arch = "wasm32"))]
impl From<DesktopSetting> for Setting {
    fn from(setting: DesktopSetting) -> Self {
        Self::Desktop(setting)
    }
}

/// 一个设置项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(
    not(feature = "experimental-modules"),
    allow(
        dead_code,
        reason = "called only when experimental-modules or resource-extensions is enabled"
    )
)]
pub enum Setting {
    #[default]
    Language,
    RestoreWindow,
    DeveloperMode,
    MarkdownLayoutGuides,
    RemoteImages,
    UiZoom,
    /// 界面与动效 → 状态栏：状态栏显示模式（隐藏 / 底部通栏 / 悬浮胶囊）。
    StatusBarMode,
    /// 在字数旁显示预计阅读时间。
    StatusBarReadTime,
    /// 界面与动效 → 状态栏：悬浮胶囊闲置时自动淡出。
    StatusBarAutoFade,
    /// 主题与排版 → 排版：正文段落方向与块级 RTL 镜像。
    TextDirection,
    /// 主区域的表面样式。
    EditorSurface,
    /// 固定侧栏的表面样式。
    SidebarSurface,
    /// 工作区布局预设。
    LayoutPreset,
    /// 顶栏标签页显示模式（多文档时显示 / 始终显示）。
    TabBarMode,
    /// 写作工作区多标签样式（连体 / 胶囊 / 卡片内）。
    TabStyle,
    /// 界面图标风格（智能 / 线性 / 填充）。
    IconStyle,
    /// 文件和文件夹的图标来源。
    FileIcons,
    /// 已加载图标包时，同一偏好改用下拉菜单。
    FileIconThemes,
    /// 是否在侧栏隐藏 Markdown 文件的 `.md` / `.markdown` 扩展名。
    HideMarkdownExt,
    /// 侧栏文件树右键菜单风格（笔记优先 / 传统文件树）。
    TreeMenuStyle,
    /// 写作工作区侧栏双击文件时的打开位置（独立窗口 / 当前窗口）。
    TreeDoubleClick,
    /// 非 macOS 桌面端在顶栏左上角显示主菜单按钮（`ui.menuButton`）。
    AppMenuButton,
    MarkdownHideSyntax,
    /// Markdown 文档新建或打开时的默认写作视图（富文本 / 源码）。
    MarkdownDefaultView,
    SelectionToolbar,
    MarkdownAutoPair,
    MarkdownShortcuts,
    MarkdownTabEscape,
    OpenFolder,
    DropFolder,
    ImageDetails,
    ImageUploads,
    ImageBase(plinth_editor::paste::ImageLocation),
    ImageScope,
    ImageBrowse,
    ImageWorkspaceOverride,
    ImageLocation,
    ImageSavePreview,
    ImageLinkPreview,
    ImageAskName,
    ImageSyntax,
    ImageAlt,
    ImageFolder,
    ImageName,
    MarkdownDropFileAction,
    ImageHost(crate::app::image_hosts::Field),
    /// Desktop-only settings entries.
    #[cfg(not(target_arch = "wasm32"))]
    Desktop(DesktopSetting),
    /// 磁盘与云端产生差异时的默认冲突处理策略。
    SyncConflictPolicy,
    WorkspaceConfig,
    /// 导入时自动将外链图片本地化。
    ImportLocalizeImages,
    /// 导入完成后自动打开目标目录。
    ImportOpenAfter,
    /// 当前启用的导出预设方案。
    ExportPreset,
    /// 默认导出 PDF 纸张尺寸。
    ExportPdfPageSize,
    /// 导出 HTML 时内联样式与图片。
    ExportHtmlInlineAssets,
    /// 导出标准 Markdown 时对 YAML Front Matter 的处理。
    ExportMarkdownFrontMatter,
    /// 外观（自动、浅色、深色）。
    Theme,
    /// 浅色外观使用的主题。
    LightTheme,
    /// 深色外观使用的主题。
    DarkTheme,
    /// 主题包声明的配色。相同主题在两个模式下共享一行。
    ThemePalette {
        dark: bool,
    },
    /// 当前主题在清单中提供的可选配色或阅读节奏。
    ThemeOption(plinth_theme::ThemeOption),
    /// 当前主题声明的泛化选项组（开关或单选）。
    ThemeGroup {
        index: u8,
        toggle: bool,
    },
    /// 进入「状态栏」二级设置页。
    StatusBarSettings,
    /// 进入「动效与动画」二级设置页。
    MotionSettings,
    /// 进入「高级与诊断」二级设置页。
    AdvancedSettings,
    /// 进入「源码与差异编辑」二级设置页。
    SourceDiffSettings,
    /// 进入「笔记模板」二级设置页。
    TemplateSettings,
    /// 打开全细粒度主题工作室二级页面。
    ThemeStudio,
    /// 从内置推荐中选择本机字体或按需下载。
    QuickFont(QuickFont),
    /// 界面字体（侧栏、标签页与菜单）。
    UiFont,
    /// 正文字体（Markdown 正文）。
    BodyFont,
    /// 标题字体（Markdown H1–H6）。
    HeadingFont,
    /// 代码字体（Markdown 代码块、行内代码与源码）。
    CodeFont,
    /// 字体大小。
    MarkdownFontSize,
    /// 正文字重（偏细 350 / 标准 400 / 稍粗 450）。
    BodyFontWeight,
    /// 正文行高。
    LineHeight,
    /// Markdown 正文的附加字间距。
    LetterSpacing,
    /// 编辑窗口内容宽度。
    ContentWidth,
    /// 段落间距。
    ParagraphSpacing,
    /// 顶层纯文本段落首行缩进。
    FirstLineIndent,
    /// 编辑区字体。
    EditorFont,
    /// 编辑区字号。
    EditorSize,
    /// Tab 宽度。
    TabWidth,
    /// 自动保存。
    AutoSave,
    /// 切换文件时保存上一份文档。
    SaveOnSwitch,
    /// 只读写单个布尔配置的文件开关。带额外副作用的选项单独处理。
    FileSwitch(FileSwitch),
    /// 新建文档默认使用的换行符风格。
    DefaultLineEnding,
    /// 启动行为（打开新文件、恢复文件夹、恢复文件和文件夹）。
    StartupBehavior,
    /// 默认文件位置。
    DefaultFileLocation,
    /// 文件树显示的文件范围。
    FilesVisibility,
    /// 文件树显示隐藏项。
    ShowHiddenFiles,
    /// 遵循 `.gitignore` / `.ignore` 规则隐藏文件与目录。
    FilesRespectGitignore,
    /// 格式筛选模式（黑名单排除 / 白名单仅包含）。
    FilesFilterMode,
    /// 显示笔记文档（`.md`、`.txt` 等）。
    FilesShowNotes,
    /// 显示附件与办公文档（图片、PDF、Office 等）。
    FilesShowAttachments,
    /// 显示配置文件（`.json`、`.toml`、`.yaml` 等）。
    FilesShowConfig,
    /// 显示源代码文件（`.rs`、`.ts`、`.py` 等）。
    FilesShowCode,
    /// 自定义扩展名列表（逗号分隔）。
    FilesCustomFormats,
    /// 工作区排除匹配模式（逗号分隔）。
    FilesExclude,
    /// 工作区内保存 Markdown 模板的相对目录。
    TemplatesFolder,
    /// 模板 `{{date}}` 与「插入当前日期」的默认日期格式。
    TemplateDateFormat,
    /// 模板 `{{time}}` 与「插入当前时间」的默认时间格式。
    TemplateTimeFormat,
    /// 打开或创建工作区模板目录。
    OpenTemplatesFolder,
    /// 自动换行。
    WordWrap,
    /// 文件视图底部的大纲。
    Outline,
    /// 显示行号。
    LineNumbers,
    /// 差异单栏显示。
    DiffInline,
    /// 文件树把连续的单子目录合并显示为一行。
    CompactFolders,
    /// macOS 上将 Plinth 设为 `.md` / `.markdown` 的系统默认打开方式。
    DefaultMarkdownApp,
    /// Inspect Finder's Markdown preview extensions without changing file associations.
    QuickLook,
    /// Markdown 预览显示行号（`markdown.lineNumbers`）。
    MarkdownLineNumbers,
    /// Markdown 代码块显示行号和分隔线（`markdown.codeLineNumbers`）。
    MarkdownCodeLineNumbers,
    /// Render ordinary single newlines as visible breaks in Markdown (`markdown.preserveLineBreaks`).
    MarkdownPreserveLineBreaks,
    /// 编辑 Markdown 时淡化光标所在段落以外的文字（`markdown.focusMode`）。
    MarkdownFocus,
    /// 编辑 Markdown 时光标所在的行停在中间（`markdown.typewriterMode`）。
    MarkdownTypewriter,
    /// 定时检查更新。
    CheckUpdates,
    /// 应用内更新检查使用的版本通道（稳定版 / 测试版）。
    UpdateChannel,
    /// 联网命令的代理策略（跟随系统 / 直连 / 自定义地址）。
    NetworkProxy,
    /// 重置所有确认弹窗的「不再询问」记录。
    ResetWarnings,
    /// 打开 macOS 系统设置管理「访达」服务菜单入口。
    FinderService,
    /// 「关于」页的版本号，只读。
    Version,
    /// 「通用」页的更新状态和「检查更新」按钮。
    Updates,
    /// 「关于」页的「更新日志」：在阅读标签中打开，列出各版的更改。
    ReleaseNotes,
    /// 「关于」页的官网链接。
    Website,
    /// 在线使用文档。
    Documentation,
    /// 新建终端时运行的 shell（`terminal.shell`）。
    TerminalShell,
    /// 终端面板的位置：编辑区下方或右侧。
    TerminalPosition,
    /// 终端标签的位置：顶部或右侧。
    TerminalTabPosition,
    /// 终端字体。
    TerminalFont,
    /// 终端字号。
    TerminalSize,
    /// 终端中选中文字时自动复制。
    TerminalCopyOnSelect,
    /// 关闭仍有程序运行的终端标签前确认。
    TerminalConfirmClose,
    /// 用户未设置提示符时使用 plinth 的提示符。
    TerminalPrompt,
    /// 注入 shell 集成，按命令分块。
    TerminalShellIntegration,
    /// 暂停内容增强的快捷键，保留终端管理和复制、粘贴。
    TerminalApplicationPriority,
    /// 终端中用作 Meta 键的 ⌥（只在 macOS 上列出）。
    TerminalOptionAsMeta,
    /// 终端模块的开关。
    TerminalModule,
    /// 扩展与插件体系总开关（`experimental.extensions`）。
    ExperimentalExtensions,
    /// 「扩展」页：打开本地扩展目录。
    ExtensionsDirectory,
    /// 「扩展」页：重新扫描扩展目录并刷新能力。
    ExtensionsReload,
    /// 「快捷键」页顶部的搜索框。
    ///
    /// 该页没有设置项，选中这一项即表示停留在该页。
    KeySearch,
    /// 通用页：外部传入文件打开方式。
    ExternalFileOpen,
    /// 通用页（macOS）：关闭最后一个窗口时退出应用。
    QuitOnLastWindowClose,
    /// 界面与动效页：状态栏和统计弹窗的字数统计单位。
    WordCountUnit,
    /// 界面与动效页：界面过渡与微交互动效开关。
    UiAnimations,
    /// 界面与动效页：独立动效偏好。
    Motion(plinth_config::Motion),
    /// 界面与动效页（macOS）：工作区侧栏、窗口外缘与设置分类栏的原生毛玻璃开关。
    SidebarVibrancy,
    /// 界面与动效页（macOS）：透过主题底色显示的原生毛玻璃比例。
    SidebarTransparency,
    /// 编辑与写作页：中文与英文数字间自动加空格。
    AutoSpaceCjk,
    /// 编辑与写作页：中文全角括号、书名号、直角引号自动配对。
    AutoPairCjk,
    /// 编辑与写作页：中文引号优先输入「」和『』直角引号。
    CornerQuotes,
    /// 编辑与写作页：全角井号、大于号、顿号等中文快捷前缀转换为 Markdown 块。
    CjkShortcuts,
    /// 编辑与写作页：英文直引号自动转换为弯引号（`markdown.smartQuotes`）。
    MarkdownSmartQuotes,
    /// 编辑与写作页：`--` / `---` 自动转换为短/长破折号（`markdown.smartDashes`）。
    MarkdownSmartDashes,
    /// 编辑与写作页：短输入序列自动替换为排版符号（`markdown.textReplacements`）。
    MarkdownTextReplacements,
    /// 编辑与写作页：打字机模式与专注模式开关联动。
    MarkdownTypewriterSyncFocus,
    /// 编辑与写作页：实时预览中单击链接的行为（进入编辑或直接打开）。
    MarkdownLinkClick,
    /// 编辑与写作页：复制纯文本时保留 Markdown 标记。
    MarkdownCopyAsMarkdown,
    /// 编辑与写作页：粘贴富文本/HTML 时自动转为 Markdown。
    MarkdownPasteHtmlAsMarkdown,
    /// 编辑与写作页：英文拼写检查与波浪线提示。
    SpellCheck,
    /// 编辑与写作页：输入英文时自动更正常见拼写错误（`markdown.spellAutoCorrect`）。
    SpellAutoCorrect,
    /// 编辑与写作页：自定义拼写检查词典词条（逗号分隔）。
    SpellCheckDictionary,
    /// Markdown 页：严格 `CommonMark` / GFM 模式（关闭非标准扩展语法）。
    MarkdownStrictMode,
    /// Markdown 页：无序列表默认标记符号（`-` / `*` / `+`）。
    MarkdownBulletMarker,
    /// Markdown 页：YAML Front Matter 默认展示方式（属性面板 / YAML 源码 / 隐藏）。
    MarkdownFrontMatterView,
    /// Markdown 页：文档没有 YAML 属性时隐藏空属性头面板。
    MarkdownHideEmptyFrontMatter,
    /// Markdown 页：扩展行内高亮语法 `==文本==`。
    MarkdownExtHighlight,
    /// Markdown 页：扩展行内上标与下标语法 `^sup^` / `~sub~`。
    MarkdownExtSuperSub,
    /// Markdown 页：Obsidian 风格双链 `[[...]]` 与嵌入语法。
    MarkdownExtWikiLinks,
    /// Markdown 页：行内/尾注脚注语法 `[^id]`。
    MarkdownExtFootnotes,
    /// Markdown 页：提示块语法 `> [!NOTE]`。
    MarkdownExtCallouts,
    /// Markdown 页：隐藏注释语法 `%%...%%`。
    MarkdownExtComments,
    /// Markdown 页：代码块长行自动折行；关闭后改为横向滚动。
    MarkdownCodeWordWrap,
    /// Markdown 页：数学公式总开关。
    MarkdownMathEnabled,
    /// Markdown 页：允许单 `$ ... $` 行内公式定界符。
    MarkdownMathSingleDollar,
    /// Markdown 页：支持 `\( ... \)` 与 `\[ ... \]` LaTeX 数学定界符。
    MarkdownMathLatexDelimiters,
    /// Markdown 页：已完成任务列表项 `- [x]` 附带删除线。
    MarkdownTaskStrikethrough,
    /// Markdown 页：`:emoji:` 短码表情替换。
    MarkdownExtEmoji,
    /// Markdown 页：自动识别裸网址与邮箱为链接（Autolink）。
    MarkdownExtAutolink,
    /// Markdown 页：将 `[TOC]` 展开为文内目录。
    MarkdownExtToc,
    /// Markdown 页：超宽表格保留列宽并横向滚动。
    MarkdownTableHorizontalScroll,
    /// Markdown 页：块级数学公式对齐方式（居中 / 左对齐）。
    MarkdownMathAlign,
    /// Markdown 页：启用 `mermaid` 代码块矢量图表渲染。
    MarkdownMermaidEnabled,
    /// Markdown 页：过高的 Mermaid 图表按视口比例自动折叠。
    MarkdownDiagramCollapseTall,
    /// Markdown 页：新建空文档默认以一级标题（`# `）起笔。
    NewDocDefaultH1,
    /// Markdown 页：长代码段或表格默认折叠，点击展开阅读。
    CollapseTallBlocks,
    /// Markdown 页：支持用 `⌘1–⌘6` 快速切换标题层级。
    HeadingShortcutsTypora,
    /// Markdown 页：启用可折叠 Markdown 标题（H1–H6 嵌套折叠并记住每篇文档的折叠状态）。
    MarkdownCollapsibleHeadings,
    /// Markdown 页：拖动标题手柄时默认移动完整章节（按住 Option / Alt 可临时切换）。
    MarkdownDragHeadingSection,
    /// 文件与工作区页：侧栏文件树行高密度（紧凑 / 舒适）。
    SidebarDensity,
    /// 文件与工作区页：删除文件或目录前先弹出二次确认。
    ConfirmDelete,
    /// 文件与工作区页：删除后的回收站去向（系统废纸篓 / 工作区 `.trash/` / 彻底删除）。
    TrashDestination,
    /// 文件与工作区页：新建笔记与「另存为」默认扩展名（`.md` / `.markdown` / `.txt`）。
    DefaultFileExtension,
    /// 文件与工作区页：未命名笔记首次保存时默认使用的文件名策略。
    DefaultFileName,
    /// 文件与工作区页：工作区文件树排序规则。
    FileTreeSortOrder,
    /// 文件与工作区页：清空「最近打开」的文件夹与文件历史记录。
    ClearRecentFiles,
    /// 文件与工作区页：移动或重命名笔记时自动或确认更新双链与相对 Markdown 链接。
    AutoUpdateLinksOnRename,
    /// 图像与附件页：拖入或粘贴本地图片时的默认复制策略（复制外部 / 始终复制 / 保留路径）。
    ImageInsertAction,
    /// 图像与附件页：图片链接路径格式（相对路径 / `./` 前缀 / 绝对路径）。
    ImageRelativePath,
    /// 图像与附件页：写入图片链接时对空格、`%`、`#` 等字符做百分号编码（`markdown.escapeImageUrl`）。
    ImageEscapeUrl,
    /// 图像与附件页：粘贴含网络图片的网页或 Markdown 时自动下载并本地化。
    ImageLocalizeRemote,
    /// 同步页：打开「同步通道配置」表单二级页面。
    SyncProfileForm,
    /// 同步页：当前工作区云盘托管、常用目录数量与同步安全状态只读概览。
    SyncStatusOverview,
    /// 导入与导出页：导出完成后的后置动作（仅提示 / 显示所在目录 / 打开文件）。
    ExportAfterAction,
    /// 导入与导出页：导出 PDF 时生成书签目录大纲（`/Outlines`）。
    ExportPdfOutline,
    /// 导入与导出页：导出 PDF 时展示页眉页脚与页码。
    ExportPdfHeaderFooter,
    /// 导入与导出页：导出 PNG 长图时的像素倍率（1x / 2x / 3x）。
    ExportImageScale,
    /// 导入与导出页：导出标准 Markdown 时将 `[[WikiLink]]` 转为相对链接。
    ExportMarkdownWikilinks,
    /// 导入与导出页：图形化导出预设管理入口（下钻二级页面）。
    ExportPresetsManager,
    /// 导入与导出二级页：选择要编辑的预设。
    ExportSubpagePreset,
    /// 导入与导出二级页：预设名称。
    ExportSubpageName,
    /// 导入与导出二级页：设为当前默认预设。
    ExportSubpageApply,
    /// 导入与导出二级页：复制为新预设。
    ExportSubpageDuplicate,
    /// 导入与导出二级页：删除当前自定义预设。
    ExportSubpageDelete,
    /// 导入与导出二级页：预设 PDF 纸张尺寸。
    ExportSubpagePdfPageSize,
    /// 导入与导出二级页：预设 PDF 书签大纲。
    ExportSubpagePdfOutline,
    /// 导入与导出二级页：预设 PDF 页眉页脚与页码。
    ExportSubpagePdfHeaderFooter,
    /// 导入与导出二级页：预设 PNG 导出倍率。
    ExportSubpageImageScale,
    /// 导入与导出二级页：预设 HTML 内联资源。
    ExportSubpageHtmlInlineAssets,
    /// 导入与导出二级页：预设 Markdown Front Matter 策略。
    ExportSubpageMarkdownFrontMatter,
    /// 导入与导出二级页：预设 Markdown 双链转相对链接。
    ExportSubpageMarkdownWikilinks,
    /// 同步二级页：当前工作区与托管状态摘要。
    SyncFormWorkspace,
    /// 同步二级页：启用该工作区远端同步绑定。
    SyncFormEnabled,
    /// 同步二级页：远端同步通道类型（Git / GitHub / S3 / `WebDAV`）。
    SyncFormChannel,
    /// 同步二级页：远端地址或 API 基准 URL。
    SyncFormRemoteUrl,
    /// 同步二级页：存储桶名称或 `owner/repo`。
    SyncFormBucketOrRepo,
    /// 同步二级页：远端对象前缀或 Git 分支名。
    SyncFormPrefixOrBranch,
    /// 同步二级页：S3 / R2 区域标识。
    SyncFormRegion,
    /// 同步二级页：启用客户端端到端加密（E2EE）。
    SyncFormE2ee,
    /// 同步二级页：保存当前工作区同步通道配置。
    SyncFormSave,
    /// 同步二级页：移除当前工作区同步绑定。
    SyncFormRemove,
    /// 通用页：一键复制环境与版本诊断信息。
    CopyDiagnostics,
    /// 通用页：打开本地日志与崩溃记录目录。
    OpenLogsDirectory,
}

impl Setting {
    /// 各模式只列出可用的附属设置。搜索仍能找到收起的选项。
    pub(crate) fn visible_in_status_mode(self, mode: plinth_config::StatusBarMode) -> bool {
        use plinth_config::StatusBarMode;
        match self {
            Self::StatusBarAutoFade => mode == StatusBarMode::Floating,
            Self::StatusBarReadTime | Self::WordCountUnit => mode != StatusBarMode::Hidden,
            _ => true,
        }
    }

    /// 仅在文件树显示范围为「自定义」时展开细分格式筛选。搜索仍能命中这些项。
    pub(crate) fn visible_in_files_visibility(
        self,
        visibility: plinth_config::FileTreeVisibility,
    ) -> bool {
        use plinth_config::FileTreeVisibility;
        match self {
            Self::FilesFilterMode
            | Self::FilesShowNotes
            | Self::FilesShowAttachments
            | Self::FilesShowConfig
            | Self::FilesShowCode
            | Self::FilesCustomFormats => visibility == FileTreeVisibility::Custom,
            _ => true,
        }
    }

    /// 设置页和快速搜索共用的别名，允许用另一种语言的常用称呼查找。
    pub(crate) fn search_aliases(self) -> &'static [&'static str] {
        match self {
            Self::ContentWidth => &[
                "内容宽度",
                "正文宽度",
                "行宽",
                "栏宽",
                "content width",
                "text width",
                "line width",
                "column width",
            ],
            Self::LetterSpacing => &["字距", "字间距", "字符间距", "tracking", "letter spacing"],
            Self::LineHeight => &["行距", "line spacing", "line height"],
            Self::BodyFont => &["正文字体", "body font"],
            Self::MarkdownFontSize => &["字体大小", "font size"],
            Self::FirstLineIndent => &["首行空两格", "first line indent"],
            Self::SaveOnSwitch => &["切换时保存", "save on switch"],
            Self::AutoSave => &["自动保存", "自动存储", "auto save", "autosave"],
            Self::MarkdownTypewriter => &["打字机模式", "typewriter"],
            Self::MarkdownDefaultView => &[
                "源码模式",
                "富文本",
                "默认视图",
                "source mode",
                "rich text",
                "default view",
            ],
            Self::SidebarSurface
            | Self::SidebarVibrancy
            | Self::SidebarDensity
            | Self::TreeMenuStyle => &["侧边栏", "侧栏", "sidebar"],
            Self::TreeDoubleClick => &[
                "双击",
                "独立窗口",
                "新窗口打开",
                "侧栏",
                "double click",
                "standalone window",
            ],
            Self::FileSwitch(FileSwitch::RememberRecentFiles) | Self::ClearRecentFiles => &[
                "最近打开",
                "打开最近",
                "最近文件",
                "open recent",
                "recent files",
            ],
            Self::TerminalModule => &[
                "终端",
                "内置终端",
                "命令行",
                "terminal",
                "built-in terminal",
                "shell",
            ],
            Self::WordWrap => &["自动换行", "word wrap"],
            Self::Theme => &["主题", "背景颜色", "theme"],
            #[cfg(not(target_arch = "wasm32"))]
            Self::Desktop(setting) => match setting {
                DesktopSetting::ThemeBuilder => &[
                    "去官网定制",
                    "在线定制",
                    "主题定制器",
                    "theme builder",
                    "customize online",
                ],
                DesktopSetting::InstallTheme => &["导入主题", "import theme"],
                DesktopSetting::ExportTheme => {
                    &["导出主题", "备份主题", "export theme", "backup theme"]
                }
                DesktopSetting::DiscardedDraftsFolder => &[
                    "备份",
                    "草稿备份",
                    "恢复草稿",
                    "不保存",
                    "backup",
                    "recover drafts",
                ],
                DesktopSetting::RecoveryCopies => &[
                    "备份",
                    "恢复副本",
                    "文件恢复副本",
                    "同步恢复副本",
                    "清理旧恢复副本",
                    "查看旧副本",
                    "backup",
                    "recovery copies",
                    "file recovery copies",
                    "sync recovery copies",
                    "clean up recovery copies",
                ],
                DesktopSetting::FileRecoveryFolder => &[
                    "备份",
                    "文件备份",
                    "恢复副本",
                    "backup",
                    "file backup",
                    "recovery copies",
                ],
                DesktopSetting::SyncRecoveryFolder => &[
                    "备份",
                    "同步备份",
                    "恢复副本",
                    "backup",
                    "sync backup",
                    "recovery copies",
                ],
                DesktopSetting::CleanRecoveryCopies => &[
                    "备份",
                    "清理备份",
                    "恢复副本",
                    "查看旧副本",
                    "backup",
                    "clean up recovery copies",
                ],
                _ => &[],
            },
            Self::ImageUploads => &[
                "图床",
                "自动上传",
                "上传图片",
                "上传插件",
                "图片上传",
                "测试上传",
                "本机端口",
                "自定义命令",
                "阿里云",
                "腾讯云",
                "七牛云",
                "image host",
                "auto upload",
                "upload images",
                "picgo",
                "piclist",
                "github",
                "oss",
                "cos",
                "kodo",
                "qiniu",
                "r2",
                "cloudflare",
                "s3",
                "http api",
                "uploader",
            ],
            Self::KeySearch => &["快捷键", "keyboard shortcuts"],
            Self::RestoreWindow => &[
                "启动",
                "会话恢复",
                "上次窗口",
                "startup",
                "session",
                "reopen",
            ],
            Self::ExternalFileOpen | Self::OpenFolder | Self::DropFolder => &[
                "默认打开方式",
                "打开方式",
                "不添加",
                "启动",
                "外部文件",
                "open behavior",
                "startup",
            ],
            Self::StartupBehavior => &["启动", "启动时", "startup", "on launch"],
            Self::BodyFontWeight => &["字重", "粗细", "font weight"],
            Self::ParagraphSpacing => &["段距", "段落间距", "paragraph spacing"],
            Self::EditorSurface => &["主区域样式", "背景", "表面", "卡片", "surface"],
            Self::LayoutPreset => &[
                "极简",
                "极简沉浸",
                "清透文档",
                "全面工作台",
                "工作台",
                "布局预设",
                "minimal",
                "document",
                "workbench",
            ],
            Self::TabBarMode => &["标签栏", "多标签", "tab bar"],
            Self::TabStyle => &["连体", "胶囊", "joined", "pill", "tab style"],
            Self::ThemeOption(plinth_theme::ThemeOption::Rhythm) => {
                &["阅读节奏", "排版预设", "reading rhythm", "spacing preset"]
            }
            Self::StatusBarSettings => &[
                "状态栏",
                "字数",
                "阅读时间",
                "闲时淡化",
                "自动半透明",
                "status bar",
                "word count",
            ],
            Self::StatusBarAutoFade => &["闲时淡化", "自动半透明", "dim when idle"],
            Self::MotionSettings => &["动效", "动画", "animation", "motion"],
            Self::UiZoom => &["缩放", "zoom", "scale"],
            Self::MarkdownHideSyntax => &[
                "实时预览",
                "所见即所得",
                "隐藏语法",
                "live preview",
                "wysiwyg",
            ],
            Self::MarkdownPreserveLineBreaks => {
                &["保留换行", "单次回车", "换行", "preserve line breaks"]
            }
            Self::MarkdownTextReplacements => &["文本替换", "符号自动替换", "text replacements"],
            Self::SelectionToolbar => &["浮动工具栏", "选中工具栏", "selection toolbar"],
            Self::CornerQuotes => &["直角引号", "corner quotes"],
            Self::AutoSpaceCjk => &["盘古之白", "中英文空格", "pangu", "cjk spacing"],
            Self::MarkdownStrictMode => &["commonmark", "gfm", "严格模式", "strict mode"],
            Self::MarkdownFrontMatterView | Self::MarkdownHideEmptyFrontMatter => &[
                "YAML 属性头",
                "属性头",
                "yaml",
                "属性",
                "文档属性",
                "front matter",
                "properties",
            ],
            Self::MarkdownExtWikiLinks => &["双链", "wikilink", "wiki links"],
            Self::MarkdownExtCallouts => &["提示块", "标注", "callout", "admonition"],
            Self::MarkdownMathEnabled => &["latex", "公式", "math", "katex"],
            Self::MarkdownMermaidEnabled => &["流程图", "图表", "mermaid", "diagram"],
            Self::FileSwitch(FileSwitch::HotExit) => {
                &["热退出", "未保存草稿", "hot exit", "unsaved"]
            }
            Self::TrashDestination => &["废纸篓", "回收站", "trash", "recycle bin"],
            Self::AutoUpdateLinksOnRename => &["双链更新", "重命名链接", "update links"],
            Self::FilesVisibility => &["过滤", "显示范围", "file filter", "visibility"],
            Self::FilesFilterMode => &[
                "黑名单",
                "白名单",
                "排除模式",
                "仅显示所选",
                "blacklist",
                "whitelist",
            ],
            Self::HideMarkdownExt => &["扩展名", "后缀", "extension"],
            Self::ExportPreset | Self::ExportPresetsManager => &[
                "导出预设",
                "简洁分享",
                "紧凑阅读",
                "默认标准",
                "export preset",
            ],
            Self::ExportPdfPageSize => &["a4", "letter", "纸张", "pdf"],
            Self::ExportPdfHeaderFooter => &["页码", "页眉", "页脚", "header", "footer"],
            Self::ExportImageScale => &["长图", "png", "导出图片", "image scale"],
            Self::TemplateSettings => &["模板", "日期格式", "时间格式", "templates"],
            Self::ExperimentalExtensions => &["插件", "扩展包", "plugins", "extensions"],
            Self::TerminalShell => &["zsh", "bash", "fish", "shell"],
            Self::TerminalOptionAsMeta => &["option", "alt", "meta"],
            _ => &[],
        }
    }

    /// 返回搜索 `query` 时列出的设置项，顺序与搜索结果中从上到下的顺序相同（见
    /// [`search_sections`]）；键盘上下移动按此顺序进行。
    pub fn found(query: &str, modules: Modules) -> Vec<Setting> {
        (search_sections(query, modules).into_iter())
            .flat_map(|(_, section)| section.items)
            .collect()
    }

    /// 返回列出的各页（见 [`SettingsPage::listed`]）的全部设置项，顺序为从第一页到最后一页、
    /// 每页从上到下。
    ///
    /// 键盘上下移动按此顺序进行，越过一页的首尾时切换到相邻页。
    pub fn all(modules: Modules) -> Vec<Setting> {
        SettingsPage::listed(modules)
            .flat_map(|page| match page {
                // 「快捷键」页没有设置项，移动到该页即选中该页的搜索框。
                SettingsPage::Keys => vec![Setting::KeySearch],
                page => page
                    .visible_sections(modules)
                    .into_iter()
                    .flat_map(|section| section.items)
                    .collect(),
            })
            .collect()
    }

    /// 返回设置项所在的页。
    pub fn page(self) -> Option<SettingsPage> {
        static PAGES: LazyLock<HashMap<Setting, SettingsPage>> = LazyLock::new(|| {
            let mut pages = HashMap::from([(Setting::KeySearch, SettingsPage::Keys)]);
            for macos in [true, false] {
                let mut seen = std::collections::HashSet::from([Setting::KeySearch]);
                for page in SettingsPage::ALL {
                    // 收录平台专属项和条件项的固定归属，显示时再按当前配置过滤。
                    for section in page.sections_for_platform(macos) {
                        for setting in section.items {
                            debug_assert!(seen.insert(setting), "设置项被重复分组：{setting:?}");
                            if let Some(previous) = pages.insert(setting, page) {
                                debug_assert_eq!(previous, page, "设置项跨页重复：{setting:?}");
                            }
                        }
                    }
                }
            }
            let subpages: &[(Setting, SettingsPage)] = &[
                (Setting::StatusBarSettings, SettingsPage::Interface),
                (Setting::MotionSettings, SettingsPage::Interface),
                (Setting::AdvancedSettings, SettingsPage::General),
                (Setting::SourceDiffSettings, SettingsPage::Editor),
                (Setting::TemplateSettings, SettingsPage::Files),
                #[cfg(not(target_arch = "wasm32"))]
                (
                    Setting::Desktop(DesktopSetting::ThemeFiles),
                    SettingsPage::Appearance,
                ),
                #[cfg(not(target_arch = "wasm32"))]
                (
                    Setting::Desktop(DesktopSetting::RecoveryCopies),
                    SettingsPage::Files,
                ),
                (Setting::ImageLocation, SettingsPage::Images),
                (Setting::ImageDetails, SettingsPage::Images),
                (Setting::ImageUploads, SettingsPage::Images),
                (Setting::ExportPresetsManager, SettingsPage::ImportExport),
                #[cfg(all(not(target_arch = "wasm32"), feature = "experimental-modules"))]
                (Setting::SyncProfileForm, SettingsPage::Workspaces),
            ];
            for &(entry, page) in subpages {
                for section in super::pages::subpage_sections(entry) {
                    for setting in section.items {
                        let previous = pages.insert(setting, page);
                        debug_assert!(previous.is_none(), "二级页设置项重复：{setting:?}");
                    }
                }
            }
            pages
        });
        let key = match self {
            Setting::FileIconThemes => Setting::FileIcons,
            Setting::UiFont => Setting::QuickFont(QuickFont::UiLatin),
            Setting::BodyFont | Setting::HeadingFont => Setting::QuickFont(QuickFont::BodyLatin),
            Setting::CodeFont => Setting::QuickFont(QuickFont::CodeLatin),
            _ => self,
        };
        PAGES.get(&key).copied()
    }
}

/// 设置项右边的控件种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingControl {
    /// 字体名输入框。
    Font,
    /// 普通文本输入框。
    Text,
    /// 加减数值。
    Stepper,
    /// 百分比滑杆，带读数和恢复默认按钮。
    Slider,
    /// 分段控件（2–3 项短枚举选项）。
    Segmented,
    /// 开关。
    Switch,
    /// 默认 shell、Git 程序：点击后弹出菜单或直接输入的值。
    Command,
    /// 点击后弹出菜单的值，显示当前选择。
    Choice,
    /// 「快捷键」页的搜索框；不按设置行排列，整页单独布局（[`KeysLayout`]）。
    Search,
    /// Clicking the displayed value copies it to the clipboard.
    CopyValue,
    /// 右侧一段链接文字，后跟外链箭头；点击后在浏览器中打开。
    Link,
    /// 右侧的按钮（「检查更新」）。
    Button,
}

/// 返回一段界面文字的函数；文字随当前界面语言变化，常量表中以此代替字符串。
pub type Label = fn() -> &'static str;

/// 主题缩略图及返回其名称的函数，顺序为从左到右。
pub const THEME_CHOICES: [(ThemeChoice, Label); 3] = [
    (ThemeChoice::Auto, || t!("settings-theme-auto")),
    (ThemeChoice::Light, || t!("settings-theme-light")),
    (ThemeChoice::Dark, || t!("settings-theme-dark")),
];

const THEME_SEGMENT_LABELS: [Label; 3] = [
    || t!("settings-theme-auto"),
    || t!("settings-theme-light"),
    || t!("settings-theme-dark"),
];

const LAYOUT_PRESET_LABELS: [Label; 3] = [
    || t!("settings-layout-preset-minimal"),
    || t!("settings-layout-preset-document"),
    || t!("settings-layout-preset-workbench"),
];

const TAB_BAR_MODE_LABELS: [Label; 2] = [
    || t!("settings-tab-bar-mode-multi-only-short"),
    || t!("settings-tab-bar-mode-always-short"),
];

const SURFACE_LABELS: [Label; 3] = [
    || t!("settings-surface-theme"),
    || t!("settings-surface-flat"),
    || t!("settings-surface-card"),
];

const TAB_STYLE_LABELS: [Label; 2] = [
    || t!("settings-tab-style-joined"),
    || t!("settings-tab-style-pill"),
];

const FILE_VISIBILITY_LABELS: [Label; 3] = [
    || t!("settings-files-visibility-all"),
    || t!("settings-files-visibility-supported"),
    || t!("settings-files-visibility-custom"),
];
const FILE_FILTER_MODE_LABELS: [Label; 2] = [
    || t!("settings-files-filter-mode-blacklist"),
    || t!("settings-files-filter-mode-whitelist"),
];
const TREE_MENU_STYLE_LABELS: [Label; 2] = [
    || t!("settings-tree-menu-style-note-first"),
    || t!("settings-tree-menu-style-file-explorer"),
];
const TREE_DOUBLE_CLICK_LABELS: [Label; 2] = [
    || t!("settings-tree-double-click-new-window"),
    || t!("settings-tree-double-click-current-window"),
];

const DEFAULT_LINE_ENDING_LABELS: [Label; 2] = [
    || t!("settings-default-eol-lf"),
    || t!("settings-default-eol-crlf"),
];

const MARKDOWN_DEFAULT_VIEW_LABELS: [Label; 2] = [
    || t!("settings-markdown-default-view-rich"),
    || t!("settings-markdown-default-view-source"),
];

const TRASH_DESTINATION_LABELS: [Label; 3] = [
    || t!("settings-trash-dest-system"),
    || t!("settings-trash-dest-workspace"),
    || t!("settings-trash-dest-permanent"),
];

const DEFAULT_FILE_EXT_LABELS: [Label; 3] = [
    || t!("settings-default-ext-md"),
    || t!("settings-default-ext-markdown"),
    || t!("settings-default-ext-txt"),
];

const DEFAULT_FILE_NAME_LABELS: [Label; 2] = [
    || t!("settings-default-file-name-untitled"),
    || t!("settings-default-file-name-heading"),
];

const LINK_UPDATE_POLICY_LABELS: [Label; 3] = [
    || t!("settings-auto-update-links-always"),
    || t!("settings-auto-update-links-ask"),
    || t!("settings-auto-update-links-never"),
];

const IMAGE_SYNTAX_LABELS: [Label; 2] = [|| "Markdown", || "HTML"];
const IMAGE_ALT_LABELS: [Label; 2] = [
    || t!("settings-image-alt-name"),
    || t!("settings-image-alt-empty"),
];

const IMAGE_INSERT_ACTION_LABELS: [Label; 3] = [
    || t!("settings-image-insert-external"),
    || t!("settings-image-insert-always"),
    || t!("settings-image-insert-keep"),
];

const IMAGE_PATH_STYLE_LABELS: [Label; 3] = [
    || t!("settings-image-path-relative"),
    || t!("settings-image-path-dot-slash"),
    || t!("settings-image-path-absolute"),
];

const MARKDOWN_FOCUS_LABELS: [Label; 3] = [
    || t!("settings-markdown-focus-off"),
    || t!("settings-markdown-focus-sentence"),
    || t!("settings-markdown-focus-paragraph"),
];

const MARKDOWN_LINK_CLICK_LABELS: [Label; 2] = [
    || t!("settings-link-click-edit"),
    || t!("settings-link-click-open"),
];

const FRONT_MATTER_VIEW_LABELS: [Label; 3] = [
    || t!("settings-markdown-front-matter-properties"),
    || t!("settings-markdown-front-matter-source"),
    || t!("settings-markdown-front-matter-hidden"),
];

const BULLET_MARKER_LABELS: [Label; 3] = [
    || t!("settings-markdown-bullet-dash"),
    || t!("settings-markdown-bullet-asterisk"),
    || t!("settings-markdown-bullet-plus"),
];

const MATH_ALIGN_LABELS: [Label; 2] = [
    || t!("settings-markdown-math-align-center"),
    || t!("settings-markdown-math-align-left"),
];

const EXPORT_PDF_PAGE_SIZE_LABELS: [Label; 3] = [
    || t!("settings-export-pdf-a4"),
    || t!("settings-export-pdf-letter"),
    || t!("settings-export-pdf-a5"),
];

const EXPORT_FRONT_MATTER_LABELS: [Label; 2] = [
    || t!("settings-export-front-matter-keep"),
    || t!("settings-export-front-matter-strip"),
];

const SYNC_CONFLICT_POLICY_LABELS: [Label; 2] = [
    || t!("settings-sync-conflict-auto-short"),
    || t!("settings-sync-conflict-ask-short"),
];

const EXPORT_IMAGE_SCALE_LABELS: [Label; 3] = [
    || t!("settings-export-image-scale-1x"),
    || t!("settings-export-image-scale-2x"),
    || t!("settings-export-image-scale-3x"),
];

const EXPORT_AFTER_ACTION_LABELS: [Label; 3] = [
    || t!("settings-export-after-none"),
    || t!("settings-export-after-reveal"),
    || t!("settings-export-after-open"),
];

const TERMINAL_POSITION_LABELS: [Label; 2] = [
    || t!("settings-terminal-position-bottom"),
    || t!("settings-terminal-position-right"),
];

const TERMINAL_TAB_POSITION_LABELS: [Label; 2] = [
    || t!("settings-terminal-tab-position-top"),
    || t!("settings-terminal-tab-position-right"),
];

const SYNC_CHANNEL_LABELS: [Label; 4] = [
    || t!("settings-sync-channel-git"),
    || t!("settings-sync-channel-github"),
    || t!("settings-sync-channel-s3"),
    || t!("settings-sync-channel-webdav"),
];

const STATUS_BAR_MODE_LABELS: [Label; 3] = [
    || t!("settings-status-bar-mode-hidden"),
    || t!("settings-status-bar-mode-bar"),
    || t!("settings-status-bar-mode-floating"),
];

const TEXT_DIRECTION_LABELS: [Label; 3] = [
    || t!("settings-text-direction-auto"),
    || t!("settings-text-direction-ltr"),
    || t!("settings-text-direction-rtl"),
];

const UPDATE_CHANNEL_LABELS: [Label; 2] = [
    || t!("settings-update-channel-stable"),
    || t!("settings-update-channel-beta"),
];

const SIDEBAR_DENSITY_LABELS: [Label; 2] = [
    || t!("settings-sidebar-density-compact"),
    || t!("settings-sidebar-density-comfortable"),
];

const LINE_NUMBERS_LABELS: [Label; 3] = [
    || t!("settings-line-numbers-sparse"),
    || t!("settings-line-numbers-all"),
    || t!("settings-line-numbers-off"),
];

const FILE_ICON_LABELS: [Label; 2] = [
    || t!("settings-file-icons-plinth"),
    || t!("settings-file-icons-system"),
];

const ICON_STYLE_LABELS: [Label; 3] = [
    || t!("settings-icon-style-smart"),
    || t!("settings-icon-style-regular"),
    || t!("settings-icon-style-filled"),
];

const CONTENT_WIDTH_LABELS: [Label; 4] = [
    || t!("settings-text-width-narrow"),
    || t!("settings-text-width-standard"),
    || t!("settings-text-width-wide"),
    || t!("settings-text-width-full"),
];

const FIRST_LINE_INDENT_LABELS: [Label; 2] = [
    || t!("settings-first-line-indent-off"),
    || t!("settings-first-line-indent-two"),
];

impl Setting {
    /// 返回分段控件各段从左到右的标签函数列表；非分段控件返回 `None`。
    pub fn segmented_labels(self) -> Option<&'static [Label]> {
        self.segmented_labels_for(true)
    }

    /// 返回分段控件各段标签；保留签名供调用方按需查询。
    pub fn segmented_labels_for(self, _body_supports_light: bool) -> Option<&'static [Label]> {
        match self {
            Setting::Theme => Some(&THEME_SEGMENT_LABELS),
            Setting::FirstLineIndent => Some(&FIRST_LINE_INDENT_LABELS),
            Setting::ContentWidth => Some(&CONTENT_WIDTH_LABELS),
            Setting::LayoutPreset => Some(&LAYOUT_PRESET_LABELS),
            Setting::TabBarMode => Some(&TAB_BAR_MODE_LABELS),
            Setting::EditorSurface | Setting::SidebarSurface => Some(&SURFACE_LABELS),
            Setting::TabStyle => Some(&TAB_STYLE_LABELS),
            Setting::IconStyle => Some(&ICON_STYLE_LABELS),
            Setting::FileIcons => Some(&FILE_ICON_LABELS),
            Setting::TreeMenuStyle => Some(&TREE_MENU_STYLE_LABELS),
            Setting::TreeDoubleClick => Some(&TREE_DOUBLE_CLICK_LABELS),
            Setting::FilesVisibility => Some(&FILE_VISIBILITY_LABELS),
            Setting::FilesFilterMode => Some(&FILE_FILTER_MODE_LABELS),
            Setting::StatusBarMode => Some(&STATUS_BAR_MODE_LABELS),
            Setting::TextDirection => Some(&TEXT_DIRECTION_LABELS),
            Setting::TrashDestination => Some(&TRASH_DESTINATION_LABELS),
            Setting::DefaultFileExtension => Some(&DEFAULT_FILE_EXT_LABELS),
            Setting::DefaultFileName => Some(&DEFAULT_FILE_NAME_LABELS),
            Setting::AutoUpdateLinksOnRename => Some(&LINK_UPDATE_POLICY_LABELS),
            Setting::ImageSyntax => Some(&IMAGE_SYNTAX_LABELS),
            Setting::ImageAlt => Some(&IMAGE_ALT_LABELS),
            Setting::ImageInsertAction => Some(&IMAGE_INSERT_ACTION_LABELS),
            Setting::ImageRelativePath => Some(&IMAGE_PATH_STYLE_LABELS),
            Setting::DefaultLineEnding => Some(&DEFAULT_LINE_ENDING_LABELS),
            Setting::MarkdownFocus => Some(&MARKDOWN_FOCUS_LABELS),
            Setting::MarkdownLinkClick => Some(&MARKDOWN_LINK_CLICK_LABELS),
            Setting::MarkdownDefaultView => Some(&MARKDOWN_DEFAULT_VIEW_LABELS),
            Setting::MarkdownFrontMatterView => Some(&FRONT_MATTER_VIEW_LABELS),
            Setting::MarkdownBulletMarker => Some(&BULLET_MARKER_LABELS),
            Setting::MarkdownMathAlign => Some(&MATH_ALIGN_LABELS),
            Setting::ExportPdfPageSize | Setting::ExportSubpagePdfPageSize => {
                Some(&EXPORT_PDF_PAGE_SIZE_LABELS)
            }
            Setting::ExportImageScale | Setting::ExportSubpageImageScale => {
                Some(&EXPORT_IMAGE_SCALE_LABELS)
            }
            Setting::ExportAfterAction => Some(&EXPORT_AFTER_ACTION_LABELS),
            Setting::ExportMarkdownFrontMatter | Setting::ExportSubpageMarkdownFrontMatter => {
                Some(&EXPORT_FRONT_MATTER_LABELS)
            }
            Setting::SyncConflictPolicy => Some(&SYNC_CONFLICT_POLICY_LABELS),
            Setting::SyncFormChannel => Some(&SYNC_CHANNEL_LABELS),
            Setting::TerminalPosition => Some(&TERMINAL_POSITION_LABELS),
            Setting::TerminalTabPosition => Some(&TERMINAL_TAB_POSITION_LABELS),
            Setting::UpdateChannel => Some(&UPDATE_CHANNEL_LABELS),
            Setting::SidebarDensity => Some(&SIDEBAR_DENSITY_LABELS),
            Setting::LineNumbers => Some(&LINE_NUMBERS_LABELS),
            _ => None,
        }
    }
}

// 简单开关只登记一次键名、默认值和双语文案。页面仍决定呈现顺序。
macro_rules! file_switches {
    ($($name:ident => $field:ident, $default:literal, $label:expr, $desc:expr;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum FileSwitch { $($name,)* }

        impl FileSwitch {
            pub(super) fn label(self) -> &'static str {
                match self { $(Self::$name => $label,)* }
            }

            pub(super) fn description(self) -> &'static str {
                match self { $(Self::$name => $desc,)* }
            }

            pub(crate) fn enabled(self, config: &plinth_config::Config) -> bool {
                match self { $(Self::$name => config.$field.unwrap_or($default),)* }
            }

            pub(crate) fn set(self, config: &mut plinth_config::Config, on: bool) {
                match self { $(Self::$name => config.$field = Some(on),)* }
            }
        }
    };
}

file_switches! {
    HotExit => hot_exit, true, t!("settings-hot-exit"), t!("settings-hot-exit-desc");
    ConfirmClose => confirm_close, false, t!("settings-confirm-close"), t!("settings-confirm-close-desc");
    ConfirmDragAndDrop => confirm_drag_and_drop, true, t!("settings-confirm-drag"), t!("settings-confirm-drag-desc");
    RememberRecentFiles => remember_recent_files, true, t!("settings-remember-recent-files"), t!("settings-remember-recent-files-desc");
    TrimTrailingWhitespace => trim_trailing_whitespace, false, t!("settings-trim-trailing"), t!("settings-trim-trailing-desc");
    InsertFinalNewline => insert_final_newline, false, t!("settings-insert-final-newline"), t!("settings-insert-final-newline-desc");
}
