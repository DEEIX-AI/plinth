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

    assert_eq!(
        SettingsPage::ImportExport.title(),
        plinth_i18n::t!("settings-page-import-export")
    );
    assert!(SettingsPage::Agent.is_beta());
    assert!(SettingsPage::Extensions.is_beta());
    assert!(!SettingsPage::Sync.is_beta());
    assert!(!SettingsPage::About.is_beta());
}

#[cfg(not(feature = "experimental-modules"))]
#[test]
fn v010_scope_pruning_hides_deferred_modules_and_preserves_legacy_configs() {
    use crate::app::input::desktop_menu::spec::{
        DesktopEntry, edit_entries, file_entries, view_entries,
    };
    use crate::keymap::Action;

    // 1. 0.0.6 旧配置即使打开了终端、Agent、扩展开关，默认构建仍关闭它们，只露出正式设置分页。
    let dir = search_folder("v010-scope-pruning");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\nBody\n").unwrap();
    let mut app = app_with(&note, false);
    app.config.terminal_enabled = Some(true);
    app.config.experimental_agent = Some(true);
    app.config.experimental_extensions = Some(true);

    assert!(!app.terminal_enabled());
    assert!(!app.agent_enabled());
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
            Setting::ExportPdfPageSize,
            Setting::ExportHtmlInlineAssets,
            Setting::ExportMarkdownFrontMatter,
        ]
    );

    // 3. 所有列出的设置与搜索结果均排除已裁剪模块和入口，系统云盘入口仍然保留。
    let all_settings = Setting::all(app.settings_modules());
    for hidden in [
        Setting::TerminalModule,
        Setting::ExperimentalAgent,
        Setting::ExperimentalExtensions,
        Setting::SyncNow,
        Setting::SyncProfilesFile,
        Setting::ImportLocalizeImages,
        Setting::ImportOpenAfter,
        Setting::ExportPresetsFile,
        Setting::ExportPandocPath,
    ] {
        assert!(!all_settings.contains(&hidden), "{hidden:?} must be hidden");
    }
    assert!(Setting::found("终端", app.settings_modules()).is_empty());
    assert!(Setting::found("pandoc", app.settings_modules()).is_empty());
    assert!(Setting::found("Agent", app.settings_modules()).is_empty());
    let import_hits = Setting::found("导入", app.settings_modules());
    assert!(
        !import_hits.contains(&Setting::ImportLocalizeImages)
            && !import_hits.contains(&Setting::ImportOpenAfter)
            && import_hits.iter().all(|s| {
                *s == Setting::InstallTheme
                    || matches!(
                        s,
                        Setting::ExportPreset
                            | Setting::ExportPdfPageSize
                            | Setting::ExportHtmlInlineAssets
                            | Setting::ExportMarkdownFrontMatter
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

    // 4. 桌面菜单、命令可用性与快捷键列表同样屏蔽延期入口，保留原生导出。
    let collect_actions = |entries: Vec<DesktopEntry>| -> Vec<Action> {
        let mut out = Vec::new();
        for entry in entries {
            match entry {
                DesktopEntry::Command(a) => out.push(a),
                DesktopEntry::Group(_, actions) => out.extend_from_slice(actions),
                _ => {}
            }
        }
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
        Action::EnableTerminal,
        Action::ToggleTerminalPanel,
        Action::NewTerminal,
        Action::ImportAuto,
        Action::ImportNotion,
        Action::ImportFeishu,
        Action::ImportDocx,
        Action::ImportMarkdownFolder,
        Action::ExportDocx,
        Action::SyncWorkspace,
        Action::PasteAsAi,
        Action::MarkSelectionAsAi,
        Action::ToggleAttribution,
    ] {
        assert!(!app.action_available(hidden_action), "{hidden_action:?}");
        assert!(!file_actions.contains(&hidden_action), "{hidden_action:?}");
        assert!(!edit_actions.contains(&hidden_action), "{hidden_action:?}");
        assert!(!view_actions.contains(&hidden_action), "{hidden_action:?}");
        assert!(!key_actions.contains(&hidden_action), "{hidden_action:?}");
    }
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
