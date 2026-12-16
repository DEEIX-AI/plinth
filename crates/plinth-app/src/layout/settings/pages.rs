//! 设置页分类、各页分组与设置搜索匹配逻辑。

use super::*;
use plinth_i18n::t;

/// 设置的一个分类，对应左侧分类栏中的一项和右侧的一页。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    General,
    Appearance,
    Editor,
    /// Markdown 语法、换行、代码块与数学图表设置。
    Markdown,
    Workspace,
    /// 图像与附件：目录、命名规则与网络图片加载策略。
    Images,
    /// 工作区管理：托管与本地挂载工作区列表、远端同步通道与冲突处理策略。
    Workspaces,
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
    /// 关于：版本号、更新日志与产品资源链接。
    About,
}

/// 各可选模块是否开启：决定分类栏列出哪些页。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modules {
    pub terminal: bool,
    pub theme_colorways: bool,
    pub theme_rhythms: bool,
}

/// 嵌在设置卡片顶部的交互式动画/实时模拟演示类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingDemo {
    /// 行内符号自动配对演示。
    AutoPair,
    /// 按 `Tab` 跳出行内格式演示。
    TabEscape,
    /// 状态栏角标与日期格式实时模拟预览。
    StatusBar,
}

impl SettingDemo {
    /// 返回该交互演示横幅在设置卡片中的逻辑高度。
    pub fn height(self) -> f32 {
        match self {
            SettingDemo::AutoPair | SettingDemo::TabEscape => SETTINGS_DEMO_H,
            SettingDemo::StatusBar => 118.0,
        }
    }
}

/// 单次交互演示循环的总时长（毫秒）。
pub const DEMO_CYCLE_MS: u64 = 3800;
/// 循环开头的淡入窗口时长（毫秒）。
pub const DEMO_FADE_IN_MS: u64 = 180;
/// 循环末尾开始淡出的时间点（毫秒）。
pub const DEMO_FADE_OUT_START_MS: u64 = 3350;

const DEMO_ACTIVE_WINDOWS_MS: [(u64, u64); 11] = [
    (0, DEMO_FADE_IN_MS),
    (350, 530),
    (650, 900),
    (850, 1030),
    (1120, 1300),
    (1300, 1480),
    (1390, 1570),
    (1660, 1840),
    (1750, 1930),
    (2050, 2230),
    (DEMO_FADE_OUT_START_MS, DEMO_CYCLE_MS),
];

/// 返回交互演示在循环时刻 `t_ms` 之后下一次需要唤醒重绘的延迟毫秒数。
///
/// 活动动画窗口（按键按下/回弹、光标滑动、首尾淡入淡出）内按约 60fps（16 ms）唤醒；
/// 静止等待段落直接休眠到下一关键动作起点，实现待机零 CPU 空转。
pub fn demo_next_tick_delay_ms(t_ms: u64) -> u64 {
    let t = t_ms % DEMO_CYCLE_MS;
    if let Some((_, end)) = DEMO_ACTIVE_WINDOWS_MS
        .iter()
        .copied()
        .find(|&(start, end)| t >= start && t < end)
    {
        return 16.min(end - t).max(1);
    }
    let next_start = DEMO_ACTIVE_WINDOWS_MS
        .iter()
        .map(|&(start, _)| start)
        .find(|&start| start > t)
        .unwrap_or(DEMO_CYCLE_MS);
    (next_start - t).max(16)
}

/// 一页中的一组设置项，共用一块底色，可以带标题。
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// 组标题；为 `None` 时不显示标题。
    pub title: Option<&'static str>,
    /// 可选的顶部交互演示横幅。
    pub demo: Option<SettingDemo>,
    /// 组内的设置项，从上到下排列。
    pub items: Vec<Setting>,
}

impl SettingsPage {
    /// 全部分类，顺序与分类栏从上到下的顺序一致。
    pub const ALL: [SettingsPage; 13] = [
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::Editor,
        SettingsPage::Markdown,
        SettingsPage::Workspace,
        SettingsPage::Images,
        SettingsPage::Workspaces,
        SettingsPage::ImportExport,
        SettingsPage::Keys,
        SettingsPage::Agent,
        SettingsPage::Extensions,
        SettingsPage::Terminal,
        SettingsPage::About,
    ];

    /// 返回该分页是否包含脚本化交互演示横幅。
    pub fn has_demos(self) -> bool {
        matches!(self, SettingsPage::Editor)
    }

    /// 返回该分页是否显示 Beta 徽标。
    pub fn is_beta(self) -> bool {
        matches!(self, SettingsPage::Agent | SettingsPage::Extensions)
    }

    /// 返回该设置页在当前构建配置下是否对外展示。
    ///
    /// `v0.1.0` 默认构建暂不考虑外部 Agent / AI 归属与扩展模块，隐藏对应设置页；
    /// 开启 `experimental-modules` 编译特性后恢复展示。
    pub fn available_in_build(self) -> bool {
        cfg!(feature = "experimental-modules")
            || !matches!(self, SettingsPage::Agent | SettingsPage::Extensions)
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
            SettingsPage::Editor => t!("settings-page-editor"),
            SettingsPage::Markdown => t!("settings-page-markdown"),
            SettingsPage::Agent => t!("settings-page-agent"),
            SettingsPage::Extensions => t!("settings-page-extensions"),
            SettingsPage::Terminal => t!("settings-page-terminal"),
            SettingsPage::Keys => t!("settings-page-keys"),
            SettingsPage::General => t!("settings-page-general"),
            SettingsPage::Workspace => t!("settings-page-workspace"),
            SettingsPage::Images => t!("settings-page-images"),
            SettingsPage::Workspaces => t!("settings-page-workspaces"),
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
        if self == Self::Appearance {
            for section in &mut sections {
                section.items.retain(|setting| match setting {
                    Setting::ThemeOption(plinth_theme::ThemeOption::Colorway) => {
                        modules.theme_colorways
                    }
                    Setting::ThemeOption(plinth_theme::ThemeOption::Rhythm) => {
                        modules.theme_rhythms
                    }
                    _ => true,
                });
            }
        }
        sections
    }

    pub(crate) fn sections_for_platform(self, macos: bool) -> Vec<Section> {
        let group = |title, items| Section {
            title: Some(title),
            demo: None,
            items,
        };
        let group_with_demo = |title, demo, items| Section {
            title: Some(title),
            demo: Some(demo),
            items,
        };
        match self {
            SettingsPage::General => {
                let mut app_items = vec![Setting::ExternalFileOpen, Setting::RestoreWindow];
                if macos {
                    app_items.push(Setting::QuitOnLastWindowClose);
                }
                #[cfg(not(target_arch = "wasm32"))]
                app_items.extend([Setting::TerminalModule, Setting::DeveloperMode]);
                app_items.push(Setting::ResetWarnings);

                #[allow(unused_mut)]
                let mut sections = vec![
                    group(t!("settings-section-language"), vec![Setting::Language]),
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
                        os.push(Setting::DefaultMarkdownApp);
                    }
                    os.push(Setting::ShellCommand);
                    if macos {
                        os.push(Setting::FinderService);
                    }
                    sections.push(group(t!("settings-section-os"), os));
                }

                sections
            }
            SettingsPage::Appearance => {
                let mut theme_items = vec![
                    Setting::Theme,
                    Setting::LightTheme,
                    Setting::DarkTheme,
                    Setting::ThemeOption(plinth_theme::ThemeOption::Colorway),
                    Setting::ThemeOption(plinth_theme::ThemeOption::Rhythm),
                ];
                #[cfg(not(target_arch = "wasm32"))]
                if macos {
                    theme_items.extend([Setting::SidebarVibrancy, Setting::SidebarTransparency]);
                }
                theme_items.extend([
                    Setting::ThemeStudio,
                    #[cfg(not(target_arch = "wasm32"))]
                    Setting::InstallTheme,
                    #[cfg(not(target_arch = "wasm32"))]
                    Setting::ThemesDirectory,
                ]);
                #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
                let mut interface_items = vec![
                    Setting::LayoutPreset,
                    Setting::TabBarMode,
                    Setting::TabStyle,
                    Setting::IconStyle,
                    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
                    Setting::FileIcons,
                    Setting::UiZoom,
                    Setting::UiAnimations,
                ];
                #[cfg(not(target_arch = "wasm32"))]
                if !macos {
                    interface_items.push(Setting::AppMenuButton);
                }
                vec![
                    group(t!("settings-section-theme"), theme_items),
                    group(
                        t!("settings-section-fonts"),
                        vec![
                            Setting::UiFont,
                            Setting::BodyFont,
                            Setting::HeadingFont,
                            Setting::CodeFont,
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
                    group(t!("settings-section-interface"), interface_items),
                    group_with_demo(
                        t!("settings-section-status-bar"),
                        SettingDemo::StatusBar,
                        vec![
                            Setting::StatusBarMode,
                            Setting::WordCountUnit,
                            Setting::StatusBarShowSelection,
                            Setting::StatusBarDateFormat,
                            Setting::StatusBarAutoFade,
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
                        Setting::MarkdownCopyAsMarkdown,
                        Setting::MarkdownPasteHtmlAsMarkdown,
                        Setting::MarkdownDropFileAction,
                    ],
                ),
                group_with_demo(
                    t!("settings-section-auto-pair"),
                    SettingDemo::AutoPair,
                    vec![Setting::MarkdownAutoPair],
                ),
                group_with_demo(
                    t!("settings-section-smart-tab"),
                    SettingDemo::TabEscape,
                    vec![Setting::MarkdownTabEscape],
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
                        Setting::EditorFont,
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
                        Setting::MarkdownExtWikiLinks,
                        Setting::MarkdownExtFootnotes,
                        Setting::MarkdownExtCallouts,
                        Setting::MarkdownExtComments,
                        Setting::MarkdownExtEmoji,
                        Setting::MarkdownExtAutolink,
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
                    t!("settings-section-markdown-math-diagrams"),
                    vec![
                        Setting::MarkdownMathEnabled,
                        Setting::MarkdownMathSingleDollar,
                        Setting::MarkdownMathLatexDelimiters,
                        Setting::MarkdownMathAlign,
                        Setting::MarkdownMermaidEnabled,
                        Setting::MarkdownDiagramCollapseTall,
                        Setting::CollapseTallBlocks,
                    ],
                ),
            ],
            SettingsPage::Workspace => vec![
                group(
                    t!("settings-section-workspace-startup"),
                    vec![
                        Setting::StartupBehavior,
                        Setting::DefaultFileLocation,
                        Setting::OpenFolder,
                        Setting::FileSwitch(FileSwitch::RememberRecentFiles),
                        Setting::ClearRecentFiles,
                    ],
                ),
                group(t!("settings-section-save-restore"), {
                    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
                    let mut items = vec![
                        Setting::AutoSave,
                        Setting::FileSwitch(FileSwitch::HotExit),
                        Setting::FileSwitch(FileSwitch::ConfirmClose),
                        Setting::DefaultFileExtension,
                        Setting::DefaultFileName,
                        Setting::DefaultLineEnding,
                        Setting::FileSwitch(FileSwitch::InsertFinalNewline),
                    ];
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        items.push(Setting::DiscardedDraftsFolder);
                        items.push(Setting::TemplatesFolder);
                    }
                    items
                }),
                group(
                    t!("settings-section-workspace-safety"),
                    vec![
                        Setting::ConfirmDelete,
                        Setting::TrashDestination,
                        Setting::AutoUpdateLinksOnRename,
                    ],
                ),
                group(
                    t!("settings-section-tree-outline"),
                    vec![
                        Setting::FileTreeSortOrder,
                        Setting::FilesVisibility,
                        Setting::FilesExclude,
                        Setting::HideMarkdownExt,
                        Setting::TreeMenuStyle,
                        Setting::CompactFolders,
                        Setting::SidebarDensity,
                        Setting::Outline,
                    ],
                ),
                group(
                    t!("settings-section-workspace-config"),
                    vec![Setting::WorkspaceConfig],
                ),
            ],
            SettingsPage::Images => vec![
                group(
                    t!("settings-section-attachments"),
                    vec![
                        Setting::WorkspaceImageFolder,
                        Setting::ImageFolder,
                        Setting::ImageName,
                    ],
                ),
                group(
                    t!("settings-section-image-insert"),
                    vec![
                        Setting::ImageInsertAction,
                        Setting::ImageRelativePath,
                        Setting::ImageEscapeUrl,
                    ],
                ),
                group(
                    t!("settings-section-remote-images"),
                    vec![
                        Setting::RemoteImages,
                        Setting::ImageLocalizeRemote,
                        Setting::CleanUnusedImages,
                    ],
                ),
            ],
            SettingsPage::Workspaces => {
                #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
                let mut folder_items = Vec::new();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    folder_items.push(Setting::WorkspaceNewManaged);
                    folder_items.push(Setting::SyncAddFolder);
                    if macos || cfg!(windows) {
                        folder_items.push(Setting::SyncAddICloudFolder);
                    }
                }
                let mut channel_items = Vec::new();
                #[cfg(all(not(target_arch = "wasm32"), feature = "experimental-modules"))]
                {
                    channel_items.push(Setting::SyncNow);
                    channel_items.push(Setting::SyncProfilesFile);
                }
                channel_items.push(Setting::SyncProfileForm);
                vec![
                    group(t!("settings-section-sync-folders"), folder_items),
                    group(
                        t!("settings-section-sync-policy"),
                        vec![Setting::SyncConflictPolicy, Setting::SyncStatusOverview],
                    ),
                    group(t!("settings-section-sync-status"), channel_items),
                ]
            }
            SettingsPage::ImportExport => {
                #[cfg_attr(
                    not(all(not(target_arch = "wasm32"), feature = "experimental-modules")),
                    allow(unused_mut)
                )]
                let mut sections = vec![
                    #[cfg(feature = "experimental-modules")]
                    group(
                        t!("settings-section-import-defaults"),
                        vec![Setting::ImportLocalizeImages, Setting::ImportOpenAfter],
                    ),
                    group(t!("settings-section-export-defaults"), {
                        let mut items = vec![Setting::ExportPreset, Setting::ExportAfterAction];
                        #[cfg(all(not(target_arch = "wasm32"), feature = "experimental-modules"))]
                        items.push(Setting::ExportPresetsFile);
                        items
                    }),
                    group(
                        t!("settings-section-export-pdf-image"),
                        vec![
                            Setting::ExportPdfPageSize,
                            Setting::ExportPdfOutline,
                            Setting::ExportPdfHeaderFooter,
                            Setting::ExportImageScale,
                        ],
                    ),
                    group(
                        t!("settings-section-export-html-md"),
                        vec![
                            Setting::ExportHtmlInlineAssets,
                            Setting::ExportMarkdownFrontMatter,
                            Setting::ExportMarkdownWikilinks,
                        ],
                    ),
                    group(
                        t!("settings-section-export-roadmap"),
                        vec![Setting::ExportPresetsManager],
                    ),
                ];
                #[cfg(all(not(target_arch = "wasm32"), feature = "experimental-modules"))]
                sections.push(group(
                    t!("settings-section-external-tools"),
                    vec![Setting::ExportPandocPath],
                ));
                sections
            }
            SettingsPage::Agent => vec![
                Section {
                    title: Some(t!("settings-section-agent-env")),
                    demo: None,
                    items: vec![Setting::AgentRescan],
                },
                Section {
                    title: Some(t!("settings-section-agent-skill")),
                    demo: None,
                    items: vec![Setting::AgentInstallSkill],
                },
                Section {
                    title: Some(t!("settings-section-agent-prompt")),
                    demo: None,
                    items: vec![Setting::AgentSetupPrompt, Setting::AgentInstallGuide],
                },
                Section {
                    title: Some(t!("settings-section-agent-cli")),
                    demo: None,
                    items: vec![
                        Setting::AgentInstallCli,
                        Setting::AgentCliExamples,
                        Setting::AgentConfigPrompt,
                    ],
                },
                Section {
                    title: Some(t!("settings-section-attribution")),
                    demo: None,
                    items: vec![
                        Setting::AttributionEnabled,
                        Setting::AttributionShowHighlights,
                        Setting::AgentHookCommand,
                    ],
                },
            ],
            SettingsPage::Extensions => vec![Section {
                title: Some(t!("settings-section-extensions-manage")),
                demo: None,
                items: vec![
                    Setting::ExperimentalExtensions,
                    Setting::ExtensionsDirectory,
                    Setting::ExtensionsReload,
                ],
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
            SettingsPage::About => {
                #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
                let mut diag = vec![
                    Setting::Version,
                    Setting::ReleaseNotes,
                    Setting::CopyDiagnostics,
                ];
                #[cfg(not(target_arch = "wasm32"))]
                diag.push(Setting::OpenLogsDirectory);
                vec![
                    group(t!("settings-section-diagnostics"), diag),
                    group(
                        t!("settings-section-resources"),
                        vec![
                            Setting::Website,
                            Setting::Repository,
                            Setting::License,
                            Setting::Tribute,
                        ],
                    ),
                ]
            }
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
    let group = |title, items| Section {
        title: Some(title),
        demo: None,
        items,
    };
    match entry {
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

/// Search page names, section names, labels and descriptions in display order.
pub fn search_sections(query: &str, modules: Modules) -> Vec<(SettingsPage, Section)> {
    let query = query.to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    let mut found = Vec::new();
    for page in SettingsPage::listed(modules) {
        let page_name = page.title().to_lowercase();
        let sections = if page == SettingsPage::Keys {
            vec![Section {
                title: None,
                demo: None,
                items: vec![Setting::KeySearch],
            }]
        } else {
            page.visible_sections(modules)
        };
        let mut inherited_title: Option<&'static str> = None;
        for mut section in sections {
            if section.title.is_some() {
                inherited_title = section.title;
            }
            let effective_title = section.title.or(inherited_title);
            let group_name = effective_title.unwrap_or_default().to_lowercase();
            section.items.retain(|setting| {
                words.iter().all(|word| {
                    page_name.contains(word) || group_name.contains(word) || setting.matches(word)
                })
            });
            if !section.items.is_empty() {
                section.title = effective_title;
                found.push((page, section));
            }
        }
    }
    found
}
