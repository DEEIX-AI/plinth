//! The release and experimental hosts must share catalog interaction and consent behavior.
use super::*;
use crate::app::lifecycle::alert::AlertPart;
use crate::app::snapshot::{blank_app, click, paint, sample_folder, shoot};
use plinth_config::files::extensions_dir;
use std::fs;
use winit::keyboard::{Key, NamedKey};

pub(super) const FORMAT: &str = r#"{
  "id":"test.words","name":"Words","version":"1.0.0","winc":">=0.3.0",
  "permissions":[{"kind":"process","command":"tr","args":["a-z","A-Z"]}],
  "contributes":{"commands":[{"id":"uppercase","title":"Uppercase","command":"tr",
    "args":["a-z","A-Z"],"in":"background","shell":false,"stdin":"selection",
    "output":"replaceSelection","when":{"extensions":["txt"]}}]}}"#;

pub(super) fn approve(app: &mut App) {
    press_first_action(app);
    assert!(app.overlays.alert.is_none());
}

pub(super) fn press_first_action(app: &mut App) {
    paint(app);
    let rect = app
        .overlays
        .alert
        .as_ref()
        .unwrap()
        .hits
        .rect_of(&AlertPart::Button(0))
        .unwrap();
    click(app, (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
}

pub(super) fn manager(name: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let root = extensions_dir().unwrap();
    fs::create_dir_all(&root).unwrap();
    let mut app = blank_app(false);
    app.store.config_path = Some(dir.join("config.json"));
    app.config.experimental_extensions = Some(true);
    app.open_settings_page(Some(crate::layout::SettingsPage::Extensions));
    app.settings.motion = None;
    app.sync_extensions();
    paint(&mut app);
    (app, root)
}

pub(super) fn manage_click(app: &mut App, action: crate::layout::PluginAction) {
    paint(app);
    let view = app.extensions_layout(app.settings_layout().body);
    let r = view
        .controls()
        .find(|(_, p)| *p == crate::layout::SettingsPart::Plugin(action))
        .expect("available plugin action")
        .0;
    assert!(
        app.settings_layout()
            .card
            .contains(r.x + r.w / 2., r.y + r.h / 2.),
        "{action:?} {r:?} {:?}",
        view.body
    );
    click(app, (r.x + r.w / 2., r.y + r.h / 2.));
}

#[test]
fn catalog_templates_filter_cards_details_and_disabled_local_packages() {
    use crate::app::CatalogView::{self, All, Templates};
    use crate::layout::PluginAction::{Browse, Categories, FilterInstalled};
    let (mut app, root) = manager("catalog-templates");
    let raw = serde_json::json!({
        "schema":1,"extensions":[{
            "id":"writer.notes","name":"Notes","version":"1.0.0","minPlinth":"0.1.4",
            "repository":"writer/notes","tag":"v1","asset":"notes.zip","official":false,
            "sha256":"a".repeat(64),"categories":["templates"],"permissions":[],
            "summary":{"en":"Writing tools","zh":"写作工具"}
        }]
    });
    app.finish_catalog(plinth_plugin::catalog::parse(
        &serde_json::to_vec(&raw).unwrap(),
    ));
    manage_click(&mut app, Browse(All));
    paint(&mut app);
    for action in [Categories, crate::layout::PluginAction::Refresh] {
        let part = crate::layout::SettingsPart::Plugin(action);
        assert_eq!(
            app.hits
                .extensions_parts
                .entries()
                .filter(|(_, p)| **p == part)
                .count(),
            1
        );
    }
    manage_click(&mut app, Categories);
    assert!(app.popup().is_some());
    app.run_menu_command(crate::app::MenuCommand::Desktop(
        crate::app::input::context_menu::DesktopMenuCommand::ExtensionItemAction(Browse(Templates)),
    ));
    assert_eq!(app.extension_browser().view, Templates);
    let release = app.catalog_releases()[0].clone();
    assert!(CatalogView::metadata(&release).contains(Templates.label()));
    app.settings.extension_query.set_text(Templates.label());
    let cards = app.extensions_layout(app.settings_layout().body).items;
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].badges, [(Templates.label(), false)]);
    shoot(&mut app, "catalog-templates");

    // A local package remains filterable without a catalog entry or active commands.
    plinth_plugin::install(super::template_tests::template_source().path(), &root).unwrap();
    app.sync_extensions();
    assert!(!app.extensions.entries[0].enabled);
    app.manage_plugin(Browse(CatalogView::Installed));
    app.manage_plugin(FilterInstalled(Templates));
    let cards = app.extensions_layout(app.settings_layout().body).items;
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].badges, [(Templates.label(), false)]);
}

#[test]
fn incompatible_platform_explains_why_download_is_unavailable() {
    use crate::app::CatalogView;
    use crate::layout::PluginAction::{Browse, Download};
    use plinth_config::plugin::Platform;

    let (mut app, _) = manager("catalog-platform");
    let other = if Platform::LOCAL == Platform::Linux {
        "macos"
    } else {
        "linux"
    };
    let index = serde_json::json!({"schema":1, "extensions":[{
        "id":"writer.ink","name":"Ink","version":"1.0.0","minPlinth":"0.1.0",
        "repository":"writer/ink","tag":"v1","asset":"ink.zip","official":false,
        "sha256":"a".repeat(64),"categories":["icons"],"platforms":[other],
        "summary":{"en":"Icons","zh":"图标"}
    }]});
    app.finish_catalog(plinth_plugin::catalog::parse(
        &serde_json::to_vec(&index).unwrap(),
    ));
    app.manage_plugin(Browse(CatalogView::All));
    let summary = CatalogView::summary(&app.catalog_releases()[0], None);
    assert!(summary.contains(t!("catalog-platform-unavailable")));
    for width in [320., 800.] {
        let layout = app.extensions_layout(plinth_render::Rect::new(0., 0., width, 920.));
        assert_eq!(layout.items.len(), 1);
        assert!(
            !layout
                .controls()
                .any(|(_, part)| part == crate::layout::SettingsPart::Plugin(Download(0)))
        );
    }
    app.manage_plugin(Download(0));
    assert!(!app.plugin_transfer_active());
}

#[test]
fn catalog_filters_locally_and_restores_installed_view_on_error() {
    use crate::app::CatalogView::*;
    use crate::layout::PluginAction::*;
    let (mut app, _) = manager("extension-catalog-filters");
    let item = serde_json::json!({
        "id":"writer.ink","name":"Ink","version":"1.2.0","minPlinth":"0.1.0-beta.1",
        "repository":"writer/ink","tag":"v1","asset":"ink.zip","official":false,
        "sha256":"a".repeat(64),"categories":["icons"],"permissions":[],
        "summary":{"en":"Icons","zh":"图标"}
    });
    app.finish_catalog(Err("offline".into()));
    assert_eq!(app.extension_browser().view, Installed);
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    app.finish_catalog(plinth_plugin::catalog::parse(
        &serde_json::to_vec(&serde_json::json!({"schema":1,"extensions":[item]})).unwrap(),
    ));
    manage_click(&mut app, Browse(All));
    let count = |app: &App| {
        app.extensions_layout(plinth_render::Rect::new(0., 0., 640., 920.))
            .items
            .len()
    };
    assert_eq!(count(&app), 1);
    app.manage_plugin(Browse(Themes));
    assert_eq!(count(&app), 0);
    app.manage_plugin(Browse(Icons));
    assert_eq!(count(&app), 1);
    manage_click(&mut app, Search);
    assert_eq!(app.focus, crate::app::Focus::ExtensionSearch);
    app.settings.extension_query.set_text("none");
    assert_eq!(count(&app), 0);
    manage_click(&mut app, ClearSearch);
    assert_eq!(app.settings.extension_query.text(), "");
    app.settings.extension_query.set_text(" WRITER ");
    assert_eq!(count(&app), 1);
    app.manage_plugin(Browse(Updates));
    assert_eq!(count(&app), 0);
    app.open_catalog_category(Icons);
    assert_eq!(count(&app), 1);
    for (rect, _) in app
        .extensions_layout(plinth_render::Rect::new(0., 0., 320., 1200.))
        .controls()
    {
        assert!(rect.x >= 0. && rect.right() <= 320.);
    }
    app.set_experimental_extensions(false);
    assert!(app.catalog_releases().is_empty());
}

#[test]
#[ignore = "requires access to the published GitHub catalog"]
fn published_catalog_installs_official_resources_only_after_confirmation() {
    use crate::app::CatalogView::*;
    use crate::layout::PluginAction::*;
    let (mut app, root) = manager("extension-catalog-live");
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(806., 910., 2.);
    app.relayout();
    manage_click(&mut app, Browse(All));
    assert_eq!(
        app.extension_browser().view,
        All,
        "{:?}",
        app.overlays.alert.as_ref().map(|a| &a.detail)
    );
    let ids: Vec<_> = app
        .catalog_releases()
        .iter()
        .enumerate()
        .filter(|(_, r)| r.official && r.compatible())
        .map(|(i, r)| (i, r.id.clone()))
        .collect();
    assert!(!ids.is_empty());
    shoot(&mut app, "extension-catalog");
    for (i, id) in ids {
        app.manage_plugin(Preview(i));
        assert!(app.overlays.form_dialog.is_some());
        assert!(!root.join(&id).exists());
        paint(&mut app);
        let confirm = app
            .hits
            .dialog_parts
            .rect_of(&crate::layout::DialogPart::Confirm)
            .unwrap();
        click(
            &mut app,
            (confirm.x + confirm.w / 2., confirm.y + confirm.h / 2.),
        );
        assert!(app.overlays.form_dialog.is_none());
        assert!(!root.join(&id).exists());
        let detail = &app.overlays.alert.as_ref().unwrap().detail;
        assert!(detail.contains(&id), "{id} review failed: {detail}");
        app.alert_key(&Key::Named(NamedKey::Escape), false);
        assert!(!root.join(&id).exists());
        app.manage_plugin(Download(i));
        let alert = app
            .overlays
            .alert
            .as_ref()
            .expect("expected install confirmation");
        assert!(
            alert.detail.contains(&id),
            "{id} on retry: {}",
            alert.detail
        );
        approve(&mut app);
        assert!(root.join(&id).join("plugin.json").is_file());
        assert!(
            app.extensions
                .entries
                .iter()
                .any(|e| e.id == id && e.is_valid())
        );
    }
    app.clear_flash();
    shoot(&mut app, "extension-installed");
    app.manage_plugin(Browse(Updates));
    let layout = app.extensions_layout(app.settings_layout().body);
    assert_eq!(app.extension_browser().view, Updates);
    assert!(layout.items.is_empty());
    assert!(
        !layout
            .buttons
            .iter()
            .any(|b| matches!(b.part, crate::layout::SettingsPart::Plugin(Download(_))))
    );
}

#[test]
#[ignore = "requires access to the published GitHub catalog and release assets"]
fn published_catalog_updates_and_removes_only_after_confirmation() {
    use crate::app::CatalogView::*;
    use crate::layout::PluginAction::*;
    let (mut app, root) = manager("extension-catalog-update-live");
    app.manage_plugin(Browse(All));
    let (index, id) = app
        .catalog_releases()
        .iter()
        .enumerate()
        .find(|(_, r)| r.official && r.compatible() && r.id.starts_with("plinth.locale-"))
        .map(|(i, r)| (i, r.id.clone()))
        .expect("compatible published language pack");
    let path = root.join(&id).join("plugin.json");
    assert!(!path.exists());
    app.manage_plugin(Download(index));
    approve(&mut app);
    let current = fs::read(&path).unwrap();

    // Simulate an older installed version only in the isolated profile. The update ZIP,
    // catalog version and digest must come from the published release unchanged.
    let mut old: serde_json::Value = serde_json::from_slice(&current).unwrap();
    old["version"] = "0.0.1".into();
    let old = serde_json::to_vec(&old).unwrap();
    fs::write(&path, &old).unwrap();
    app.sync_extensions();
    assert_eq!(app.extensions.entries[0].id, id);
    app.toggle_extension(0);
    app.manage_plugin(Browse(Updates));
    assert_eq!(
        app.extensions_layout(app.settings_layout().body)
            .items
            .len(),
        1
    );
    app.manage_plugin(Download(index));
    assert!(app.overlays.alert.as_ref().unwrap().detail.contains(&id));
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    assert_eq!(fs::read(&path).unwrap(), old);
    app.manage_plugin(Download(index));
    approve(&mut app);
    assert_eq!(fs::read(&path).unwrap(), current);
    assert!(!app.extensions.state.is_enabled(&id));
    app.manage_plugin(Browse(Updates));
    assert!(
        app.extensions_layout(app.settings_layout().body)
            .items
            .is_empty()
    );

    app.manage_plugin(Browse(Installed));
    app.manage_plugin(Remove(0));
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    assert_eq!(fs::read(&path).unwrap(), current);
    app.manage_plugin(Remove(0));
    approve(&mut app);
    assert!(!root.join(id).exists());
    assert!(app.extensions.entries.is_empty());
}

#[test]
fn browser_navigation_never_changes_hidden_preferences() {
    use crate::app::{Focus, input::keyboard::KeyPress};
    use winit::keyboard::{KeyCode, KeyLocation, PhysicalKey};
    let (mut app, _) = manager("catalog-navigation");
    let mut press = |key, code| {
        app.on_key_press(
            &KeyPress {
                logical_key: Key::Named(key),
                physical_key: PhysicalKey::Code(code),
                state: winit::event::ElementState::Pressed,
                location: KeyLocation::Standard,
                text: None,
                repeat: false,
            },
            "",
            None,
        );
        assert!(app.extensions_enabled());
        assert_eq!(
            app.extension_browser().view,
            crate::app::CatalogView::Installed
        );
        app.focus
    };
    assert_eq!(
        press(NamedKey::ArrowLeft, KeyCode::ArrowLeft),
        Focus::Settings
    );
    assert_eq!(press(NamedKey::Tab, KeyCode::Tab), Focus::ExtensionSearch);
    assert_eq!(
        press(NamedKey::ArrowLeft, KeyCode::ArrowLeft),
        Focus::ExtensionSearch
    );
    assert_eq!(press(NamedKey::Tab, KeyCode::Tab), Focus::Settings);
}

#[test]
fn find_shortcut_selects_the_local_extension_query() {
    use winit::keyboard::{KeyCode, KeyLocation, ModifiersState, PhysicalKey};
    let (mut app, _) = manager("catalog-find");
    app.settings.extension_query.set_text("themes");
    app.settings
        .extension_query
        .move_to_edge(crate::field::Direction::Forward, false);
    app.settings.scroll = 200.;
    app.pointer.modifiers = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    app.on_key_press(
        &crate::app::input::keyboard::KeyPress {
            logical_key: Key::Character("f".into()),
            physical_key: PhysicalKey::Code(KeyCode::KeyF),
            state: winit::event::ElementState::Pressed,
            location: KeyLocation::Standard,
            text: None,
            repeat: false,
        },
        "f",
        None,
    );
    assert_eq!(app.focus, crate::app::Focus::ExtensionSearch);
    assert_eq!(app.settings.extension_query.selected_text(), "themes");
    assert_eq!(app.settings.scroll, 0.);
    assert!(app.catalog_releases().is_empty());
}

#[test]
fn silent_catalog_failure_cools_down_without_alert_or_locking_transfers() {
    let (mut app, _) = manager("extension-catalog-silent-cooldown");
    assert!(app.catalog_should_auto_refresh());
    assert!(!app.plugin_transfer_active());

    let request_id = app.link.shared.extension_catalog.borrow().request_id;
    app.finish_catalog_with(request_id, false, Err("offline".into()));

    assert!(app.overlays.alert.is_none());
    assert!(!app.plugin_transfer_active());
    assert!(!app.catalog_loading());
    assert!(!app.catalog_should_auto_refresh());

    // A stale completion from an older request id is ignored.
    let stale_id = request_id;
    app.link
        .shared
        .extension_catalog
        .borrow_mut()
        .begin(Some(crate::plinth::WindowKey::for_test(1)), true)
        .unwrap();
    app.finish_catalog_with(stale_id, true, Ok((Vec::new(), None)));
    assert!(app.catalog_loading());
}

#[test]
fn closing_settings_releases_its_catalog_request_for_the_next_window() {
    use crate::layout::SettingsPage;
    use crate::plinth::Plinth;

    let mut windows = Plinth::new(None, None);
    let main = windows.add_detached(blank_app(false));
    let settings = windows.settings_for_test(main, SettingsPage::General);
    let shared = settings.link.shared.clone();
    let old = shared
        .extension_catalog
        .borrow_mut()
        .begin(settings.link.key, true)
        .unwrap();
    assert!(settings.catalog_loading());
    windows.settle_for_test();
    assert!(windows.app(main).catalog_loading());
    let settings = windows.settings_for_test(main, SettingsPage::General);
    settings.window.hidden = true;
    windows.settle_for_test();
    assert!(!windows.app(main).catalog_loading());
    let next = windows.settings_for_test(main, SettingsPage::General);
    let current = shared
        .extension_catalog
        .borrow_mut()
        .begin(next.link.key, true)
        .unwrap();
    assert_ne!(old, current);
    next.finish_catalog_with(old, true, Err("late".into()));
    assert!(next.catalog_loading());
    assert!(next.overlays.alert.is_none());
    next.finish_catalog_with(current, false, Err("offline".into()));
    assert!(!next.catalog_loading());
}

#[test]
fn open_language_menu_follows_catalog_reordering_and_rejects_old_actions() {
    use crate::app::MenuTarget;
    use crate::app::input::context_menu::{DesktopMenuCommand, MenuCommand, MenuEntry};

    let (mut app, _) = manager("extension-catalog-language-reorder");
    let item = |id: &str, category: &str, official: bool| {
        serde_json::from_value::<plinth_plugin::catalog::Release>(serde_json::json!({
            "id": id, "name": id, "version": "1.2.0", "minPlinth":"0.1.0-beta.1",
            "repository": if official { "DEEIX-AI/plinth-extensions" } else { "writer/ink" },
            "tag":"v1", "asset":"pack.zip", "official":official, "sha256":"a".repeat(64),
            "categories":[category], "summary":{"en":"Extension","zh":"扩展"}
        }))
        .unwrap()
    };
    let language = item("plinth.locale-ja-jp", "languages", true);
    app.finish_catalog(Ok(vec![language.clone()]));
    app.open_context_menu(MenuTarget::SettingsLanguage, (10., 10.));
    let choice = |app: &App| {
        let menu = app.overlays.context_menu.as_ref().unwrap();
        let mut choices = menu.entries.iter().filter_map(|entry| match entry {
            MenuEntry::Item(
                MenuCommand::Desktop(DesktopMenuCommand::InstallCatalogLanguage(choice)),
                true,
            ) => Some(*choice),
            _ => None,
        });
        let choice = choices.next().unwrap();
        assert!(choices.next().is_none());
        choice
    };
    let old = choice(&app);
    assert_eq!(app.catalog_language(old).unwrap().id, language.id);
    app.finish_catalog(Ok(vec![
        item("writer.theme", "themes", false),
        language.clone(),
        item("writer.extra", "languages", false),
    ]));
    assert!(app.catalog_language(old).is_none());
    let current = choice(&app);
    assert_eq!(app.catalog_language(current).unwrap().id, language.id);
    app.reset_catalog();
    assert!(app.catalog_language(current).is_none());
}
