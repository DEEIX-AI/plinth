//! Resource builds must enforce the same policy for old installations and new packages.
use crate::app::snapshot::{blank_app, paint, sample_folder};
use crate::layout::SettingsPage;
use plinth_config::files::extensions_dir;
use std::fs;

#[test]
fn resource_switch_is_independent_and_reload_rechecks_the_entire_manifest() {
    let mut app = blank_app(false);
    assert!(SettingsPage::Extensions.available_in_build());
    assert!(!app.extensions_enabled());
    let root = extensions_dir().unwrap();
    let folder = root.join("paper.weekly");
    fs::create_dir_all(&folder).unwrap();
    let source = r#"{
        "id":"paper.weekly","name":"Weekly","version":"1.0.0","winc":">=0.3.0",
        "contributes":{"snippets":[{"language":"markdown","path":"writing.json"}]}
    }"#;
    fs::write(folder.join("plugin.json"), source).unwrap();
    fs::write(
        folder.join("writing.json"),
        r#"{"Weekly":{"prefix":"weekly","body":"$CURRENT_YEAR $1"}}"#,
    )
    .unwrap();
    app.set_experimental_extensions(true);
    assert!(app.extensions.entries[0].is_valid());
    assert!(app.extensions.snippets.is_empty());
    app.toggle_extension(0);
    assert_eq!(app.extensions.snippets.len(), 1);
    fs::write(
        folder.join("plugin.json"),
        source.replace("\"snippets\":", "\"commands\":[],\"snippets\":"),
    )
    .unwrap();
    app.sync_extensions();
    assert!(!app.extensions.entries[0].is_valid());
    assert!(app.extensions.snippets.is_empty());
    assert!(app.extensions.commands.is_empty());
    assert!(app.extensions.items.is_empty());
    app.set_experimental_extensions(false);
    assert!(app.extensions.entries.is_empty());
}

#[test]
fn offline_language_switch_uses_trusted_confirmations_and_restores_the_builtin() {
    // The locale is shared by all application windows in this process.
    if std::env::var_os("PLINTH_ISOLATED_LANGUAGE_TEST").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env("PLINTH_ISOLATED_LANGUAGE_TEST", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let mut app = blank_app(false);
    app.set_experimental_extensions(true);
    for (index, tag) in ["ja-JP", "ko-KR", "de-DE", "fr-FR"].iter().enumerate() {
        app.install_language(index);
        assert_eq!(plinth_i18n::external_locale().as_deref(), Some(*tag));
        assert_eq!(plinth_i18n::trusted!("common-cancel"), "Cancel");
        assert_eq!(plinth_i18n::trusted!("plugin-install"), "Install");
        assert_ne!(plinth_i18n::t!("common-cancel"), "Cancel");
    }
    assert_eq!(plinth_i18n::t!("settings-title"), "Réglages");
    app.set_experimental_extensions(false);
    assert!(plinth_i18n::external_locale().is_none());
}

#[test]
fn disabling_a_legacy_pack_invalidates_its_open_slash_menu() {
    use crate::app::preview::markdown::suggest::Hit;
    use plinth_editor::Command;
    let mut app = blank_app(false);
    let folder = extensions_dir().unwrap().join("paper.daily");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("plinth-extension.toml"),
        r#"
schema_version = 1
id = "paper.daily"
name = "Daily"
version = "1.0.0"
author = "Paper"
description = "Writing"
[contributes]
snippets = "slash.toml"
"#,
    )
    .unwrap();
    fs::write(
        folder.join("slash.toml"),
        r#"
[[snippets]]
id = "daily"
title = "Daily Note"
keywords = ["daily"]
body = "Daily text"
"#,
    )
    .unwrap();
    app.set_experimental_extensions(true);
    app.toggle_extension(0);
    assert_eq!(app.extensions.snippets.len(), 1);
    let doc = sample_folder("legacy-slash").join("daily.md");
    fs::write(&doc, "").unwrap();
    app.open_path(&doc);
    // Record the opened document before typing. Switching documents does not trigger suggestions.
    app.track_suggest();
    app.run(Command::Insert("/daily".into()));
    app.track_suggest();
    let row = app
        .preview
        .markdown
        .suggest
        .hits
        .iter()
        .position(|h| matches!(h, Hit::Snippet { dynamic: false, .. }))
        .unwrap();
    paint(&mut app);
    app.toggle_extension(0);
    assert!(app.extensions.snippets.is_empty());
    app.accept_suggest(row);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text_range(0, usize::MAX)
            .unwrap(),
        "/daily"
    );
}
