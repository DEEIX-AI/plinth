use crate as plugin;
use plinth_ext::Tier;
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
        // A Winc-compatible JSONC manifest, plus Plinth icon themes.
        "id":"paper.icons","name":"%title%","version":"1.0.0","winc":">=0.3.0",
        "contributes":{
            "iconThemes":[{"id":"ink","label":"%title%","path":"./icons/theme.json"}],
            "snippets":[{"language":"markdown","path":"snippets.json"}],
        }
    }"#,
    )
    .unwrap();
    fs::write(root.join("locales/en-US.json"), r#"{"title":"Ink"}"#).unwrap();
    fs::write(
        root.join("snippets.json"),
        r#"{
            "Callout":{"prefix":"tip","body":"> Tip"},
            "Rust":{"scope":"rust","prefix":"fn","body":"fn"},
            "Cursor":{"prefix":"stop","body":"$1"},
            "Variable":{"prefix":"select","body":"$TM_SELECTED_TEXT"},
            "Placeholder":{"prefix":"name","body":"${1:name}"}
        }"#,
    )
    .unwrap();
    fs::write(root.join("icons/theme.json"),r#"{
      "defaults":{"fileNames":{"README.md":"a.svg"},"fileExtensions":{"md":"b.svg"},"folder":"a.svg","folderNamesExpanded":{"src":"b.svg"}},
      "dark":{"fileExtensions":{"md":"a.svg"}}
    }"#).unwrap();
    for (name, color) in [("a", "red"), ("b", "blue")] {
        fs::write(root.join(format!("icons/{name}.svg")),format!(r#"<svg width="16" height="16" xmlns="http://www.w3.org/2000/svg"><rect width="16" height="16" fill="{color}"/></svg>"#)).unwrap();
    }
}

#[test]
fn icon_priority_locales_and_dynamic_markdown_snippets() {
    let dir = scratch("icon-priority");
    example(&dir);
    let pkg = plugin::inspect(&dir).unwrap();
    assert!(pkg.supported() && pkg.has_assets());
    assert_eq!(pkg.tier(), Tier::L0);
    assert_eq!(pkg.snippets.len(), 4);
    assert_eq!(pkg.snippets[0].body, "> Tip");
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
fn structurally_valid_executable_pack_does_not_become_a_static_extension() {
    let dir = scratch("executable-plugin");
    fs::write(dir.join("plugin.json"),r#"{"id":"git.example","name":"Git","version":"1.0.0","winc":">=0.3.0","permissions":[{"kind":"process","command":"git","args":["status"]}],"contributes":{"commands":[{"id":"status","title":"Status","command":"git","args":["status"],"in":"background","shell":false}]}}"#).unwrap();
    let pkg = plugin::inspect(&dir).unwrap();
    assert_eq!(pkg.manifest.commands.len(), 1);
    assert_eq!(pkg.tier(), Tier::L1);
    assert!(!pkg.has_assets());
}

#[test]
fn invalid_assets_and_ambiguous_packages_are_rejected() {
    let dir = scratch("unsafe-pack");
    example(&dir);
    fs::write(dir.join("plinth-extension.toml"), "").unwrap();
    assert!(plugin::inspect(&dir).is_err());
    fs::remove_file(dir.join("plinth-extension.toml")).unwrap();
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
        old.replace(">=0.3.0", ">=9.0.0"),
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
fn git_source_validates_urls_before_clone_and_discards_checkout() {
    let root = scratch("git-plugins");
    for url in [
        "file:///no",
        "https://user@example.org/repo",
        "http://example.org/repo",
    ] {
        let result = plugin::from_git(
            &root,
            url,
            |_, _, _| panic!("unexpected clone"),
            plugin::inspect,
        );
        assert!(result.is_err());
    }
    let (p, head) = plugin::from_git(
        &root,
        "https://example.org/repo",
        |dir, _, folder| {
            let repo = dir.join(folder);
            example(&repo);
            fs::create_dir(repo.join(".git")).unwrap();
            Ok("fake-head".into())
        },
        |path| plugin::install(path, &root),
    )
    .unwrap();
    assert_eq!(head, "fake-head");
    assert_eq!(p.manifest.id, "paper.icons");
    assert!(!root.join("paper.icons/.git").exists());
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

const CMD: &str = r#"{
"id":"paper.example","name":"Paper","version":"1.0.0","winc":">=0.3.0",
"permissions":[{"kind":"process","command":"git","args":["status"]}],
"contributes":{"commands":[{"id":"show","title":"Show","command":"git","args":["status","--","${file:name}"],"in":"background","shell":false,
"when":{"projectFiles":[".git"],"extensions":["md"]}}]}}"#;

#[test]
fn manual_commands_need_a_reviewed_installation_and_die_on_replacement() {
    let root = scratch("process-grant");
    let source = root.join("source");
    let dest = root.join("installed");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("plugin.json"), CMD).unwrap();
    let pkg = plugin::install(&source, &dest).unwrap();
    let path = dest.join("paper.example");
    let mut state = plinth_ext::ExtensionsState::default();
    assert!(pkg.can_activate());
    assert_eq!(pkg.grant, plugin::inspect(&path).unwrap().grant);
    assert!(!pkg.enabled(&state));
    assert!(pkg.set_enabled(&mut state, true, None).is_err());
    assert!(pkg.set_enabled(&mut state, true, Some("wrong")).is_err());
    assert!(state.grants.is_empty());
    pkg.set_enabled(&mut state, true, pkg.grant.as_deref())
        .unwrap();
    assert!(pkg.enabled(&state));
    fs::write(path.join("plugin.json"), CMD.replace("1.0.0", "1.1.0")).unwrap();
    assert!(!plugin::inspect(&path).unwrap().enabled(&state));
    let (new, _) = plugin::update("paper.example", &source, &dest).unwrap();
    assert!(!new.enabled(&state));
    assert_ne!(new.grant, pkg.grant);
    new.set_enabled(&mut state, true, new.grant.as_deref())
        .unwrap();
    new.set_enabled(&mut state, false, None).unwrap();
    assert!(state.grants.is_empty());
    assert!(!new.enabled(&state));
}

#[test]
fn invocation_keeps_arguments_literal_and_requires_all_conditions() {
    use plugin::commands::{Context, resolve};
    let root = scratch("process-args");
    let path = root.join("plugin.json");
    fs::write(&path, CMD).unwrap();
    let pkg = plugin::inspect(&root).unwrap();
    let cmd = pkg.local_commands().next().unwrap();
    let file = root.join("a & b.MD");
    let ctx = Context {
        file: Some(&file),
        project: Some(&root),
        ..Context::default()
    };
    assert!(resolve(cmd, ctx).is_none());
    fs::create_dir(root.join(".git")).unwrap();
    let call = resolve(cmd, ctx).unwrap();
    assert_eq!(call.args, ["status", "--", "a & b.MD"]);
    assert_eq!(call.cwd, root);
    assert!(resolve(cmd, Context { file: None, ..ctx }).is_none());
    for unsupported in [
        CMD.replace(
            "\"in\":\"background\"",
            "\"in\":\"background\",\"save\":\"all\"",
        ),
        CMD.replace("\"when\":{", "\"when\":{\"remote\":true,"),
        CMD.replace("\"args\":[\"status\",\"--\"", "\"args\":[\"diff\",\"--\""),
    ] {
        fs::write(&path, unsupported).unwrap();
        if let Ok(pkg) = plugin::inspect(&root) {
            assert_eq!(pkg.local_commands().count(), 0);
        }
    }
}

#[test]
fn concurrent_state_writer_leaves_the_snapshot_untouched() {
    use plugin::commands::{read_state, save_state};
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
fn stale_writers_cannot_restore_a_revoked_grant() {
    use plugin::commands::{read_state, save_state};
    let root = scratch("process-state");
    let path = root.join("extensions-state.json");
    let initial = read_state(&path).unwrap();
    let mut granted = initial.clone();
    granted.grants.insert(
        "example".into(),
        plinth_ext::PermissionGrant {
            permissions_hash: "hash".into(),
        },
    );
    assert!(save_state(&path, &initial, &granted).unwrap());
    assert!(save_state(&path, &granted, &initial).unwrap());
    assert!(!save_state(&path, &granted, &granted).unwrap());
    assert_eq!(read_state(&path).unwrap(), initial);
    fs::write(&path, "broken").unwrap();
    assert!(!save_state(&path, &initial, &granted).unwrap());
}

#[test]
fn settings_inputs_and_flags_are_typed_and_persist_selectively() {
    use plugin::commands::{Context, resolve_with};
    use plugin::fields::{Field, Schema};
    let root = scratch("parameters");
    fs::write(root.join("plugin.json"),r#"{
      "id":"ex.settings","version":"1.0.0","name":"Example","winc":">=0.3.0",
      "permissions":[{"kind":"process","command":"tool"}],
      "contributes":{
        "settings":[
          {"key":"token","title":"Token","type":"secret"},
          {"key":"level","title":"Level","type":"number","default":2,"integer":true,"min":1,"max":5},
          {"key":"verbose","title":"Verbose","type":"boolean","default":true,"flag":"--verbose"},
          {"key":"mode","title":"Mode","type":"choice","default":"fast","options":["fast","slow"]}
        ],
        "inputs":[
          {"key":"otp","title":"Secret","type":"secret"},
          {"key":"more","title":"Options","type":"flags","options":["--a","--b"],"remember":true,"required":true},
          {"key":"value","title":"Value","type":"text","remember":false,"required":true}
        ],
        "commands":[{"id":"go","title":"Go","command":"tool","in":"background","shell":false,
          "args":["${setting:verbose}","${setting:level}","${input:more}","${input:value}"],
          "when":{"settings":{"mode":"fast"}}}]
      }}"#).unwrap();
    let pkg = plugin::inspect(&root).unwrap();
    let schema = Schema::new(&pkg.manifest);
    let cmd = pkg.local_commands().next().unwrap();
    let mut state = plinth_ext::ExtensionsState::default();
    let mut v = schema.values(&state, "ex.settings", Some(&root));
    assert!(schema.setting("token").is_none() && schema.input("otp").is_none());
    let level = Field::Setting("level".into());
    let mode = Field::Setting("mode".into());
    let more = Field::Input("more".into());
    let text = Field::Input("value".into());
    assert_eq!(schema.required_fields(cmd), [more.clone(), text.clone()]);
    for bad in ["6", "1.5", "NaN", ""] {
        assert!(schema.parse(&level, bad).is_none())
    }
    assert!(schema.parse(&more, "[]").is_some());
    for bad in [r#"["--c"]"#, r#"["--a","--a"]"#] {
        assert!(schema.parse(&more, bad).is_none())
    }
    assert!(schema.parse(&mode, "other").is_none());
    assert!(schema.parse(&text, " ").is_none());
    for (f, raw) in [(&level, "4"), (&more, r#"["--b","--a"]"#), (&text, "x y")] {
        f.put(&mut v, schema.parse(f, raw).unwrap());
    }
    let ctx = Context {
        project: Some(&root),
        ..Default::default()
    };
    let call = resolve_with(cmd, ctx, &schema, &v).unwrap();
    assert_eq!(call.args, ["--verbose", "4", "--a", "--b", "x y"]);
    mode.put(&mut v, schema.parse(&mode, "slow").unwrap());
    assert!(resolve_with(cmd, ctx, &schema, &v).is_none());
    schema.store(
        &mut state,
        "ex.settings",
        Some(&root),
        &v,
        &[level.clone(), more.clone(), text.clone()],
    );
    let restored = schema.values(&state, "ex.settings", Some(&root));
    for project in [None, Some(root.join("other"))] {
        let other = schema.values(&state, "ex.settings", project.as_deref());
        assert_eq!(level.get(&other), level.get(&v));
        assert!(more.get(&other).is_none());
    }
    assert_eq!(level.get(&restored), level.get(&v));
    assert_eq!(more.get(&restored), more.get(&v));
    assert!(text.get(&restored).is_none());
}

#[test]
fn interface_resolves_only_own_commands_and_dialogs() {
    use plugin::{
        fields::Schema,
        interface::{Place, Target},
    };
    let root = scratch("interface");
    let src=include_str!("../testdata/transform/plugin.json")
        .replace(r#""platforms": ["macos", "linux"],"#,"")
        .replace(r#""menus": ["#,r#""menus": [{"where":["editor"],"command":"other.plugin.translate"},{"where":["editor"],"command":"copy"},"#);
    fs::write(root.join("plugin.json"), src).unwrap();
    let pkg = plugin::inspect(&root).unwrap();
    let items = pkg.interface(7, &Schema::new(&pkg.manifest));
    assert_eq!(items.len(), 6);
    assert!(items.iter().all(|i| i.index == 7));
    assert_eq!(
        items
            .iter()
            .filter(|i| matches!(i.place, Place::Menu(..)))
            .count(),
        1
    );
    assert!(
        items
            .iter()
            .any(|i| matches!(i.place, Place::Button(..)) && i.target == Target::Dialog(0))
    );
    assert!(items.iter().any(|i| i.target == Target::Settings));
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
      // Winc theme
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
fn only_supported_manual_tools_are_exposed_after_review() {
    use plugin::tools::Operation;
    let dir = scratch("plugin-tools");
    let path = dir.join("plugin.json");
    let manifest = r#"{
      "id":"test.tools","name":"Tools","version":"1.0.0","winc":">=0.3.0",
      "permissions":[{"kind":"process","command":"prettier"}],
      "contributes":{"formatters":[{"language":"markdown","command":"prettier --stdin-filepath {file}","formatOnSave":true}]}
    }"#;
    fs::write(&path, manifest).unwrap();
    let p = plugin::inspect(&dir).unwrap();
    assert_eq!(p.tier(), Tier::L1);
    assert!(!p.enabled(&Default::default()));
    let (op, cmd) = p.actions().next().unwrap();
    assert_eq!(op, Operation::Formatter);
    assert_eq!(cmd.run.args, ["--stdin-filepath", "${file:path}"]);
    assert!(cmd.run_on_save.is_none());
    assert_eq!(cmd.when.languages.as_deref().unwrap(), ["markdown"]);
    for variant in [
        manifest.replace("{file}", "{temp-file}"),
        manifest.replace("prettier --", "other --"),
        manifest.replace("\"formatOnSave\":true", "\"localBin\":[\"bin\"]"),
    ] {
        fs::write(&path, variant).unwrap();
        if let Ok(p) = plugin::inspect(&dir) {
            assert!(!p.can_activate() && p.actions().next().is_none());
        }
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
    fs::write(source.join("plugin.json"), r#"{"id":"paper.icons","name":"Paper","version":"2.0.0","winc":">=0.3.0","contributes":{}}"#).unwrap();
    assert!(Change::stage(&root, &source, Some(id)).is_err());
    assert_eq!(
        plugin::inspect(&root.join(id)).unwrap().manifest.version,
        "1.0.0"
    );
    assert!(plugin::backups(&root).is_empty());
}

#[test]
fn language_pack_is_a_reviewed_l0_resource_and_survives_zip() {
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
        assert_eq!(pkg.tier(), Tier::L0);
        pkg.check_resources().unwrap();
        assert!(pkg.can_activate() && pkg.grant.is_none() && pkg.warnings.is_empty());
        let (lang, coverage) = &pkg.localizations[0];
        assert_eq!(lang.locale, tag);
        assert_eq!(coverage.translated, 2);
        assert!(coverage.unknown.is_empty());
    }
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
    let json = serde_json::json!({
        "id":"writer.ink","name":"Ink","version":version,"winc":">=0.3.0",
        "contributes":{"snippets":[{"language":"markdown","path":"notes.json"}]}
    });
    fs::write(folder.join("plugin.json"), json.to_string()).unwrap();
    fs::write(
        folder.join("notes.json"),
        r#"{"Notes":{"prefix":"notes","body":"My Notes"}}"#,
    )
    .unwrap();
    let data = plugin::pack(&folder).unwrap();
    let entry = serde_json::json!({
        "id":"writer.ink","name":"Ink","version":version,"minPlinth":"0.1.0-beta.1",
        "repository":"writer/ink","tag":"v1","asset":"ink.zip","official":false,
        "sha256":plinth_ext::sha256_hex(&data),"categories":["writing"],"permissions":[],
        "summary":{"en":"Notes","zh":"笔记"}
    });
    (entry, data)
}

fn parse_catalog(entries: &[serde_json::Value]) -> Result<Vec<crate::catalog::Release>, String> {
    crate::catalog::parse(
        &serde_json::to_vec(&serde_json::json!({"schema":1,"extensions":entries})).unwrap(),
    )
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
fn catalog_rejects_spoofed_sources_and_duplicate_ids() {
    let (item, _) = catalog_fixture("1.1.0");
    assert!(parse_catalog(&[item.clone(), item.clone()]).is_err());
    for (key, value) in [
        ("repository", "writer/ink@invalid"),
        ("asset", "../bad.zip"),
        ("tag", "../../ref"),
        ("id", "plinth.ink"),
        ("sha256", "bad"),
        ("minPlinth", "v1"),
    ] {
        let mut malformed = item.clone();
        malformed[key] = value.into();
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
        ("permissions", serde_json::json!([{"kind":"process"}])),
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
fn resource_policy_uses_raw_declarations_and_nested_snippet_variables() {
    let dir = scratch("resource-policy");
    let root = scratch("review");
    let path = dir.join("plugin.json");
    let mut manifest = serde_json::json!({
        "id":"paper.letters","name":"Writing","version":"1.0.0","winc":">=0.3.0",
        "contributes":{"snippets":[{"language":"markdown","path":"pieces.json"}]}
    });
    fs::write(&path, manifest.to_string()).unwrap();
    let pieces = dir.join("pieces.json");
    let write = |body: &str| {
        fs::write(
            &pieces,
            serde_json::json!({
                "Title":{"prefix":"title","body":body}
            })
            .to_string(),
        )
        .unwrap()
    };
    write("$CURRENT_YEAR ${TM_SELECTED_TEXT:${1:Title}}$0");
    plugin::inspect(&dir).unwrap().check_resources().unwrap();
    plugin::Change::stage(&root, &dir, None)
        .unwrap()
        .check_resources()
        .unwrap();
    write("${1:${TM_SELECTED_TEXT:$TM_FILEPATH}}");
    let package = plugin::inspect(&dir).unwrap();
    assert!(package.can_activate());
    assert!(package.check_resources().is_err());
    assert!(
        plugin::Change::stage(&root, &dir, None)
            .unwrap()
            .check_resources()
            .is_err()
    );
    assert!(!root.join("paper.letters").exists());
    write("$0");
    manifest["contributes"]["commands"] = serde_json::json!([]);
    fs::write(&path, manifest.to_string()).unwrap();
    let mixed = plugin::inspect(&dir).unwrap();
    assert!(mixed.has_assets());
    assert!(mixed.check_resources().unwrap_err().contains("commands"));
    manifest["contributes"]
        .as_object_mut()
        .unwrap()
        .remove("commands");
    manifest["contributes"]["newCapability"] = serde_json::json!([]);
    fs::write(&path, manifest.to_string()).unwrap();
    assert!(
        plugin::inspect(&dir)
            .and_then(|p| p.check_resources())
            .is_err()
    );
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

    // 字体路径越界或对比度严重不足均会被拒绝。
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
