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
    /// 工作区管理、文件树、侧栏与同步。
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

impl Setting {
    pub(super) fn is_upload_child(self) -> bool {
        matches!(self, Setting::ImageHost(_)) || desktop::UPLOAD_SETTINGS.contains(&self)
    }

    pub(crate) fn upload_switch() -> Option<Self> {
        desktop::UPLOAD_SETTINGS.first().copied()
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

    /// 返回该分页在设置左侧分类栏中显示的线性图标。
    pub const fn icon(self) -> crate::icons::UiIcon {
        use crate::icons::UiIcon;
        match self {
            SettingsPage::General => UiIcon::Sliders,
            SettingsPage::Appearance => UiIcon::Palette,
            SettingsPage::Interface => UiIcon::PanelLeft,
            SettingsPage::Editor => UiIcon::ComposeNew,
            SettingsPage::Markdown => UiIcon::Markdown,
            SettingsPage::Files => UiIcon::Save,
            SettingsPage::Workspaces => UiIcon::WorkspaceGrid,
            SettingsPage::Images => UiIcon::Image,
            SettingsPage::ImportExport => UiIcon::ShareExport,
            SettingsPage::Keys => UiIcon::Keyboard,
            SettingsPage::Extensions => UiIcon::Puzzle,
            SettingsPage::Terminal => UiIcon::SquareTerminal,
            SettingsPage::About => UiIcon::Info,
        }
    }

    /// 返回该分页是否显示 Beta 徽标。
    pub fn is_beta(self) -> bool {
        matches!(self, Self::Workspaces | Self::Extensions | Self::Terminal)
            || (self == Self::ImportExport && !cfg!(feature = "experimental-modules"))
    }

    /// 返回该设置页在当前构建配置下是否对外展示。
    ///
    /// 标准桌面版启用 `resource-extensions`，可显示扩展页。用户关闭扩展后仍可在此重新开启。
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
            SettingsPage::General => general_sections(macos),
            SettingsPage::Appearance => appearance_sections(macos),
            SettingsPage::Interface => interface_sections(macos),
            SettingsPage::Editor => editor_sections(),
            SettingsPage::Markdown => markdown_sections(),
            SettingsPage::Files => files_sections(),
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
                group(t!("settings-section-remote-images"), {
                    let mut items = vec![Setting::RemoteImages, Setting::ImageLocalizeRemote];
                    if Setting::upload_switch().is_some() {
                        items.push(Setting::ImageUploads);
                    }
                    items
                }),
            ],
            SettingsPage::Workspaces => workspaces_sections(macos),
            SettingsPage::ImportExport => self.import_export_sections(),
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
            SettingsPage::About => {
                let mut items = vec![
                    Setting::Version,
                    Setting::ReleaseNotes,
                    Setting::Website,
                    Setting::Documentation,
                ];
                if is_desktop() {
                    items.push(Setting::Telemetry);
                }
                vec![group(None, items)]
            }
        }
    }

    fn import_export_sections(self) -> Vec<Section> {
        // 实验构建中导入、导出共用一页，只给导出部分标记。
        let export_group = if self.is_beta() { group } else { beta_group };
        let mut sections = vec![
            #[cfg(feature = "experimental-modules")]
            group(
                t!("settings-section-import-defaults"),
                vec![Setting::ImportLocalizeImages, Setting::ImportOpenAfter],
            ),
            export_group(t!("settings-section-export-defaults"), {
                let mut items = vec![Setting::ExportPreset, Setting::ExportAfterAction];
                items.extend(desktop::export_default_item());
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
                    Setting::ExportHtmlOutline,
                    Setting::ExportMarkdownFrontMatter,
                    Setting::ExportMarkdownWikilinks,
                ],
            ),
        ];
        sections.extend(desktop::import_export_extra_section(export_group));
        sections
    }

    /// 返回这一页的第一项；切换到这一页时选中第一项。
    pub fn first(self) -> Setting {
        match self {
            SettingsPage::Keys => Setting::KeySearch,
            page => page.sections()[0].items[0],
        }
    }
}

fn general_sections(macos: bool) -> Vec<Section> {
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

    if let Some(os) = desktop::os_section(macos) {
        sections.push(os);
    }

    sections.push(group(None, vec![Setting::AdvancedSettings]));
    sections
}

fn appearance_sections(macos: bool) -> Vec<Section> {
    let mut theme = vec![
        Setting::Theme,
        Setting::LightTheme,
        Setting::ThemePalette { dark: false },
        Setting::DarkTheme,
        Setting::ThemePalette { dark: true },
        Setting::ThemeOption(plinth_theme::ThemeOption::Rhythm),
        Setting::ThemeStudio,
    ];
    desktop::extend_appearance_theme(&mut theme);
    let mut sections = vec![
        group(t!("settings-section-theme"), theme),
        group(
            t!("settings-section-icons"),
            vec![Setting::FileIcons, Setting::ShowFileIcons],
        ),
        group(
            t!("settings-body-font"),
            vec![
                Setting::QuickFont(QuickFont::BodyLatin),
                Setting::QuickFont(QuickFont::BodyCjk),
                Setting::TypographySettings,
            ],
        ),
    ];
    if macos && desktop::IS_DESKTOP {
        sections.push(group(
            t!("settings-section-os"),
            vec![
                Setting::SidebarVibrancy,
                Setting::SidebarTransparency,
                Setting::NativeMenus,
            ],
        ));
    }
    if cfg!(any(windows, target_os = "linux")) && !macos {
        sections.push(group(
            t!("settings-section-os"),
            vec![Setting::NativeTitleBar, Setting::TitleMenuBar],
        ));
    }
    sections
}

fn interface_sections(macos: bool) -> Vec<Section> {
    let mut window = vec![Setting::LayoutPreset, Setting::UiZoom];
    desktop::extend_interface_window(macos, &mut window);
    vec![
        group(t!("settings-section-interface"), window),
        group(
            t!("settings-section-surfaces"),
            vec![
                Setting::SidebarSurface,
                Setting::EditorSurface,
                Setting::TabStyle,
            ],
        ),
        group(
            t!("settings-section-tabs"),
            vec![
                Setting::TabBarMode,
                Setting::StatusBarSettings,
                Setting::MotionSettings,
            ],
        ),
    ]
}

fn editor_sections() -> Vec<Section> {
    vec![
        group(
            t!("settings-section-writing-interaction"),
            vec![
                Setting::MarkdownDefaultView,
                Setting::MarkdownHideSyntax,
                Setting::SelectionToolbar,
                Setting::MarkdownLinkClick,
                Setting::ProseTabIndent,
                Setting::SourceDiffSettings,
            ],
        ),
        group(
            t!("settings-section-pairing-shortcuts"),
            vec![
                Setting::MarkdownAutoPair,
                Setting::MarkdownTabEscape,
                Setting::AutoPairCjk,
                Setting::CornerQuotes,
                Setting::CjkShortcuts,
            ],
        ),
        group(
            t!("settings-section-punctuation-spacing"),
            vec![
                Setting::AutoSpaceCjk,
                Setting::MarkdownSmartQuotes,
                Setting::MarkdownSmartDashes,
                Setting::MarkdownTextReplacements,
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
            t!("settings-section-focus-and-proofing"),
            vec![
                Setting::MarkdownFocus,
                Setting::MarkdownTypewriter,
                Setting::MarkdownTypewriterSyncFocus,
                Setting::SpellCheck,
                Setting::SpellAutoCorrect,
                Setting::SpellCheckDictionary,
            ],
        ),
    ]
}

fn markdown_sections() -> Vec<Section> {
    vec![
        group(
            t!("settings-section-markdown-syntax"),
            vec![
                Setting::MarkdownPreserveLineBreaks,
                Setting::MarkdownBulletMarker,
                Setting::MarkdownIndentSize,
                Setting::MarkdownTaskStrikethrough,
                Setting::NewDocDefaultH1,
                Setting::HeadingShortcutsTypora,
                Setting::MarkdownOutline,
                Setting::MarkdownCollapsibleHeadings,
                Setting::MarkdownDragHeadingSection,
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
                Setting::MarkdownStrictMode,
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
    ]
}

fn files_sections() -> Vec<Section> {
    let mut save_restore = vec![
        Setting::AutoSave,
        Setting::SaveOnSwitch,
        Setting::FileSwitch(FileSwitch::HotExit),
    ];
    save_restore.extend(desktop::files_recovery_items());
    vec![
        group(t!("settings-section-save-restore"), save_restore),
        group(
            t!("settings-section-new-files"),
            vec![
                Setting::DefaultFileName,
                Setting::DefaultFileExtension,
                Setting::DefaultLineEnding,
                Setting::FileSwitch(FileSwitch::InsertFinalNewline),
                Setting::FileSwitch(FileSwitch::TrimTrailingWhitespace),
                Setting::TemplateSettings,
            ],
        ),
        group(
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
    ]
}

fn workspaces_sections(macos: bool) -> Vec<Section> {
    let mut folder_items = desktop::workspace_folder_items(macos);
    folder_items.push(Setting::WorkspaceConfig);
    let mut sections = vec![
        group(t!("settings-section-sync-folders"), folder_items),
        group(
            t!("settings-section-tree"),
            vec![
                Setting::CompactFolders,
                Setting::HideMarkdownExt,
                Setting::SidebarDensity,
                Setting::TreeMenuStyle,
                Setting::TreeDoubleClick,
            ],
        ),
        group(
            t!("settings-section-tree-filters"),
            vec![
                Setting::FilesVisibility,
                Setting::ShowHiddenFiles,
                Setting::FilesRespectGitignore,
                Setting::FilesFilterMode,
                Setting::FileType(FileTypeSwitch::Notes),
                Setting::FileType(FileTypeSwitch::Attachments),
                Setting::FileType(FileTypeSwitch::Config),
                Setting::FileType(FileTypeSwitch::Code),
                Setting::FilesCustomFormats,
                Setting::FilesExclude,
                Setting::FileTreeSortOrder,
            ],
        ),
        group(
            t!("settings-section-sync-policy"),
            vec![Setting::SyncConflictPolicy, Setting::SyncStatusOverview],
        ),
    ];
    sections.extend(desktop::sync_status_sections());
    sections
}

/// 返回当前平台是否包含桌面端专属设置项。
pub(super) const fn is_desktop() -> bool {
    desktop::IS_DESKTOP
}

/// 返回全部详情二级设置页入口及其所属一级页。
pub(super) fn detail_subpage_roots() -> &'static [(Setting, SettingsPage)] {
    desktop::DETAIL_SUBPAGE_ROOTS
}

/// 返回下钻二级设置页的分组布局；非二级入口时返回空列表。
pub(crate) fn subpage_sections(entry: Setting) -> Vec<Section> {
    if let Some(sections) = desktop::subpage_sections(entry) {
        return sections;
    }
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
        Setting::TypographySettings => vec![
            group(
                t!("settings-section-typography"),
                vec![
                    Setting::MarkdownFontSize,
                    Setting::BodyFontWeight,
                    Setting::LineHeight,
                    Setting::LetterSpacing,
                    Setting::ContentWidth,
                    Setting::ParagraphSpacing,
                    Setting::FirstLineIndent,
                    Setting::TextDirection,
                    Setting::MarkdownLineNumbers,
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
                t!("settings-ui-font"),
                vec![
                    Setting::QuickFont(QuickFont::UiLatin),
                    Setting::QuickFont(QuickFont::UiCjk),
                ],
            ),
        ],
        Setting::MotionSettings => vec![group(
            t!("settings-section-motion"),
            std::iter::once(Setting::UiAnimations)
                .chain(plinth_config::Motion::ALL.map(Setting::Motion))
                .collect(),
        )],
        Setting::AdvancedSettings => {
            let mut items = desktop::advanced_prefix_items();
            items.extend([Setting::ResetWarnings, Setting::CopyDiagnostics]);
            items.extend(desktop::advanced_suffix_items());
            vec![group(t!("settings-section-advanced"), items)]
        }
        Setting::SourceDiffSettings => vec![group(
            t!("settings-section-source-diff"),
            vec![
                Setting::EditorSize,
                Setting::TabWidth,
                Setting::LineNumbers,
                Setting::WordWrap,
                Setting::DiffInline,
                Setting::MarkdownShortcuts,
            ],
        )],
        Setting::TemplateSettings => {
            let mut items = vec![
                Setting::TemplatesFolder,
                Setting::TemplateDateFormat,
                Setting::TemplateTimeFormat,
            ];
            desktop::extend_template_items(&mut items);
            vec![group(t!("settings-section-templates"), items)]
        }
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
        Setting::ImageUploads => {
            use crate::app::image_hosts::Field;
            use Setting::ImageHost;
            let &[switch, keep_local, port, test] = desktop::UPLOAD_SETTINGS else {
                return Vec::new();
            };
            let mut connection = vec![ImageHost(Field::Edit), ImageHost(Field::Name), port];
            connection.extend(Field::CONNECTION.map(ImageHost));
            vec![
                group(
                    None,
                    vec![
                        switch,
                        ImageHost(Field::Profile),
                        ImageHost(Field::Auto),
                        keep_local,
                    ],
                ),
                group(None, connection),
                group(None, vec![test]),
                group(
                    None,
                    vec![ImageHost(Field::Forget), ImageHost(Field::Remove)],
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
                    Setting::ExportSubpageHtmlOutline,
                    Setting::ExportSubpageMarkdownFrontMatter,
                    Setting::ExportSubpageMarkdownWikilinks,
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
    AliasExact,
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
    if aliases.iter().any(|alias| alias.to_lowercase() == query) {
        return Some(MatchRank::AliasExact);
    }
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

/// 返回当前模块配置下某设置页参与搜索的分组列表（包含下钻二级页中的设置项）。
pub(super) fn searchable_page_sections(page: SettingsPage, modules: Modules) -> Vec<Section> {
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
    desktop::extend_search_subpages(page, &mut sections);
    if page == SettingsPage::Appearance {
        sections.extend(subpage_sections(Setting::TypographySettings));
    }
    if page == SettingsPage::Editor {
        for section in subpage_sections(Setting::SourceDiffSettings) {
            sections.push(section);
        }
    }
    if page == SettingsPage::Files {
        for section in subpage_sections(Setting::TemplateSettings) {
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
    sections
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
        let sections = searchable_page_sections(page, modules);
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
        assert!(subpage_sections(Setting::SyncProfileForm).is_empty());
        assert_eq!(
            Setting::SyncConflictPolicy.page(),
            Some(SettingsPage::Workspaces)
        );
        assert_eq!(
            Setting::SyncStatusOverview.page(),
            Some(SettingsPage::Workspaces)
        );
        assert_eq!(Setting::SyncProfileForm.page(), None);
        assert_eq!(Setting::SyncFormEnabled.page(), None);
    }

    #[test]
    fn workspace_surfaces_and_file_icons_have_separate_settings_pages() {
        for macos in [false, true] {
            let items = |page: SettingsPage| {
                page.sections_for_platform(macos)
                    .into_iter()
                    .flat_map(|section| section.items)
                    .collect::<Vec<_>>()
            };
            let appearance = items(SettingsPage::Appearance);
            let layout = items(SettingsPage::Interface);
            assert!(appearance.contains(&Setting::FileIcons));
            assert!(!layout.contains(&Setting::FileIcons));
            for setting in [
                Setting::SidebarSurface,
                Setting::EditorSurface,
                Setting::TabStyle,
            ] {
                assert!(layout.contains(&setting));
                assert!(!appearance.contains(&setting));
            }
        }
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

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use super::super::DesktopSetting;
    use super::{Section, Setting, SettingsPage, beta_group, group};
    use plinth_i18n::t;

    pub(super) const IS_DESKTOP: bool = true;

    pub(super) const DETAIL_SUBPAGE_ROOTS: &[(Setting, SettingsPage)] = &[
        (Setting::StatusBarSettings, SettingsPage::Interface),
        (Setting::TypographySettings, SettingsPage::Appearance),
        (Setting::MotionSettings, SettingsPage::Interface),
        (Setting::AdvancedSettings, SettingsPage::General),
        (Setting::SourceDiffSettings, SettingsPage::Editor),
        (Setting::TemplateSettings, SettingsPage::Files),
        (
            Setting::Desktop(DesktopSetting::ThemeFiles),
            SettingsPage::Appearance,
        ),
        (
            Setting::Desktop(DesktopSetting::RecoveryCopies),
            SettingsPage::Files,
        ),
        (Setting::ImageLocation, SettingsPage::Images),
        (Setting::ImageDetails, SettingsPage::Images),
        (Setting::ImageUploads, SettingsPage::Images),
        (Setting::ExportPresetsManager, SettingsPage::ImportExport),
        #[cfg(feature = "experimental-modules")]
        (Setting::SyncProfileForm, SettingsPage::Workspaces),
    ];

    pub(super) const UPLOAD_SETTINGS: &[Setting] = &[
        Setting::Desktop(DesktopSetting::ImageUpload),
        Setting::Desktop(DesktopSetting::ImageUploadKeepLocal),
        Setting::Desktop(DesktopSetting::ImageUploadPort),
        Setting::Desktop(DesktopSetting::TestImageUpload),
    ];

    impl Setting {
        pub(crate) fn is_image_upload_switch(self) -> bool {
            self == Setting::Desktop(DesktopSetting::ImageUpload)
        }

        pub(crate) fn is_image_upload_keep_local(self) -> bool {
            self == Setting::Desktop(DesktopSetting::ImageUploadKeepLocal)
        }

        pub(crate) fn is_image_upload_port(self) -> bool {
            self == Setting::Desktop(DesktopSetting::ImageUploadPort)
        }
    }

    pub(super) fn os_section(macos: bool) -> Option<Section> {
        let mut os = Vec::new();
        if macos {
            os.extend([Setting::DefaultMarkdownApp, Setting::QuickLook]);
        }
        os.push(Setting::Desktop(DesktopSetting::ShellCommand));
        if macos {
            os.push(Setting::FinderService);
        }
        Some(group(t!("settings-section-os"), os))
    }

    pub(super) fn extend_appearance_theme(theme: &mut Vec<Setting>) {
        theme.push(Setting::Desktop(DesktopSetting::ThemeFiles));
    }

    pub(super) fn extend_interface_window(macos: bool, window: &mut Vec<Setting>) {
        if !macos {
            window.push(Setting::AppMenuButton);
        }
    }

    pub(super) fn files_recovery_items() -> Vec<Setting> {
        vec![
            Setting::Desktop(DesktopSetting::DiscardedDraftsFolder),
            Setting::Desktop(DesktopSetting::RecoveryCopies),
        ]
    }

    pub(super) fn workspace_folder_items(macos: bool) -> Vec<Setting> {
        let mut folder_items = vec![
            Setting::Desktop(DesktopSetting::WorkspaceNewManaged),
            Setting::Desktop(DesktopSetting::SyncAddFolder),
        ];
        if macos || cfg!(windows) {
            folder_items.push(Setting::Desktop(DesktopSetting::SyncAddICloudFolder));
        }
        folder_items
    }

    pub(super) fn sync_status_sections() -> Vec<Section> {
        #[cfg(feature = "experimental-modules")]
        {
            vec![group(
                t!("settings-section-sync-status"),
                vec![
                    Setting::Desktop(DesktopSetting::SyncNow),
                    Setting::Desktop(DesktopSetting::SyncProfilesFile),
                    Setting::SyncProfileForm,
                ],
            )]
        }
        #[cfg(not(feature = "experimental-modules"))]
        {
            Vec::new()
        }
    }

    pub(super) fn advanced_prefix_items() -> Vec<Setting> {
        vec![
            Setting::TerminalModule,
            Setting::DeveloperMode,
            Setting::MarkdownLayoutGuides,
            Setting::MarkdownInputTrace,
        ]
    }

    pub(super) fn advanced_suffix_items() -> Vec<Setting> {
        vec![Setting::OpenLogsDirectory]
    }

    pub(super) fn export_default_item() -> Option<Setting> {
        #[cfg(feature = "experimental-modules")]
        {
            Some(Setting::Desktop(DesktopSetting::ExportPresetsFile))
        }
        #[cfg(not(feature = "experimental-modules"))]
        {
            None
        }
    }

    pub(super) fn import_export_extra_section(
        export_group: fn(&'static str, Vec<Setting>) -> Section,
    ) -> Option<Section> {
        #[cfg(feature = "experimental-modules")]
        {
            Some(export_group(
                t!("settings-section-external-tools"),
                vec![Setting::Desktop(DesktopSetting::ExportPandocPath)],
            ))
        }
        #[cfg(not(feature = "experimental-modules"))]
        {
            let _ = export_group;
            None
        }
    }

    pub(super) fn subpage_sections(entry: Setting) -> Option<Vec<Section>> {
        match entry {
            Setting::Desktop(DesktopSetting::RecoveryCopies) => Some(vec![group(
                t!("settings-section-save-restore"),
                vec![
                    Setting::Desktop(DesktopSetting::FileRecoveryFolder),
                    Setting::Desktop(DesktopSetting::SyncRecoveryFolder),
                    Setting::Desktop(DesktopSetting::CleanRecoveryCopies),
                ],
            )]),
            Setting::Desktop(DesktopSetting::ThemeFiles) => Some(vec![beta_group(
                t!("settings-section-theme-files"),
                vec![
                    Setting::Desktop(DesktopSetting::ThemeBuilder),
                    Setting::Desktop(DesktopSetting::InstallTheme),
                    Setting::Desktop(DesktopSetting::ExportTheme),
                    Setting::Desktop(DesktopSetting::ThemesDirectory),
                    Setting::Desktop(DesktopSetting::ResetTheme),
                ],
            )]),
            #[cfg(feature = "experimental-modules")]
            Setting::SyncProfileForm => Some(vec![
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
            ]),
            _ => None,
        }
    }

    pub(super) fn extend_template_items(items: &mut Vec<Setting>) {
        items.push(Setting::OpenTemplatesFolder);
    }

    pub(super) fn extend_search_subpages(page: SettingsPage, sections: &mut Vec<Section>) {
        let entry = match page {
            SettingsPage::Appearance => Setting::Desktop(DesktopSetting::ThemeFiles),
            SettingsPage::Files => Setting::Desktop(DesktopSetting::RecoveryCopies),
            _ => return,
        };
        sections.extend(super::subpage_sections(entry));
    }
}

#[cfg(target_arch = "wasm32")]
mod desktop {
    use super::{Section, Setting, SettingsPage};

    pub(super) const IS_DESKTOP: bool = false;

    pub(super) const DETAIL_SUBPAGE_ROOTS: &[(Setting, SettingsPage)] = &[
        (Setting::StatusBarSettings, SettingsPage::Interface),
        (Setting::TypographySettings, SettingsPage::Appearance),
        (Setting::MotionSettings, SettingsPage::Interface),
        (Setting::AdvancedSettings, SettingsPage::General),
        (Setting::SourceDiffSettings, SettingsPage::Editor),
        (Setting::TemplateSettings, SettingsPage::Files),
        (Setting::ImageLocation, SettingsPage::Images),
        (Setting::ImageDetails, SettingsPage::Images),
        (Setting::ImageUploads, SettingsPage::Images),
        (Setting::ExportPresetsManager, SettingsPage::ImportExport),
    ];

    pub(super) const UPLOAD_SETTINGS: &[Setting] = &[];

    impl Setting {
        pub(crate) fn is_image_upload_switch(self) -> bool {
            false
        }
        pub(crate) fn is_image_upload_keep_local(self) -> bool {
            false
        }
        pub(crate) fn is_image_upload_port(self) -> bool {
            false
        }
    }

    pub(super) fn os_section(_macos: bool) -> Option<Section> {
        None
    }

    pub(super) fn extend_appearance_theme(_theme: &mut Vec<Setting>) {}

    pub(super) fn extend_interface_window(_macos: bool, _window: &mut Vec<Setting>) {}

    pub(super) fn files_recovery_items() -> Vec<Setting> {
        Vec::new()
    }

    pub(super) fn workspace_folder_items(_macos: bool) -> Vec<Setting> {
        Vec::new()
    }

    pub(super) fn sync_status_sections() -> Vec<Section> {
        Vec::new()
    }

    pub(super) fn advanced_prefix_items() -> Vec<Setting> {
        Vec::new()
    }

    pub(super) fn advanced_suffix_items() -> Vec<Setting> {
        Vec::new()
    }

    pub(super) fn export_default_item() -> Option<Setting> {
        None
    }

    pub(super) fn import_export_extra_section(
        _export_group: fn(&'static str, Vec<Setting>) -> Section,
    ) -> Option<Section> {
        None
    }

    pub(super) fn subpage_sections(_entry: Setting) -> Option<Vec<Section>> {
        None
    }

    pub(super) fn extend_template_items(_items: &mut Vec<Setting>) {}

    pub(super) fn extend_search_subpages(_page: SettingsPage, _sections: &mut Vec<Section>) {}
}
