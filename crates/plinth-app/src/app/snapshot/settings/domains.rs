//! 设置领域划分与功能裁剪边界测试：独立分类页归属、「导入与导出」标题稳定性与默认构建可见性。

use super::*;

#[test]
fn settings_pages_map_to_expected_domains() {
    assert_eq!(
        Setting::MarkdownPreserveLineBreaks.page(),
        Some(SettingsPage::Markdown)
    );
    assert_eq!(
        Setting::MarkdownCodeLineNumbers.page(),
        Some(SettingsPage::Markdown)
    );
    assert_eq!(Setting::RemoteImages.page(), Some(SettingsPage::Images));
    assert_eq!(Setting::ImageName.page(), Some(SettingsPage::Images));
    assert_eq!(
        Setting::WorkspaceImageFolder.page(),
        Some(SettingsPage::Images)
    );
    assert_eq!(Setting::SyncConflictPolicy.page(), Some(SettingsPage::Sync));
    #[cfg(not(target_arch = "wasm32"))]
    assert_eq!(Setting::SyncAddFolder.page(), Some(SettingsPage::Sync));
    assert_eq!(Setting::Version.page(), Some(SettingsPage::About));
    assert_eq!(Setting::ReleaseNotes.page(), Some(SettingsPage::About));
    assert_eq!(Setting::Website.page(), Some(SettingsPage::About));
    assert_eq!(Setting::Repository.page(), Some(SettingsPage::About));
    assert_eq!(Setting::License.page(), Some(SettingsPage::About));

    assert!(Setting::SyncProfileForm.is_planned());
    assert!(Setting::ExportPresetsManager.is_planned());
    assert!(!Setting::Language.is_planned());

    // Graduated dev settings live in their semantic domains with real controls.
    for markdown_real in [
        Setting::MarkdownStrictMode,
        Setting::MarkdownPreserveLineBreaks,
        Setting::MarkdownBulletMarker,
        Setting::MarkdownFrontMatterView,
        Setting::MarkdownHideEmptyFrontMatter,
        Setting::MarkdownExtHighlight,
        Setting::MarkdownExtSuperSub,
        Setting::MarkdownExtWikiLinks,
        Setting::MarkdownExtFootnotes,
        Setting::MarkdownExtCallouts,
        Setting::MarkdownExtComments,
        Setting::MarkdownCodeLineNumbers,
        Setting::MarkdownCodeWordWrap,
        Setting::MarkdownMathEnabled,
        Setting::MarkdownMathSingleDollar,
        Setting::MarkdownMathLatexDelimiters,
        Setting::MarkdownTaskStrikethrough,
        Setting::MarkdownExtEmoji,
        Setting::MarkdownExtAutolink,
        Setting::MarkdownExtToc,
        Setting::MarkdownTableHorizontalScroll,
        Setting::MarkdownMathAlign,
        Setting::MarkdownMermaidEnabled,
        Setting::MarkdownDiagramCollapseTall,
    ] {
        assert_eq!(markdown_real.page(), Some(SettingsPage::Markdown));
        assert!(!markdown_real.is_planned());
    }
    for editor_real in [
        Setting::MarkdownAutoPair,
        Setting::MarkdownTabEscape,
        Setting::AutoSpaceCjk,
        Setting::AutoPairCjk,
        Setting::CornerQuotes,
        Setting::CjkShortcuts,
        Setting::MarkdownFocus,
        Setting::MarkdownTypewriterSyncFocus,
        Setting::MarkdownLinkClick,
        Setting::MarkdownCopyAsMarkdown,
        Setting::MarkdownPasteHtmlAsMarkdown,
        Setting::SpellCheck,
        Setting::SpellCheckDictionary,
    ] {
        assert_eq!(editor_real.page(), Some(SettingsPage::Editor));
        assert!(!editor_real.is_planned());
    }
    for workspace_real in [
        Setting::AutoSave,
        Setting::ConfirmDelete,
        Setting::TrashDestination,
        Setting::DefaultFileExtension,
        Setting::FileTreeSortOrder,
        Setting::AutoUpdateLinksOnRename,
        Setting::RememberRecentFiles,
        Setting::InsertFinalNewline,
        Setting::DefaultLineEnding,
        Setting::FilesVisibility,
        Setting::FilesExclude,
        Setting::MarkdownDropFileAction,
    ] {
        assert_eq!(workspace_real.page(), Some(SettingsPage::Workspace));
        assert!(!workspace_real.is_planned());
    }
    assert_eq!(
        Setting::AutoSave.control(),
        crate::layout::SettingControl::Segmented
    );
    assert_eq!(
        Setting::TrashDestination.control(),
        crate::layout::SettingControl::Segmented
    );
    assert_eq!(
        Setting::DefaultFileExtension.control(),
        crate::layout::SettingControl::Segmented
    );
    assert_eq!(
        Setting::AutoUpdateLinksOnRename.control(),
        crate::layout::SettingControl::Segmented
    );
    assert_eq!(
        Setting::ConfirmDelete.control(),
        crate::layout::SettingControl::Switch
    );
    assert_eq!(
        Setting::FileTreeSortOrder.control(),
        crate::layout::SettingControl::Choice
    );
    assert_eq!(
        Setting::DefaultLineEnding.control(),
        crate::layout::SettingControl::Segmented
    );
    for images_real in [
        Setting::WorkspaceImageFolder,
        Setting::ImageFolder,
        Setting::ImageName,
        Setting::ImageInsertAction,
        Setting::ImageRelativePath,
        Setting::RemoteImages,
        Setting::ImageLocalizeRemote,
        Setting::CleanUnusedImages,
    ] {
        assert_eq!(images_real.page(), Some(SettingsPage::Images));
        assert!(!images_real.is_planned());
    }
    assert_eq!(
        Setting::ImageInsertAction.control(),
        crate::layout::SettingControl::Segmented
    );
    assert_eq!(
        Setting::ImageRelativePath.control(),
        crate::layout::SettingControl::Segmented
    );
    assert_eq!(
        Setting::ImageLocalizeRemote.control(),
        crate::layout::SettingControl::Switch
    );
    assert_eq!(
        Setting::CleanUnusedImages.control(),
        crate::layout::SettingControl::Button
    );
    assert_eq!(Setting::SyncConflictPolicy.page(), Some(SettingsPage::Sync));
    assert!(!Setting::SyncConflictPolicy.is_planned());
    assert_eq!(
        Setting::SyncConflictPolicy.control(),
        crate::layout::SettingControl::Segmented
    );
    assert_eq!(Setting::SyncStatusOverview.page(), Some(SettingsPage::Sync));
    assert!(!Setting::SyncStatusOverview.is_planned());
    assert_eq!(
        Setting::SyncStatusOverview.control(),
        crate::layout::SettingControl::CopyValue
    );
    assert!(Setting::SyncProfileForm.is_planned());
    assert_eq!(Setting::SyncProfileForm.page(), Some(SettingsPage::Sync));
    for export_real in [
        Setting::ExportPreset,
        Setting::ExportAfterAction,
        Setting::ExportPdfPageSize,
        Setting::ExportPdfOutline,
        Setting::ExportPdfHeaderFooter,
        Setting::ExportImageScale,
        Setting::ExportHtmlInlineAssets,
        Setting::ExportMarkdownFrontMatter,
        Setting::ExportMarkdownWikilinks,
    ] {
        assert_eq!(export_real.page(), Some(SettingsPage::ImportExport));
        assert!(!export_real.is_planned());
    }
    assert_eq!(
        Setting::ExportAfterAction.control(),
        crate::layout::SettingControl::Segmented
    );
    assert_eq!(
        Setting::ExportImageScale.control(),
        crate::layout::SettingControl::Segmented
    );
    assert_eq!(
        Setting::ExportPdfOutline.control(),
        crate::layout::SettingControl::Switch
    );
    assert_eq!(
        Setting::ExportPdfHeaderFooter.control(),
        crate::layout::SettingControl::Switch
    );
    assert_eq!(
        Setting::ExportMarkdownWikilinks.control(),
        crate::layout::SettingControl::Switch
    );
    assert_eq!(
        Setting::MarkdownFocus.control(),
        crate::layout::SettingControl::Segmented
    );
    assert_eq!(
        Setting::MarkdownLinkClick.control(),
        crate::layout::SettingControl::Segmented
    );

    assert_eq!(Setting::AgentRescan.page(), Some(SettingsPage::Agent));
    assert_eq!(
        Setting::AgentRescan.control(),
        crate::layout::SettingControl::Button
    );
    assert!(!Setting::CopyDiagnostics.is_planned());
    assert_eq!(
        Setting::CopyDiagnostics.control(),
        crate::layout::SettingControl::Button
    );
    assert!(!Setting::OpenLogsDirectory.is_planned());
    assert_eq!(
        Setting::OpenLogsDirectory.control(),
        crate::layout::SettingControl::Button
    );
    assert_eq!(
        SettingsPage::ImportExport.title(),
        plinth_i18n::t!("settings-page-import-export")
    );
    assert!(SettingsPage::Agent.is_beta());
    assert!(SettingsPage::Extensions.is_beta());
    assert!(!SettingsPage::Sync.is_beta());
    assert!(!SettingsPage::About.is_beta());
}

#[test]
fn planned_settings_render_as_non_interactive_placeholders() {
    use crate::layout::SettingControl;

    let mut app = blank_app(false);
    let initial_config = app.config.clone();
    app.open_settings();
    app.settings_show_page(SettingsPage::Sync);
    paint(&mut app);

    let planned = Setting::SyncProfileForm;
    assert_eq!(planned.control(), SettingControl::Planned);
    assert!(planned.is_planned());
    assert_eq!(planned.page(), Some(SettingsPage::Sync));

    let layout = app.settings_layout();
    let row = layout
        .row(planned)
        .expect("planned setting should lay out on Sync page");
    let control = row.control;
    assert!(control.w > 0.0 && control.h > 0.0);

    // Clicking or hovering a planned row's badge is non-interactive and mutates nothing.
    let cx = control.x + control.w / 2.0;
    let cy = control.y + control.h / 2.0;
    assert_eq!(app.settings_part_at(cx, cy), None);
    click(&mut app, (cx, cy));
    assert_eq!(app.config, initial_config);

    // Keyboard activation and stepping on a planned item also leave config untouched.
    app.settings_open_result(planned);
    assert_eq!(app.settings.selected, planned);
    app.settings_activate();
    app.settings_step(true);
    app.settings_step(false);
    assert_eq!(app.config, initial_config);

    // Search surfaces planned items and jumping selects them on their target page.
    let found = Setting::found("同步通道", app.settings_modules());
    assert!(found.contains(&planned));
    app.settings_open_result(Setting::ExportPresetsManager);
    assert_eq!(app.settings_layout().page, SettingsPage::ImportExport);
    assert_eq!(app.settings.selected, Setting::ExportPresetsManager);
}

#[cfg(not(feature = "experimental-modules"))]
#[test]
fn v010_scope_pruning_hides_deferred_modules_and_preserves_legacy_configs() {
    use crate::app::input::desktop_menu::spec::{
        DesktopEntry, edit_entries, file_entries, view_entries,
    };
    use crate::keymap::Action;

    // 1. 默认构建已开放 Agent、扩展与终端设置入口，同时保持同步通道与 Pandoc 等延期项隔离。
    let dir = search_folder("v010-scope-pruning");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\nBody\n").unwrap();
    let mut app = app_with(&note, false);

    assert!(!app.terminal_enabled());
    assert!(app.agent_enabled());
    assert!(!app.extensions_enabled());

    app.open_settings();
    paint(&mut app);
    let listed_pages: Vec<SettingsPage> = SettingsPage::listed(app.settings_modules()).collect();
    assert_eq!(
        listed_pages,
        [
            SettingsPage::General,
            SettingsPage::Appearance,
            SettingsPage::Editor,
            SettingsPage::Markdown,
            SettingsPage::Workspace,
            SettingsPage::Images,
            SettingsPage::Sync,
            SettingsPage::ImportExport,
            SettingsPage::Keys,
            SettingsPage::Agent,
            SettingsPage::Extensions,
            SettingsPage::About,
        ]
    );

    // 2. 导出页标题固定为「导入与导出」，默认构建下仅保留零依赖原生导出设置。
    assert_eq!(
        SettingsPage::ImportExport.title(),
        plinth_i18n::t!("settings-page-import-export")
    );
    let export_settings: Vec<Setting> = SettingsPage::ImportExport
        .sections()
        .into_iter()
        .flat_map(|s| s.items)
        .collect();
    assert_eq!(
        export_settings,
        [
            Setting::ExportPreset,
            Setting::ExportAfterAction,
            Setting::ExportPdfPageSize,
            Setting::ExportPdfOutline,
            Setting::ExportPdfHeaderFooter,
            Setting::ExportImageScale,
            Setting::ExportHtmlInlineAssets,
            Setting::ExportMarkdownFrontMatter,
            Setting::ExportMarkdownWikilinks,
            Setting::ExportPresetsManager,
        ]
    );

    // 3. 延期数据同步通道与外部导入/Pandoc 入口仍被屏蔽，常驻的终端开关与系统云盘入口正常列出。
    let all_settings = Setting::all(app.settings_modules());
    for hidden in [
        Setting::SyncNow,
        Setting::SyncProfilesFile,
        Setting::ImportLocalizeImages,
        Setting::ImportOpenAfter,
        Setting::ExportPresetsFile,
        Setting::ExportPandocPath,
    ] {
        assert!(!all_settings.contains(&hidden), "{hidden:?} must be hidden");
    }
    assert!(all_settings.contains(&Setting::TerminalModule));
    assert!(all_settings.contains(&Setting::ExperimentalExtensions));
    assert!(Setting::found("pandoc", app.settings_modules()).is_empty());
    assert!(!Setting::found("Agent", app.settings_modules()).is_empty());
    let import_hits = Setting::found("导入", app.settings_modules());
    assert!(
        !import_hits.contains(&Setting::ImportLocalizeImages)
            && !import_hits.contains(&Setting::ImportOpenAfter)
            && import_hits.iter().all(|s| {
                *s == Setting::InstallTheme
                    || matches!(
                        s,
                        Setting::ExportPreset
                            | Setting::ExportAfterAction
                            | Setting::ExportPdfPageSize
                            | Setting::ExportPdfOutline
                            | Setting::ExportPdfHeaderFooter
                            | Setting::ExportImageScale
                            | Setting::ExportHtmlInlineAssets
                            | Setting::ExportMarkdownFrontMatter
                            | Setting::ExportMarkdownWikilinks
                            | Setting::ExportPresetsManager
                    )
            }),
        "unexpected import hits: {import_hits:?}"
    );
    let sync_hits = Setting::found("同步", app.settings_modules());
    assert!(
        !sync_hits.contains(&Setting::SyncNow) && !sync_hits.contains(&Setting::SyncProfilesFile),
        "unexpected sync hits: {sync_hits:?}"
    );
    assert!(all_settings.contains(&Setting::SyncConflictPolicy));
    #[cfg(not(target_arch = "wasm32"))]
    assert!(all_settings.contains(&Setting::SyncAddFolder));

    // 4. 桌面菜单、命令可用性与快捷键列表同样屏蔽延期导入导出入口，常驻终端与 AI 归属命令可用。
    fn walk_entries(entries: &[DesktopEntry], out: &mut Vec<Action>) {
        for entry in entries {
            match entry {
                DesktopEntry::Command(a) => out.push(*a),
                DesktopEntry::Group(_, actions) => out.extend_from_slice(actions),
                DesktopEntry::Submenu(_, children) => walk_entries(children, out),
                _ => {}
            }
        }
    }
    let collect_actions = |entries: Vec<DesktopEntry>| -> Vec<Action> {
        let mut out = Vec::new();
        walk_entries(&entries, &mut out);
        out
    };
    let file_actions = collect_actions(file_entries(true));
    let edit_actions = collect_actions(edit_entries());
    let view_actions = collect_actions(view_entries(true));
    let key_actions: Vec<Action> = app
        .keys_layout()
        .rows()
        .map(|(_, row)| row.action)
        .collect();

    for hidden_action in [
        Action::ImportAuto,
        Action::ImportNotion,
        Action::ImportFeishu,
        Action::ImportDocx,
        Action::ImportMarkdownFolder,
        Action::ExportDocx,
        Action::SyncWorkspace,
    ] {
        assert!(!app.action_available(hidden_action), "{hidden_action:?}");
        assert!(!file_actions.contains(&hidden_action), "{hidden_action:?}");
        assert!(!edit_actions.contains(&hidden_action), "{hidden_action:?}");
        assert!(!view_actions.contains(&hidden_action), "{hidden_action:?}");
        assert!(!key_actions.contains(&hidden_action), "{hidden_action:?}");
    }
    for graduated_action in [
        Action::EnableTerminal,
        Action::ToggleTerminalPanel,
        Action::NewTerminal,
        Action::PasteAsAi,
        Action::MarkSelectionAsAi,
        Action::ToggleAttribution,
    ] {
        assert!(
            graduated_action.available_in_build(),
            "{graduated_action:?} should be available in build"
        );
    }
    assert!(view_actions.contains(&Action::EnableTerminal));
    assert!(view_actions.contains(&Action::ToggleTerminalPanel));
    assert!(view_actions.contains(&Action::ToggleAttribution));
    assert!(edit_actions.contains(&Action::PasteAsAi));
    assert!(edit_actions.contains(&Action::MarkSelectionAsAi));
    assert!(app.action_available(Action::EnableTerminal));
    assert!(!app.action_available(Action::ToggleTerminalPanel));
    app.config.terminal_enabled = Some(true);
    let key_actions_with_terminal: Vec<Action> = app
        .keys_layout()
        .rows()
        .map(|(_, row)| row.action)
        .collect();
    assert!(key_actions_with_terminal.contains(&Action::NewTerminal));
    assert!(!app.action_available(Action::EnableTerminal));
    assert!(app.action_available(Action::ToggleTerminalPanel));
    assert!(app.action_available(Action::NewTerminal));
    for kept_export in [
        Action::ExportPdf,
        Action::ExportHtml,
        Action::ExportImage,
        Action::ExportMarkdown,
    ] {
        assert!(app.action_available(kept_export), "{kept_export:?}");
        assert!(file_actions.contains(&kept_export), "{kept_export:?}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
