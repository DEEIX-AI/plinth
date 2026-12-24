//! 设置页分类、各页分组与设置搜索匹配逻辑。

use super::*;
use plinth_i18n::t;

/// 设置的一个分类，对应左侧分类栏中的一项和右侧的一页。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    General,
    Appearance,
    Interface,
    Editor,
    /// Markdown 语法、换行、代码块与数学图表设置。
    Markdown,
    Files,
    /// 图像与附件：目录、命名规则与网络图片加载策略。
    Images,
    /// 工作区管理、文件树、侧栏大纲与同步。
    Workspaces,
    /// 导入与导出：导入默认策略、导出默认规则与外部工具。
    ImportExport,
    /// 扩展与插件（Beta）：管理本地 L0/L1 扩展包与目录。
    Extensions,
    /// 终端：默认 shell、面板位置、字体、字号和终端行为。
    Terminal,
    /// 快捷键：只列出键位，不含设置项，整页由 [`KeysLayout`] 单独布局。
    Keys,
    /// 关于：版本号、更新日志与产品资源链接。
    About,
}

/// 各可选模块是否开启：决定分类栏列出哪些页。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modules {
    pub terminal: bool,
    pub theme_tools: bool,
    pub(crate) theme_colorways: [Option<themes::ColorwayStrip>; 2],
    pub theme_rhythms: bool,
    pub theme_groups: [Option<bool>; 8],
    pub editable_theme: bool,
    pub sidebar_vibrancy: bool,
    pub icon_packs: bool,
    pub extensions: bool,
    pub updates: bool,
    pub update_channels: bool,
}

/// 一页中的一组设置项，共用一块底色，可以带标题。
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// 组标题；为 `None` 时不显示标题。
    pub title: Option<&'static str>,
    /// 组内的设置项，从上到下排列。
    pub items: Vec<Setting>,
    /// 仅此分组处于 Beta 阶段。整页标记由 [`SettingsPage::is_beta`] 决定。
    pub beta: bool,
}

fn group(title: impl Into<Option<&'static str>>, items: Vec<Setting>) -> Section {
    Section {
        title: title.into(),
        items,
        beta: false,
    }
}

fn beta_group(title: &'static str, items: Vec<Setting>) -> Section {
    Section {
        beta: true,
        ..group(title, items)
    }
}

impl SettingsPage {
    /// 全部分类，顺序与分类栏从上到下的顺序一致。
    pub const ALL: [SettingsPage; 13] = [
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::Interface,
        SettingsPage::Editor,
        SettingsPage::Markdown,
        SettingsPage::Files,
        SettingsPage::Workspaces,
        SettingsPage::Images,
        SettingsPage::ImportExport,
        SettingsPage::Keys,
        SettingsPage::Extensions,
        SettingsPage::Terminal,
        SettingsPage::About,
    ];

    /// 返回该分页是否显示 Beta 徽标。
    pub fn is_beta(self) -> bool {
        matches!(self, Self::Workspaces | Self::Extensions | Self::Terminal)
            || (self == Self::ImportExport && !cfg!(feature = "experimental-modules"))
    }

    /// 返回该设置页在当前构建配置下是否对外展示。
    ///
    /// `v0.1.0` 默认构建暂不考虑扩展模块，隐藏对应设置页；
    /// 桌面端开启 `resource-extensions` 后可单独展示该页面。
    pub fn available_in_build(self) -> bool {
        crate::extensions::AVAILABLE || !matches!(self, SettingsPage::Extensions)
    }

    /// 返回分类栏列出的分类，顺序同 [`Self::ALL`]；「终端」按开关动态显隐。
    pub fn listed(modules: Modules) -> impl Iterator<Item = SettingsPage> {
        Self::ALL.into_iter().filter(move |&page| match page {
            SettingsPage::Terminal => modules.terminal,
            page => page.available_in_build(),
        })
    }

    /// 返回分类的标题。
    pub fn title(self) -> &'static str {
        match self {
            SettingsPage::Appearance => t!("settings-page-appearance"),
            SettingsPage::Interface => t!("settings-page-interface"),
            SettingsPage::Editor => t!("settings-page-editor"),
            SettingsPage::Markdown => t!("settings-page-markdown"),
            SettingsPage::Extensions => t!("settings-page-extensions"),
            SettingsPage::Terminal => t!("settings-page-terminal"),
            SettingsPage::Keys => t!("settings-page-keys"),
            SettingsPage::General => t!("settings-page-general"),
            SettingsPage::Files => t!("settings-page-files"),
            SettingsPage::Images => t!("settings-page-images"),
            SettingsPage::Workspaces => t!("settings-page-workspaces"),
            SettingsPage::ImportExport if !cfg!(feature = "experimental-modules") => {
                t!("settings-page-export")
            }
            SettingsPage::ImportExport => t!("settings-page-import-export"),
            SettingsPage::About => t!("settings-page-about"),
        }
    }

    /// 返回这一页的各组设置项，组内的项从上到下排列。
    pub fn sections(self) -> Vec<Section> {
        self.sections_for_platform(cfg!(target_os = "macos"))
    }

    /// 控件、搜索结果与键盘导航共用实际可见分组。
    pub fn visible_sections(self, modules: Modules) -> Vec<Section> {
        let mut sections = self.sections();
        if matches!(self, Self::General | Self::Extensions) {
            for section in &mut sections {
                section.items.retain(|setting| match setting {
                    Setting::CheckUpdates => modules.updates,
                    Setting::UpdateChannel => modules.updates && modules.update_channels,
                    Setting::ExtensionsDirectory | Setting::ExtensionsReload => modules.extensions,
                    _ => true,
                });
            }
        }
        if matches!(self, Self::Appearance | Self::Interface) {
            for section in &mut sections {
                if modules.icon_packs || (modules.extensions && cfg!(not(target_arch = "wasm32"))) {
                    if let Some(setting) =
                        section.items.iter_mut().find(|s| **s == Setting::FileIcons)
                    {
                        *setting = Setting::FileIconThemes;
                    } else if cfg!(not(target_arch = "wasm32"))
                        && section.items.contains(&Setting::IconStyle)
                    {
                        section.items.push(Setting::FileIconThemes);
                    }
                }
                section.items.retain(|setting| match setting {
                    Setting::ThemeStudio => modules.theme_tools,
                    Setting::HeadingFont => false,
                    Setting::ThemePalette { dark } => {
                        modules.theme_colorways[*dark as usize].is_some()
                    }
                    Setting::ThemeOption(plinth_theme::ThemeOption::Rhythm) => {
                        modules.theme_rhythms
                    }
                    Setting::SidebarTransparency => modules.sidebar_vibrancy,
                    _ => true,
                });
            }
        }
        sections.retain(|section| !section.items.is_empty());
        sections
    }

    pub(crate) fn sections_for_platform(self, macos: bool) -> Vec<Section> {
        match self {
            SettingsPage::General => {
                let mut app_items = vec![
                    Setting::Language,
                    Setting::ExternalFileOpen,
                    Setting::RestoreWindow,
                ];
                if macos {
                    app_items.push(Setting::QuitOnLastWindowClose);
                }
                let mut sections = vec![
                    group(t!("settings-section-application"), app_items),
                    group(
                        t!("settings-section-updates"),
                        vec![
                            Setting::CheckUpdates,
                            Setting::UpdateChannel,
                            Setting::Updates,
                            Setting::NetworkProxy,
                        ],
                    ),
                ];

                #[cfg(not(target_arch = "wasm32"))]
                {
                    let mut os = Vec::new();
                    if macos {
                        os.extend([Setting::DefaultMarkdownApp, Setting::QuickLook]);
                    }
                    os.push(Setting::ShellCommand);
                    if macos {
                        os.push(Setting::FinderService);
                    }
                    sections.push(group(t!("settings-section-os"), os));
                }

                sections.push(group(None, vec![Setting::AdvancedSettings]));
                sections
            }
            SettingsPage::Appearance => {
                #[cfg_attr(
                    target_arch = "wasm32",
                    allow(unused_mut, reason = "mutated on desktop targets, unchanged on wasm32")
                )]
                let mut theme = vec![
                    Setting::Theme,
                    Setting::LightTheme,
                    Setting::ThemePalette { dark: false },
                    Setting::DarkTheme,
                    Setting::ThemePalette { dark: true },
                    Setting::ThemeOption(plinth_theme::ThemeOption::Rhythm),
                    Setting::ThemeStudio,
                ];
                #[cfg(not(target_arch = "wasm32"))]
                if macos {
                    theme.extend([Setting::SidebarVibrancy, Setting::SidebarTransparency]);
                }
                #[cfg_attr(
                    target_arch = "wasm32",
                    allow(unused_mut, reason = "mutated on desktop targets, unchanged on wasm32")
                )]
                let mut icons = vec![Setting::IconStyle];
                #[cfg(not(target_arch = "wasm32"))]
                if macos {
                    icons.push(Setting::FileIcons);
                }
                vec![
                    group(t!("settings-section-theme"), theme),
                    group(t!("settings-section-icons"), icons),
                    group(
                        t!("settings-ui-font"),
                        vec![
                            Setting::QuickFont(QuickFont::UiLatin),
                            Setting::QuickFont(QuickFont::UiCjk),
                        ],
                    ),
                    group(
                        t!("settings-body-font"),
                        vec![
                            Setting::QuickFont(QuickFont::BodyLatin),
                            Setting::QuickFont(QuickFont::BodyCjk),
                        ],
                    ),
                    group(
                        t!("settings-code-font"),
                        vec![
                            Setting::QuickFont(QuickFont::CodeLatin),
                            Setting::QuickFont(QuickFont::CodeCjk),
                        ],
                    ),
                    group(
                        t!("settings-section-typography"),
                        vec![
                            Setting::MarkdownFontSize,
                            Setting::LineHeight,
                            Setting::ParagraphSpacing,
                            Setting::FirstLineIndent,
                            Setting::LetterSpacing,
                            Setting::ContentWidth,
                            Setting::TextDirection,
                            Setting::MarkdownLineNumbers,
                        ],
                    ),
                    #[cfg(not(target_arch = "wasm32"))]
                    beta_group(
                        t!("settings-section-theme-files"),
                        vec![Setting::InstallTheme, Setting::ThemesDirectory],
                    ),
                ]
            }
            SettingsPage::Interface => {
                #[cfg_attr(
                    target_arch = "wasm32",
                    allow(unused_mut, reason = "mutated on desktop targets, unchanged on wasm32")
                )]
                let mut window = vec![
                    Setting::LayoutPreset,
                    Setting::UiZoom,
                    Setting::EditorSurface,
                    Setting::SidebarSurface,
                ];
                #[cfg(not(target_arch = "wasm32"))]
                if !macos {
                    window.push(Setting::AppMenuButton);
                }
                vec![
                    group(t!("settings-section-interface"), window),
                    group(
                        t!("settings-section-tabs"),
                        vec![
                            Setting::TabBarMode,
                            Setting::TabStyle,
                            Setting::StatusBarSettings,
                            Setting::MotionSettings,
                        ],
                    ),
                ]
            }
            SettingsPage::Editor => vec![
                group(
                    t!("settings-section-writing-interaction"),
                    vec![
                        Setting::MarkdownHideSyntax,
                        Setting::SelectionToolbar,
                        Setting::MarkdownLinkClick,
                    ],
                ),
                group(
                    t!("settings-section-clipboard"),
                    vec![
                        Setting::MarkdownCopyAsMarkdown,
                        Setting::MarkdownPasteHtmlAsMarkdown,
                        Setting::MarkdownDropFileAction,
                    ],
                ),
                group(
                    t!("settings-section-input-assistance"),
                    vec![Setting::MarkdownAutoPair, Setting::MarkdownTabEscape],
                ),
                group(
                    t!("settings-section-smart-punctuation"),
                    vec![
                        Setting::MarkdownSmartQuotes,
                        Setting::MarkdownSmartDashes,
                        Setting::MarkdownTextReplacements,
                    ],
                ),
                group(
                    t!("settings-section-cjk-typography"),
                    vec![
                        Setting::AutoSpaceCjk,
                        Setting::AutoPairCjk,
                        Setting::CornerQuotes,
                        Setting::CjkShortcuts,
                    ],
                ),
                group(
                    t!("settings-section-focus-flow"),
                    vec![
                        Setting::MarkdownFocus,
                        Setting::MarkdownTypewriter,
                        Setting::MarkdownTypewriterSyncFocus,
                    ],
                ),
                group(
                    t!("settings-section-spell-check"),
                    vec![
                        Setting::SpellCheck,
                        Setting::SpellAutoCorrect,
                        Setting::SpellCheckDictionary,
                    ],
                ),
                group(
                    t!("settings-section-source-diff"),
                    vec![
                        Setting::EditorSize,
                        Setting::TabWidth,
                        Setting::LineNumbers,
                        Setting::WordWrap,
                        Setting::DiffInline,
                        Setting::MarkdownShortcuts,
                    ],
                ),
            ],
            SettingsPage::Markdown => vec![
                group(
                    t!("settings-section-markdown-syntax"),
                    vec![
                        Setting::MarkdownStrictMode,
                        Setting::MarkdownPreserveLineBreaks,
                        Setting::MarkdownBulletMarker,
                        Setting::MarkdownTaskStrikethrough,
                        Setting::NewDocDefaultH1,
                        Setting::HeadingShortcutsTypora,
                    ],
                ),
                group(
                    t!("settings-section-markdown-front-matter"),
                    vec![
                        Setting::MarkdownFrontMatterView,
                        Setting::MarkdownHideEmptyFrontMatter,
                    ],
                ),
                group(
                    t!("settings-section-markdown-extensions"),
                    vec![
                        Setting::MarkdownExtHighlight,
                        Setting::MarkdownExtSuperSub,
                        Setting::MarkdownExtComments,
                        Setting::MarkdownExtEmoji,
                    ],
                ),
                group(
                    t!("settings-section-markdown-structure"),
                    vec![
                        Setting::MarkdownExtWikiLinks,
                        Setting::MarkdownExtAutolink,
                        Setting::MarkdownExtFootnotes,
                        Setting::MarkdownExtCallouts,
                        Setting::MarkdownExtToc,
                    ],
                ),
                group(
                    t!("settings-section-markdown-code-table"),
                    vec![
                        Setting::MarkdownCodeLineNumbers,
                        Setting::MarkdownCodeWordWrap,
                        Setting::MarkdownTableHorizontalScroll,
                    ],
                ),
                group(
                    t!("settings-section-markdown-math"),
                    vec![
                        Setting::MarkdownMathEnabled,
                        Setting::MarkdownMathSingleDollar,
                        Setting::MarkdownMathLatexDelimiters,
                        Setting::MarkdownMathAlign,
                    ],
                ),
                group(
                    t!("settings-section-markdown-diagrams"),
                    vec![
                        Setting::MarkdownMermaidEnabled,
                        Setting::MarkdownDiagramCollapseTall,
                        Setting::CollapseTallBlocks,
                    ],
                ),
            ],
            SettingsPage::Files => vec![
                beta_group(
                    t!("settings-section-save-restore"),
                    vec![
                        Setting::AutoSave,
                        Setting::SaveOnSwitch,
                        Setting::FileSwitch(FileSwitch::HotExit),
                        #[cfg(not(target_arch = "wasm32"))]
                        Setting::DiscardedDraftsFolder,
                        #[cfg(not(target_arch = "wasm32"))]
                        Setting::FileRecoveryFolder,
                        #[cfg(not(target_arch = "wasm32"))]
                        Setting::SyncRecoveryFolder,
                        #[cfg(not(target_arch = "wasm32"))]
                        Setting::CleanRecoveryCopies,
                    ],
                ),
                beta_group(
                    t!("settings-section-new-files"),
                    vec![
                        Setting::DefaultFileName,
                        Setting::DefaultFileExtension,
                        Setting::DefaultLineEnding,
                        Setting::FileSwitch(FileSwitch::InsertFinalNewline),
                        Setting::FileSwitch(FileSwitch::TrimTrailingWhitespace),
                    ],
                ),
                beta_group(
                    t!("settings-section-workspace-startup"),
                    vec![
                        Setting::StartupBehavior,
                        Setting::DefaultFileLocation,
                        Setting::OpenFolder,
                        Setting::DropFolder,
                        Setting::FileSwitch(FileSwitch::RememberRecentFiles),
                        Setting::ClearRecentFiles,
                    ],
                ),
                group(
                    t!("settings-section-workspace-safety"),
                    vec![
                        Setting::FileSwitch(FileSwitch::ConfirmClose),
                        Setting::ConfirmDelete,
                        Setting::FileSwitch(FileSwitch::ConfirmDragAndDrop),
                        Setting::TrashDestination,
                        Setting::AutoUpdateLinksOnRename,
                    ],
                ),
            ],
            SettingsPage::Images => vec![
                group(
                    t!("settings-section-image-insert"),
                    vec![
                        Setting::ImageLocation,
                        Setting::ImageInsertAction,
                        Setting::ImageAskName,
                        Setting::ImageDetails,
                    ],
                ),
                group(
                    t!("settings-section-remote-images"),
                    vec![Setting::RemoteImages, Setting::ImageLocalizeRemote],
                ),
            ],
            SettingsPage::Workspaces => {
                let mut folder_items = Vec::new();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    folder_items.push(Setting::WorkspaceNewManaged);
                    folder_items.push(Setting::SyncAddFolder);
                    if macos || cfg!(windows) {
                        folder_items.push(Setting::SyncAddICloudFolder);
                    }
                }
                folder_items.push(Setting::WorkspaceConfig);
                #[cfg_attr(
                    not(all(not(target_arch = "wasm32"), feature = "experimental-modules")),
                    allow(unused_mut, reason = "mutated when experimental-modules is enabled")
                )]
                let mut sections = vec![
                    group(t!("settings-section-sync-folders"), folder_items),
                    group(
                        t!("settings-section-tree-filters"),
                        vec![
                            Setting::FilesVisibility,
                            Setting::ShowHiddenFiles,
                            Setting::FilesExclude,
                            Setting::FileTreeSortOrder,
                        ],
                    ),
                    group(
                        t!("settings-section-tree-outline"),
                        vec![
                            Setting::CompactFolders,
                            Setting::HideMarkdownExt,
                            Setting::SidebarDensity,
                            Setting::TreeMenuStyle,
                            Setting::Outline,
                        ],
                    ),
                    group(
                        t!("settings-section-sync-policy"),
                        vec![Setting::SyncConflictPolicy, Setting::SyncStatusOverview],
                    ),
                ];
                #[cfg(all(not(target_arch = "wasm32"), feature = "experimental-modules"))]
                sections.push(group(
                    t!("settings-section-sync-status"),
                    vec![
                        Setting::SyncNow,
                        Setting::SyncProfilesFile,
                        Setting::SyncProfileForm,
                    ],
                ));
                sections
            }
            SettingsPage::ImportExport => {
                // 实验构建中导入、导出共用一页，只给导出部分标记。
                let export_group = if self.is_beta() { group } else { beta_group };
                #[cfg_attr(
                    not(all(not(target_arch = "wasm32"), feature = "experimental-modules")),
                    allow(unused_mut, reason = "mutated when experimental-modules is enabled")
                )]
                let mut sections = vec![
                    #[cfg(feature = "experimental-modules")]
                    group(
                        t!("settings-section-import-defaults"),
                        vec![Setting::ImportLocalizeImages, Setting::ImportOpenAfter],
                    ),
                    export_group(t!("settings-section-export-defaults"), {
                        let mut items = vec![Setting::ExportPreset, Setting::ExportAfterAction];
                        #[cfg(all(not(target_arch = "wasm32"), feature = "experimental-modules"))]
                        items.push(Setting::ExportPresetsFile);
                        items.push(Setting::ExportPresetsManager);
                        items
                    }),
                    export_group(
                        t!("settings-section-export-pdf-image"),
                        vec![
                            Setting::ExportPdfPageSize,
                            Setting::ExportPdfOutline,
                            Setting::ExportPdfHeaderFooter,
                            Setting::ExportImageScale,
                        ],
                    ),
                    export_group(
                        t!("settings-section-export-html-md"),
                        vec![
                            Setting::ExportHtmlInlineAssets,
                            Setting::ExportMarkdownFrontMatter,
                            Setting::ExportMarkdownWikilinks,
                        ],
                    ),
                ];
                #[cfg(all(not(target_arch = "wasm32"), feature = "experimental-modules"))]
                sections.push(export_group(
                    t!("settings-section-external-tools"),
                    vec![Setting::ExportPandocPath],
                ));
                sections
            }
            SettingsPage::Extensions => vec![group(
                t!("plugin-manager"),
                vec![
                    Setting::ExperimentalExtensions,
                    Setting::ExtensionsDirectory,
                    Setting::ExtensionsReload,
                ],
            )],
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
            SettingsPage::About => vec![group(
                None,
                vec![
                    Setting::Version,
                    Setting::ReleaseNotes,
                    Setting::Website,
                    Setting::Documentation,
                ],
            )],
        }
    }

    /// 返回这一页的第一项；切换到这一页时选中第一项。
    pub fn first(self) -> Setting {
        match self {
            SettingsPage::Keys => Setting::KeySearch,
            page => page.sections()[0].items[0],
        }
    }
}

/// 返回下钻二级设置页的分组布局；非二级入口时返回空列表。
pub(crate) fn subpage_sections(entry: Setting) -> Vec<Section> {
    match entry {
        Setting::StatusBarSettings => vec![group(
            t!("settings-section-status-bar"),
            vec![
                Setting::StatusBarMode,
                Setting::WordCountUnit,
                Setting::StatusBarReadTime,
                Setting::StatusBarAutoFade,
            ],
        )],
        Setting::MotionSettings => vec![group(
            t!("settings-section-motion"),
            std::iter::once(Setting::UiAnimations)
                .chain(plinth_config::Motion::ALL.map(Setting::Motion))
                .collect(),
        )],
        Setting::AdvancedSettings => vec![group(
            t!("settings-section-advanced"),
            vec![
                #[cfg(not(target_arch = "wasm32"))]
                Setting::TerminalModule,
                #[cfg(not(target_arch = "wasm32"))]
                Setting::DeveloperMode,
                #[cfg(not(target_arch = "wasm32"))]
                Setting::MarkdownLayoutGuides,
                Setting::ResetWarnings,
                Setting::CopyDiagnostics,
                #[cfg(not(target_arch = "wasm32"))]
                Setting::OpenLogsDirectory,
            ],
        )],
        Setting::ImageLocation => {
            let mut items: Vec<_> = plinth_editor::paste::ImageLocation::ALL
                .into_iter()
                .map(Setting::ImageBase)
                .collect();
            items.extend([Setting::ImageFolder, Setting::ImageBrowse]);
            vec![
                group(None, items),
                group(
                    None,
                    vec![
                        Setting::ImageSavePreview,
                        Setting::ImageScope,
                        Setting::ImageWorkspaceOverride,
                    ],
                ),
            ]
        }
        Setting::ImageDetails => vec![
            group(None, vec![Setting::ImageName]),
            group(
                t!("settings-image-insertion"),
                vec![Setting::ImageSyntax, Setting::ImageAlt],
            ),
            group(
                t!("settings-image-links"),
                vec![Setting::ImageRelativePath, Setting::ImageEscapeUrl],
            ),
            group(None, vec![Setting::ImageLinkPreview]),
        ],
        Setting::ExportPresetsManager => vec![
            group(
                t!("settings-section-export-subpage-preset"),
                vec![
                    Setting::ExportSubpagePreset,
                    Setting::ExportSubpageName,
                    Setting::ExportSubpageApply,
                    Setting::ExportSubpageDuplicate,
                    Setting::ExportSubpageDelete,
                ],
            ),
            group(
                t!("settings-section-export-pdf-image"),
                vec![
                    Setting::ExportSubpagePdfPageSize,
                    Setting::ExportSubpagePdfOutline,
                    Setting::ExportSubpagePdfHeaderFooter,
                    Setting::ExportSubpageImageScale,
                ],
            ),
            group(
                t!("settings-section-export-html-md"),
                vec![
                    Setting::ExportSubpageHtmlInlineAssets,
                    Setting::ExportSubpageMarkdownFrontMatter,
                    Setting::ExportSubpageMarkdownWikilinks,
                ],
            ),
        ],
        Setting::SyncProfileForm => vec![
            group(
                t!("settings-section-sync-form-channel"),
                vec![
                    Setting::SyncFormWorkspace,
                    Setting::SyncFormEnabled,
                    Setting::SyncFormChannel,
                ],
            ),
            group(
                t!("settings-section-sync-form-endpoint"),
                vec![
                    Setting::SyncFormRemoteUrl,
                    Setting::SyncFormBucketOrRepo,
                    Setting::SyncFormPrefixOrBranch,
                    Setting::SyncFormRegion,
                    Setting::SyncFormE2ee,
                    Setting::SyncFormSave,
                    Setting::SyncFormRemove,
                ],
            ),
        ],
        _ => Vec::new(),
    }
}

/// 以命中位置排序，同一优先级保留页面内原顺序。键盘和绘制共用这份结果。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum MatchRank {
    Exact,
    Label,
    Category,
    Description,
}

fn match_rank(
    setting: Setting,
    query: &str,
    words: &[&str],
    page: &str,
    group: &str,
    extensions_enabled: bool,
) -> Option<MatchRank> {
    let label = setting.label().to_lowercase();
    if label == query {
        return Some(MatchRank::Exact);
    }
    let aliases = setting.search_aliases();
    let mut rank = MatchRank::Label;
    for &word in words {
        if label.contains(word) || aliases.iter().any(|alias| alias.contains(word)) {
            continue;
        }
        if group.contains(word) || page.contains(word) {
            rank = rank.max(MatchRank::Category);
        } else if setting
            .description(extensions_enabled)
            .is_some_and(|s| s.to_lowercase().contains(word))
            || (matches!(setting, Setting::ThemePalette { .. })
                && t!("settings-palette").to_lowercase().contains(word))
        {
            rank = MatchRank::Description;
        } else {
            return None;
        }
    }
    Some(rank)
}

/// 将相邻的同组命中合并，保留每一组的来源标题。
pub fn search_sections(query: &str, modules: Modules) -> Vec<(SettingsPage, Section)> {
    let query = query.trim().to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    let mut found = Vec::new();
    for page in SettingsPage::listed(modules) {
        // 保留原「外观」搜索入口，方便沿用旧分类名查找移到两页的设置。
        let mut page_name = page.title().to_lowercase();
        if matches!(page, SettingsPage::Appearance | SettingsPage::Interface) {
            page_name.push(' ');
            page_name.push_str(&t!("settings-appearance-alias").to_lowercase());
        }
        if page == SettingsPage::Extensions {
            page_name.push(' ');
            page_name.push_str(&t!("settings-extensions-alias").to_lowercase());
        }
        let mut sections = if page == SettingsPage::Keys {
            vec![group(None, vec![Setting::KeySearch])]
        } else {
            page.visible_sections(modules)
        };
        if page == SettingsPage::General {
            for section in subpage_sections(Setting::AdvancedSettings) {
                sections.push(section);
            }
        }
        if page == SettingsPage::Interface {
            for entry in [Setting::StatusBarSettings, Setting::MotionSettings] {
                for section in subpage_sections(entry) {
                    sections.push(section);
                }
            }
        }
        if page == SettingsPage::Images {
            for entry in [Setting::ImageLocation, Setting::ImageDetails] {
                let items = subpage_sections(entry)
                    .into_iter()
                    .flat_map(|s| s.items)
                    .filter(|s| {
                        !matches!(s, Setting::ImageWorkspaceOverride | Setting::ImageScope)
                            && !(cfg!(target_arch = "wasm32") && *s == Setting::ImageBrowse)
                    })
                    .collect();
                sections.push(group(entry.label(), items));
            }
        }
        let mut inherited_title: Option<&'static str> = None;
        for section in sections {
            if section.title.is_some() {
                inherited_title = section.title;
            }
            let effective_title = section.title.or(inherited_title);
            let group_name = effective_title.unwrap_or_default().to_lowercase();
            for setting in section.items {
                if let Some(rank) = match_rank(
                    setting,
                    &query,
                    &words,
                    &page_name,
                    &group_name,
                    modules.extensions,
                ) {
                    found.push((rank, page, effective_title, section.beta, setting));
                }
            }
        }
    }
    found.sort_by_key(|hit| hit.0);
    let mut sections: Vec<(SettingsPage, Section)> = Vec::new();
    for (_, page, title, beta, setting) in found {
        if let Some((last_page, last)) = sections.last_mut()
            && *last_page == page
            && last.title == title
            && last.beta == beta
        {
            last.items.push(setting);
        } else {
            sections.push((
                page,
                Section {
                    title,
                    beta,
                    items: vec![setting],
                },
            ));
        }
    }
    sections
}

#[cfg(all(test, not(feature = "experimental-modules")))]
mod tests {
    use super::*;

    #[test]
    fn sync_profile_form_is_hidden_in_default_builds() {
        for macos in [true, false] {
            let sections = SettingsPage::Workspaces.sections_for_platform(macos);
            assert!(
                !sections
                    .iter()
                    .flat_map(|s| &s.items)
                    .any(|&s| s == Setting::SyncProfileForm),
                "SyncProfileForm must be hidden in default builds"
            );
            assert!(
                sections
                    .iter()
                    .all(|s| s.title != Some(t!("settings-section-sync-status"))),
                "Remote Sync section must not appear when empty in default builds"
            );
        }
        assert_eq!(Setting::SyncProfileForm.page(), None);
        assert_eq!(Setting::SyncFormEnabled.page(), None);
    }

    #[test]
    fn file_icons_setting_is_only_shown_on_macos() {
        let macos_items: Vec<Setting> = SettingsPage::Appearance
            .sections_for_platform(true)
            .into_iter()
            .flat_map(|s| s.items)
            .collect();
        let other_items: Vec<Setting> = SettingsPage::Appearance
            .sections_for_platform(false)
            .into_iter()
            .flat_map(|s| s.items)
            .collect();
        assert_eq!(
            macos_items.contains(&Setting::FileIcons),
            cfg!(not(target_arch = "wasm32"))
        );
        assert!(!other_items.contains(&Setting::FileIcons));
    }

    #[test]
    fn update_channel_setting_is_hidden_in_single_channel_builds() {
        let mut modules = Modules {
            terminal: false,
            theme_tools: false,
            theme_colorways: [None, None],
            theme_rhythms: false,
            theme_groups: [None; 8],
            editable_theme: false,
            sidebar_vibrancy: false,
            icon_packs: false,
            extensions: false,
            updates: true,
            update_channels: false,
        };
        let hidden: Vec<Setting> = SettingsPage::General
            .visible_sections(modules)
            .into_iter()
            .flat_map(|s| s.items)
            .collect();
        assert!(!hidden.contains(&Setting::UpdateChannel));
        assert!(!Setting::all(modules).contains(&Setting::UpdateChannel));

        modules.update_channels = true;
        let shown: Vec<Setting> = SettingsPage::General
            .visible_sections(modules)
            .into_iter()
            .flat_map(|s| s.items)
            .collect();
        assert!(shown.contains(&Setting::UpdateChannel));
        assert!(Setting::all(modules).contains(&Setting::UpdateChannel));
    }
}
