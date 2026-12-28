//! 设置项的显示名称、说明文案、控件种类与离散选项文案映射。

use plinth_config::Motion;
use plinth_i18n::t;

use super::{Setting, SettingControl};

#[cfg(not(target_arch = "wasm32"))]
use super::DesktopSetting;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;

impl Setting {
    /// 子页面滚动条的会话内标识，无需依赖枚举的内存布局。
    pub(crate) fn scroll_key(self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut key = DefaultHasher::new();
        self.hash(&mut key);
        key.finish()
    }

    /// 返回设置项左侧显示的名称。
    pub fn label(self) -> &'static str {
        match self {
            Setting::Language => t!("settings-language"),
            Setting::RestoreWindow => t!("settings-restore-window"),
            Setting::DeveloperMode => t!("settings-developer-mode"),
            Setting::MarkdownLayoutGuides => t!("settings-markdown-layout-guides"),
            Setting::RemoteImages => t!("settings-remote-images"),
            Setting::UiZoom => t!("settings-ui-zoom"),
            Setting::StatusBarMode => t!("settings-status-bar-mode"),
            Setting::StatusBarReadTime => t!("settings-status-bar-read-time"),
            Setting::StatusBarAutoFade => t!("settings-status-bar-auto-fade"),
            Setting::TextDirection => t!("settings-text-direction"),
            Setting::LayoutPreset => t!("settings-layout-preset"),
            Setting::TabBarMode => t!("settings-tab-bar-mode"),
            Setting::EditorSurface => t!("settings-editor-surface"),
            Setting::SidebarSurface => t!("settings-sidebar-surface"),
            Setting::TabStyle => t!("settings-tab-style"),
            Setting::IconStyle => t!("settings-icon-style"),
            Setting::FileIcons | Setting::FileIconThemes => t!("settings-file-icons"),
            Setting::HideMarkdownExt => t!("settings-hide-markdown-ext"),
            Setting::TreeMenuStyle => t!("settings-tree-menu-style"),
            Setting::AppMenuButton => t!("settings-app-menu-button"),
            Setting::MarkdownHideSyntax => t!("settings-markdown-hide-syntax"),
            Setting::SelectionToolbar => t!("settings-selection-toolbar"),
            Setting::MarkdownAutoPair => t!("settings-markdown-auto-pair"),
            Setting::MarkdownShortcuts => t!("settings-markdown-shortcuts"),
            Setting::MarkdownTabEscape => t!("settings-markdown-tab-escape"),
            Setting::OpenFolder => t!("settings-open-folder"),
            Setting::DropFolder => t!("settings-drop-folder"),
            Setting::ImageWorkspaceOverride => t!("settings-workspace-image-folder"),
            Setting::ImageLocation => t!("settings-image-location"),
            Setting::ImageBase(location) => match location {
                plinth_editor::paste::ImageLocation::Document => t!("settings-image-document"),
                plinth_editor::paste::ImageLocation::DocumentFolder => {
                    t!("settings-image-document-folder")
                }
                plinth_editor::paste::ImageLocation::Workspace => t!("settings-image-workspace"),
                plinth_editor::paste::ImageLocation::WorkspaceFolder => {
                    t!("settings-image-workspace-folder")
                }
                plinth_editor::paste::ImageLocation::Custom => t!("settings-image-custom"),
            },
            Setting::ImageBrowse => t!("settings-default-file-location-choose"),
            Setting::ImageScope => t!("settings-image-scope"),
            Setting::ImageLinkPreview => t!("settings-image-link-preview"),
            Setting::ImageSavePreview => t!("settings-image-save-preview"),
            Setting::ImageAskName => t!("settings-image-ask-name"),
            Setting::ImageSyntax => t!("settings-image-syntax"),
            Setting::ImageAlt => t!("settings-image-alt"),
            Setting::ImageFolder => t!("settings-image-folder"),
            Setting::ImageHost(field) => field.label(),
            Setting::ImageName => t!("settings-image-name"),
            Setting::MarkdownDropFileAction => t!("settings-drop-file-action"),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::Desktop(desktop) => desktop::label(desktop),
            Setting::SyncConflictPolicy => t!("settings-sync-conflict-policy"),
            Setting::WorkspaceConfig => t!("settings-workspace-config"),
            Setting::ImportLocalizeImages => t!("settings-import-localize-images"),
            Setting::ImportOpenAfter => t!("settings-import-open-after"),
            Setting::ExportPreset => t!("settings-export-preset"),
            Setting::ExportPdfPageSize => t!("settings-export-pdf-page-size"),
            Setting::ExportHtmlInlineAssets => t!("settings-export-html-inline-assets"),
            Setting::ExportMarkdownFrontMatter => t!("settings-export-markdown-front-matter"),
            Setting::Theme => t!("settings-theme"),
            Setting::LightTheme => t!("settings-light-theme"),
            Setting::DarkTheme => t!("settings-dark-theme"),
            Setting::ThemePalette { .. }
            | Setting::ThemeOption(plinth_theme::ThemeOption::Colorway) => {
                t!("settings-theme-colorway")
            }
            Setting::ThemeOption(plinth_theme::ThemeOption::Rhythm) => t!("settings-theme-rhythm"),
            Setting::ThemeGroup { .. } => t!("settings-theme-option"),
            Setting::StatusBarSettings => t!("settings-status-bar-entry"),
            Setting::MotionSettings => t!("settings-motion-entry"),
            Setting::AdvancedSettings => t!("settings-advanced-entry"),
            Setting::ThemeStudio => t!("settings-theme-studio"),
            Setting::QuickFont(slot) if slot.cjk() => t!("settings-font-cjk"),
            Setting::QuickFont(_) => t!("settings-font-western"),
            Setting::UiFont => t!("settings-ui-font"),
            Setting::BodyFont => t!("settings-body-font"),
            Setting::HeadingFont => t!("settings-heading-font"),
            Setting::CodeFont => t!("settings-code-font"),
            Setting::MarkdownFontSize => t!("settings-markdown-font-size"),
            Setting::BodyFontWeight => t!("settings-body-font-weight"),
            Setting::LineHeight => t!("settings-line-height"),
            Setting::LetterSpacing => t!("settings-letter-spacing"),
            Setting::ContentWidth => t!("settings-content-width"),
            Setting::ParagraphSpacing => t!("settings-paragraph-spacing"),
            Setting::FirstLineIndent => t!("settings-first-line-indent"),
            Setting::EditorFont => t!("settings-editor-font"),
            Setting::EditorSize => t!("settings-editor-size"),
            Setting::TabWidth => t!("settings-tab-width"),
            Setting::DefaultLineEnding => t!("settings-default-eol"),
            Setting::AutoSave => t!("settings-auto-save"),
            Setting::SaveOnSwitch => t!("settings-save-on-switch"),
            Setting::FileSwitch(item) => item.label(),
            Setting::StartupBehavior => t!("settings-startup-behavior"),
            Setting::DefaultFileLocation => t!("settings-default-file-location"),
            Setting::WordWrap => t!("settings-word-wrap"),
            Setting::LineNumbers => t!("settings-line-numbers"),
            Setting::DiffInline => t!("settings-diff-inline"),
            Setting::ExperimentalExtensions => t!("settings-experimental-extensions"),
            Setting::ExtensionsDirectory => t!("settings-extensions-directory"),
            Setting::ExtensionsReload => t!("settings-extensions-reload"),
            Setting::Outline => t!("settings-outline"),
            Setting::CompactFolders => t!("settings-compact-folders"),
            Setting::FilesVisibility => t!("settings-files-visibility"),
            Setting::ShowHiddenFiles => t!("workspace-tree-show-hidden"),
            Setting::FilesRespectGitignore => t!("settings-files-respect-gitignore"),
            Setting::FilesFilterMode => t!("settings-files-filter-mode"),
            Setting::FilesShowNotes => t!("settings-files-show-notes"),
            Setting::FilesShowAttachments => t!("settings-files-show-attachments"),
            Setting::FilesShowConfig => t!("settings-files-show-config"),
            Setting::FilesShowCode => t!("settings-files-show-code"),
            Setting::FilesCustomFormats => t!("settings-files-custom-formats"),
            Setting::FilesExclude => t!("settings-files-exclude"),
            Setting::TemplatesFolder => t!("settings-templates-folder"),
            Setting::TemplateDateFormat => t!("settings-template-date-format"),
            Setting::TemplateTimeFormat => t!("settings-template-time-format"),
            Setting::OpenTemplatesFolder => t!("settings-open-templates-folder"),
            Setting::DefaultMarkdownApp => t!("settings-default-markdown-app"),
            Setting::MarkdownLineNumbers => t!("settings-markdown-line-numbers"),
            Setting::MarkdownCodeLineNumbers => t!("settings-markdown-code-line-numbers"),
            Setting::MarkdownPreserveLineBreaks => t!("settings-markdown-preserve-line-breaks"),
            Setting::MarkdownFocus => t!("settings-markdown-focus"),
            Setting::MarkdownTypewriter => t!("settings-markdown-typewriter"),
            Setting::CheckUpdates => t!("settings-check-updates"),
            Setting::UpdateChannel => t!("settings-update-channel"),
            Setting::Version => t!("settings-version"),
            Setting::Website => t!("settings-website"),
            Setting::Documentation => t!("settings-documentation"),
            Setting::Updates => t!("settings-updates"),
            Setting::ReleaseNotes => t!("settings-release-notes"),
            Setting::TerminalShell => t!("settings-terminal-shell"),
            Setting::TerminalPosition => t!("settings-terminal-position"),
            Setting::TerminalTabPosition => t!("settings-terminal-tab-position"),
            Setting::TerminalFont => t!("settings-terminal-font"),
            Setting::TerminalSize => t!("settings-terminal-size"),
            Setting::TerminalCopyOnSelect => t!("settings-terminal-copy-on-select"),
            Setting::TerminalConfirmClose => t!("settings-terminal-confirm-close"),
            Setting::TerminalPrompt => t!("settings-terminal-prompt"),
            Setting::TerminalShellIntegration => t!("settings-terminal-shell-integration"),
            Setting::TerminalApplicationPriority => t!("settings-terminal-application-priority"),
            Setting::TerminalOptionAsMeta => t!("settings-terminal-option-as-meta"),
            Setting::NetworkProxy => t!("settings-network-proxy"),
            Setting::ResetWarnings => t!("settings-reset-warnings"),
            Setting::QuickLook => t!("settings-quick-look"),
            Setting::FinderService => t!("settings-finder-service"),
            Setting::TerminalModule => t!("settings-enable-terminal-module"),
            Setting::KeySearch => t!("settings-key-search"),
            Setting::ExternalFileOpen => t!("settings-external-file-open"),
            Setting::QuitOnLastWindowClose => t!("settings-quit-on-last-window"),
            Setting::WordCountUnit => t!("settings-status-bar-word-count-display"),
            Setting::UiAnimations => t!("settings-ui-animations"),
            Setting::Motion(effect) => match effect {
                Motion::ScrollBounce => t!("settings-motion-scroll-bounce"),
                Motion::SmoothScroll => t!("settings-motion-smooth-scroll"),
                Motion::CaretGlide => t!("settings-motion-caret-glide"),
                Motion::TableDrag => t!("settings-motion-table-drag"),
                Motion::Reorder => t!("settings-motion-reorder"),
                Motion::Highlight => t!("settings-motion-highlight"),
                Motion::Fold => t!("settings-motion-fold"),
                Motion::Sidebar => t!("settings-motion-sidebar"),
            },
            Setting::SidebarVibrancy => t!("settings-sidebar-vibrancy"),
            Setting::SidebarTransparency => t!("settings-sidebar-transparency"),
            Setting::AutoSpaceCjk => t!("settings-auto-space-cjk"),
            Setting::AutoPairCjk => t!("settings-auto-pair-cjk"),
            Setting::CornerQuotes => t!("settings-corner-quotes"),
            Setting::CjkShortcuts => t!("settings-cjk-shortcuts"),
            Setting::MarkdownSmartQuotes => t!("settings-markdown-smart-quotes"),
            Setting::MarkdownSmartDashes => t!("settings-markdown-smart-dashes"),
            Setting::MarkdownTextReplacements => t!("settings-markdown-text-replacements"),
            Setting::MarkdownTypewriterSyncFocus => t!("settings-typewriter-sync-focus"),
            Setting::MarkdownLinkClick => t!("settings-link-click"),
            Setting::MarkdownCopyAsMarkdown => t!("settings-copy-as-markdown"),
            Setting::MarkdownPasteHtmlAsMarkdown => t!("settings-paste-html-as-markdown"),
            Setting::SpellCheck => t!("settings-spell-check"),
            Setting::SpellAutoCorrect => t!("settings-spell-auto-correct"),
            Setting::SpellCheckDictionary => t!("settings-spell-dict"),
            Setting::MarkdownStrictMode => t!("settings-markdown-strict-mode"),
            Setting::MarkdownBulletMarker => t!("settings-markdown-bullet-marker"),
            Setting::MarkdownFrontMatterView => t!("settings-markdown-front-matter-view"),
            Setting::MarkdownHideEmptyFrontMatter => {
                t!("settings-markdown-hide-empty-front-matter")
            }
            Setting::MarkdownExtHighlight => t!("settings-markdown-ext-highlight"),
            Setting::MarkdownExtSuperSub => t!("settings-markdown-ext-super-sub"),
            Setting::MarkdownExtWikiLinks => t!("settings-markdown-ext-wiki-links"),
            Setting::MarkdownExtFootnotes => t!("settings-markdown-ext-footnotes"),
            Setting::MarkdownExtCallouts => t!("settings-markdown-ext-callouts"),
            Setting::MarkdownExtComments => t!("settings-markdown-ext-comments"),
            Setting::MarkdownCodeWordWrap => t!("settings-markdown-code-word-wrap"),
            Setting::MarkdownMathEnabled => t!("settings-markdown-math-enabled"),
            Setting::MarkdownMathSingleDollar => t!("settings-markdown-math-single-dollar"),
            Setting::MarkdownMathLatexDelimiters => {
                t!("settings-markdown-math-latex-delimiters")
            }
            Setting::MarkdownTaskStrikethrough => t!("settings-markdown-task-strikethrough"),
            Setting::MarkdownExtEmoji => t!("settings-markdown-ext-emoji"),
            Setting::MarkdownExtAutolink => t!("settings-markdown-ext-autolink"),
            Setting::MarkdownExtToc => t!("settings-markdown-ext-toc"),
            Setting::MarkdownTableHorizontalScroll => {
                t!("settings-markdown-table-horizontal-scroll")
            }
            Setting::MarkdownMathAlign => t!("settings-markdown-math-align"),
            Setting::MarkdownMermaidEnabled => t!("settings-markdown-mermaid-enabled"),
            Setting::MarkdownDiagramCollapseTall => {
                t!("settings-markdown-diagram-collapse-tall")
            }
            Setting::NewDocDefaultH1 => t!("settings-new-doc-default-h1"),
            Setting::CollapseTallBlocks => t!("settings-collapse-tall-blocks"),
            Setting::HeadingShortcutsTypora => t!("settings-heading-shortcuts-typora"),
            Setting::MarkdownCollapsibleHeadings => t!("settings-markdown-collapsible-headings"),
            Setting::MarkdownDragHeadingSection => t!("settings-markdown-drag-heading-section"),
            Setting::SidebarDensity => t!("settings-sidebar-density"),
            Setting::ConfirmDelete => t!("settings-confirm-delete"),
            Setting::TrashDestination => t!("settings-trash-destination"),
            Setting::DefaultFileExtension => t!("settings-default-file-extension"),
            Setting::DefaultFileName => t!("settings-default-file-name"),
            Setting::FileTreeSortOrder => t!("settings-tree-sort-order"),
            Setting::ClearRecentFiles => t!("settings-clear-recent"),
            Setting::AutoUpdateLinksOnRename => t!("settings-auto-update-links"),
            Setting::ImageInsertAction => t!("settings-image-insert-action"),
            Setting::ImageRelativePath => t!("settings-image-path-style"),
            Setting::ImageEscapeUrl => t!("settings-image-escape-url"),
            Setting::ImageLocalizeRemote => t!("settings-image-localize-remote"),
            Setting::ImageDetails => t!("settings-image-details"),
            Setting::ImageUploads => t!("settings-image-uploads"),
            Setting::SyncProfileForm => t!("settings-sync-profile-form"),
            Setting::SyncStatusOverview => t!("settings-sync-status-overview"),
            Setting::ExportAfterAction => t!("settings-export-after-action"),
            Setting::ExportPdfOutline => t!("settings-export-pdf-outline"),
            Setting::ExportPdfHeaderFooter => t!("settings-export-pdf-header-footer"),
            Setting::ExportImageScale => t!("settings-export-image-scale"),
            Setting::ExportMarkdownWikilinks => t!("settings-export-markdown-wikilinks"),
            Setting::ExportPresetsManager => t!("settings-export-presets-manager"),
            Setting::ExportSubpagePreset => t!("settings-export-subpage-preset"),
            Setting::ExportSubpageName => t!("settings-export-subpage-name"),
            Setting::ExportSubpageApply => t!("settings-export-subpage-apply"),
            Setting::ExportSubpageDuplicate => t!("settings-export-subpage-duplicate"),
            Setting::ExportSubpageDelete => t!("settings-export-subpage-delete"),
            Setting::ExportSubpagePdfPageSize => t!("settings-export-pdf-page-size"),
            Setting::ExportSubpagePdfOutline => t!("settings-export-pdf-outline"),
            Setting::ExportSubpagePdfHeaderFooter => t!("settings-export-pdf-header-footer"),
            Setting::ExportSubpageImageScale => t!("settings-export-image-scale"),
            Setting::ExportSubpageHtmlInlineAssets => t!("settings-export-html-inline-assets"),
            Setting::ExportSubpageMarkdownFrontMatter => {
                t!("settings-export-markdown-front-matter")
            }
            Setting::ExportSubpageMarkdownWikilinks => t!("settings-export-markdown-wikilinks"),
            Setting::SyncFormWorkspace => t!("settings-sync-form-workspace"),
            Setting::SyncFormEnabled => t!("settings-sync-form-enabled"),
            Setting::SyncFormChannel => t!("settings-sync-form-channel"),
            Setting::SyncFormRemoteUrl => t!("settings-sync-form-remote-url"),
            Setting::SyncFormBucketOrRepo => t!("settings-sync-form-bucket-or-repo"),
            Setting::SyncFormPrefixOrBranch => t!("settings-sync-form-prefix-or-branch"),
            Setting::SyncFormRegion => t!("settings-sync-form-region"),
            Setting::SyncFormE2ee => t!("settings-sync-form-e2ee"),
            Setting::SyncFormSave => t!("settings-sync-form-save"),
            Setting::SyncFormRemove => t!("settings-sync-form-remove"),
            Setting::CopyDiagnostics => t!("settings-copy-diagnostics"),
            Setting::OpenLogsDirectory => t!("settings-open-logs-dir"),
        }
    }

    /// 返回名称下方的说明文字；没有说明时返回 `None`。
    pub fn description(self, extensions_enabled: bool) -> Option<&'static str> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Setting::Desktop(desktop) => desktop::description(desktop),
            Setting::Language if cfg!(target_os = "macos") => {
                Some(t!("settings-language-menu-desc"))
            }
            Setting::RemoteImages => Some(t!("settings-remote-images-desc")),
            Setting::AppMenuButton => Some(t!("settings-app-menu-button-desc")),
            Setting::MarkdownHideSyntax => Some(t!("settings-markdown-hide-syntax-desc")),
            Setting::SelectionToolbar => Some(t!("settings-selection-toolbar-desc")),
            Setting::MarkdownAutoPair => Some(t!("settings-markdown-auto-pair-desc")),
            Setting::MarkdownShortcuts => Some(t!("settings-markdown-shortcuts-desc")),
            Setting::MarkdownTabEscape => Some(t!("settings-markdown-tab-escape-desc")),
            Setting::MarkdownCodeLineNumbers => {
                Some(t!("settings-markdown-code-line-numbers-desc"))
            }
            Setting::MarkdownPreserveLineBreaks => {
                Some(t!("settings-markdown-preserve-line-breaks-desc"))
            }
            Setting::OpenFolder => Some(t!("settings-open-folder-desc")),
            Setting::DropFolder => Some(t!("settings-drop-folder-desc")),
            Setting::ImageFolder => Some(t!("settings-image-folder-desc")),
            Setting::ImageWorkspaceOverride => Some(t!("settings-workspace-image-folder-desc")),

            Setting::ImageHost(field) => field.description(),
            Setting::ImageName => Some(t!("settings-image-name-desc")),
            Setting::MarkdownDropFileAction if cfg!(target_os = "macos") => {
                Some(t!("settings-drop-file-action-desc-macos"))
            }
            Setting::MarkdownDropFileAction => Some(t!("settings-drop-file-action-desc")),
            Setting::SyncConflictPolicy => Some(t!("settings-sync-conflict-policy-desc")),
            Setting::WorkspaceConfig => Some(t!("settings-workspace-config-path")),
            Setting::ImportLocalizeImages => Some(t!("settings-import-localize-images-desc")),
            Setting::ImportOpenAfter => Some(t!("settings-import-open-after-desc")),
            Setting::ExportPreset => Some(t!("settings-export-preset-desc")),
            Setting::ExportPdfPageSize => Some(t!("settings-export-pdf-page-size-desc")),
            Setting::ExportHtmlInlineAssets => Some(t!("settings-export-html-inline-assets-desc")),
            Setting::ExportMarkdownFrontMatter => {
                Some(t!("settings-export-markdown-front-matter-desc"))
            }
            Setting::TerminalModule => Some(t!("settings-terminal-module-desc")),
            Setting::UiAnimations => Some(t!("settings-ui-animations-desc")),
            Setting::Motion(effect) => Some(match effect {
                Motion::ScrollBounce => t!("settings-motion-scroll-bounce-desc"),
                Motion::SmoothScroll => t!("settings-motion-smooth-scroll-desc"),
                Motion::CaretGlide => t!("settings-motion-caret-glide-desc"),
                Motion::TableDrag => t!("settings-motion-table-drag-desc"),
                Motion::Reorder => t!("settings-motion-reorder-desc"),
                Motion::Highlight => t!("settings-motion-highlight-desc"),
                Motion::Fold => t!("settings-motion-fold-desc"),
                Motion::Sidebar => t!("settings-motion-sidebar-desc"),
            }),
            Setting::LayoutPreset => Some(t!("settings-layout-preset-desc")),
            Setting::TabBarMode => Some(t!("settings-tab-bar-mode-desc")),
            Setting::EditorSurface => Some(t!("settings-editor-surface-desc")),
            Setting::SidebarSurface => Some(t!("settings-sidebar-surface-desc")),
            Setting::TabStyle => Some(t!("settings-tab-style-desc")),
            Setting::IconStyle => Some(t!("settings-icon-style-desc")),
            Setting::FileIcons | Setting::FileIconThemes => Some(t!("settings-file-icons-desc")),
            Setting::HideMarkdownExt => Some(t!("settings-hide-markdown-ext-desc")),
            Setting::TreeMenuStyle => Some(t!("settings-tree-menu-style-desc")),
            Setting::AutoSave => Some(t!("settings-auto-save-desc")),
            Setting::SaveOnSwitch => Some(t!("settings-save-on-switch-desc")),
            Setting::FileSwitch(item) => Some(item.description()),
            Setting::TabWidth => Some(t!("settings-tab-width-desc")),
            Setting::DefaultLineEnding => Some(t!("settings-default-eol-desc")),
            Setting::StartupBehavior => Some(t!("settings-startup-behavior-desc")),
            Setting::DefaultFileLocation => Some(t!("settings-default-file-location-desc")),
            Setting::WordWrap => Some(t!("settings-word-wrap-desc")),
            Setting::Outline => Some(t!("settings-outline-desc")),
            Setting::CompactFolders => Some(t!("settings-compact-folders-desc")),
            Setting::FilesVisibility => Some(t!("settings-files-visibility-desc")),
            Setting::ShowHiddenFiles => Some(t!("settings-files-show-hidden-desc")),
            Setting::FilesRespectGitignore => Some(t!("settings-files-respect-gitignore-desc")),
            Setting::FilesFilterMode => Some(t!("settings-files-filter-mode-desc")),
            Setting::FilesShowNotes => Some(t!("settings-files-show-notes-desc")),
            Setting::FilesShowAttachments => Some(t!("settings-files-show-attachments-desc")),
            Setting::FilesShowConfig => Some(t!("settings-files-show-config-desc")),
            Setting::FilesShowCode => Some(t!("settings-files-show-code-desc")),
            Setting::FilesCustomFormats => Some(t!("settings-files-custom-formats-desc")),
            Setting::FilesExclude => Some(t!("settings-files-exclude-desc")),
            Setting::TemplatesFolder => Some(t!("settings-templates-folder-desc")),
            Setting::TemplateDateFormat => Some(t!("settings-template-date-format-desc")),
            Setting::TemplateTimeFormat => Some(t!("settings-template-time-format-desc")),
            Setting::OpenTemplatesFolder => Some(t!("settings-open-templates-folder-desc")),
            Setting::DefaultMarkdownApp => Some(t!("settings-default-markdown-app-desc")),
            Setting::LineNumbers => Some(t!("settings-line-numbers-desc")),
            Setting::DiffInline => Some(t!("settings-diff-inline-desc")),
            Setting::ExperimentalExtensions => Some(if !extensions_enabled {
                t!("plugin-off-detail")
            } else {
                t!("plugin-resource-mode")
            }),
            Setting::ExtensionsDirectory => Some(t!("settings-extensions-directory-desc")),
            Setting::ExtensionsReload => Some(t!("settings-extensions-reload-desc")),
            // 绘制时换成当前的更新状态（`UpdateState`）。
            Setting::Updates => Some(t!("settings-updates-off")),
            Setting::CheckUpdates => Some(t!("settings-check-updates-desc")),
            Setting::NetworkProxy => Some(t!("settings-network-proxy-desc")),
            Setting::ResetWarnings => Some(t!("settings-reset-warnings-desc")),
            Setting::QuickLook => Some(t!("settings-quick-look-desc")),
            Setting::FinderService => Some(t!("settings-finder-service-desc")),
            Setting::TerminalShell => Some(t!("settings-terminal-shell-desc")),
            Setting::TerminalCopyOnSelect => Some(t!("settings-terminal-copy-on-select-desc")),
            Setting::TerminalConfirmClose => Some(t!("settings-terminal-confirm-close-desc")),
            Setting::TerminalPrompt => Some(t!("settings-terminal-prompt-desc")),
            Setting::TerminalShellIntegration => {
                Some(t!("settings-terminal-shell-integration-desc"))
            }
            Setting::TerminalOptionAsMeta => Some(t!("settings-terminal-option-as-meta-desc")),
            Setting::TerminalApplicationPriority => {
                Some(t!("settings-terminal-application-priority-desc"))
            }
            Setting::ExternalFileOpen => Some(t!("settings-external-file-open-desc")),
            Setting::AutoSpaceCjk => Some(t!("settings-auto-space-cjk-desc")),
            Setting::AutoPairCjk => Some(t!("settings-auto-pair-cjk-desc")),
            Setting::CornerQuotes => Some(t!("settings-corner-quotes-desc")),
            Setting::CjkShortcuts => Some(t!("settings-cjk-shortcuts-desc")),
            Setting::MarkdownSmartQuotes => Some(t!("settings-markdown-smart-quotes-desc")),
            Setting::MarkdownSmartDashes => Some(t!("settings-markdown-smart-dashes-desc")),
            Setting::MarkdownTextReplacements => {
                Some(t!("settings-markdown-text-replacements-desc"))
            }
            Setting::MarkdownFocus => Some(t!("settings-markdown-focus-desc")),
            Setting::MarkdownTypewriterSyncFocus => Some(t!("settings-typewriter-sync-focus-desc")),
            Setting::MarkdownLinkClick if cfg!(target_os = "macos") => {
                Some(t!("settings-link-click-desc-macos"))
            }
            Setting::MarkdownLinkClick => Some(t!("settings-link-click-desc")),
            Setting::MarkdownCopyAsMarkdown => Some(t!("settings-copy-as-markdown-desc")),
            Setting::MarkdownPasteHtmlAsMarkdown => {
                Some(t!("settings-paste-html-as-markdown-desc"))
            }
            Setting::SpellCheck => Some(t!("settings-spell-check-desc")),
            Setting::SpellAutoCorrect => Some(t!("settings-spell-auto-correct-desc")),
            Setting::SpellCheckDictionary => Some(t!("settings-spell-dict-desc")),
            Setting::MarkdownStrictMode => Some(t!("settings-markdown-strict-mode-desc")),
            Setting::MarkdownBulletMarker => Some(t!("settings-markdown-bullet-marker-desc")),
            Setting::MarkdownFrontMatterView => {
                Some(t!("settings-markdown-front-matter-view-desc"))
            }
            Setting::MarkdownHideEmptyFrontMatter => {
                Some(t!("settings-markdown-hide-empty-front-matter-desc"))
            }
            Setting::MarkdownExtHighlight => Some(t!("settings-markdown-ext-highlight-desc")),
            Setting::MarkdownExtSuperSub => Some(t!("settings-markdown-ext-super-sub-desc")),
            Setting::MarkdownExtWikiLinks => Some(t!("settings-markdown-ext-wiki-links-desc")),
            Setting::MarkdownExtFootnotes => Some(t!("settings-markdown-ext-footnotes-desc")),
            Setting::MarkdownExtCallouts => Some(t!("settings-markdown-ext-callouts-desc")),
            Setting::MarkdownExtComments => Some(t!("settings-markdown-ext-comments-desc")),
            Setting::MarkdownCodeWordWrap => Some(t!("settings-markdown-code-word-wrap-desc")),
            Setting::MarkdownMathEnabled => Some(t!("settings-markdown-math-enabled-desc")),
            Setting::MarkdownMathSingleDollar => {
                Some(t!("settings-markdown-math-single-dollar-desc"))
            }
            Setting::MarkdownMathLatexDelimiters => {
                Some(t!("settings-markdown-math-latex-delimiters-desc"))
            }
            Setting::MarkdownTaskStrikethrough => {
                Some(t!("settings-markdown-task-strikethrough-desc"))
            }
            Setting::MarkdownExtEmoji => Some(t!("settings-markdown-ext-emoji-desc")),
            Setting::MarkdownExtAutolink => Some(t!("settings-markdown-ext-autolink-desc")),
            Setting::MarkdownExtToc => Some(t!("settings-markdown-ext-toc-desc")),
            Setting::MarkdownTableHorizontalScroll => {
                Some(t!("settings-markdown-table-horizontal-scroll-desc"))
            }
            Setting::MarkdownMathAlign => Some(t!("settings-markdown-math-align-desc")),
            Setting::MarkdownMermaidEnabled => Some(t!("settings-markdown-mermaid-enabled-desc")),
            Setting::MarkdownDiagramCollapseTall => {
                Some(t!("settings-markdown-diagram-collapse-tall-desc"))
            }
            Setting::SidebarVibrancy => Some(t!("settings-sidebar-vibrancy-desc")),
            Setting::ConfirmDelete => Some(t!("settings-confirm-delete-desc")),
            Setting::DeveloperMode => Some(t!("settings-developer-mode-desc")),
            Setting::MarkdownLayoutGuides => Some(t!("settings-markdown-layout-guides-desc")),
            Setting::TrashDestination => Some(t!("settings-trash-destination-desc")),
            Setting::DefaultFileExtension => Some(t!("settings-default-file-extension-desc")),
            Setting::DefaultFileName => Some(t!("settings-default-file-name-desc")),
            Setting::FileTreeSortOrder => Some(t!("settings-tree-sort-order-desc")),
            Setting::ClearRecentFiles => Some(t!("settings-clear-recent-desc")),
            Setting::AutoUpdateLinksOnRename => Some(t!("settings-auto-update-links-desc")),
            Setting::ImageInsertAction => Some(t!("settings-image-insert-action-desc")),
            Setting::ImageRelativePath => Some(t!("settings-image-path-style-desc")),
            Setting::ImageEscapeUrl => Some(t!("settings-image-escape-url-desc")),
            Setting::ImageLocalizeRemote => Some(t!("settings-image-localize-remote-desc")),
            Setting::SyncProfileForm => Some(t!("settings-sync-profile-form-desc")),
            Setting::SyncStatusOverview => Some(t!("settings-sync-status-overview-desc")),
            Setting::ExportAfterAction => Some(t!("settings-export-after-action-desc")),
            Setting::ExportPdfOutline => Some(t!("settings-export-pdf-outline-desc")),
            Setting::ExportPdfHeaderFooter => Some(t!("settings-export-pdf-header-footer-desc")),
            Setting::ExportImageScale => Some(t!("settings-export-image-scale-desc")),
            Setting::ExportMarkdownWikilinks => Some(t!("settings-export-markdown-wikilinks-desc")),
            Setting::ExportPresetsManager => Some(t!("settings-export-presets-manager-desc")),
            Setting::ExportSubpagePreset => Some(t!("settings-export-subpage-preset-desc")),
            Setting::ExportSubpageApply => Some(t!("settings-export-subpage-apply-desc")),
            Setting::WordCountUnit => Some(t!("settings-status-bar-word-count-display-desc")),
            Setting::StatusBarReadTime => Some(t!("settings-status-bar-read-time-desc")),
            Setting::StatusBarAutoFade => Some(t!("settings-status-bar-auto-fade-desc")),
            Setting::SyncFormWorkspace => Some(t!("settings-sync-form-workspace-desc")),
            Setting::SyncFormEnabled => Some(t!("settings-sync-form-enabled-desc")),
            Setting::SyncFormChannel => Some(t!("settings-sync-form-channel-desc")),
            Setting::SyncFormE2ee => Some(t!("settings-sync-form-e2ee-desc")),
            Setting::CopyDiagnostics => Some(t!("settings-copy-diagnostics-desc")),
            Setting::OpenLogsDirectory => Some(t!("settings-open-logs-dir-desc")),
            Setting::UpdateChannel => Some(t!("settings-update-channel-desc")),
            Setting::NewDocDefaultH1 => Some(t!("settings-new-doc-default-h1-desc")),
            Setting::CollapseTallBlocks => Some(t!("settings-collapse-tall-blocks-desc")),
            Setting::HeadingShortcutsTypora if cfg!(target_os = "macos") => {
                Some(t!("settings-heading-shortcuts-typora-desc-macos"))
            }
            Setting::HeadingShortcutsTypora => Some(t!("settings-heading-shortcuts-typora-desc")),
            Setting::MarkdownCollapsibleHeadings => {
                Some(t!("settings-markdown-collapsible-headings-desc"))
            }
            Setting::MarkdownDragHeadingSection => {
                Some(t!("settings-markdown-drag-heading-section-desc"))
            }
            Setting::SidebarDensity => Some(t!("settings-sidebar-density-desc")),
            Setting::ThemeOption(plinth_theme::ThemeOption::Rhythm) => {
                Some(t!("settings-theme-rhythm-desc"))
            }
            Setting::StatusBarSettings => Some(t!("settings-status-bar-entry-desc")),
            Setting::MotionSettings => Some(t!("settings-motion-entry-desc")),
            Setting::AdvancedSettings => Some(t!("settings-advanced-entry-desc")),
            Setting::ThemeStudio => Some(t!("settings-theme-studio-desc")),
            _ => None,
        }
    }

    /// 是否进入字体与降级链二级页面。
    pub const fn opens_font_subpage(self) -> bool {
        matches!(
            self,
            Setting::UiFont | Setting::BodyFont | Setting::HeadingFont | Setting::CodeFont
        )
    }

    /// 是否属于「同步通道表单」二级页内受当前工作区托管条件约束的输入控件。
    #[cfg(feature = "experimental-modules")]
    pub const fn is_sync_form_input(self) -> bool {
        matches!(
            self,
            Setting::SyncFormEnabled
                | Setting::SyncFormChannel
                | Setting::SyncFormRemoteUrl
                | Setting::SyncFormBucketOrRepo
                | Setting::SyncFormPrefixOrBranch
                | Setting::SyncFormRegion
                | Setting::SyncFormE2ee
        )
    }

    /// 该步进器控件是否支持点击中间数值区域直接键入编辑。
    pub fn stepper_editable(self) -> bool {
        matches!(
            self,
            Setting::MarkdownFontSize
                | Setting::LineHeight
                | Setting::ParagraphSpacing
                | Setting::LetterSpacing
                | Setting::EditorSize
                | Setting::TerminalSize
                | Setting::TabWidth
        )
    }

    /// 返回设置项右侧的控件种类。
    pub fn control(self) -> SettingControl {
        match self {
            Setting::EditorFont | Setting::TerminalFont => SettingControl::Font,
            Setting::EditorSize | Setting::TerminalSize | Setting::TabWidth | Setting::UiZoom => {
                SettingControl::Stepper
            }
            Setting::SidebarTransparency
            | Setting::MarkdownFontSize
            | Setting::BodyFontWeight
            | Setting::LineHeight
            | Setting::ParagraphSpacing
            | Setting::LetterSpacing
            | Setting::ContentWidth => SettingControl::Slider,
            Setting::ImageHost(field) => field.control(),
            Setting::ImageFolder
            | Setting::ImageName
            | Setting::FilesExclude
            | Setting::FilesCustomFormats
            | Setting::TemplatesFolder
            | Setting::TemplateDateFormat
            | Setting::TemplateTimeFormat
            | Setting::SpellCheckDictionary
            | Setting::ExportSubpageName
            | Setting::SyncFormRemoteUrl
            | Setting::SyncFormBucketOrRepo
            | Setting::SyncFormPrefixOrBranch
            | Setting::SyncFormRegion => SettingControl::Text,
            #[cfg(not(target_arch = "wasm32"))]
            Setting::Desktop(desktop) => desktop::control(desktop),
            Setting::Theme
            | Setting::FirstLineIndent
            | Setting::LayoutPreset
            | Setting::TabBarMode
            | Setting::EditorSurface
            | Setting::SidebarSurface
            | Setting::TabStyle
            | Setting::IconStyle
            | Setting::FileIcons
            | Setting::FilesVisibility
            | Setting::FilesFilterMode
            | Setting::TreeMenuStyle
            | Setting::DefaultLineEnding
            | Setting::MarkdownFocus
            | Setting::MarkdownLinkClick
            | Setting::MarkdownFrontMatterView
            | Setting::MarkdownBulletMarker
            | Setting::MarkdownMathAlign
            | Setting::TrashDestination
            | Setting::DefaultFileExtension
            | Setting::DefaultFileName
            | Setting::AutoUpdateLinksOnRename
            | Setting::ImageSyntax
            | Setting::ImageAlt
            | Setting::ImageInsertAction
            | Setting::ImageRelativePath
            | Setting::SyncConflictPolicy
            | Setting::SyncFormChannel
            | Setting::ExportAfterAction
            | Setting::ExportPdfPageSize
            | Setting::ExportImageScale
            | Setting::ExportMarkdownFrontMatter
            | Setting::ExportSubpagePdfPageSize
            | Setting::ExportSubpageImageScale
            | Setting::ExportSubpageMarkdownFrontMatter
            | Setting::StatusBarMode
            | Setting::TextDirection
            | Setting::TerminalPosition
            | Setting::TerminalTabPosition
            | Setting::UpdateChannel
            | Setting::SidebarDensity
            | Setting::LineNumbers => SettingControl::Segmented,
            Setting::ThemePalette { .. } => SettingControl::Choice,
            Setting::LightTheme
            | Setting::DarkTheme
            | Setting::ThemeOption(_)
            | Setting::ThemeGroup { toggle: false, .. } => SettingControl::Choice,
            Setting::ThemeGroup { toggle: true, .. } => SettingControl::Switch,
            Setting::RestoreWindow
            | Setting::RemoteImages
            | Setting::DeveloperMode
            | Setting::MarkdownLayoutGuides
            | Setting::StatusBarReadTime
            | Setting::StatusBarAutoFade
            | Setting::AppMenuButton
            | Setting::HideMarkdownExt
            | Setting::ShowHiddenFiles
            | Setting::FilesRespectGitignore
            | Setting::FilesShowNotes
            | Setting::FilesShowAttachments
            | Setting::FilesShowConfig
            | Setting::FilesShowCode
            | Setting::MarkdownHideSyntax
            | Setting::SelectionToolbar
            | Setting::MarkdownAutoPair
            | Setting::MarkdownShortcuts
            | Setting::MarkdownTabEscape
            | Setting::AutoSave
            | Setting::SaveOnSwitch
            | Setting::FileSwitch(_)
            | Setting::ConfirmDelete
            | Setting::CompactFolders
            | Setting::WordWrap
            | Setting::Outline
            | Setting::DiffInline
            | Setting::UiAnimations
            | Setting::Motion(_)
            | Setting::SidebarVibrancy
            | Setting::ExperimentalExtensions
            | Setting::QuitOnLastWindowClose
            | Setting::MarkdownLineNumbers
            | Setting::MarkdownCodeLineNumbers
            | Setting::MarkdownPreserveLineBreaks
            | Setting::MarkdownStrictMode
            | Setting::MarkdownHideEmptyFrontMatter
            | Setting::MarkdownExtHighlight
            | Setting::MarkdownExtSuperSub
            | Setting::MarkdownExtWikiLinks
            | Setting::MarkdownExtFootnotes
            | Setting::MarkdownExtCallouts
            | Setting::MarkdownExtComments
            | Setting::MarkdownCodeWordWrap
            | Setting::MarkdownMathEnabled
            | Setting::MarkdownMathSingleDollar
            | Setting::MarkdownMathLatexDelimiters
            | Setting::MarkdownTaskStrikethrough
            | Setting::MarkdownExtEmoji
            | Setting::MarkdownExtAutolink
            | Setting::MarkdownExtToc
            | Setting::MarkdownTableHorizontalScroll
            | Setting::MarkdownMermaidEnabled
            | Setting::MarkdownDiagramCollapseTall
            | Setting::NewDocDefaultH1
            | Setting::CollapseTallBlocks
            | Setting::HeadingShortcutsTypora
            | Setting::MarkdownCollapsibleHeadings
            | Setting::MarkdownDragHeadingSection
            | Setting::MarkdownTypewriter
            | Setting::MarkdownTypewriterSyncFocus
            | Setting::AutoSpaceCjk
            | Setting::AutoPairCjk
            | Setting::CornerQuotes
            | Setting::CjkShortcuts
            | Setting::MarkdownSmartQuotes
            | Setting::MarkdownSmartDashes
            | Setting::MarkdownTextReplacements
            | Setting::MarkdownCopyAsMarkdown
            | Setting::MarkdownPasteHtmlAsMarkdown
            | Setting::SpellCheck
            | Setting::SpellAutoCorrect
            | Setting::CheckUpdates
            | Setting::TerminalModule
            | Setting::TerminalCopyOnSelect
            | Setting::TerminalConfirmClose
            | Setting::TerminalPrompt
            | Setting::TerminalShellIntegration
            | Setting::TerminalApplicationPriority
            | Setting::ImportLocalizeImages
            | Setting::ImageAskName
            | Setting::ImageLocalizeRemote
            | Setting::ImageEscapeUrl
            | Setting::ImportOpenAfter
            | Setting::ExportHtmlInlineAssets
            | Setting::ExportPdfOutline
            | Setting::ExportPdfHeaderFooter
            | Setting::ExportMarkdownWikilinks
            | Setting::ExportSubpagePdfOutline
            | Setting::ExportSubpagePdfHeaderFooter
            | Setting::ExportSubpageHtmlInlineAssets
            | Setting::ExportSubpageMarkdownWikilinks
            | Setting::SyncFormEnabled
            | Setting::SyncFormE2ee => SettingControl::Switch,
            Setting::TerminalShell | Setting::NetworkProxy => SettingControl::Command,
            Setting::QuickFont(_)
            | Setting::UiFont
            | Setting::BodyFont
            | Setting::HeadingFont
            | Setting::CodeFont
            | Setting::WordCountUnit
            | Setting::TerminalOptionAsMeta
            | Setting::StartupBehavior
            | Setting::ImageBase(_)
            | Setting::ImageDetails
            | Setting::ImageUploads
            | Setting::ImageLocation
            | Setting::StatusBarSettings
            | Setting::MotionSettings
            | Setting::AdvancedSettings
            | Setting::DefaultFileLocation
            | Setting::MarkdownDropFileAction
            | Setting::FileIconThemes
            | Setting::FileTreeSortOrder
            | Setting::ExternalFileOpen
            | Setting::Language
            | Setting::OpenFolder
            | Setting::DropFolder
            | Setting::ExportPreset
            | Setting::ExportSubpagePreset => SettingControl::Choice,
            Setting::KeySearch => SettingControl::Search,
            Setting::ImageSavePreview
            | Setting::ImageLinkPreview
            | Setting::Version
            | Setting::SyncStatusOverview
            | Setting::SyncFormWorkspace => SettingControl::CopyValue,
            Setting::ReleaseNotes | Setting::Website | Setting::Documentation => {
                SettingControl::Link
            }
            Setting::Updates
            | Setting::DefaultMarkdownApp
            | Setting::ResetWarnings
            | Setting::QuickLook
            | Setting::FinderService
            | Setting::WorkspaceConfig
            | Setting::ImageScope
            | Setting::ImageBrowse
            | Setting::ImageWorkspaceOverride
            | Setting::ClearRecentFiles
            | Setting::OpenTemplatesFolder
            | Setting::CopyDiagnostics
            | Setting::OpenLogsDirectory
            | Setting::ExtensionsDirectory
            | Setting::ExtensionsReload
            | Setting::ExportPresetsManager
            | Setting::ExportSubpageApply
            | Setting::ExportSubpageDuplicate
            | Setting::ExportSubpageDelete
            | Setting::SyncProfileForm
            | Setting::SyncFormSave
            | Setting::SyncFormRemove
            | Setting::ThemeStudio => SettingControl::Button,
        }
    }
}

/// 返回「Markdown 预览正文宽度」中选项 `choice` 的名字。
pub fn text_width_label(choice: plinth_config::TextWidth) -> &'static str {
    use plinth_config::TextWidth::{Full, Narrow, Standard, Wide};
    match choice {
        Narrow => t!("settings-text-width-narrow"),
        Standard => t!("settings-text-width-standard"),
        Wide => t!("settings-text-width-wide"),
        Full => t!("settings-text-width-full"),
    }
}

/// 返回「启动选项」设置中选项 `choice` 的名字。
pub fn startup_behavior_label(choice: plinth_config::StartupBehavior) -> &'static str {
    use plinth_config::StartupBehavior::{RestoreFilesAndFolders, RestoreFolders, StartPage};
    match choice {
        StartPage => t!("settings-startup-behavior-start-page"),
        RestoreFolders => t!("settings-startup-behavior-restore-folders"),
        RestoreFilesAndFolders => t!("settings-startup-behavior-restore-files-and-folders"),
    }
}

/// 返回「拖入普通文件到正文」设置中选项 `choice` 的显示文字。
pub fn drop_file_action_label(choice: plinth_config::DropFileAction) -> &'static str {
    use plinth_config::DropFileAction::{Ask, InsertLink, Open};

    match choice {
        Open => t!("settings-drop-file-action-open"),
        InsertLink => t!("settings-drop-file-action-insert-link"),
        Ask => t!("settings-drop-file-action-ask"),
    }
}

/// 返回「Meta 键」设置中选项 `choice` 的名字。
pub fn option_as_meta_label(choice: plinth_config::OptionAsMeta) -> &'static str {
    use plinth_config::OptionAsMeta::{Both, Left, None, Right};
    match choice {
        Left => t!("settings-terminal-option-as-meta-left"),
        Right => t!("settings-terminal-option-as-meta-right"),
        Both => t!("settings-terminal-option-as-meta-both"),
        None => t!("settings-terminal-option-as-meta-none"),
    }
}

/// 返回「字体大小 / 正文字号」中「跟随主题」以外的「字数统计单位」选项名称。
pub fn word_count_unit_label(choice: plinth_config::WordCountUnit) -> &'static str {
    use plinth_config::WordCountUnit::{Characters, CharactersWithSpaces, Words};
    match choice {
        Words => t!("settings-word-count-words"),
        Characters => t!("settings-word-count-chars"),
        CharactersWithSpaces => t!("settings-word-count-chars-spaces"),
    }
}

/// 返回「PDF 默认纸张尺寸」选项 `choice` 的显示文字。
pub fn pdf_page_size_label(choice: plinth_config::PdfPageSize) -> &'static str {
    use plinth_config::PdfPageSize::{A4, A5, Letter};
    match choice {
        A4 => t!("settings-export-pdf-a4"),
        Letter => t!("settings-export-pdf-letter"),
        A5 => t!("settings-export-pdf-a5"),
    }
}

/// 返回「导出 Markdown YAML Front Matter」选项 `choice` 的显示文字。
pub fn front_matter_export_label(choice: plinth_config::FrontMatterExport) -> &'static str {
    use plinth_config::FrontMatterExport::{Keep, Strip};
    match choice {
        Keep => t!("settings-export-front-matter-keep"),
        Strip => t!("settings-export-front-matter-strip"),
    }
}

/// 返回「同步冲突处理策略」选项 `choice` 的显示文字。
pub fn sync_conflict_policy_label(choice: plinth_config::SyncConflictPolicy) -> &'static str {
    use plinth_config::SyncConflictPolicy::{AlwaysAsk, AutoMerge};
    match choice {
        AutoMerge => t!("settings-sync-conflict-auto"),
        AlwaysAsk => t!("settings-sync-conflict-ask"),
    }
}

/// 返回「默认换行符」选项 `choice` 的显示文字。
pub fn default_eol_label(choice: plinth_config::DefaultEol) -> &'static str {
    use plinth_config::DefaultEol::{CrLf, Lf};
    match choice {
        Lf => t!("settings-default-eol-lf"),
        CrLf => t!("settings-default-eol-crlf"),
    }
}

/// 返回「布局预设」选项 `choice` 的显示文字。
pub fn layout_preset_label(choice: plinth_config::LayoutPreset) -> &'static str {
    use plinth_config::LayoutPreset::{Document, Minimal, Workbench};
    match choice {
        Minimal => t!("settings-layout-preset-minimal"),
        Document => t!("settings-layout-preset-document"),
        Workbench => t!("settings-layout-preset-workbench"),
    }
}

/// 返回「标签栏显示模式」选项 `choice` 的显示文字。
pub fn tab_bar_mode_label(choice: plinth_config::TabBarMode) -> &'static str {
    use plinth_config::TabBarMode::{Always, MultiOnly};
    match choice {
        MultiOnly => t!("settings-tab-bar-mode-multi-only"),
        Always => t!("settings-tab-bar-mode-always"),
    }
}

/// 返回「标签样式」选项 `choice` 的显示文字。
pub fn tab_style_label(choice: plinth_config::TabStyle) -> &'static str {
    use plinth_config::TabStyle::{Joined, Pill};
    match choice {
        Joined => t!("settings-tab-style-joined"),
        Pill => t!("settings-tab-style-pill"),
    }
}

/// 返回「图标风格」选项 `choice` 的显示文字。
pub fn icon_style_label(choice: plinth_config::IconStyle) -> &'static str {
    use plinth_config::IconStyle::{Filled, Regular, Smart};
    match choice {
        Smart => t!("settings-icon-style-smart"),
        Regular => t!("settings-icon-style-regular"),
        Filled => t!("settings-icon-style-filled"),
    }
}

/// 返回「侧栏右键菜单风格」选项 `choice` 的显示文字。
pub fn tree_menu_style_label(choice: plinth_config::TreeMenuStyle) -> &'static str {
    use plinth_config::TreeMenuStyle::{FileExplorer, NoteFirst};
    match choice {
        NoteFirst => t!("settings-tree-menu-style-note-first"),
        FileExplorer => t!("settings-tree-menu-style-file-explorer"),
    }
}

/// 返回「文件树排序方式」选项 `choice` 的显示文字。
pub fn file_tree_sort_order_label(choice: plinth_config::FileTreeSortOrder) -> &'static str {
    use plinth_config::FileTreeSortOrder::{CreatedDesc, ModifiedDesc, NameAsc, NameDesc};
    match choice {
        NameAsc => t!("settings-tree-sort-name-asc"),
        NameDesc => t!("settings-tree-sort-name-desc"),
        ModifiedDesc => t!("settings-tree-sort-modified-desc"),
        CreatedDesc => t!("settings-tree-sort-created-desc"),
    }
}

/// 返回「外部文件打开方式」选项 `choice` 的显示文字。
pub fn external_file_open_label(choice: plinth_config::ExternalFileOpen) -> &'static str {
    use plinth_config::ExternalFileOpen::{NewTab, NewWindow, Standalone};
    match choice {
        Standalone => t!("settings-external-file-open-standalone"),
        NewTab => t!("settings-external-file-open-new-tab"),
        NewWindow => t!("settings-external-file-open-new-window"),
    }
}

/// 返回「更新通道」选项 `choice` 的显示文字。
pub fn update_channel_label(choice: plinth_config::UpdateChannel) -> &'static str {
    use plinth_config::UpdateChannel::{Beta, Stable};
    match choice {
        Stable => t!("settings-update-channel-stable"),
        Beta => t!("settings-update-channel-beta"),
    }
}

impl Setting {
    pub(crate) fn opens_image_subpage(self) -> bool {
        matches!(
            self,
            Self::ImageLocation | Self::ImageDetails | Self::ImageUploads
        )
    }

    pub(super) fn requires_full_description(self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(
            self,
            Self::Desktop(
                DesktopSetting::RecoveryCopies
                    | DesktopSetting::CleanRecoveryCopies
                    | DesktopSetting::DiscardedDraftsFolder
                    | DesktopSetting::TestImageUpload
                    | DesktopSetting::SyncAddFolder
            )
        ) {
            return true;
        }
        matches!(
            self,
            Self::MarkdownStrictMode
                | Self::TrashDestination
                | Self::ImageUploads
                | Self::ImageLocalizeRemote
                | Self::CopyDiagnostics
        )
    }

    pub(crate) fn opens_folder(self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(
            self,
            Self::Desktop(
                DesktopSetting::FileRecoveryFolder
                    | DesktopSetting::SyncRecoveryFolder
                    | DesktopSetting::DiscardedDraftsFolder
                    | DesktopSetting::ThemesDirectory
            ) | Self::OpenTemplatesFolder
        ) {
            return true;
        }
        matches!(self, Self::OpenLogsDirectory | Self::ExtensionsDirectory)
    }

    pub(crate) fn opens_detail_subpage(self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self == Self::Desktop(DesktopSetting::RecoveryCopies) {
            return true;
        }
        self.opens_image_subpage()
            || matches!(
                self,
                Self::StatusBarSettings | Self::MotionSettings | Self::AdvancedSettings
            )
    }

    pub(crate) fn detail_parent(self) -> Option<Self> {
        if let Some(parent) = self.image_parent() {
            return Some(parent);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(parent) = desktop::detail_parent(self) {
            return Some(parent);
        }
        match self {
            Self::StatusBarMode
            | Self::WordCountUnit
            | Self::StatusBarReadTime
            | Self::StatusBarAutoFade => Some(Self::StatusBarSettings),
            Self::UiAnimations | Self::Motion(_) => Some(Self::MotionSettings),
            Self::ResetWarnings | Self::CopyDiagnostics => Some(Self::AdvancedSettings),
            _ => None,
        }
    }

    pub(crate) fn image_parent(self) -> Option<Self> {
        match self {
            Self::ImageBase(_)
            | Self::ImageFolder
            | Self::ImageBrowse
            | Self::ImageScope
            | Self::ImageSavePreview
            | Self::ImageWorkspaceOverride => Some(Self::ImageLocation),
            Self::ImageName
            | Self::ImageSyntax
            | Self::ImageAlt
            | Self::ImageRelativePath
            | Self::ImageEscapeUrl
            | Self::ImageLinkPreview => Some(Self::ImageDetails),
            s if s.is_upload_child() => Some(Self::ImageUploads),
            _ => None,
        }
    }

    pub fn slider_spec(self) -> Option<SliderSpec> {
        self.slider_spec_for(true)
    }

    pub fn slider_spec_for(self, body_supports_light: bool) -> Option<SliderSpec> {
        match self {
            Self::MarkdownFontSize => Some(SliderSpec {
                min: *plinth_config::Config::MARKDOWN_FONT_SIZE_RANGE.start(),
                max: *plinth_config::Config::MARKDOWN_FONT_SIZE_RANGE.end(),
                step: 1.0,
                ticks: (*plinth_config::Config::MARKDOWN_FONT_SIZE_RANGE.end()
                    - *plinth_config::Config::MARKDOWN_FONT_SIZE_RANGE.start())
                    as usize
                    + 1,
                origin_fraction: 0.0,
            }),
            Self::BodyFontWeight => Some(if body_supports_light {
                SliderSpec {
                    min: 350.0,
                    max: 450.0,
                    step: 50.0,
                    ticks: 3,
                    origin_fraction: 0.0,
                }
            } else {
                SliderSpec {
                    min: 400.0,
                    max: 450.0,
                    step: 50.0,
                    ticks: 2,
                    origin_fraction: 0.0,
                }
            }),
            Self::LineHeight => Some(SliderSpec {
                min: 1.35,
                max: 2.15,
                step: 0.05,
                ticks: 17,
                origin_fraction: 0.0,
            }),
            Self::ParagraphSpacing => Some(SliderSpec {
                min: 0.0,
                max: 2.0,
                step: 0.1,
                ticks: 21,
                origin_fraction: 0.0,
            }),
            Self::LetterSpacing => Some(SliderSpec {
                min: -0.03,
                max: 0.06,
                step: 0.005,
                ticks: 19,
                origin_fraction: 1.0 / 3.0,
            }),
            Self::ContentWidth => Some(SliderSpec {
                min: 0.0,
                max: 3.0,
                step: 1.0,
                ticks: 4,
                origin_fraction: 0.0,
            }),
            _ => None,
        }
    }

    pub fn is_typography_slider(self) -> bool {
        self.slider_spec().is_some()
    }
}

/// 离散刻度滑杆的取值区间、步进、刻度点数量与填充起点（`0.0` 从左端起，`> 0.0` 如字间距从 `0 em` 起）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SliderSpec {
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub ticks: usize,
    pub origin_fraction: f32,
}

impl SliderSpec {
    pub fn fraction(self, value: f32) -> f32 {
        ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
    }

    pub fn snap(self, fraction: f32) -> f32 {
        let raw = self.min + (self.max - self.min) * fraction.clamp(0.0, 1.0);
        let steps = ((raw - self.min) / self.step).round();
        let snapped = self.min + steps * self.step;
        // 避免 f32 舍入噪声（如 1.20000005）。
        ((snapped * 1000.0).round() / 1000.0).clamp(self.min, self.max)
    }
}
