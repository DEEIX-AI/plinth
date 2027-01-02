//! Resource builds must enforce the same policy for old installations and new packages.
use crate::app::snapshot::{blank_app, paint, sample_folder};
use crate::layout::SettingsPage;
use plinth_config::files::extensions_dir;
use std::fs;

#[test]
fn resource_switch_is_independent_and_reload_rechecks_the_entire_manifest() {
    let mut app = blank_app(false);
    assert!(SettingsPage::Extensions.available_in_build());
    assert!(app.extensions_enabled());
    app.set_experimental_extensions(false);
    assert!(!app.extensions_enabled());
    let root = extensions_dir().unwrap();
    let folder = root.join("paper.theme");
    fs::create_dir_all(&folder).unwrap();
    let source = r#"{
        "id":"paper.theme","name":"Paper Theme","version":"1.0.0","winc":">=0.3.0",
        "contributes":{"themes":["theme.toml"]}
    }"#;
    fs::write(folder.join("plugin.json"), source).unwrap();
    fs::write(
        folder.join("theme.toml"),
        r##"
schema_version = 2
id = "paper.theme"
name = "Paper Theme"
version = "1.0.0"
color_scheme = "light"

[palette]
frame = "#f5f5f5"
card = "#ffffff"
text = "#1f2328"
text_muted = "#59636e"
accent = "#0969da"
"##,
    )
    .unwrap();
    app.set_experimental_extensions(true);
    assert!(app.extensions.entries[0].is_valid());
    assert!(app.extensions.themes.is_empty());
    app.toggle_extension(0);
    assert_eq!(app.extensions.themes.len(), 1);
    fs::write(
        folder.join("plugin.json"),
        source.replace("\"themes\":", "\"commands\":[],\"themes\":"),
    )
    .unwrap();
    app.sync_extensions();
    assert!(!app.extensions.entries[0].is_valid());
    assert!(app.extensions.themes.is_empty());
    app.toggle_extension(0);
    assert!(
        !app.extensions
            .state
            .is_enabled(&app.extensions.entries[0].id)
    );
    fs::write(folder.join("plugin.json"), source).unwrap();
    app.sync_extensions();
    assert!(app.extensions.entries[0].is_valid());
    assert!(!app.extensions.entries[0].enabled);
    app.set_experimental_extensions(false);
    assert!(app.extensions.entries.is_empty());
}

#[test]
fn offline_language_switch_uses_trusted_confirmations_and_restores_the_builtin() {
    use winit::keyboard::{Key, NamedKey};

    if !super::language_tests::isolated() {
        return;
    }
    let mut app = blank_app(false);
    let root = sample_folder("localized-permanent-delete");
    fs::write(root.join("draft.md"), "keep").unwrap();
    app.open_path(&root);
    let draft = app.editor.workspace.as_ref().unwrap().root.join("draft.md");
    app.set_experimental_extensions(true);
    for (index, &(tag, _id, name, _messages)) in super::language_tests::FIXTURES.iter().enumerate()
    {
        super::language_tests::install_fixture(&mut app, index);
        let (_, active) = app.extensions.active_localization().unwrap();
        assert_eq!(active.name, name);
        assert_eq!(plinth_i18n::external_locale().as_deref(), Some(tag));
        assert_eq!(plinth_i18n::trusted!("common-cancel"), "Cancel");
        assert_eq!(plinth_i18n::trusted!("plugin-install"), "Install");
        assert_ne!(plinth_i18n::t!("common-cancel"), "Cancel");
        assert_ne!(plinth_i18n::t!("plugin-install"), "Install");
        assert_ne!(plinth_i18n::t!("cmd-show-commands"), "Show All Commands");
        let moved = plinth_i18n::t!("common-trash-moved-items", count = 2);
        assert!(moved.contains('2'), "{tag}: {moved}");
        assert_ne!(
            moved,
            plinth_i18n::trusted!("common-trash-moved-items", count = 2)
        );
    }
    assert_eq!(plinth_i18n::t!("settings-title"), "Réglages");
    // Review critical text with an explicit overlay, independent of which keys ship in a pack.
    plinth_i18n::set_external_locale("fr-FR", &[("ui/main.ftl",
        "common-delete-button = Supprimer\ncommon-delete-confirm-item = Supprimer { $name } ?\ncommon-delete-confirm-detail = Suppression"
    )]).unwrap();
    assert_eq!(plinth_i18n::t!("common-delete-button"), "Supprimer");
    app.config.confirm_delete = Some(false);
    app.ask_delete_all(vec![draft.clone()], true);
    let alert = app.overlays.alert.as_ref().unwrap();
    assert!(alert.message.contains("Permanently delete") && alert.message.contains("draft.md"));
    assert!(alert.detail.contains("can’t be undone"));
    assert_eq!(alert.buttons[0].title, "Delete Permanently");
    assert!(alert.suppression.is_none());
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert_eq!(fs::read_to_string(draft).unwrap(), "keep");
    app.set_experimental_extensions(false);
    assert!(plinth_i18n::external_locale().is_none());
}

#[test]
fn desktop_resource_entry_allows_manual_archives_but_rejects_command_and_snippet_packages() {
    use super::store_tests::{FORMAT, approve, manage_click, manager};
    use crate::layout::PluginAction::Install;
    use winit::keyboard::{Key, NamedKey};

    let (mut app, root) = manager("resources-manual");
    assert_eq!(app.settings_layout().page, SettingsPage::Extensions);
    paint(&mut app);
    let add = app.settings_layout().ext_install.unwrap();
    crate::app::snapshot::click(&mut app, (add.x + 5., add.y + 5.));
    assert!(app.popup().is_some());
    app.dismiss_popup();
    manage_click(&mut app, Install);
    // ZIP, folder and cancel. No Git installation in resource-only mode.
    assert_eq!(app.overlays.alert.as_ref().unwrap().buttons.len(), 3);
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    let source = sample_folder("resources-manual-source").join("package");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("plugin.json"), FORMAT).unwrap();
    app.prepare_local_plugin(None, source);
    assert_eq!(app.overlays.alert.as_ref().unwrap().buttons.len(), 1);
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    assert!(!root.join("test.words").exists());

    let archive = icon_archive();
    app.prepare_local_plugin(None, archive);
    assert!(!root.join("example.icons").exists());
    approve(&mut app);
    assert!(root.join("example.icons").join("icons.json").is_file());
    assert!(app.extensions.entries[0].enabled);
}

fn icon_archive() -> std::path::PathBuf {
    let source = sample_folder("plugin-icons").join("package");
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("plugin.json"),
        r#"{
        "id":"example.icons","name":"Icons","version":"1.0.0","winc":">=0.3.0",
        "contributes":{"iconThemes":[{"id":"ink","label":"Ink","path":"icons.json"}]}
    }"#,
    )
    .unwrap();
    fs::write(
        source.join("icons.json"),
        r#"{"defaults":{"folder":"a.svg"}}"#,
    )
    .unwrap();
    fs::write(
        source.join("a.svg"),
        r#"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg"><rect width="16" height="16" fill="red"/></svg>"#,
    )
    .unwrap();
    let archive = source.with_extension("zip");
    fs::write(&archive, plinth_plugin::pack(&source).unwrap()).unwrap();
    archive
}

#[test]
fn plugin_update_and_reinstall_keep_the_disabled_preference() {
    use plinth_plugin::Change;
    let (mut app, root) = super::store_tests::manager("plugin-reinstall");
    let archive = icon_archive();
    let id = "example.icons";
    app.apply_plugin_change(Change::stage(&root, &archive, None).unwrap());
    assert!(app.extensions.entries[0].enabled);
    app.toggle_extension(0);
    let state = plinth_config::files::extensions_state_path().unwrap();
    let disabled = fs::read(&state).unwrap();
    app.apply_plugin_change(Change::stage(&root, &archive, Some(id)).unwrap());
    assert!(!app.extensions.entries[0].enabled);
    app.apply_plugin_change(Change::removal(&root, id).unwrap());
    app.apply_plugin_change(Change::stage(&root, &archive, None).unwrap());
    assert!(!app.extensions.entries[0].enabled);
    assert_eq!(fs::read(&state).unwrap(), disabled);
}

#[test]
fn plugin_install_reports_when_enabling_fails_without_changing_the_state() {
    use plinth_plugin::Change;
    let (mut app, root) = super::store_tests::manager("plugin-enable-failed");
    let archive = icon_archive();
    let state = plinth_config::files::extensions_state_path().unwrap();
    let id = "example.icons";
    for original in [r#"{"enabled":{"other.pack":false}}"#, "invalid"] {
        fs::write(&state, original).unwrap();
        let _lock = (original != "invalid").then(|| {
            plinth_config::WorkspaceLayout::acquire_lock_at(&state.with_extension("json.lock"))
                .unwrap()
        });
        app.apply_plugin_change(Change::stage(&root, &archive, None).unwrap());
        assert!(!app.plugin_transfer_active());
        assert!(root.join(id).join("icons.json").is_file());
        assert_eq!(fs::read_to_string(&state).unwrap(), original);
        assert!(app.extensions.icon_packs.is_empty());
        assert_eq!(app.notice.kind, crate::app::NoticeKind::Error);
        assert!(app.notice.text.as_deref().unwrap().contains(id));
        plinth_plugin::remove(id, &root).unwrap();
    }
}

#[test]
fn plugin_install_completion_rejects_same_version_replacement() {
    let (mut app, root) = super::store_tests::manager("replaced-before-callback");
    let (tx, rx) = std::sync::mpsc::channel();
    app.plugin_runs.defer_completion = Some(tx);
    let archive = icon_archive();
    app.apply_plugin_change(plinth_plugin::Change::stage(&root, &archive, None).unwrap());
    plinth_plugin::remove("example.icons", &root).unwrap();
    plinth_plugin::install(&archive, &root).unwrap();
    app.handle_event(rx.try_recv().unwrap());
    assert!(app.extensions.entries[0].is_valid());
    assert!(!app.extensions.entries[0].enabled);
    let path = plinth_config::files::extensions_state_path().unwrap();
    assert!(
        !plinth_plugin::state::read_state(&path)
            .unwrap()
            .enabled
            .contains_key("example.icons")
    );
}

#[test]
fn plugin_install_completion_cannot_enable_an_already_removed_package() {
    let (mut app, root) = super::store_tests::manager("plugin-removed-mid-install");
    let (tx, rx) = std::sync::mpsc::channel();
    app.plugin_runs.defer_completion = Some(tx);
    app.apply_plugin_change(plinth_plugin::Change::stage(&root, &icon_archive(), None).unwrap());
    plinth_plugin::remove("example.icons", &root).unwrap();
    app.handle_event(rx.try_recv().unwrap());
    assert!(!app.plugin_transfer_active());
    assert!(app.extensions.entries.is_empty());
    let path = plinth_config::files::extensions_state_path().unwrap();
    let state = plinth_plugin::state::read_state(&path).unwrap();
    assert!(!state.enabled.contains_key("example.icons"));
}

#[test]
fn plugin_install_completion_respects_the_global_switch() {
    let (mut app, root) = super::store_tests::manager("plugin-disabled-mid-install");
    let (tx, rx) = std::sync::mpsc::channel();
    app.plugin_runs.defer_completion = Some(tx);
    app.apply_plugin_change(plinth_plugin::Change::stage(&root, &icon_archive(), None).unwrap());
    app.set_experimental_extensions(false);
    app.handle_event(rx.try_recv().unwrap());
    assert!(!app.plugin_transfer_active());
    app.set_experimental_extensions(true);
    assert!(!app.extensions.entries[0].enabled);
}

#[test]
fn catalog_dialog_preserves_the_list_and_does_not_install_or_switch_language() {
    use super::store_tests::{manage_click, manager};
    use crate::app::{
        CatalogView,
        dialog::FormKind,
        snapshot::{click, shoot},
    };
    use crate::layout::{PluginAction::*, SettingsPart};
    use plinth_render::Rect;
    use winit::keyboard::{Key, NamedKey};
    let (mut app, root) = manager("resources-preview");
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(990., 748., 2.);
    app.relayout();
    let pack = |id: &str, name: &str, summary: &str| {
        serde_json::json!({
            "id":id, "name":name, "version":"0.1.0","minPlinth":"0.1.0-beta.5",
            "repository":"DEEIX-AI/plinth-extensions","tag":"v1","asset":"pack.zip","official":true,
            "sha256":"a".repeat(64),"categories":["languages"],"permissions":[],
            "summary":{"en":name,"zh":summary}
        })
    };
    let de = pack(
        "plinth.locale-de-de",
        "Deutsch",
        "德语界面预览，已翻译常用操作和部分设置，其余文案回退到英文。",
    );
    let fr = pack(
        "plinth.locale-fr-fr",
        "Français",
        "法语界面预览，已翻译常用操作和部分设置，其余文案回退到英文。",
    );
    let ja = pack(
        "plinth.locale-ja-jp",
        "日本語",
        "日语界面预览，已翻译常用操作和部分设置，其余文案回退到英文。",
    );
    let ko = pack(
        "plinth.locale-ko-kr",
        "한국어",
        "韩语界面预览，已翻译常用操作和部分设置，其余文案回退到英文。",
    );
    let list = |items: Vec<serde_json::Value>| {
        items
            .into_iter()
            .map(|item| serde_json::from_value(item).map_err(|e| e.to_string()))
            .collect()
    };
    let locale = plinth_i18n::external_locale();
    app.finish_catalog(list(vec![de.clone(), fr.clone(), ja, ko]));
    manage_click(&mut app, Browse(CatalogView::All));
    let wide = Rect::new(0., 0., 700., 900.);
    let layout = app.extensions_layout(wide);
    assert_eq!(layout.items.iter().filter(|r| r.preview).count(), 4);
    for i in 0..4 {
        manage_click(&mut app, SelectRelease(i));
        let layout = app.extensions_layout(wide);
        assert_eq!(layout.selected, i);
        assert!(
            layout
                .buttons
                .iter()
                .any(|b| b.part == SettingsPart::Plugin(Download(i)))
        );
    }
    let saved_scroll = app.settings.scroll;
    shoot(&mut app, "catalog-list");
    manage_click(&mut app, Readme(3));
    let failed = app.extensions_layout(wide);
    assert_eq!(failed.detail_tabs.as_ref().unwrap().active, Some(1));
    assert!(failed.lines.iter().any(|(_, s, _)| s.contains("README")));
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.settings.scroll, saved_scroll);
    manage_click(&mut app, Details);
    assert_eq!(
        app.extensions_layout(wide).detail_tabs.unwrap().active,
        Some(0)
    );

    let previous_focus = app.focus;
    manage_click(&mut app, SelectRelease(1));
    manage_click(&mut app, Preview(1));
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    let FormKind::Desktop(crate::app::dialog::DesktopForm::Extension(preview)) = &dialog.kind
    else {
        panic!("expected preview")
    };
    assert_eq!(preview.release.name, "Français");
    assert!(preview.sample.is_none());
    assert!(app.form_plan(dialog).enabled);
    assert!(!root.join("plinth.locale-fr-fr").exists());
    assert_eq!(plinth_i18n::external_locale(), locale);
    assert!(app.overlays.alert.is_none());
    shoot(&mut app, "catalog-dialog");
    app.dialog_key(&Key::Named(NamedKey::Escape), "", false);
    assert!(app.overlays.form_dialog.is_none());
    assert_eq!(app.focus, previous_focus);
    assert_eq!(app.settings.scroll, saved_scroll);
    app.select_theme(true);
    manage_click(&mut app, SelectRelease(2));
    manage_click(&mut app, Preview(2));
    shoot(&mut app, "catalog-dialog-dark");
    let close = app
        .hits
        .dialog_parts
        .rect_of(&crate::layout::DialogPart::Close)
        .unwrap();
    click(&mut app, (close.x + close.w / 2., close.y + close.h / 2.));
    assert!(app.overlays.form_dialog.is_none());
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(640., 812., 2.);
    app.relayout();
    shoot(&mut app, "catalog-list-narrow");
    manage_click(&mut app, SelectRelease(2));
    manage_click(&mut app, Preview(2));
    shoot(&mut app, "catalog-dialog-narrow");
    click(&mut app, (12., 100.));
    assert!(app.overlays.form_dialog.is_none());
    app.settings.extension_query.set_text("fran");
    manage_click(&mut app, SelectRelease(1));
    manage_click(&mut app, Preview(1));
    app.finish_catalog(list(vec![fr, de.clone()]));
    assert!(
        app.form_plan(app.overlays.form_dialog.as_ref().unwrap())
            .enabled
    );
    app.finish_catalog(list(vec![de]));
    assert!(
        !app.form_plan(app.overlays.form_dialog.as_ref().unwrap())
            .enabled
    );
    app.submit_form_dialog();
    assert!(app.overlays.form_dialog.is_some());
    paint(&mut app);
    let cancel = app
        .hits
        .dialog_parts
        .rect_of(&crate::layout::DialogPart::Cancel)
        .unwrap();
    click(
        &mut app,
        (cancel.x + cancel.w / 2., cancel.y + cancel.h / 2.),
    );
    assert!(app.overlays.form_dialog.is_none());
    assert_eq!(app.settings.extension_query.text(), "fran");
    assert!(!root.join("plinth.locale-fr-fr").exists());
    assert!(app.overlays.alert.is_none());
}

#[test]
fn edit_manifest_and_resource_open_plugin_files_in_editor() {
    use crate::layout::PluginAction::*;

    let mut app = blank_app(false);
    let root = extensions_dir().unwrap();

    let good = root.join("paper.styled");
    fs::create_dir_all(&good).unwrap();
    fs::write(
        good.join("plugin.json"),
        r#"{
            "id":"paper.styled","name":"Styled","version":"1.0.0","winc":">=0.3.0",
            "contributes":{"themes":["theme.toml"]}
        }"#,
    )
    .unwrap();
    fs::write(
        good.join("theme.toml"),
        r##"
schema_version = 2
id = "paper.styled"
name = "Styled"
version = "1.0.0"
color_scheme = "light"

[palette]
frame = "#f5f5f5"
card = "#ffffff"
text = "#1f2328"
text_muted = "#59636e"
accent = "#0969da"
"##,
    )
    .unwrap();

    let broken = root.join("paper.broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("plugin.json"), "{ invalid json").unwrap();

    app.set_experimental_extensions(true);
    app.open_settings_page(Some(SettingsPage::Extensions));
    let broken_idx = app
        .extensions
        .entries
        .iter()
        .position(|e| e.id == "paper.broken")
        .unwrap();
    let good_idx = app
        .extensions
        .entries
        .iter()
        .position(|e| e.id == "paper.styled")
        .unwrap();
    assert!(!app.extensions.entries[broken_idx].is_valid());
    assert!(app.extensions.entries[good_idx].is_valid());
    assert_eq!(
        app.extensions.entries[good_idx].primary_resource.as_deref(),
        Some("theme.toml")
    );

    use crate::app::input::context_menu::{DesktopMenuCommand, MenuCommand, MenuEntry};
    let has_action = |app: &crate::app::App, idx: usize, action| {
        app.extension_item_menu_entries(idx)
            .into_iter()
            .any(|entry| {
                matches!(
                    entry,
                    MenuEntry::Item(
                        MenuCommand::Desktop(DesktopMenuCommand::ExtensionItemAction(a)),
                        true
                    ) if a == action
                )
            })
    };
    assert!(has_action(&app, broken_idx, EditManifest(broken_idx)));
    assert!(!has_action(&app, broken_idx, EditResource(broken_idx)));
    assert!(has_action(&app, good_idx, EditManifest(good_idx)));
    assert!(has_action(&app, good_idx, EditResource(good_idx)));

    app.manage_plugin(EditManifest(broken_idx));
    assert!(!app.settings.open);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        plinth_config::files::canonicalize(broken.join("plugin.json"))
            .ok()
            .as_deref()
    );

    app.open_settings_page(Some(SettingsPage::Extensions));
    app.manage_plugin(EditResource(good_idx));
    assert!(!app.settings.open);
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        plinth_config::files::canonicalize(good.join("theme.toml"))
            .ok()
            .as_deref()
    );
}

#[test]
fn style_overlays_apply_to_active_theme_and_restore_when_cleared() {
    let mut app = blank_app(false);
    let original_line_height = app.theme_variant().style.line_height;
    let overlay = plinth_theme::parse_style_overlay(
        r#"
schema_version = 1
id = "example.wide-leading"
name = "Wide Leading"

[typography]
line_height = 2.15

[elements.blockquote]
bar_color = "$accent"
"#,
    )
    .unwrap();
    app.theme.registry.set_style_overlays(vec![overlay]);
    app.apply_theme(plinth_config::ThemeChoice::Light);
    assert_eq!(app.theme_variant().style.line_height, 2.15);
    assert_eq!(
        app.theme_variant().colors.quote_bar,
        Some(app.theme_variant().palette.accent)
    );

    app.theme.registry.set_style_overlays(Vec::new());
    app.apply_theme(plinth_config::ThemeChoice::Light);
    assert_eq!(app.theme_variant().style.line_height, original_line_height);
}

#[test]
fn install_and_switch_language_packs_from_general_settings() {
    use super::store_tests::{manage_click, manager};
    use crate::app::{
        MenuCommand, MenuTarget,
        snapshot::{click_part, shoot},
    };
    use crate::layout::{Setting, SettingsPart};
    use plinth_i18n::{Locale, LocaleChoice, t};
    if !super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = manager("language-packs");
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(900., 710., 2.);
    app.relayout();
    app.settings_show_page(SettingsPage::General);
    let menu = |app: &mut crate::app::App| {
        paint(app);
        click_part(app, SettingsPart::Action(Setting::Language));
        assert_eq!(
            app.overlays.context_menu.as_ref().map(|m| &m.target),
            Some(&MenuTarget::SettingsLanguage)
        );
    };
    let ja_release = serde_json::json!({
        "id": "plinth.locale-ja-jp",
        "name": "日本語",
        "version": "1.0.0",
        "minPlinth": "0.1.0-beta.1",
        "repository": "DEEIX-AI/plinth-extensions",
        "tag": "v1.0.0",
        "asset": "plinth.locale-ja-jp-v1.0.0.zip",
        "official": true,
        "sha256": "a".repeat(64),
        "categories": ["languages"],
        "permissions": [],
        "summary": { "en": "Japanese language pack", "zh": "日语语言包" }
    });
    app.finish_catalog(Ok(vec![serde_json::from_value(ja_release).unwrap()]));
    menu(&mut app);
    let ja = app.popup().unwrap().levels[0]
        .rows
        .iter()
        .find(|r| matches!(r, crate::app::PopupRow::Item { label, .. } if label.title == "日本語"))
        .expect("expected online 日本語 row before install");
    assert!(matches!(
        ja,
        crate::app::PopupRow::Item {
            icon: Some(crate::app::MenuIcon::Anchor(crate::icons::UiIcon::Download)),
            ..
        }
    ));
    shoot(&mut app, "language-choices");
    app.overlays.context_menu = None;
    for (i, (tag, title, save, save_as, matches)) in [
        ("ja-JP", "設定", "保存", "別名で保存：", "2 件一致"),
        ("ko-KR", "설정", "저장", "다른 이름으로 저장:", "2개 일치"),
        (
            "fr-FR",
            "Réglages",
            "Enregistrer",
            "Enregistrer sous\u{202f}:",
            "2 occurrences",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        super::language_tests::install_fixture(&mut app, i);
        assert_eq!(
            plinth_i18n::external_locale().as_deref(),
            Some(tag),
            "{:?}",
            app.extensions.entries
        );
        assert_eq!(t!("settings-title"), title);
        assert_eq!(t!("common-save"), save);
        assert_eq!(t!("common-save-as-label"), save_as);
        assert_eq!(t!("workspace-find-count", count = 2, more = ""), matches);
        assert_eq!(plinth_i18n::trusted!("plugin-install"), "Install");
        app.clear_flash();
        shoot(&mut app, &format!("language-{tag}"));
    }
    assert_eq!(app.extensions.entries.len(), 3);
    let mut reopened = blank_app(false);
    plinth_i18n::clear_external_locale();
    reopened.sync_extensions();
    assert_eq!(plinth_i18n::external_locale().as_deref(), Some("fr-FR"));
    let index = app
        .extensions
        .localizations
        .iter()
        .position(|l| l.locale == "ko-KR")
        .unwrap();
    menu(&mut app);
    app.run_menu_command(MenuCommand::SettingsExternalLocale(index));
    assert_eq!(plinth_i18n::external_locale().as_deref(), Some("ko-KR"));
    let installed = app
        .extensions
        .entries
        .iter()
        .position(|e| e.id == "plinth.locale-ko-kr")
        .unwrap();
    app.toggle_extension(installed);
    assert!(plinth_i18n::external_locale().is_none());
    app.toggle_extension(installed);
    assert_eq!(plinth_i18n::external_locale().as_deref(), Some("ko-KR"));
    plinth_plugin::remove("plinth.locale-ko-kr", &root).unwrap();
    app.sync_extensions();
    assert!(plinth_i18n::external_locale().is_none());
    menu(&mut app);
    app.run_menu_command(MenuCommand::SettingsLanguage(LocaleChoice::Fixed(
        Locale::EnUs,
    )));
    assert!(app.extensions.state.active_locale.is_none());
    assert_eq!(t!("settings-title"), "Settings");
    app.settings_show_page(SettingsPage::Extensions);
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(640., 740., 2.);
    app.relayout();
    app.clear_flash();
    shoot(&mut app, "extensions-english-narrow");
    manage_click(
        &mut app,
        crate::layout::PluginAction::Browse(crate::app::CatalogView::All),
    );
    assert_eq!(app.extension_browser().view, crate::app::CatalogView::All);
}

#[test]
fn ui_audit_fixes_verify_alerts_theme_overrides_focus_and_font_reload() {
    use super::store_tests::{manage_click, manager};
    use crate::app::{CatalogView, snapshot::shoot};
    use crate::layout::{DialogPart, PluginAction::*};
    use plinth_plugin::Change;
    use plinth_theme::CONTROL_CONTRAST;
    use winit::keyboard::{Key, NamedKey};

    // 1. Built-in themes & colorways keep active chip / heading / desc contrast >= 4.5:1
    for theme in plinth_theme::builtin_themes() {
        let mut variants = vec![theme.clone()];
        for cw in theme.options.labels(plinth_theme::ThemeOption::Colorway) {
            variants.push(std::sync::Arc::new(theme.customized(Some(&cw.id), None)));
        }
        for t in variants {
            for dark in [false, true] {
                let Some(variant) = t.variant(dark) else {
                    continue;
                };
                let p = crate::theme::Palette::resolve(variant.palette, variant, &t.layout);
                let canvas = if p.dark {
                    p.editor_bg
                } else {
                    p.popup_bg.over(plinth_render::Color::hex(0).alpha(0.022))
                };
                let bg = p.tint_accent(crate::theme::TintTier::Soft);
                let fg = plinth_theme::ColorPair::on(canvas, bg, p.accent).foreground;
                let composited = bg.over(canvas);
                let ratio = fg.over(composited).contrast(composited);
                assert!(
                    ratio >= CONTROL_CONTRAST,
                    "{} dark={dark}: ExtChip active contrast {ratio:.2} < {CONTROL_CONTRAST}",
                    t.meta.id
                );
                // Built-in themes omit density & [chrome] group_bg/separator, keeping defaults intact.
                assert_eq!(
                    p.cpui_theme().control_height,
                    crate::theme::SETTINGS_CONTROL_H
                );
            }
        }
    }

    let (mut app, root) = manager("ui-audit-fixes");
    app.config.language = Some(plinth_i18n::LocaleChoice::Fixed(plinth_i18n::Locale::ZhCn));
    plinth_i18n::set_locale(plinth_i18n::Locale::ZhCn);
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(1000., 760., 2.);
    app.settings.standalone = false;
    app.settings.open = true;
    app.settings_show_page(SettingsPage::Appearance);
    app.relayout();

    // 2. Explicit [chrome] overrides + popup_radius=0 + density="compact" apply without changing built-ins.
    let sq_dir = root.join("audit.square");
    fs::create_dir_all(&sq_dir).unwrap();
    fs::write(
        sq_dir.join("plugin.json"),
        r#"{"id":"audit.square","name":"Audit Square","version":"1.0.0","contributes":{"themes":["theme.toml"]}}"#,
    )
    .unwrap();
    fs::write(
        sq_dir.join("theme.toml"),
        r##"
schema_version = 2
id = "audit.square"
name = "Audit Square"
version = "1.0.0"
color_scheme = "light"

[components]
popup.radius = 0
control.radius = 0

[layout]
density = "compact"

[palette]
frame = "#f0ede6"
card = "#faf7f0"
text = "#1f2328"
text_muted = "#59636e"
accent = "#0969da"

[chrome]
group_bg = "#f4edf8"
group_border = "#6b4c9a"
separator = "#c48a3a"
control_bg = "#e8e2f0"
control_border = "#4a6fa5"
tab_divider = "#d95f02"
primary_hover = "#00ff00"
"##,
    )
    .unwrap();
    app.sync_extensions();
    let sq_idx = app
        .extensions
        .entries
        .iter()
        .position(|e| e.id == "audit.square")
        .unwrap();
    app.toggle_extension(sq_idx);
    let sq_tid = app.extensions.entries[sq_idx].contributed_themes[0].clone();
    let prev_light = app.config.light_theme.clone();
    app.config.light_theme = Some(sq_tid);
    app.select_theme(false);
    assert_eq!(app.palette.popup_radius, 0.0);
    assert_eq!(app.palette.cpui_theme().control_height, 26.0);
    assert_eq!(
        app.palette.cpui_theme().surface,
        plinth_render::Color::hex(0xF4EDF8)
    );
    assert_eq!(
        app.palette.cpui_theme().surface_border,
        plinth_render::Color::hex(0x6B4C9A)
    );
    assert_eq!(
        app.palette.cpui_theme().divider,
        plinth_render::Color::hex(0xC48A3A)
    );
    assert_eq!(
        app.palette.control_border_explicit,
        Some(plinth_render::Color::hex(0x4A6FA5))
    );
    assert_eq!(
        app.palette.tab_strip_divider(),
        plinth_render::Color::hex(0xD95F02)
    );
    assert_eq!(
        app.settings_layout()
            .row(crate::layout::Setting::LightTheme)
            .map(|r| r.control.h),
        Some(26.0)
    );
    app.relayout();
    shoot(&mut app, "audit-square-fixed");

    // 3. Accent override clears stale primary_hover.
    app.set_accent_color(Some("#D95F02".into()));
    assert_eq!(app.palette.interaction.primary_hover, None);
    assert_eq!(app.palette.interaction.primary_pressed, None);
    app.set_accent_color(None);
    app.config.light_theme = prev_light;
    app.select_theme(false);
    app.toggle_extension(sq_idx);

    // 4. Icon-only plugin toggle must NOT trigger apply_fonts() (font_rev stays unchanged).
    let ic_dir = root.join("audit.icons");
    fs::create_dir_all(&ic_dir).unwrap();
    fs::write(
        ic_dir.join("plugin.json"),
        r#"{"id":"audit.icons","name":"Audit Icons","version":"1.0.0","contributes":{"iconThemes":[{"id":"ink","label":"Ink","path":"icons.json"}]}}"#,
    )
    .unwrap();
    fs::write(
        ic_dir.join("icons.json"),
        r#"{"$schema":"urn:plinth:icon-theme-v1.schema.json","defaults":{"folder":"f.svg"}}"#,
    )
    .unwrap();
    fs::write(
        ic_dir.join("f.svg"),
        r##"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg"><rect width="16" height="16" fill="#3b82f6"/></svg>"##,
    )
    .unwrap();
    app.sync_extensions();
    let ic_idx = app
        .extensions
        .entries
        .iter()
        .position(|e| e.id == "audit.icons")
        .unwrap();
    let fr_before = app.font_rev;
    app.toggle_extension(ic_idx);
    assert_eq!(app.extensions.icon_packs.len(), 1);
    assert_eq!(
        app.font_rev, fr_before,
        "icon-only toggle must not reload fonts"
    );

    // 5. Plugin removal & install confirmations place action at index 0 (rightmost) and accept Enter.
    app.settings_show_page(SettingsPage::Extensions);
    app.review_plugin_change(Ok((
        Box::new(Change::removal(&root, "audit.icons").unwrap()),
        "本地目录".into(),
    )));
    {
        let alert = app.overlays.alert.as_ref().unwrap();
        assert_eq!(alert.buttons[0].title, "移除");
        assert!(alert.buttons[0].destructive);
        assert!(alert.buttons[0].key.is_none());
        assert_eq!(alert.buttons[1].title, "取消");
    }
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(app.overlays.alert.is_none());
    assert!(app.extensions.entries.iter().all(|e| e.id != "audit.icons"));

    // 6. Extension preview dialog keeps initial focus on Close (×) and draws Close focus ring.
    let de = serde_json::json!({
        "id":"plinth.locale-de-de", "name":"Deutsch", "version":"0.1.0","minPlinth":"0.1.0-beta.5",
        "repository":"DEEIX-AI/plinth-extensions","tag":"v1","asset":"pack.zip","official":true,
        "sha256":"a".repeat(64),"categories":["languages"],"permissions":[],
        "summary":{"en":"German preview","zh":"德语界面预览，其余回退英文。"}
    });
    app.finish_catalog(Ok(vec![serde_json::from_value(de).unwrap()]));
    manage_click(&mut app, Browse(CatalogView::All));
    manage_click(&mut app, Preview(0));
    assert_eq!(
        app.overlays.form_dialog.as_ref().unwrap().focus,
        DialogPart::Close
    );
    shoot(&mut app, "audit-dialog-close-ring");
    app.dialog_key(&Key::Named(NamedKey::Escape), "", false);
}
