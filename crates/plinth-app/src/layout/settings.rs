//! 设置卡片的几何：分类、各项设置的行和控件、快捷键一页。

use std::collections::HashMap;
use std::sync::LazyLock;

use super::*;

use plinth_i18n::t;

mod about;
pub(crate) mod agent;
mod controls;
pub(crate) mod extensions;
mod keys;
mod meta;
pub(crate) mod sound;
pub(crate) mod sync;
pub(crate) mod themes;

pub use about::*;
pub use controls::*;
pub use keys::*;
pub use meta::*;
pub use sync::{SyncFolderItem, SyncFoldersLayout};

/// 设置的一个分类，对应左侧分类栏中的一项和右侧的一页。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    General,
    Appearance,
    Editor,
    /// 「打字音效」分类页：内嵌精简开关、音量、本地导入及 Mechvibes 在线市场。
    Sound,
    Workspace,
    /// 导入与导出：导入默认策略、导出默认规则与外部工具。
    ImportExport,
    /// 连接 Agent：Skill 安装、CLI 工具与 AI 内容归属配置。
    Agent,
    /// 扩展与插件（Beta）：管理本地 L0/L1 扩展包与目录。
    Extensions,
    /// 终端：默认 shell、面板位置、字体、字号和终端行为。
    Terminal,
    /// 快捷键：只列出键位，不含设置项，整页由 [`KeysLayout`] 单独布局。
    Keys,
}

/// 各可选模块是否开启：决定分类栏列出哪些页。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modules {
    pub terminal: bool,
    pub agent: bool,
    pub extensions: bool,
}

impl SettingsPage {
    /// 全部分类，顺序与分类栏从上到下的顺序一致。
    pub const ALL: [SettingsPage; 10] = [
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::Editor,
        SettingsPage::Sound,
        SettingsPage::Workspace,
        SettingsPage::ImportExport,
        SettingsPage::Keys,
        SettingsPage::Terminal,
        SettingsPage::Agent,
        SettingsPage::Extensions,
    ];

    /// 返回分类栏列出的分类，顺序同 [`Self::ALL`]；模块关闭时不列出它的那一页。
    pub fn listed(modules: Modules) -> impl Iterator<Item = SettingsPage> {
        Self::ALL.into_iter().filter(move |&page| match page {
            SettingsPage::Terminal => modules.terminal,
            SettingsPage::Agent => modules.agent,
            SettingsPage::Extensions => modules.extensions,
            _ => true,
        })
    }

    /// 返回分类的标题。
    pub fn title(self) -> &'static str {
        match self {
            SettingsPage::Appearance => t!("settings-page-appearance"),
            SettingsPage::Editor => t!("settings-page-editor"),
            SettingsPage::Sound => t!("settings-page-sound"),
            SettingsPage::Agent => t!("settings-page-agent"),
            SettingsPage::Extensions => t!("settings-page-extensions"),
            SettingsPage::Terminal => t!("settings-page-terminal"),
            SettingsPage::Keys => t!("settings-page-keys"),
            SettingsPage::General => t!("settings-page-general"),
            SettingsPage::Workspace => t!("settings-page-workspace"),
            SettingsPage::ImportExport => t!("settings-page-import-export"),
        }
    }

    /// 返回这一页的各组设置项，组内的项从上到下排列。
    pub fn sections(self, custom_font_size: bool) -> Vec<Section> {
        self.sections_for_platform(custom_font_size, cfg!(target_os = "macos"))
    }

    fn sections_for_platform(self, custom_font_size: bool, macos: bool) -> Vec<Section> {
        let group = |title, items| Section {
            title: Some(title),
            items,
        };
        match self {
            SettingsPage::General => {
                let mut system = vec![Setting::Language, Setting::RestoreWindow];
                if macos {
                    system.push(Setting::DefaultMarkdownApp);
                }
                vec![
                    group(t!("settings-section-system"), system),
                    group(
                        t!("settings-section-modules"),
                        vec![
                            Setting::TerminalModule,
                            Setting::ExperimentalAgent,
                            Setting::ExperimentalExtensions,
                        ],
                    ),
                    group(
                        t!("settings-section-updates-network"),
                        vec![
                            Setting::CheckUpdates,
                            Setting::Updates,
                            Setting::SystemProxy,
                            Setting::RemoteImages,
                        ],
                    ),
                    group(
                        t!("settings-section-diagnostics"),
                        vec![Setting::Version, Setting::ReleaseNotes],
                    ),
                    group(
                        t!("settings-section-resources"),
                        vec![Setting::Website, Setting::Repository, Setting::License],
                    ),
                ]
            }
            SettingsPage::Appearance => {
                let mut fonts = vec![
                    Setting::BodyFont,
                    Setting::CodeFont,
                    Setting::CustomFontSize,
                ];
                if custom_font_size {
                    fonts.push(Setting::MarkdownFontSize);
                }
                vec![
                    Section {
                        title: Some(t!("settings-section-theme")),
                        items: vec![
                            Setting::Theme,
                            Setting::LightTheme,
                            Setting::DarkTheme,
                            #[cfg(not(target_arch = "wasm32"))]
                            Setting::InstallTheme,
                            #[cfg(not(target_arch = "wasm32"))]
                            Setting::ThemesDirectory,
                        ],
                    },
                    Section {
                        title: Some(t!("settings-section-fonts")),
                        items: fonts,
                    },
                    Section {
                        title: Some(t!("settings-section-typography")),
                        items: vec![
                            Setting::LineHeight,
                            Setting::LetterSpacing,
                            Setting::ContentWidth,
                            Setting::ParagraphSpacing,
                        ],
                    },
                    group(t!("settings-section-interface"), vec![Setting::UiZoom]),
                ]
            }
            SettingsPage::Editor => vec![
                group(
                    t!("settings-section-markdown-writing"),
                    vec![
                        Setting::SelectionToolbar,
                        Setting::MarkdownShortcuts,
                        Setting::MarkdownLineNumbers,
                        Setting::MarkdownFocus,
                        Setting::MarkdownTypewriter,
                    ],
                ),
                group(
                    t!("settings-section-source"),
                    vec![
                        Setting::EditorFont,
                        Setting::EditorSize,
                        Setting::TabWidth,
                        Setting::LineNumbers,
                        Setting::WordWrap,
                        Setting::WholeLines,
                        Setting::StickyScroll,
                        Setting::Minimap,
                        Setting::RenderWhitespace,
                    ],
                ),
                group(t!("settings-section-diff"), vec![Setting::DiffInline]),
            ],
            SettingsPage::Sound => vec![group(
                t!("settings-section-typing-sound"),
                vec![
                    Setting::TypingSound,
                    Setting::TypingSoundVolume,
                    Setting::TypingSoundImport,
                    Setting::TypingSoundDirectory,
                    Setting::TypingSoundWeb,
                ],
            )],
            SettingsPage::Workspace => {
                let mut sections = vec![
                    group(
                        t!("settings-section-save-restore"),
                        vec![
                            Setting::AutoSave,
                            Setting::HotExit,
                            Setting::ConfirmClose,
                            Setting::RestoreFolder,
                        ],
                    ),
                    group(
                        t!("settings-section-folders-tabs"),
                        vec![
                            Setting::PersistentTabs,
                            Setting::OpenFolder,
                            Setting::DropFolder,
                            Setting::PreviewOnClick,
                        ],
                    ),
                    group(
                        t!("settings-section-tree-outline"),
                        vec![Setting::CompactFolders, Setting::Outline],
                    ),
                    group(
                        t!("settings-section-attachments"),
                        vec![
                            Setting::WorkspaceImageFolder,
                            Setting::ImageFolder,
                            Setting::ImageName,
                        ],
                    ),
                ];
                {
                    let mut sync_items = Vec::new();
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        if macos || cfg!(windows) {
                            sync_items.push(Setting::SyncAddICloudFolder);
                        }
                        sync_items.push(Setting::SyncAddFolder);
                        sync_items.push(Setting::SyncNow);
                        sync_items.push(Setting::SyncProfilesFile);
                    }
                    sync_items.push(Setting::SyncConflictPolicy);
                    sections.push(group(t!("settings-section-sync-folders"), sync_items));
                }
                sections.push(group(
                    t!("settings-section-workspace-config"),
                    vec![Setting::WorkspaceConfig],
                ));
                sections
            }
            SettingsPage::ImportExport => {
                let mut sections = vec![
                    group(
                        t!("settings-section-import-defaults"),
                        vec![Setting::ImportLocalizeImages, Setting::ImportOpenAfter],
                    ),
                    group(t!("settings-section-export-defaults"), {
                        let mut items = vec![Setting::ExportPreset];
                        #[cfg(not(target_arch = "wasm32"))]
                        items.push(Setting::ExportPresetsFile);
                        items.extend([
                            Setting::ExportPdfPageSize,
                            Setting::ExportHtmlInlineAssets,
                            Setting::ExportMarkdownFrontMatter,
                        ]);
                        items
                    }),
                ];
                #[cfg(not(target_arch = "wasm32"))]
                sections.push(group(
                    t!("settings-section-external-tools"),
                    vec![Setting::ExportPandocPath],
                ));
                sections
            }
            SettingsPage::Agent => vec![
                Section {
                    title: Some(t!("settings-section-agent-skill")),
                    items: vec![Setting::AgentInstallSkill],
                },
                Section {
                    title: Some(t!("settings-section-agent-prompt")),
                    items: vec![Setting::AgentSetupPrompt, Setting::AgentInstallGuide],
                },
                Section {
                    title: Some(t!("settings-section-agent-cli")),
                    items: vec![Setting::AgentInstallCli, Setting::AgentCliExamples],
                },
                Section {
                    title: Some(t!("settings-section-attribution")),
                    items: vec![
                        Setting::AttributionEnabled,
                        Setting::AttributionShowHighlights,
                        Setting::AgentHookCommand,
                    ],
                },
            ],
            SettingsPage::Extensions => vec![Section {
                title: Some(t!("settings-section-extensions-manage")),
                items: vec![Setting::ExtensionsDirectory, Setting::ExtensionsReload],
            }],
            SettingsPage::Terminal => {
                let mut behavior = vec![Setting::TerminalApplicationPriority];
                if macos {
                    behavior.push(Setting::TerminalOptionAsMeta);
                }
                behavior.extend([Setting::TerminalCopyOnSelect, Setting::TerminalConfirmClose]);
                vec![
                    group(
                        t!("settings-section-terminal-shell"),
                        vec![
                            Setting::TerminalShell,
                            Setting::TerminalPrompt,
                            Setting::TerminalShellIntegration,
                        ],
                    ),
                    group(
                        t!("settings-section-terminal-layout"),
                        vec![
                            Setting::TerminalPosition,
                            Setting::TerminalTabPosition,
                            Setting::TerminalFont,
                            Setting::TerminalSize,
                        ],
                    ),
                    group(t!("settings-section-terminal-input"), behavior),
                ]
            }
            SettingsPage::Keys => Vec::new(),
        }
    }

    /// 返回这一页的第一项；切换到这一页时选中第一项。
    pub fn first(self) -> Setting {
        match self {
            SettingsPage::Keys => Setting::KeySearch,
            page => page.sections(false)[0].items[0],
        }
    }
}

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

/// 外观页「行高」的可选预设值（倍数）。
pub const LINE_HEIGHT_OPTIONS: [f32; 6] = [1.4, 1.5, 1.6, 1.7, 1.8, 2.0];
/// Markdown 正文的附加字间距（em）。
pub const LETTER_SPACING_OPTIONS: [f32; 8] = [-0.05, -0.02, 0.0, 0.02, 0.04, 0.08, 0.12, 0.2];

/// 格式化字间距选项的显示文本。
pub fn letter_spacing_label(value: Option<f32>) -> String {
    match value {
        None => t!("settings-follow-theme").to_owned(),
        Some(value) if value.abs() < 0.0005 => "0 em".to_owned(),
        Some(value) => {
            let sign = if value > 0.0 { "+" } else { "" };
            format!("{sign}{} em", format_number(value))
        }
    }
}
/// 外观页「内容宽度」的可选预设值（逻辑像素）。
pub const CONTENT_WIDTH_OPTIONS: [u16; 6] = [640, 720, 800, 900, 1000, 1200];
/// 外观页「段落间距」的可选预设值（em）。
pub const PARAGRAPH_SPACING_OPTIONS: [f32; 5] = [0.5, 0.75, 1.0, 1.25, 1.5];

/// 格式化行高选项的显示文本。
pub fn line_height_label(value: Option<f32>) -> String {
    match value {
        None => t!("settings-follow-theme").to_owned(),
        Some(v) => format_number(v),
    }
}

/// 格式化内容宽度选项的显示文本。
pub fn content_width_label(value: Option<u16>) -> String {
    match value {
        None => t!("settings-follow-theme").to_owned(),
        Some(px) => format!("{px} px"),
    }
}

/// 格式化段落间距选项的显示文本。
pub fn paragraph_spacing_label(value: Option<f32>) -> String {
    match value {
        None => t!("settings-follow-theme").to_owned(),
        Some(em) => format!("{} em", format_number(em)),
    }
}

fn format_number(value: f32) -> String {
    let text = format!("{value:.2}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    trimmed.to_owned()
}

/// 一页中的一组设置项，共用一块底色，可以带标题。
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// 组标题；为 `None` 时不显示标题。
    pub title: Option<&'static str>,
    /// 组内的设置项，从上到下排列。
    pub items: Vec<Setting>,
}

/// 一个设置项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Setting {
    #[default]
    Language,
    RestoreWindow,
    RemoteImages,
    UiZoom,
    StatusBar,
    SelectionToolbar,
    MarkdownShortcuts,
    OpenFolder,
    WorkspaceImageFolder,
    ImageFolder,
    ImageName,
    /// 一键创建或打开 iCloud 云盘中的 Plinth 常用目录。
    #[cfg(not(target_arch = "wasm32"))]
    SyncAddICloudFolder,
    /// 通过系统面板将本机或云盘文件夹加入常用列表。
    #[cfg(not(target_arch = "wasm32"))]
    SyncAddFolder,
    /// 立即同步当前工作区（执行 Git 提交/推送或 E2EE 对象存储同步）。
    #[cfg(not(target_arch = "wasm32"))]
    SyncNow,
    /// 打开用于配置 Git/S3/WebDAV/GitHub E2EE 同步通道的配置文件。
    #[cfg(not(target_arch = "wasm32"))]
    SyncProfilesFile,
    /// 磁盘与云端产生差异时的默认冲突处理策略。
    SyncConflictPolicy,
    WorkspaceConfig,
    /// 导入时自动将外链图片本地化。
    ImportLocalizeImages,
    /// 导入完成后自动打开目标目录。
    ImportOpenAfter,
    /// 当前启用的导出预设方案。
    ExportPreset,
    /// 打开或编辑导出预设配置文件（`export-presets.json`）。
    #[cfg(not(target_arch = "wasm32"))]
    ExportPresetsFile,
    /// 默认导出 PDF 纸张尺寸。
    ExportPdfPageSize,
    /// 导出 HTML 时内联样式与图片。
    ExportHtmlInlineAssets,
    /// 导出标准 Markdown 时对 YAML Front Matter 的处理。
    ExportMarkdownFrontMatter,
    /// 外部 Pandoc 可执行文件路径。
    #[cfg(not(target_arch = "wasm32"))]
    ExportPandocPath,
    /// 外观（自动、浅色、深色）。
    Theme,
    /// 浅色外观使用的主题。
    LightTheme,
    /// 深色外观使用的主题。
    DarkTheme,
    /// 打开用户主题目录。
    #[cfg(not(target_arch = "wasm32"))]
    ThemesDirectory,
    /// 从本机安装主题包。
    #[cfg(not(target_arch = "wasm32"))]
    InstallTheme,
    /// 正文字体（Markdown 正文）。
    BodyFont,
    /// 代码字体（Markdown 代码块、行内代码与源码）。
    CodeFont,
    /// 是否使用自定义字体大小。
    CustomFontSize,
    /// 编辑器字体大小（仅在开启自定义字体大小时显示）。
    MarkdownFontSize,
    /// 正文行高。
    LineHeight,
    /// Markdown 正文的附加字间距。
    LetterSpacing,
    /// 编辑窗口内容宽度。
    ContentWidth,
    /// 段落间距。
    ParagraphSpacing,
    /// 编辑区字体。
    EditorFont,
    /// 编辑区字号。
    EditorSize,
    /// Tab 宽度。
    TabWidth,
    /// 自动保存。
    AutoSave,
    /// 热退出：退出时不逐个询问是否保存，下次打开时恢复未保存的修改。
    HotExit,
    /// 常驻标签页：即使只打开一篇文档也显示标签栏，并在新标签页打开侧栏文档。
    PersistentTabs,
    /// 关闭窗口或退出前先确认。
    ConfirmClose,
    /// 启动时打开上次退出时打开的目录和标签。
    RestoreFolder,
    /// 粘滞滚动：滚动时在编辑区顶部钉住当前所在的函数、类和标题。
    StickyScroll,
    /// 自动换行。
    WordWrap,
    /// 超长行显示全部内容（`wholeLines`）。
    WholeLines,
    /// 编辑区右侧的缩略图。
    Minimap,
    /// 文件视图底部的大纲。
    Outline,
    /// 显示行号。
    LineNumbers,
    /// 差异单栏显示。
    DiffInline,
    /// 何时显示空格和制表符。
    RenderWhitespace,
    /// 文件树把连续的单子目录合并显示为一行。
    CompactFolders,
    /// 预览标签：在文件树中单击文件时在预览标签中打开。
    PreviewOnClick,
    /// macOS 上将 Plinth 设为 `.md` / `.markdown` 的系统默认打开方式。
    DefaultMarkdownApp,
    /// Markdown 预览显示行号（`markdown.lineNumbers`）。
    MarkdownLineNumbers,
    /// 编辑 Markdown 时淡化光标所在段落以外的文字（`markdown.focusMode`）。
    MarkdownFocus,
    /// 编辑 Markdown 时光标所在的行停在中间（`markdown.typewriterMode`）。
    MarkdownTypewriter,
    /// 打字时播放机械键盘 / 打字机音效（`editor.typingSound`）。
    TypingSound,
    /// 打字音效音量（`editor.typingSoundVolume`）。
    TypingSoundVolume,
    /// 从本地 `.zip` 或文件夹导入自定义 Mechvibes 音效包。
    TypingSoundImport,
    /// 打开存放本地与已下载音效包的目录。
    TypingSoundDirectory,
    /// 在浏览器中打开 Mechvibes 社区主页浏览更多音效包。
    TypingSoundWeb,
    /// 定时检查更新。
    CheckUpdates,
    /// 联网的命令跟随系统的代理设置（`network.systemProxy`）。
    SystemProxy,
    /// 「通用」页的版本号，只读。
    Version,
    /// 「通用」页的更新状态和「检查更新」按钮。
    Updates,
    /// 「通用」页的「更新日志」：在阅读标签中打开，列出各版的更改。
    ReleaseNotes,
    /// 「通用」页的官网链接。
    Website,
    /// 「通用」页的源代码仓库（GitHub）链接。
    Repository,
    /// 「通用」页的开源许可：许可证名称，链接到许可证全文。
    License,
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
    /// 把目录拖进已打开目录的窗口时怎样处理（`dropFolder`）。
    DropFolder,
    /// 终端模块的开关。
    TerminalModule,
    /// 实验性功能开关：连接 Agent 与 AI 内容归属（`experimental.agent`）。
    ExperimentalAgent,
    /// 实验性功能开关：扩展与插件体系 Beta（`experimental.extensions`）。
    ExperimentalExtensions,
    /// 「扩展」页：打开本地扩展目录。
    ExtensionsDirectory,
    /// 「扩展」页：重新扫描扩展目录并刷新能力。
    ExtensionsReload,
    /// AI 内容归属与侧车记录的开关（`attribution.enabled`）。
    AttributionEnabled,
    /// 在编辑器和预览中展示 AI 归属视觉标记（`attribution.showHighlights`）。
    AttributionShowHighlights,
    /// 「连接 Agent」页：复制 `npx skills add` 安装命令。
    AgentInstallSkill,
    /// 「连接 Agent」页：复制完整的 Agent 安装提示词。
    AgentSetupPrompt,
    /// 「连接 Agent」页：打开 `docs/AGENT_INSTALL.md` 说明链接。
    AgentInstallGuide,
    /// 「连接 Agent」页：一键安装 `plinth-cli` 到 `~/.local/bin`。
    AgentInstallCli,
    /// 「连接 Agent」页：复制常用 `plinth-cli` 示例命令。
    AgentCliExamples,
    /// 「连接 Agent」页：复制 Agent Hook 接入命令。
    AgentHookCommand,
    /// 「快捷键」页顶部的搜索框。
    ///
    /// 该页没有设置项，选中这一项即表示停留在该页。
    KeySearch,
}

impl Setting {
    /// 名称或说明中是否含有 `query`；`query` 须已去掉首尾空白并转为小写，比较时不区分大小写。
    pub fn matches(self, query: &str) -> bool {
        let has = |text: &str| text.to_lowercase().contains(query);
        has(self.label()) || self.description().is_some_and(has)
    }

    /// 返回搜索 `query` 时列出的设置项，顺序与搜索结果中从上到下的顺序相同（见
    /// [`search_sections`]）；键盘上下移动按此顺序进行。
    pub fn found(query: &str, custom_font_size: bool, modules: Modules) -> Vec<Setting> {
        (search_sections(query, custom_font_size, modules).into_iter())
            .flat_map(|(_, section)| section.items)
            .collect()
    }

    /// 返回列出的各页（见 [`SettingsPage::listed`]）的全部设置项，顺序为从第一页到最后一页、
    /// 每页从上到下。
    ///
    /// 键盘上下移动按此顺序进行，越过一页的首尾时切换到相邻页。
    pub fn all(custom_font_size: bool, modules: Modules) -> Vec<Setting> {
        SettingsPage::listed(modules)
            .flat_map(|page| match page {
                // 「快捷键」页没有设置项，移动到该页即选中该页的搜索框。
                SettingsPage::Keys => vec![Setting::KeySearch],
                page => page
                    .sections(custom_font_size)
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
            for page in SettingsPage::ALL {
                // 收录平台专属项和条件项的固定归属，显示时再按当前配置过滤。
                for section in page.sections_for_platform(true, true) {
                    for setting in section.items {
                        let previous = pages.insert(setting, page);
                        debug_assert!(previous.is_none(), "设置项被重复分组：{setting:?}");
                    }
                }
            }
            pages
        });
        PAGES.get(&self).copied()
    }
}

/// 设置项右边的控件种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingControl {
    /// 字体名输入框。
    Font,
    /// 紧凑数字输入框（「编辑器字体大小」）。
    Number,
    /// 普通文本输入框。
    Text,
    /// 加减数值。
    Stepper,
    /// 外观（自动、浅色、深色）分段控件。
    Themes,
    /// 开关。
    Switch,
    /// 默认 shell、Git 程序：点击后弹出菜单或直接输入的值。
    Command,
    /// 组下方的文字按钮。
    Action,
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

/// 设置页滚动条的轨道：贴着滚动区域 `area`（正文或快捷键列表）的右边，宽 4，上下各让出 4。
pub fn settings_track(area: Rect) -> Rect {
    Rect::new(area.right() - 7.0, area.y + 4.0, 4.0, area.h - 8.0)
}

/// 设置页滚动条的滑块：`area` 为滚动区域，`scroll`、`max` 为滚动量和最大滚动量；内容放得下时
/// 返回 `None`。
///
/// 绘制、点击和拖动都用这份几何。滑块的长度和位置按轨道折算，滚到底时滑块到达轨道末端。
pub fn settings_thumb(area: Rect, scroll: f32, max: f32) -> Option<Rect> {
    if max <= 0.0 {
        return None;
    }
    let track = settings_track(area);
    let thumb = scrollbar_thumb(track, scroll, max + track.h)?;
    Some(Rect::new(track.x, thumb.y, track.w, thumb.h))
}

/// 设置浮层中可以单独悬停和点击的部件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPart {
    /// 右上角的关闭按钮。
    Close,
    /// 分类栏顶部的搜索框。
    SearchField,
    /// 分类栏中的一项。
    Page(SettingsPage),
    /// The name on a search result opens its section.
    Result(Setting),
    /// 字体名、格式化命令的输入框。
    Field(Setting),
    /// 字体输入框右端的下拉按钮。
    FontMenu(Setting),
    /// 开关。
    Switch(Setting),
    /// 整行是按钮的一行，或点击后弹出菜单的值。
    Action(Setting),
    /// 点击后复制到剪贴板的值（版本号）。
    Copy(Setting),
    /// 点击后在浏览器中打开的链接。
    Link(Setting),
    /// 「快捷键」页的搜索框。
    KeySearch,
    /// 搜索框右端的「录制按键」。
    Record,
    /// 「快捷键」页「键位方案」一行的值：点击后弹出方案和导入的菜单。
    Keymap,
    /// 「快捷键」页列表中的一行，参数是该行的命令：点击后修改该命令的快捷键。
    KeyRow(keymap::Action),
    /// 悬停在一行上时出现的「编辑」。
    KeyEdit(keymap::Action),
    /// 悬停在改过的一行上时出现的「恢复默认」。
    KeyReset(keymap::Action),
    /// 修改快捷键时第几个已有的键上的 ×。
    KeyRemove(usize),
    /// 修改快捷键时的「保存」。
    KeySave,
    /// 修改快捷键时的「取消」。
    KeyCancel,
    /// 数值的减号。
    Decrease(Setting),
    /// 数值的加号。
    Increase(Setting),
    /// 外观分段控件中的一段（自动、浅色、深色）。
    Theme(ThemeChoice),
    /// 顶部主题操作条：一键随机主题。
    ThemeMixShuffle,
    /// 顶部主题操作条：保存当前随机主题为本地主题。
    ThemeMixSave,
    /// 顶部主题操作条：还原到已选主题。
    ThemeMixReset,
    /// 「文件与同步」常用文件夹：点击行直接打开该目录。
    SyncFolderOpen(usize),
    /// 「文件与同步」常用文件夹：切换置顶状态。
    SyncFolderPin(usize),
    /// 「文件与同步」常用文件夹：从常用列表移除（不删文件）。
    SyncFolderRemove(usize),
    /// 「扩展 (Beta)」页：切换第 `usize` 个 L0 扩展的启停状态。
    ExtensionToggle(usize),
    /// 「打字音效」页：按轴体分类筛选（`0..SoundCategory::ALL.len()`）。
    SoundCategory(usize),
    /// 「打字音效」页：点击分段音量滑条直接将音量设为 `10..=100` 档位之一。
    SoundVolumeLevel(u8),
    /// 「打字音效」页：试听第 `usize` 张音效包卡片。
    SoundPreview(usize),
    /// 「打字音效」页：启用、安装下载或取消选择第 `usize` 张音效包卡片。
    SoundPrimary(usize),
    /// 「打字音效」页：移除第 `usize` 张卡片对应的本地音效包。
    SoundRemove(usize),
}

/// 计算设置浮层布局所需的界面状态。
#[derive(Debug, Clone, Copy)]
pub struct SettingsView<'a> {
    /// 当前页。
    pub page: SettingsPage,
    /// 分类栏顶部搜索框中的文字；不为空白时正文换成搜索结果。
    pub query: &'a str,
    /// 外观页是否展开「编辑器字体大小」行。
    pub custom_font_size: bool,
    /// 分类栏中「终端」一项的显示比例（0 到 1，开关终端模块时渐变，见
    /// [`SettingsPage::listed`]）。
    pub terminal: f32,
    /// 分类栏中「连接 Agent」一项的显示比例（0 到 1，开关实验性 Agent 模块时渐变，见
    /// [`SettingsPage::listed`]）。
    pub agent: f32,
    /// 分类栏中「扩展」一项的显示比例（0 到 1，开关实验性扩展模块时渐变，见
    /// [`SettingsPage::listed`]）。
    pub extensions: f32,
    pub modules: Modules,
    /// 正在输入的设置项。
    pub editing: Option<Setting>,
    /// 正文的滚动量（像素）。
    pub scroll: f32,
    /// 卡片相对窗口中央的偏移（逻辑像素），见 [`settings_card`]。
    pub offset: (f32, f32),
    /// 随机主题当前是否处于未保存的实时预览状态。
    pub theme_mixer_active: bool,
    /// 「文件与同步」页要展示的常用文件夹列表。
    pub sync_folders: &'a [SyncFolderItem],
}

/// Search page names, section names, labels and descriptions in display order.
pub fn search_sections(
    query: &str,
    custom_font_size: bool,
    modules: Modules,
) -> Vec<(SettingsPage, Section)> {
    let query = query.to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    let mut found = Vec::new();
    for page in SettingsPage::listed(modules) {
        let page_name = page.title().to_lowercase();
        let sections = if page == SettingsPage::Keys {
            vec![Section {
                title: None,
                items: vec![Setting::KeySearch],
            }]
        } else {
            page.sections(custom_font_size)
        };
        for mut section in sections {
            let group_name = section.title.unwrap_or_default().to_lowercase();
            section.items.retain(|setting| {
                words.iter().all(|word| {
                    page_name.contains(word) || group_name.contains(word) || setting.matches(word)
                })
            });
            if !section.items.is_empty() {
                found.push((page, section));
            }
        }
    }
    found
}

/// 设置浮层的整套几何。
///
/// 绘制、悬停和点击都从这里取位置，保证三者一致。
///
/// 卡片在整个窗口中居中（它覆盖侧栏和编辑区），大小固定，换页时不变化；窗口放不下时缩小到窗口以内。
/// 左侧是分类栏，右侧上方是标题和关闭按钮，下方是这一页的各组设置项，放不下时滚动。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SettingsLayout {
    /// 设置卡片。
    pub card: Rect,
    /// 左侧的分类栏。
    pub nav: Rect,
    /// 分类栏顶部的搜索框。
    pub search: Rect,
    /// 分类栏中的每一项及其位置。
    pub pages: Vec<(SettingsPage, Rect)>,
    pub nav_row_height: f32,
    /// 正在显示的页。
    pub page: SettingsPage,
    /// 是否在显示搜索结果（搜索框不为空白）：此时正文是 [`search_sections`] 的各组，分类栏中
    /// 不标出当前页。
    pub searching: bool,
    /// 右侧顶部：「设置 › 外观」和关闭按钮。
    pub header: Rect,
    /// 关闭按钮。
    pub close: Rect,
    /// 标题下方可以滚动的区域。
    pub body: Rect,
    /// 「快捷键」页顶部的固定控件。
    pub keys_header: KeysHeader,
    /// 每组的底色区域。
    pub groups: Vec<Rect>,
    /// 组上方的标题：标题所在行的位置和标题文字。
    pub headings: Vec<(Rect, String)>,
    /// 组内行与行之间的细线。
    pub separators: Vec<Rect>,
    /// 各设置行。
    pub rows: Vec<SettingRow>,
    /// 外观页「主题」顶栏操作按钮的布局。
    pub theme_bar: themes::ThemeBarLayout,
    /// 「文件与同步」页常用文件夹列表卡片的布局。
    pub sync_folders: SyncFoldersLayout,
    /// 内容的总高度（像素），用于计算最大滚动量。
    pub content_h: f32,
}

/// 一行设置：名称在左，控件靠右。
///
/// `row` 是整行，选中时的圆角底色铺满整行。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingRow {
    /// 这一行对应的设置项。
    pub setting: Setting,
    /// 整行的矩形。
    pub row: Rect,
    /// 控件的矩形。
    pub control: Rect,
}

/// 要测量的设置页文字，包括当前选中的下拉值。
pub(crate) enum SettingsMeasure<'a> {
    SmallText(&'a str),
    UiText(&'a str),
    Popup(Setting),
}

impl SettingsLayout {
    /// 计算设置浮层的几何。
    ///
    /// `window` 是窗口矩形，`view` 是当前的界面状态，`measure` 返回文字的宽度（逻辑像素）。
    pub fn compute(
        window: Rect,
        view: &SettingsView<'_>,
        measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
    ) -> Self {
        Self::compute_at(settings_card(window, view.offset), view, measure, None)
    }

    /// Lay out the native settings window without a card margin or a second close button.
    pub(crate) fn compute_window(
        window: Rect,
        chrome: f32,
        view: &SettingsView<'_>,
        measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
    ) -> Self {
        Self::compute_at(window, view, measure, Some(chrome))
    }

    fn compute_at(
        card: Rect,
        view: &SettingsView<'_>,
        measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
        chrome: Option<f32>,
    ) -> Self {
        let &SettingsView {
            page,
            query,
            custom_font_size,
            terminal,
            agent,
            extensions,
            modules,
            editing,
            scroll,
            offset: _,
            theme_mixer_active,
            sync_folders: sync_items,
        } = view;
        let searching = !query.trim().is_empty();

        let nav = Rect::new(card.x, card.y, SETTINGS_NAV_W.min(card.w * 0.38), card.h);
        let top = card.y + chrome.unwrap_or_default().min(card.h);
        // 搜索框与右侧标题行垂直居中对齐，各页列在其下。「终端」一项的高度按显示比例收放，
        // 下方各项随之滑动。
        let search = Rect::new(
            nav.x + 8.0,
            top + (SETTINGS_HEADER - SETTINGS_CONTROL_H) / 2.0,
            (nav.w - 16.0).max(0.0),
            SETTINGS_CONTROL_H,
        );
        let mut y = search.bottom() + 8.0;
        let nav_items = (SettingsPage::ALL.len() - 3) as f32 + terminal + agent + extensions;
        let nav_row_height =
            ((nav.bottom() - y - 6.0) / nav_items - 2.0).clamp(0.0, SETTINGS_NAV_ROW);
        let pages = SettingsPage::ALL
            .into_iter()
            .filter_map(|page| {
                let share = match page {
                    SettingsPage::Terminal => terminal,
                    SettingsPage::Agent => agent,
                    SettingsPage::Extensions => extensions,
                    _ => 1.0,
                };
                let h = nav_row_height * share;
                let row = Rect::new(nav.x + 8.0, y, (nav.w - 16.0).max(0.0), h);
                y += (nav_row_height + 2.0) * share;
                (h > 0.0).then_some((page, row))
            })
            .collect();

        let right = Rect::new(
            nav.right(),
            top,
            (card.w - nav.w).max(0.0),
            card.bottom() - top,
        );
        let header = Rect::new(right.x, right.y, right.w, SETTINGS_HEADER.min(right.h));
        let close = if chrome.is_some() {
            Rect::default()
        } else {
            Rect::new(
                header.right() - 12.0 - BUTTON,
                header.y + (header.h - BUTTON) / 2.0,
                BUTTON,
                BUTTON,
            )
        };
        let body = Rect::new(
            right.x,
            header.bottom(),
            right.w,
            (right.bottom() - header.bottom()).max(0.0),
        );
        let keys_header = if page == SettingsPage::Keys {
            let preset_title = keymap::current_keymap_title();
            let value_w = measure(SettingsMeasure::UiText(&preset_title));
            let label_w = measure(SettingsMeasure::UiText(t!("settings-keys-keymap")));
            KeysLayout::header(body, value_w, label_w)
        } else {
            KeysLayout::header(body, 0.0, 0.0)
        };

        let (x, group_w) = (
            body.x + SETTINGS_PAD,
            (body.w - SETTINGS_PAD * 2.0).max(0.0),
        );
        let mut y = body.y - super::drawn_scroll(scroll);
        let mut groups = Vec::new();
        let mut headings = Vec::new();
        let mut separators = Vec::new();
        let mut rows = Vec::new();
        let mut theme_bar = themes::ThemeBarLayout::default();
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut sync_folders = SyncFoldersLayout::default();

        let sections = if searching {
            search_sections(query, custom_font_size, modules)
        } else {
            page.sections(custom_font_size)
                .into_iter()
                .map(|section| (page, section))
                .collect()
        };
        for (i, (source, section)) in sections.into_iter().enumerate() {
            if i > 0 {
                y += SETTINGS_GROUP_GAP;
            }
            let heading = match (searching, section.title) {
                (true, Some(title)) => Some(format!("{} › {title}", source.title())),
                (true, None) => Some(source.title().to_owned()),
                (false, title) => title.map(str::to_owned),
            };
            if let Some(title) = heading {
                let line = Rect::new(
                    x + SETTINGS_INSET,
                    y,
                    (group_w - SETTINGS_INSET).max(0.0),
                    SETTINGS_TITLE,
                );
                headings.push((line, title));
                y += SETTINGS_TITLE;
            }
            let (theme_actions, items): (Vec<_>, Vec<_>) = section
                .items
                .into_iter()
                .partition(|setting| !searching && setting.is_theme_action());
            let has_theme_bar = !searching && items.contains(&Setting::Theme);
            #[cfg(not(target_arch = "wasm32"))]
            let has_sync_folders = !searching && items.contains(&Setting::SyncAddFolder);
            let (in_group, below): (Vec<Setting>, Vec<Setting>) = items
                .into_iter()
                .partition(|s| s.control() != SettingControl::Action);

            if has_theme_bar {
                theme_bar = themes::compute(
                    x,
                    &mut y,
                    group_w,
                    theme_mixer_active,
                    !cfg!(target_arch = "wasm32"),
                    &mut |text| measure(SettingsMeasure::SmallText(text)),
                );
            }
            #[cfg(not(target_arch = "wasm32"))]
            if has_sync_folders {
                sync_folders = sync::compute(x, &mut y, group_w, sync_items, &mut |text| {
                    measure(SettingsMeasure::SmallText(text))
                });
            }
            #[cfg(target_arch = "wasm32")]
            let _ = sync_items;

            let top = y;
            for (n, setting) in in_group.into_iter().enumerate() {
                if n > 0 {
                    let inner = group_w - SETTINGS_INSET * 2.0;
                    separators.push(Rect::new(x + SETTINGS_INSET, y, inner.max(0.0), 1.0));
                }
                let editing = editing == Some(setting);
                let mut row = Rect::new(x, y, group_w, SETTINGS_ROW);
                let mut control = control_rect(setting, row, editing, measure);
                row.h = row_height(setting, row, control, &mut |text| {
                    measure(SettingsMeasure::SmallText(text))
                });
                control.y += (row.h - SETTINGS_ROW) / 2.0;
                rows.push(SettingRow {
                    setting,
                    row,
                    control,
                });
                y += row.h;
            }
            if y > top {
                groups.push(Rect::new(x, top, group_w, y - top));
            }
            for setting in theme_actions {
                let button = match setting {
                    #[cfg(not(target_arch = "wasm32"))]
                    Setting::InstallTheme => theme_bar.install,
                    #[cfg(not(target_arch = "wasm32"))]
                    Setting::ThemesDirectory => theme_bar.open_dir,
                    _ => None,
                };
                if let Some(button) = button {
                    rows.push(SettingRow {
                        setting,
                        row: button,
                        control: button,
                    });
                }
            }

            // 组下方的文字按钮：左边与组对齐，悬停底色只覆盖按钮自身的大小。
            for setting in below {
                y += 8.0;
                let row = Rect::new(x, y, SETTINGS_LINK_W.min(group_w), SETTINGS_LINK_H);
                rows.push(SettingRow {
                    setting,
                    row,
                    control: row,
                });
                y += SETTINGS_LINK_H;
            }
        }

        SettingsLayout {
            card,
            nav,
            search,
            pages,
            nav_row_height,
            page,
            searching,
            header,
            close,
            body,
            keys_header,
            groups,
            headings,
            separators,
            rows,
            theme_bar,
            sync_folders,
            content_h: y + scroll - body.y + SETTINGS_BOTTOM,
        }
    }

    /// 返回 `setting` 所在的行；没有时返回 `None`。
    pub fn row(&self, setting: Setting) -> Option<&SettingRow> {
        self.rows.iter().find(|r| r.setting == setting)
    }

    /// 返回正文的最大滚动量（像素）。
    pub fn max_scroll(&self) -> f32 {
        (self.content_h - self.body.h).max(0.0)
    }

    /// 卡片顶部与标题行同高的一条，横跨两栏：其中没有部件的地方可以拖动卡片。
    pub fn title_strip(&self) -> Rect {
        Rect::new(self.card.x, self.card.y, self.card.w, self.header.h)
    }

    /// 返回 `(x, y)` 处可点击的部件；落在控件之外时返回 `None`。
    pub fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        if self.close.contains(x, y) {
            return Some(SettingsPart::Close);
        }
        if self.search.contains(x, y) {
            return Some(SettingsPart::SearchField);
        }

        if let Some(&(page, _)) = self.pages.iter().find(|(_, r)| r.contains(x, y)) {
            return Some(SettingsPart::Page(page));
        }

        if !self.body.contains(x, y) {
            return None;
        }

        let bar = &self.theme_bar;
        if bar.shuffle.contains(x, y) {
            return Some(SettingsPart::ThemeMixShuffle);
        }
        if bar.save.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::ThemeMixSave);
        }
        if bar.reset.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::ThemeMixReset);
        }
        for (i, row) in self.sync_folders.rows.iter().enumerate() {
            if row.pin.contains(x, y) {
                return Some(SettingsPart::SyncFolderPin(i));
            }
            if row.remove.contains(x, y) {
                return Some(SettingsPart::SyncFolderRemove(i));
            }
            if row.row.contains(x, y) {
                return Some(SettingsPart::SyncFolderOpen(i));
            }
        }

        let row = self.rows.iter().find(|r| r.row.contains(x, y))?;
        if self.searching && (!row.control.contains(x, y) || row.setting == Setting::KeySearch) {
            return Some(SettingsPart::Result(row.setting));
        }
        if !row.control.contains(x, y) {
            return None;
        }

        match row.setting.control() {
            SettingControl::Font if font_menu_button(row.control).contains(x, y) => {
                Some(SettingsPart::FontMenu(row.setting))
            }
            SettingControl::Font
            | SettingControl::Number
            | SettingControl::Text
            | SettingControl::Command => Some(SettingsPart::Field(row.setting)),
            SettingControl::Switch => Some(SettingsPart::Switch(row.setting)),
            SettingControl::Action | SettingControl::Choice | SettingControl::Button => {
                Some(SettingsPart::Action(row.setting))
            }
            SettingControl::Stepper => {
                let parts = StepperParts::new(row.control);
                if parts.minus.contains(x, y) {
                    Some(SettingsPart::Decrease(row.setting))
                } else if parts.plus.contains(x, y) {
                    Some(SettingsPart::Increase(row.setting))
                } else {
                    None
                }
            }
            SettingControl::Themes => (0..THEME_CHOICES.len())
                .find(|&i| theme_segment(row.control, i).contains(x, y))
                .map(|i| SettingsPart::Theme(THEME_CHOICES[i].0)),
            SettingControl::CopyValue => Some(SettingsPart::Copy(row.setting)),
            SettingControl::Link => Some(SettingsPart::Link(row.setting)),
            SettingControl::Search => None,
        }
    }
}

/// 返回宽 `width` 的组里一行的高度。
///
/// 有说明的行按说明折成的行数加高（见 [`description_lines`]）。
///
/// `measure` 量说明文字的宽度。
fn row_height(
    setting: Setting,
    row: Rect,
    control: Rect,
    measure: &mut dyn FnMut(&str) -> f32,
) -> f32 {
    match setting.description() {
        Some(text) => {
            let room = description_room(row, control);
            let lines = description_lines(setting, text, room, measure).len();
            SETTINGS_ROW_TALL + lines.saturating_sub(1) as f32 * SETTINGS_DESC_LINE
        }
        None => SETTINGS_ROW,
    }
}

/// 返回一行中说明文字可用的宽度（逻辑像素）：从名称的左缘到控件左侧，留出 16 的间隔。
pub fn description_room(row: Rect, control: Rect) -> f32 {
    (control.x - row.x - SETTINGS_INSET - 16.0).max(0.0)
}

/// 把 `setting` 的说明 `text` 按宽度 `room` 折成多行，最多 [`SETTINGS_DESC_LINES`] 行；
/// 放不下时最后一行是剩下的全部文字，由绘制时在末尾截短。
///
/// 「软件更新」一行下方是单行的更新状态，不折行。
pub fn description_lines<'a>(
    setting: Setting,
    text: &'a str,
    room: f32,
    measure: &mut dyn FnMut(&str) -> f32,
) -> Vec<&'a str> {
    if setting == Setting::Updates {
        return vec![text];
    }
    let mut lines = crate::layout::wrap_text(text, room, measure);
    if lines.len() > SETTINGS_DESC_LINES {
        // 各行都是 `text` 的子串：最后一行从它在 `text` 中的位置一直取到末尾。
        let start = lines[SETTINGS_DESC_LINES - 1].as_ptr() as usize - text.as_ptr() as usize;
        lines.truncate(SETTINGS_DESC_LINES - 1);
        lines.push(&text[start..]);
    }
    lines
}
