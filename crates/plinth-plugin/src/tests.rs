use crate as plugin;
use std::{
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

fn scratch(name: &str) -> PathBuf {
    thread_local! {
        static STORAGE: tempfile::TempDir = tempfile::tempdir().unwrap();
    }
    let dir = STORAGE.with(|root| root.path().join(name));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn example(root: &Path) {
    fs::create_dir_all(root.join("icons")).unwrap();
    fs::create_dir_all(root.join("locales")).unwrap();
    fs::write(
        root.join("plugin.json"),
        r#"{
        // A JSONC manifest with Plinth icon themes.
        "id":"paper.icons","name":"%title%","version":"1.0.0",
        "contributes":{
            "iconThemes":[{"id":"ink","label":"%title%","path":"./icons/theme.json"}]
        }
    }"#,
    )
    .unwrap();
    fs::write(root.join("locales/en-US.json"), r#"{"title":"Ink"}"#).unwrap();
    fs::write(
        root.join("icons/theme.json"),
        r#"{
      "defaults":{"fileNames":{"README.md":"a.svg"},"fileExtensions":{"md":"b.svg"},"folder":"a.svg","folderNamesExpanded":{"src":"b.svg"}},
      "dark":{"fileExtensions":{"md":"a.svg"}}
    }"#,
    )
    .unwrap();
    for (name, color) in [("a", "red"), ("b", "blue")] {
        fs::write(
            root.join(format!("icons/{name}.svg")),
            format!(
                r#"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg"><rect width="16" height="16" fill="{color}"/></svg>"#
            ),
        )
        .unwrap();
    }
}

#[test]
fn icon_priority_and_locales() {
    let dir = scratch("icon-priority");
    example(&dir);
    let pkg = plugin::inspect(&dir).unwrap();
    assert!(pkg.supported() && pkg.has_assets() && pkg.can_activate());
    let icons = &pkg.icons[0];
    assert_eq!(icons.label, "Ink");
    assert_eq!(icons.key, "paper.icons:ink");
    let a = icons.file("README.md", false).unwrap();
    let b = icons.file("other.MD", false).unwrap();
    assert_ne!(a.rgba, b.rgba);
    assert!(Rc::ptr_eq(&a, &icons.file("other.md", true).unwrap()));
    assert!(Rc::ptr_eq(&b, &icons.folder("src", true, false).unwrap()));
    assert!(Rc::ptr_eq(&a, &icons.folder("src", false, false).unwrap()));
    assert!(icons.file("a.rs", true).is_none());
}

#[test]
fn ui_icons_share_assets_and_resolve_by_appearance() {
    let root = scratch("ui-icons");
    example(&root);
    assert!(
        plugin::inspect(&root).unwrap().icons[0]
            .ui_icons(false)
            .is_none()
    );
    fs::write(
        root.join("icons/line.svg"),
        r#"<svg width="16" height="16"><path d="M1 1L15 15" stroke="currentColor"/></svg>"#,
    )
    .unwrap();
    let mapping = root.join("icons/theme.json");
    fs::write(
        &mapping,
        r#"{
        "defaults":{"file":"a.svg","uiIcons":{"search":"line.svg","bold":"a.svg"}},
        "dark":{"uiIcons":{"search":"b.svg"}}
    }"#,
    )
    .unwrap();
    let pkg = plugin::inspect(&root).unwrap();
    let pack = &pkg.icons[0];
    let light = pack.ui_icons(false).unwrap();
    let dark = pack.ui_icons(true).unwrap();
    let green = [0, 170, 64];
    let mask = light.get("search", green).unwrap();
    assert!(
        mask.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[3] != 0 && px[..3] == green)
    );
    assert!(Rc::ptr_eq(&mask, &light.get("search", green).unwrap()));
    assert_ne!(mask, light.get("search", [100; 3]).unwrap());
    assert_eq!(dark.get("search", green).unwrap().rgba[..3], [0, 0, 255]);
    assert!(Rc::ptr_eq(
        &dark.get("bold", green).unwrap(),
        &pack.file("note.md", false).unwrap()
    ));
    assert!(dark.get("settings", green).is_none());
    for invalid in [r#"{"search":"../outside.svg"}"#, r#"{"bad key":"a.svg"}"#] {
        fs::write(
            &mapping,
            format!(r#"{{"defaults":{{"uiIcons":{invalid}}}}}"#),
        )
        .unwrap();
        assert!(plugin::inspect(&root).is_err());
    }
}

#[test]
fn packages_install_once_and_failed_installs_leave_no_visible_entries() {
    let root = scratch("package-install");
    let source = root.join("source");
    let dest = root.join("extensions");
    example(&source);
    let zip = root.join("icons.zip");
    let bytes = plugin::pack(&source).unwrap();
    assert_eq!(bytes, plugin::pack(&source).unwrap());
    fs::write(&zip, bytes).unwrap();
    plugin::install(&zip, &dest).unwrap();
    assert!(plugin::install(&source, &dest).is_err());
    let backup = plugin::remove("paper.icons", &dest).unwrap();
    assert!(backup.join("plugin.json").is_file());
    assert!(!dest.join("paper.icons").exists());
    assert!(plugin::remove("../source", &dest).is_err());
    plugin::install(&source, &dest).unwrap();
    assert!(
        plugin::inspect(&dest.join("paper.icons"))
            .unwrap()
            .has_assets()
    );
    for name in [
        "../escaped",
        "/absolute",
        "..\\outside",
        "x/../../bad",
        "a:file",
        ".git/config",
    ] {
        let data = plinth_preview::zip::write(&[(name, b"x", false)]).unwrap();
        fs::write(&zip, data).unwrap();
        assert!(plugin::install(&zip, &dest).is_err(), "{name}");
    }
    assert!(!root.join("escaped").exists());
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 2);
}

#[test]
fn executable_and_snippet_packs_fail_resource_policy() {
    let root = scratch("rejected-packs");
    let exec_dir = root.join("exec");
    fs::create_dir_all(&exec_dir).unwrap();
    fs::write(
        exec_dir.join("plugin.json"),
        r#"{"id":"git.example","name":"Git","version":"1.0.0","permissions":[{"kind":"process","command":"git","args":["status"]}],"contributes":{"commands":[{"id":"status","title":"Status","command":"git","args":["status"],"in":"background","shell":false}]}}"#,
    )
    .unwrap();
    assert!(plugin::inspect(&exec_dir).is_err());
    assert!(plugin::Change::stage(&root.join("ext"), &exec_dir, None).is_err());

    let snip_dir = root.join("snip");
    fs::create_dir_all(&snip_dir).unwrap();
    fs::write(
        snip_dir.join("plugin.json"),
        r#"{"id":"paper.snip","name":"Snip","version":"1.0.0","contributes":{"snippets":[{"language":"markdown","path":"pieces.json"}]}}"#,
    )
    .unwrap();
    fs::write(
        snip_dir.join("pieces.json"),
        r#"{"Tip":{"prefix":"tip","body":"> Tip"}}"#,
    )
    .unwrap();
    let snip_pkg = plugin::inspect(&snip_dir).unwrap();
    assert!(!snip_pkg.can_activate());
    assert!(snip_pkg.check_resources().is_err());
    assert!(plugin::Change::stage(&root.join("ext"), &snip_dir, None).is_err());

    // Minimal manifests without "winc" and legacy published language packs with "winc" + empty "permissions" both succeed.
    let legacy_lang = root.join("legacy-lang");
    fs::create_dir_all(legacy_lang.join("ui")).unwrap();
    fs::write(
        legacy_lang.join("plugin.json"),
        r#"{"id":"plinth.lang-fr","name":"Français","version":"0.3.2","winc":">=0.3.0","permissions":[],"contributes":{"localizations":[{"locale":"fr-FR","name":"Français","dir":"ui"}]}}"#,
    )
    .unwrap();
    fs::write(legacy_lang.join("ui/main.ftl"), "menu-file = Fichier\n").unwrap();
    let pkg = plugin::inspect(&legacy_lang).unwrap();
    assert!(pkg.supported() && pkg.can_activate());
    assert!(pkg.check_resources().is_ok());
    assert!(pkg.warnings.is_empty(), "{:?}", pkg.warnings);
}

#[test]
fn valid_assets_do_not_mask_unsupported_declarations() {
    let root = scratch("mixed-resources");
    let source = root.join("source");
    let dest = root.join("installed");
    example(&source);
    let manifest = source.join("plugin.json");
    let clean = fs::read_to_string(&manifest).unwrap();
    for mixed in [
        clean.replace("\"contributes\":", r#""main":"bad","contributes":"#),
        clean.replace("\"iconThemes\":", r#""commands":[],"iconThemes":"#),
        clean.replace("\"path\":", r#""unknown":true,"path":"#),
        clean.replace("\"id\":\"ink\"", r#""id":"first","id":"ink""#),
    ] {
        fs::write(&manifest, mixed).unwrap();
        let pkg = plugin::inspect(&source).unwrap();
        assert!(pkg.has_assets());
        assert!(!pkg.can_activate());
        assert!(pkg.check_resources().is_err());
        assert!(plugin::pack(&source).is_err());
        assert!(plugin::Change::stage(&dest, &source, None).is_err());
        assert!(!dest.join("paper.icons").exists());
    }
}

#[test]
fn authoring_rejects_nested_manifests_and_empty_packages() {
    let source = scratch("pack-authoring");
    example(&source);
    for name in [
        "icons/Plugin.JSON",
        "icons/Examples/demo.md",
        "TestData/a.svg",
        "kit.ZIP",
    ] {
        let nested = source.join(name);
        fs::create_dir_all(nested.parent().unwrap()).unwrap();
        fs::write(&nested, "{}").unwrap();
        assert!(plugin::pack(&source).unwrap_err().contains(name));
        fs::remove_file(nested).unwrap();
    }
    assert!(plugin::pack(&source).is_ok());
    fs::write(
        source.join("plugin.json"),
        r#"{"id":"paper.icons","name":"Paper","version":"1.0.0","contributes":{}}"#,
    )
    .unwrap();
    assert!(plugin::pack(&source).is_err());
}

#[test]
fn invalid_assets_and_symlinks_are_rejected() {
    let dir = scratch("unsafe-pack");
    example(&dir);
    for path in ["../secret.svg", "not-found.svg", "/tmp/a.svg"] {
        fs::write(
            dir.join("icons/theme.json"),
            format!(r#"{{"defaults":{{"folder":"{path}"}}}}"#),
        )
        .unwrap();
        assert!(plugin::inspect(&dir).is_err(), "{path}");
    }
    #[cfg(unix)]
    {
        example(&dir);
        std::os::unix::fs::symlink(dir.join("icons/a.svg"), dir.join("link")).unwrap();
        assert!(plugin::inspect(&dir).is_err());
    }
}

#[test]
fn update_preserves_old_version_on_errors_and_supports_restore() {
    let root = scratch("update-plugin");
    let src = root.join("src");
    let dest = root.join("installed");
    example(&src);
    plugin::install(&src, &dest).unwrap();
    let manifest = src.join("plugin.json");
    let old = fs::read_to_string(&manifest).unwrap();
    let installed = dest.join("paper.icons/plugin.json");
    for invalid in [
        "{".to_owned(),
        old.replace("paper.icons", "wrong.id"),
        old.replace(
            r#""version":"1.0.0""#,
            r#""version":"1.0.0","permissions":["process"]"#,
        ),
    ] {
        fs::write(&manifest, invalid).unwrap();
        assert!(plugin::update("paper.icons", &src, &dest).is_err());
        assert_eq!(fs::read_to_string(&installed).unwrap(), old);
    }
    fs::write(&manifest, old.replace("1.0.0", "1.1.0")).unwrap();
    let (new, backup) = plugin::update("paper.icons", &src, &dest).unwrap();
    assert_eq!(new.manifest.version, "1.1.0");
    let (restored, _) = plugin::update("paper.icons", &backup, &dest).unwrap();
    assert_eq!(restored.manifest.version, "1.0.0");
}

#[test]
fn concurrent_state_writer_leaves_the_snapshot_untouched() {
    use plugin::state::{read_state, save_state};
    let dir = scratch("state-lock");
    let path = dir.join("extensions-state.json");
    let initial = read_state(&path).unwrap();
    let mut next = initial.clone();
    next.set_enabled("example.icons", false);
    let lock =
        plinth_config::WorkspaceLayout::acquire_lock_at(&dir.join("extensions-state.json.lock"))
            .unwrap();
    assert!(!save_state(&path, &initial, &next).unwrap());
    assert_eq!(read_state(&path).unwrap(), initial);
    drop(lock);
    assert!(save_state(&path, &initial, &next).unwrap());
    assert_eq!(read_state(&path).unwrap(), next);
}

#[test]
fn stale_writers_cannot_restore_previous_state() {
    use plugin::state::{read_state, save_state};
    let root = scratch("state-cas");
    let path = root.join("extensions-state.json");
    let initial = read_state(&path).unwrap();
    let mut enabled = initial.clone();
    enabled.set_enabled("example", true);
    assert!(save_state(&path, &initial, &enabled).unwrap());
    assert!(save_state(&path, &enabled, &initial).unwrap());
    assert!(!save_state(&path, &enabled, &enabled).unwrap());
    assert_eq!(read_state(&path).unwrap(), initial);
    fs::write(&path, "broken").unwrap();
    assert!(!save_state(&path, &initial, &enabled).unwrap());
}

#[test]
fn theme_identity_survives_updates_and_assets_are_confined() {
    let dir = scratch("theme");
    let path = dir.join("plugin.json");
    let manifest = r#"{"id":"test.theme","name":"Themes","version":"1.0.0","winc":">=0.3.0",
      "contributes":{"themes":["lake.json"]}}"#;
    fs::write(&path, manifest).unwrap();
    fs::write(
        dir.join("lake.json"),
        r##"{
      // JSON theme
      "name":"Lake","base":"winc-night","colors":{"text":"#abc","accent":"#1234",},
    }"##,
    )
    .unwrap();
    let p = plugin::inspect(&dir).unwrap();
    assert!(
        p.can_activate() && p.warnings.is_empty(),
        "{:?}",
        p.warnings
    );
    let theme = &p.themes[0];
    assert!(theme.light.is_none());
    assert_eq!(
        theme.dark.as_ref().unwrap().palette.text,
        plinth_theme::Rgba::hex(0xaabbcc)
    );
    fs::write(
        dir.join("lake.json"),
        r##"{"name":"Sun","colors":{"text":"bad","other":"#abc"}}"##,
    )
    .unwrap();
    fs::write(&path, manifest.replace("1.0.0", "1.1.0")).unwrap();
    let updated = plugin::inspect(&dir).unwrap();
    assert_eq!(theme.meta.id, updated.themes[0].meta.id);
    assert_eq!(updated.warnings.len(), 2);
    for name in ["../lake.json", "missing.json", "/tmp/lake.json"] {
        fs::write(&path, manifest.replace("lake.json", name)).unwrap();
        assert!(plugin::inspect(&dir).is_err(), "{name}");
    }
}

#[test]
fn staged_install_cancellation_replacement_and_recovery_are_isolated() {
    use plugin::{Change, backups};
    let temp = scratch("review-package");
    let root = temp.join("extensions");
    let source = temp.join("package");
    let id = "paper.icons";
    example(&source);
    let prepared = Change::stage(&root, &source, None).unwrap();
    assert_eq!(prepared.preview().to.as_deref(), Some("1.0.0"));
    assert!(!root.join(id).exists());
    drop(prepared);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    let prepared = Change::stage(&root, &source, None).unwrap();
    let manifest = source.join("plugin.json");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest)
            .unwrap()
            .replace("1.0.0", "2.0.0"),
    )
    .unwrap();
    prepared.apply().unwrap();
    let version = || plugin::inspect(&root.join(id)).unwrap().manifest.version;
    assert_eq!(version(), "1.0.0");
    assert!(Change::stage(&root, &source, None).is_err());
    assert!(Change::stage(&root, &source, Some("other.id")).is_err());
    let change = Change::stage(&root, &source, Some(id)).unwrap();
    assert_eq!(change.preview().from.as_deref(), Some("1.0.0"));
    assert_eq!(change.preview().to.as_deref(), Some("2.0.0"));
    change.apply().unwrap();
    assert_eq!(version(), "2.0.0");
    let backup = backups(&root).pop().unwrap();
    Change::stage(&root, &backup.path, Some(id))
        .unwrap()
        .apply()
        .unwrap();
    assert_eq!(version(), "1.0.0");
    let removed = Change::removal(&root, id)
        .unwrap()
        .apply()
        .unwrap()
        .unwrap();
    assert!(!root.join(id).exists());
    let known = backups(&root);
    assert_eq!(known.len(), 1);
    assert_eq!(known[0].path, removed);
    Change::stage(&root, &known[0].path, None)
        .unwrap()
        .apply()
        .unwrap();
    assert_eq!(version(), "1.0.0");
}

#[test]
fn reviewed_packages_reject_stale_updates_and_modified_staging() {
    use plugin::Change;
    let temp = scratch("stale-package");
    let root = temp.join("extensions");
    let source = temp.join("source");
    example(&source);
    let id = "paper.icons";
    let install = Change::stage(&root, &source, None).unwrap();
    let stage = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
    fs::write(stage.join("new.txt"), "changed").unwrap();
    assert!(install.apply().is_err());
    assert!(!root.join(id).exists());
    plugin::install(&source, &root).unwrap();
    let replace = Change::stage(&root, &source, Some(id)).unwrap();
    let remove = Change::removal(&root, id).unwrap();
    fs::write(root.join(id).join("new.txt"), "new").unwrap();
    assert!(replace.apply().is_err());
    assert!(remove.apply().is_err());
    assert!(plugin::backups(&root).is_empty());
    assert!(root.join(id).exists());
}

#[test]
fn desktop_review_rejects_inactive_packages_and_respects_cli_lock() {
    use plugin::Change;
    let temp = scratch("package-review-lock");
    let root = temp.join("extensions");
    let source = temp.join("example");
    example(&source);
    let id = "paper.icons";
    let pending = Change::stage(&root, &source, None).unwrap();
    let lock =
        plinth_config::WorkspaceLayout::try_acquire_lock_at(&root.with_extension("packages.lock"))
            .unwrap()
            .unwrap();
    assert!(pending.apply().is_err());
    assert!(plugin::install(&source, &root).is_err());
    drop(lock);
    plugin::install(&source, &root).unwrap();
    let lock =
        plinth_config::WorkspaceLayout::try_acquire_lock_at(&root.with_extension("packages.lock"))
            .unwrap()
            .unwrap();
    assert!(Change::removal(&root, id).is_err());
    assert!(plugin::remove(id, &root).is_err());
    assert!(plugin::update(id, &source, &root).is_err());
    drop(lock);
    fs::write(
        source.join("plugin.json"),
        r#"{"id":"paper.icons","name":"Paper","version":"2.0.0","winc":">=0.3.0","contributes":{}}"#,
    )
    .unwrap();
    assert!(Change::stage(&root, &source, Some(id)).is_err());
    assert!(plugin::update(id, &source, &root).is_err());
    assert_eq!(
        plugin::inspect(&root.join(id)).unwrap().manifest.version,
        "1.0.0"
    );
    assert!(plugin::backups(&root).is_empty());
}

#[test]
fn direct_install_rejects_a_mixed_package_before_committing() {
    let temp = scratch("mixed-install");
    let source = temp.join("source");
    let root = temp.join("extensions");
    example(&source);
    let manifest = source.join("plugin.json");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        text.replace("\"iconThemes\":", "\"commands\": [], \"iconThemes\":"),
    )
    .unwrap();
    let pkg = plugin::inspect(&source).unwrap();
    assert!(pkg.has_assets());
    assert!(!pkg.can_activate());
    assert!(plugin::install(&source, &root).is_err());
    assert!(!root.join("paper.icons").exists());
    assert!(plugin::backups(&root).is_empty());
}

#[test]
fn language_pack_is_a_reviewed_resource_and_survives_zip() {
    let dir = scratch("languages");
    let root = dir.join("extensions");
    for (tag, id, name, messages) in [
        (
            "ja-JP",
            "plinth.locale-ja-jp",
            "日本語",
            "common-save = 保存\nsettings-title = 設定\n",
        ),
        (
            "fr-FR",
            "plinth.locale-fr-fr",
            "Français",
            "common-save = Enregistrer\nsettings-title = Réglages\n",
        ),
    ] {
        let source = dir.join(tag);
        fs::create_dir_all(source.join("ui")).unwrap();
        let manifest = serde_json::json!({
            "id": id,
            "name": name,
            "version": "1.0.0",
            "winc": ">=0.3.0",
            "contributes": {
                "localizations": [{ "locale": tag, "name": name, "dir": "ui" }]
            }
        });
        fs::write(
            source.join("plugin.json"),
            serde_json::to_string(&manifest).unwrap(),
        )
        .unwrap();
        fs::write(source.join("ui/main.ftl"), messages).unwrap();
        let path = dir.join(format!("{tag}.zip"));
        fs::write(&path, plugin::pack(&source).unwrap()).unwrap();
        let pkg = plugin::install(&path, &root).unwrap();
        pkg.check_resources().unwrap();
        assert!(pkg.can_activate() && pkg.warnings.is_empty());
        let (lang, coverage) = &pkg.localizations[0];
        assert_eq!(lang.locale, tag);
        assert_eq!(coverage.translated, 2);
        assert!(coverage.unknown.is_empty());
    }
}

#[test]
fn previous_language_pack_can_be_installed_but_not_republished_with_stale_arguments() {
    let temp = scratch("previous-language");
    let source = temp.join("source");
    fs::create_dir_all(source.join("ui")).unwrap();
    fs::write(
        source.join("plugin.json"),
        r#"{"id":"plinth.locale-fr-fr","name":"Français","version":"0.1.5",
            "contributes":{"localizations":[{"locale":"fr-FR","name":"Français","dir":"ui"}]}}"#,
    )
    .unwrap();
    fs::write(
        source.join("ui/main.ftl"),
        "common-save = Enregistrer\nsettings-theme-removed = Ancien thème\n",
    )
    .unwrap();
    let package = plugin::install(&source, &temp.join("extensions")).unwrap();
    assert!(package.can_activate());
    assert_eq!(package.localizations[0].1.translated, 1);
    assert!(
        plugin::pack(&source)
            .unwrap_err()
            .contains("settings-theme-removed")
    );
}

#[test]
fn invalid_translation_can_be_identified_for_update_without_loading_it() {
    let root = scratch("outdated-language");
    let dir = root.join("plinth.locale-de-de");
    fs::create_dir_all(dir.join("ui")).unwrap();
    let header = r#"{"id":"plinth.locale-de-de","name":"Deutsch","version":"0.3.0","winc":">=0.3.0",
        "contributes":{"localizations":[{"locale":"de-DE","name":"Deutsch","dir":"ui"}]}}"#;
    fs::write(dir.join("plugin.json"), header).unwrap();
    fs::write(dir.join("ui/main.ftl"), "common-save = { $unexpected }").unwrap();
    assert!(plugin::scan(&dir).is_err());
    assert_eq!(
        plugin::installed_language_version(&dir),
        Some(("0.3.0".to_owned(), true))
    );
    fs::write(
        dir.join("plugin.json"),
        header.replace("locale-de-de", "locale-fr-fr"),
    )
    .unwrap();
    assert_eq!(plugin::installed_language_version(&dir), None);
}

#[test]
fn invalid_language_updates_keep_original_and_cannot_run_code() {
    let dir = scratch("invalid-languages");
    let source = dir.join("source");
    let root = dir.join("extensions");
    fs::create_dir_all(source.join("ui")).unwrap();
    let manifest = r#"{"id":"example.french","name":"Français","version":"1.0.0","winc":">=0.3.0","contributes":{"localizations":[{"locale":"fr-fr","name":"Français","dir":"ui"}]}}"#;
    let save = |m: &str| fs::write(source.join("plugin.json"), m).unwrap();
    save(manifest);
    let set = |content: &str| fs::write(source.join("ui/file.ftl"), content).unwrap();
    set("common-save = Enregistrer");
    let pkg = plugin::install(&source, &root).unwrap();
    assert_eq!(pkg.localizations[0].0.locale, "fr-FR");
    for bad in [
        "broken = {",
        "common-save = A\ncommon-save = B",
        "common-save = A\ncommon-save = { $old }",
        "settings-theme-removed = Pas de paramètre",
        "common-save = { $secret }",
        "unknown-key = no",
    ] {
        set(bad);
        assert!(
            plugin::update("example.french", &source, &root).is_err(),
            "{bad}"
        );
    }
    set("common-save = A");
    for bad in [
        manifest.replace("fr-fr", "!!!"),
        manifest.replace(r#""ui""#, r#""../ui""#),
        manifest.replace(
            r#""contributes""#,
            r#""permissions":[{"kind":"process","command":"git"}],"contributes""#,
        ),
        manifest.replace(
            r#""dir":"ui"}"#,
            r#""dir":"ui"},{"locale":"fr-FR","name":"Test","dir":"ui"}"#,
        ),
    ] {
        save(&bad);
        assert!(plugin::inspect(&source).is_err(), "{bad}");
    }
    assert!(plugin::backups(&root).is_empty());
    assert_eq!(
        fs::read_to_string(root.join("example.french/ui/file.ftl")).unwrap(),
        "common-save = Enregistrer"
    );
}

fn catalog_fixture(version: &str) -> (serde_json::Value, Vec<u8>) {
    let folder = scratch(&format!("catalog-source-{version}"));
    fs::create_dir_all(folder.join("icons")).unwrap();
    let json = serde_json::json!({
        "id":"writer.ink","name":"Ink","version":version,"winc":">=0.3.0",
        "contributes":{"iconThemes":[{"id":"ink","label":"Ink","path":"icons/theme.json"}]}
    });
    fs::write(folder.join("plugin.json"), json.to_string()).unwrap();
    fs::write(
        folder.join("icons/theme.json"),
        r#"{"defaults":{"folder":"a.svg"}}"#,
    )
    .unwrap();
    fs::write(
        folder.join("icons/a.svg"),
        r#"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg"><rect width="16" height="16" fill="red"/></svg>"#,
    )
    .unwrap();
    let data = plugin::pack(&folder).unwrap();
    let entry = serde_json::json!({
        "id":"writer.ink","name":"Ink","version":version,"minPlinth":"0.1.0-beta.1",
        "repository":"writer/ink","tag":"v1","asset":"ink.zip","official":false,
        "sha256":plinth_ext::sha256_hex(&data),"categories":["icons"],"permissions":[],
        "summary":{"en":"Icons","zh":"图标"}
    });
    (entry, data)
}

fn parse_catalog(entries: &[serde_json::Value]) -> Result<Vec<crate::catalog::Release>, String> {
    crate::catalog::parse(
        &serde_json::to_vec(&serde_json::json!({"schema":1,"extensions":entries})).unwrap(),
    )
}

#[test]
fn development_packages_stay_local_even_with_the_official_prefix() {
    let (entry, _) = catalog_fixture("1.0.0");
    for id in ["example.notebook", "example.future"] {
        for official in [false, true] {
            let mut row = entry.clone();
            if official {
                row["official"] = true.into();
                row["repository"] = "DEEIX-AI/plinth-extensions".into();
                row["id"] = format!("plinth.{id}").into();
            } else {
                row["id"] = id.into();
            }
            assert!(
                parse_catalog(&[row]).is_err(),
                "{id}, official = {official}"
            );
        }
    }
    assert!(parse_catalog(&[entry]).is_ok());
}

#[test]
fn catalog_template_category_must_match_the_staged_package() {
    let root = scratch("catalog-templates");
    let (mut entry, icons) = catalog_fixture("1.0.0");
    entry["categories"] = serde_json::json!(["icons", "templates"]);
    let release = parse_catalog(std::slice::from_ref(&entry))
        .unwrap()
        .remove(0);
    assert!(release.stage(&root, &icons, None).is_err());

    let source = scratch("catalog-writing-pack");
    fs::write(
        source.join("plugin.json"),
        serde_json::json!({
            "id":"writer.ink","name":"Ink","version":"1.0.0",
            "contributes":{
                "templates":[{"id":"note","title":"Insert note","path":"note.md"}],
                "panels":[{"id":"tools","title":"Tools","actions":["note"]}]
            }
        })
        .to_string(),
    )
    .unwrap();
    fs::write(source.join("note.md"), "## {{title}}").unwrap();
    let zip = plugin::pack(&source).unwrap();
    entry["sha256"] = plinth_ext::sha256_hex(&zip).into();
    entry["categories"] = serde_json::json!(["icons"]);
    let release = parse_catalog(std::slice::from_ref(&entry))
        .unwrap()
        .remove(0);
    assert!(release.stage(&root, &zip, None).is_err());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    entry["categories"] = serde_json::json!(["templates"]);
    let release = parse_catalog(&[entry]).unwrap().remove(0);
    let change = release.stage(&root, &zip, None).unwrap();
    assert_eq!(change.preview().templates, ["Insert note"]);
    assert_eq!(change.preview().panels, ["Tools"]);
    assert!(!root.join("writer.ink").exists());
}

#[test]
fn catalog_accepts_only_complete_rgb_swatches_without_loading_preview_assets() {
    let (mut entry, _) = catalog_fixture("1.0.0");
    entry["categories"] = serde_json::json!(["themes"]);
    entry["themePreview"] = serde_json::json!({
        "frame":"#000001", "card":"#123456", "text":"#AbCdEF",
        "textMuted":"#778899", "accent":"#ffee11", "selection":"#ff0000"
    });
    let colors = |item| parse_catalog(&[item]).unwrap()[0].theme_colors();
    assert_eq!(
        colors(entry.clone()),
        Some([1, 0x123456, 0xabcdef, 0x778899, 0xffee11, 0xff0000])
    );
    for invalid in [
        "#fff".into(),
        "https://example.com/image.png".into(),
        serde_json::Value::Null,
    ] {
        entry["themePreview"]["card"] = invalid;
        assert_eq!(colors(entry.clone()), None);
    }
}

#[test]
fn catalog_checks_platform_before_install_or_update() {
    use plinth_config::plugin::{Platform, Platforms};
    let (mut row, _) = catalog_fixture("1.0.0");
    assert!(parse_catalog(&[row.clone()]).unwrap()[0].compatible());
    for os in Platforms::ALL.iter() {
        row["platforms"] = serde_json::json!([os.key()]);
        let release = parse_catalog(&[row.clone()]).unwrap().remove(0);
        assert_eq!(release.compatible(), os == Platform::LOCAL);
    }
    for bad in ["[]", "null", r#"["bsd"]"#, r#"["macos","macos"]"#] {
        row["platforms"] = serde_json::from_str(bad).unwrap();
        assert!(parse_catalog(&[row.clone()]).is_err());
    }
}

#[test]
fn catalog_rejects_spoofed_sources_and_duplicate_ids() {
    let (item, _) = catalog_fixture("1.1.0");
    assert!(parse_catalog(&[item.clone(), item.clone()]).is_err());
    for (key, value) in [
        ("repository", serde_json::json!("writer/ink@invalid")),
        ("asset", serde_json::json!("../bad.zip")),
        ("tag", serde_json::json!("../../ref")),
        ("id", serde_json::json!("plinth.ink")),
        ("sha256", serde_json::json!("bad")),
        ("minPlinth", serde_json::json!("v1")),
        ("permissions", serde_json::json!([{"kind":"process"}])),
    ] {
        let mut malformed = item.clone();
        malformed[key] = value;
        assert!(parse_catalog(&[malformed]).is_err(), "{key}");
    }
    assert!(crate::catalog::parse(br#"{"schema":2,"extensions":[]}"#).is_err());
}

#[test]
fn catalog_stages_only_matching_newer_releases_and_leaves_cancelled_changes_uninstalled() {
    let root = scratch("catalog-install");
    let (entry, zip) = catalog_fixture("1.2.0");
    for (key, bad) in [
        ("id", "writer.paper".into()),
        ("version", "2.0.0".into()),
        ("minPlinth", "999.0.0".into()),
    ] {
        let mut changed = entry.clone();
        changed[key] = bad;
        let release = parse_catalog(&[changed]).unwrap().remove(0);
        assert!(release.stage(&root, &zip, None).is_err(), "{key}");
    }
    let release = parse_catalog(&[entry]).unwrap().remove(0);
    assert!(release.stage(&root, &zip[1..], None).is_err());
    drop(release.stage(&root, &zip, None).unwrap());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    release.stage(&root, &zip, None).unwrap().apply().unwrap();
    assert!(release.stage(&root, &zip, Some("1.2.0")).is_err());
    let (next, data) = catalog_fixture("1.10.0");
    let update = parse_catalog(&[next]).unwrap().remove(0);
    assert!(update.stage(&root, &data, Some("1.1.0")).is_err());
    update
        .stage(&root, &data, Some("1.2.0"))
        .unwrap()
        .apply()
        .unwrap();
    assert_eq!(
        plugin::inspect(&root.join("writer.ink"))
            .unwrap()
            .manifest
            .version,
        "1.10.0"
    );
}

#[test]
fn scans_once_and_resolves_icon_labels_without_reading_the_package_again() {
    let root = scratch("locale-scan");
    example(&root);
    fs::write(root.join("locales/fr-FR.json"), r#"{"title":"Encre"}"#).unwrap();
    let scanned = plugin::scan(&root).unwrap();
    fs::remove_dir_all(root).unwrap();
    let package = scanned.resolve("fr-FR");
    assert_eq!(package.manifest.name, "Encre");
    assert_eq!(package.icons[0].label, "Encre");
}

#[test]
fn toml_theme_in_plugin_loads_bundled_fonts_and_style_preset() {
    let root = scratch("plugin-toml-theme");
    let themes_dir = root.join("themes");
    let fonts_dir = themes_dir.join("fonts");
    fs::create_dir_all(&fonts_dir).unwrap();
    fs::write(fonts_dir.join("Custom.ttf"), b"fake-font-bytes").unwrap();
    fs::write(
        themes_dir.join("academic.toml"),
        r##"
schema_version = 1
id = "paper.academic"
name = "Paper Academic"
version = "1.0.0"
color_scheme = "light"
style_preset = "academic"

[typography]
body_font = ["PaperFont"]

[[fonts]]
family = "PaperFont"
src = "fonts/Custom.ttf"
license = "OFL-1.1"

[palette]
frame = "#f5f5f5"
card = "#ffffff"
text = "#1f2328"
text_muted = "#59636e"
accent = "#0969da"
"##,
    )
    .unwrap();
    fs::write(
        root.join("plugin.json"),
        serde_json::json!({
            "id": "paper.academic-theme",
            "name": "Paper Academic Theme",
            "version": "1.0.0",
            "winc": ">=0.3.0",
            "contributes": { "themes": ["themes/academic.toml"] }
        })
        .to_string(),
    )
    .unwrap();

    let pkg = plugin::inspect(&root).unwrap();
    pkg.check_resources().unwrap();
    assert_eq!(pkg.themes.len(), 1);
    let theme = &pkg.themes[0];
    assert!(theme.meta.id.starts_with("plugin."));
    assert_eq!(theme.fonts.assets.len(), 1);
    assert_eq!(theme.fonts.assets[0].family, "PaperFont");
    assert_eq!(
        theme.light.as_ref().unwrap().style.headings[0].rule,
        plinth_theme::style_preset(plinth_theme::StylePresetId::Academic)
            .style
            .headings[0]
            .rule
    );

    let bad_traversal = fs::read_to_string(themes_dir.join("academic.toml"))
        .unwrap()
        .replace("fonts/Custom.ttf", "../escape.ttf");
    fs::write(themes_dir.join("academic.toml"), bad_traversal).unwrap();
    assert!(plugin::inspect(&root).is_err());

    let bad_contrast = r##"
schema_version = 1
id = "paper.academic"
name = "Paper Academic"
version = "1.0.0"
color_scheme = "light"

[palette]
frame = "#ffffff"
card = "#ffffff"
text = "#fafafa"
text_muted = "#fafafa"
accent = "#fafafa"
"##;
    fs::write(themes_dir.join("academic.toml"), bad_contrast).unwrap();
    assert!(plugin::inspect(&root).is_err());

    let pastel_syntax = r##"
schema_version = 1
id = "paper.pastel"
name = "Paper Pastel"
version = "1.0.0"
color_scheme = "light"

[palette]
frame = "#eff1f5"
card = "#eff1f5"
text = "#4c4f69"
text_muted = "#5c5f77"
accent = "#1e66f5"

[syntax]
string = "#40a02b"
number = "#fe640b"
decorator = "#df8e1d"
"##;
    fs::write(themes_dir.join("academic.toml"), pastel_syntax).unwrap();
    let pkg = plugin::inspect(&root).expect("pastel syntax should warn, not fail");
    assert_eq!(pkg.themes.len(), 1);
    assert!(
        pkg.warnings
            .iter()
            .any(|w| w.contains("syntax.string/editor_bg")),
        "expected contrast warning, got: {:?}",
        pkg.warnings
    );
}

#[test]
fn style_overlays_pass_resource_check_and_reject_invalid_toml() {
    let root = scratch("plugin-style-overlays");
    let overlays_dir = root.join("overlays");
    fs::create_dir_all(&overlays_dir).unwrap();
    fs::write(
        overlays_dir.join("editorial.toml"),
        r#"
schema_version = 1
id = "paper.editorial-overlay"
name = "Editorial Overlay"
style_preset = "editorial"

[elements.blockquote]
bar_color = "$accent"
"#,
    )
    .unwrap();
    fs::write(
        root.join("plugin.json"),
        serde_json::json!({
            "id": "paper.editorial-overlay",
            "name": "Editorial Overlay",
            "version": "1.0.0",
            "winc": ">=0.3.0",
            "contributes": { "styleOverlays": ["overlays/editorial.toml"] }
        })
        .to_string(),
    )
    .unwrap();

    let pkg = plugin::inspect(&root).unwrap();
    pkg.check_resources().unwrap();
    assert!(pkg.has_assets());
    assert_eq!(pkg.style_overlays.len(), 1);
    assert_eq!(
        pkg.style_overlays[0].name.as_deref(),
        Some("Editorial Overlay")
    );

    fs::write(overlays_dir.join("editorial.toml"), "invalid_field = 1\n").unwrap();
    assert!(plugin::inspect(&root).is_err());
}

#[test]
fn toml_theme_in_plugin_loads_backdrop_image_and_rejects_traversal() {
    let root = scratch("plugin-backdrop-image");
    let themes_dir = root.join("themes");
    let assets_dir = themes_dir.join("assets");
    fs::create_dir_all(&assets_dir).unwrap();
    fs::write(assets_dir.join("bg.png"), b"tiny-png").unwrap();
    fs::write(
        themes_dir.join("paper.toml"),
        r##"
schema_version = 1
id = "paper.backdrop"
name = "Paper Backdrop"
version = "1.0.0"
color_scheme = "light"

[palette]
frame = "#f5f5f5"
card = "#ffffff"
text = "#1f2328"
text_muted = "#59636e"
accent = "#0969da"

[palette.backdrop]
image = "assets/bg.png"
image_opacity = 0.35
image_fit = "cover"
"##,
    )
    .unwrap();
    fs::write(
        root.join("plugin.json"),
        serde_json::json!({
            "id": "paper.backdrop-plugin",
            "name": "Paper Backdrop Plugin",
            "version": "1.0.0",
            "winc": ">=0.3.0",
            "contributes": { "themes": ["themes/paper.toml"] }
        })
        .to_string(),
    )
    .unwrap();

    let pkg = plugin::inspect(&root).unwrap();
    let img = pkg.themes[0]
        .light
        .as_ref()
        .unwrap()
        .backdrop_image
        .as_ref()
        .expect("backdrop_image loaded");
    assert_eq!(img.src, "assets/bg.png");
    assert!(
        img.path
            .as_ref()
            .is_some_and(|p| p.ends_with("assets/bg.png"))
    );

    let bad = fs::read_to_string(themes_dir.join("paper.toml"))
        .unwrap()
        .replace("assets/bg.png", "../outside.png");
    fs::write(themes_dir.join("paper.toml"), bad).unwrap();
    assert!(plugin::inspect(&root).is_err());
}

#[test]
fn theme_sources_track_only_toml_themes_without_index_skew() {
    let root = scratch("plugin-theme-sources");
    let themes_dir = root.join("themes");
    fs::create_dir_all(&themes_dir).unwrap();
    fs::write(
        themes_dir.join("legacy.json"),
        serde_json::json!({
            "name": "Legacy JSON",
            "base": "winc-day",
            "colors": { "editor.background": "#ffffff" }
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        themes_dir.join("modern.toml"),
        r##"
schema_version = 1
id = "paper.modern"
name = "Paper Modern"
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
    fs::write(
        root.join("plugin.json"),
        serde_json::json!({
            "id": "paper.mixed-themes",
            "name": "Paper Mixed Themes",
            "version": "1.0.0",
            "winc": ">=0.3.0",
            "contributes": { "themes": ["themes/legacy.json", "themes/modern.toml"] }
        })
        .to_string(),
    )
    .unwrap();

    let pkg = plugin::inspect(&root).unwrap();
    assert_eq!(pkg.themes.len(), 2);
    assert_eq!(pkg.theme_sources.len(), 1);
    let legacy_id = &pkg.themes[0].meta.id;
    let modern_id = &pkg.themes[1].meta.id;
    assert!(!pkg.theme_sources.contains_key(legacy_id));
    assert!(
        pkg.theme_sources
            .get(modern_id)
            .is_some_and(|p| p.ends_with("themes/modern.toml"))
    );
}

const TEMPLATE_MANIFEST: &str = r#"{
    "id":"example.actions","name":"Entries","version":"1.0.0",
    "contributes":{"templates":[{"id":"record","title":"插入记录","path":"record.md"}]}
}"#;

#[test]
fn template_only_archive_is_reviewed_and_updated_without_caching_the_body() {
    let dir = scratch("template-archive");
    let source = dir.join("source");
    let root = dir.join("extensions");
    let installed = root.join("example.actions");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("plugin.json"), TEMPLATE_MANIFEST).unwrap();
    fs::write(source.join("record.md"), "条目 🌳 {{cursor}}").unwrap();
    let archive = dir.join("entries.zip");
    fs::write(&archive, plugin::pack(&source).unwrap()).unwrap();
    let pending = plugin::Change::stage(&root, &archive, None).unwrap();
    assert_eq!(pending.preview().templates, ["插入记录"]);
    assert!(pending.preview().panels.is_empty());
    assert!(!installed.exists());
    pending.apply().unwrap();
    let package = plugin::scan(&installed).unwrap().resolve("zh-CN");
    assert!(package.can_activate());
    let path = &package.manifest.templates[0].path;
    assert_eq!(
        plugin::read_template(&installed, path).unwrap(),
        "条目 🌳 {{cursor}}"
    );
    fs::write(
        source.join("plugin.json"),
        TEMPLATE_MANIFEST.replace("1.0.0", "1.1.0"),
    )
    .unwrap();
    fs::write(source.join(path), "更新").unwrap();
    let pending = plugin::Change::stage(&root, &source, Some("example.actions")).unwrap();
    assert_eq!(pending.preview().to.as_deref(), Some("1.1.0"));
    let backup = pending.apply().unwrap().unwrap();
    assert_eq!(plugin::read_template(&installed, path).unwrap(), "更新");
    assert_eq!(
        plugin::read_template(&backup, path).unwrap(),
        "条目 🌳 {{cursor}}"
    );
}

#[test]
fn review_panel_with_templates_and_refuse_invalid_update_as_a_unit() {
    let dir = scratch("panel-archive");
    let source = dir.join("source");
    let root = dir.join("extensions");
    fs::create_dir(&source).unwrap();
    let manifest = TEMPLATE_MANIFEST.replace(
        r#""templates""#,
        r#""panels":[{"id":"entries","title":"条目","actions":["record"]}],"templates""#,
    );
    fs::write(source.join("plugin.json"), &manifest).unwrap();
    fs::write(source.join("record.md"), "问题").unwrap();
    let archive = dir.join("entries.zip");
    fs::write(&archive, plugin::pack(&source).unwrap()).unwrap();
    let pending = plugin::Change::stage(&root, &archive, None).unwrap();
    assert_eq!(pending.preview().templates, ["插入记录"]);
    assert_eq!(pending.preview().panels, ["条目"]);
    pending.apply().unwrap();

    fs::write(source.join("record.md"), "replacement").unwrap();
    let bad = manifest.replace(r#"["record"]"#, r#"["other.record"]"#);
    fs::write(source.join("plugin.json"), bad).unwrap();
    assert!(plugin::Change::stage(&root, &source, Some("example.actions")).is_err());
    let installed = root.join("example.actions");
    let package = plugin::inspect(&installed).unwrap();
    assert!(package.can_activate());
    assert_eq!(package.manifest.panels[0].actions, ["record"]);
    assert!(package.manifest.panels[0].description.is_empty());
    assert_eq!(
        fs::read_to_string(installed.join("record.md")).unwrap(),
        "问题"
    );
}

#[test]
fn empty_templates_are_rejected_during_pack_install_and_invocation() {
    let dir = scratch("template-empty");
    let root = dir.join("extensions");
    let source = dir.join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("plugin.json"), TEMPLATE_MANIFEST).unwrap();
    let file = Path::new("record.md");
    for body in [
        "",
        " \t\r\n　",
        "{{cursor}}",
        "\u{feff} {{ cursor }}\n{{cursor}}",
    ] {
        fs::write(source.join(file), body).unwrap();
        assert!(
            plugin::read_template(&source, file)
                .unwrap_err()
                .contains("record.md")
        );
        assert!(plugin::inspect(&source).is_err());
        assert!(plugin::pack(&source).is_err());
        assert!(plugin::install(&source, &root).is_err());
        assert!(!root.join("example.actions").exists());
    }
    for body in [
        "---\ntags: [test]\n---\n",
        "{{title}}",
        "{{cursor}}正文",
        "{{unknown}}",
    ] {
        fs::write(source.join(file), body).unwrap();
        assert_eq!(plugin::read_template(&source, file).unwrap(), body);
        assert!(plugin::pack(&source).is_ok());
    }
}

#[test]
fn templates_recheck_file_bounds_and_identity_at_install_and_read() {
    let dir = scratch("template-bounds");
    let root = dir.join("extensions");
    let source = dir.join("source");
    fs::create_dir(&source).unwrap();
    let file = Path::new("record.md");
    let manifest = source.join("plugin.json");
    fs::write(&manifest, TEMPLATE_MANIFEST).unwrap();
    let rejected = || {
        assert!(plugin::read_template(&source, file).is_err());
        assert!(plugin::install(&source, &root).is_err());
        assert!(!root.join("example.actions").exists());
    };
    rejected();
    let path = source.join(file);
    fs::write(&path, vec![b'a'; plugin::MAX_TEMPLATE_BYTES as usize + 1]).unwrap();
    assert!(plugin::scan(&source).is_err());
    rejected();
    fs::write(&path, [0xff]).unwrap();
    // Registry discovery only needs the declaration. Explicit validation checks UTF-8 too.
    assert!(plugin::scan(&source).is_ok());
    rejected();
    fs::write(&path, "valid").unwrap();
    for bad in ["../source/record.md", "plugin.json", "./record.md"] {
        assert!(plugin::read_template(&source, Path::new(bad)).is_err());
    }
    for invalid in [
        TEMPLATE_MANIFEST.replace("\"templates\"", r#""commands":[],"templates""#),
        TEMPLATE_MANIFEST.replace("\"templates\"", r#""panels":[],"templates""#),
        TEMPLATE_MANIFEST.replace("\"templates\"", r#""localizations":[],"templates""#),
        TEMPLATE_MANIFEST.replace("\"title\"", r#""onClick":"edit","title""#),
    ] {
        fs::write(&manifest, invalid).unwrap();
        assert!(plugin::Change::stage(&root, &source, None).is_err());
        assert!(!root.join("example.actions").exists());
    }
}

#[cfg(unix)]
#[test]
fn templates_reject_replaced_package_and_file_links() {
    use std::os::unix::fs::symlink;
    let dir = scratch("template-links");
    let source = dir.join("package");
    fs::create_dir(&source).unwrap();
    let path = Path::new("record.md");
    fs::write(source.join(path), "local").unwrap();
    fs::write(source.join("plugin.json"), TEMPLATE_MANIFEST).unwrap();
    assert!(plugin::inspect(&source).unwrap().can_activate());
    symlink(&source, dir.join("linked-package")).unwrap();
    assert!(plugin::read_template(&dir.join("linked-package"), path).is_err());
    symlink(&source, source.join("linked-dir")).unwrap();
    assert!(plugin::read_template(&source, Path::new("linked-dir/record.md")).is_err());
    fs::rename(source.join(path), dir.join("outside.md")).unwrap();
    symlink(dir.join("outside.md"), source.join(path)).unwrap();
    assert!(plugin::read_template(&source, path).is_err());
    assert!(plugin::inspect(&source).is_err());
}

#[test]
fn icon_theme_schema_is_valid_json_and_accepts_schema_field() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../docs/schemas/icon-theme-v1.schema.json"
    ))
    .unwrap();
    assert_eq!(
        schema.get("$id").and_then(serde_json::Value::as_str),
        Some("urn:plinth:icon-theme-v1.schema.json")
    );

    let dir = scratch("icon-schema-field");
    fs::write(
        dir.join("plugin.json"),
        r#"{"id":"acme.icon-schema","name":"Icons","version":"1.0.0","contributes":{"iconThemes":[{"id":"ink","label":"Ink","path":"icons.json"}]}}"#,
    )
    .unwrap();
    fs::write(
        dir.join("icons.json"),
        r#"{"$schema":"urn:plinth:icon-theme-v1.schema.json","defaults":{"folder":"f.svg"}}"#,
    )
    .unwrap();
    fs::write(
        dir.join("f.svg"),
        r##"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg"><rect width="16" height="16" fill="#3b82f6"/></svg>"##,
    )
    .unwrap();
    let pkg = plugin::inspect(&dir).unwrap();
    assert_eq!(pkg.icons.len(), 1);
    assert!(pkg.can_activate());
}
