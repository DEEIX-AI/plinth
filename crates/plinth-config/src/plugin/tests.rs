use super::*;

#[test]
fn parses_minimal_manifest_without_winc() {
    let manifest = Plugin::parse(
        r#"{
            // JSONC comment
            "$schema": "urn:plinth:plugin.schema.json",
            "id": "acme.paper",
            "name": "Paper",
            "version": "1.2.3",
            "description": "Calm paper theme",
            "contributes": {
                "themes": ["themes/paper.toml"],
                "styleOverlays": ["overlays/dense.toml"],
                "iconThemes": [{ "id": "ink", "label": "Ink", "path": "./icons/theme.json" }]
            }
        }"#,
    )
    .unwrap();
    assert_eq!(manifest.id, "acme.paper");
    assert_eq!(manifest.name, "Paper");
    assert_eq!(manifest.version, "1.2.3");
    assert_eq!(manifest.description, "Calm paper theme");
    assert_eq!(manifest.platforms, Platforms::ALL);
    assert_eq!(manifest.themes, vec![PathBuf::from("themes/paper.toml")]);
    assert_eq!(
        manifest.style_overlays,
        vec![PathBuf::from("overlays/dense.toml")]
    );
    assert_eq!(manifest.icon_themes.len(), 1);
    assert_eq!(
        manifest.icon_themes[0].path,
        PathBuf::from("icons/theme.json")
    );
    assert!(manifest.problems.is_empty(), "{:?}", manifest.problems);
}

#[test]
fn accepts_legacy_winc_and_empty_permissions_silently() {
    let manifest = Plugin::parse(
        r#"{
            "id": "plinth.lang-fr",
            "name": "Français",
            "version": "0.3.2",
            "winc": ">=0.3.0",
            "permissions": [],
            "contributes": {
                "localizations": [{ "locale": "fr-fr", "name": "Français", "dir": "ui" }]
            }
        }"#,
    )
    .unwrap();
    assert_eq!(manifest.localizations.len(), 1);
    assert_eq!(manifest.localizations[0].locale, "fr-FR");
    assert!(manifest.problems.is_empty(), "{:?}", manifest.problems);
}

#[test]
fn rejects_non_empty_permissions_and_non_string_winc() {
    let err = Plugin::parse(
        r#"{"id":"bad.exec","name":"Bad","version":"1.0.0","permissions":["process"]}"#,
    )
    .unwrap_err();
    assert!(err.contains("permissions"), "{err}");

    assert!(
        Plugin::parse(
            r#"{"id":"bad.perm","name":"Bad","version":"1.0.0","permissions":"process"}"#
        )
        .is_err()
    );
    assert!(
        Plugin::parse(r#"{"id":"bad.winc","name":"Bad","version":"1.0.0","winc":123}"#).is_err()
    );
}

#[test]
fn reports_unknown_and_duplicate_keys_and_invalid_entries() {
    let text = r#"{
        "id": "acme.mixed",
        "name": "First",
        "name": "Second",
        "version": "1.0.0",
        "requires": [],
        "contributes": {
            "snippets": [{ "language": "markdown", "path": "a.json" }],
            "iconThemes": [
                { "id": "bad.id", "label": "Bad", "path": "theme.json" },
                { "id": "ok", "label": "Ok", "path": "../escape.json" }
            ],
            "localizations": [
                { "locale": "not_a_tag", "name": "X", "dir": "ui" },
                { "locale": "ja-jp", "name": "日本語", "dir": "ja" },
                { "locale": "ja-JP", "name": "Dup", "dir": "ja2" }
            ]
        }
    }"#;
    let (parsed, problems) = authoring::analyze(text);
    let (manifest, _) = parsed.unwrap();
    assert_eq!(manifest.name, "Second");
    assert!(manifest.icon_themes.is_empty());
    assert_eq!(manifest.localizations.len(), 1);
    assert_eq!(manifest.localizations[0].locale, "ja-JP");
    assert!(
        problems
            .iter()
            .any(|p| !p.error && p.message.contains("name"))
    );
    assert!(
        problems
            .iter()
            .any(|p| !p.error && p.message.contains("requires"))
    );
    assert!(
        problems
            .iter()
            .any(|p| !p.error && p.message.contains("snippets"))
    );
    assert!(
        problems
            .iter()
            .any(|p| p.error && p.message.contains("bad.id"))
    );
    assert!(
        problems
            .iter()
            .any(|p| p.error && p.message.contains("../escape.json"))
    );
    assert!(
        problems
            .iter()
            .any(|p| p.error && p.message.contains("not_a_tag"))
    );
}

#[test]
fn rejects_invalid_ids_versions_and_platforms() {
    for bad in [
        r#"{"id":"Bad","name":"A","version":"1.0.0"}"#,
        r#"{"id":"a.","name":"A","version":"1.0.0"}"#,
        r#"{"id":"con","name":"A","version":"1.0.0"}"#,
        r#"{"id":"a.b","name":"A","version":"1.0"}"#,
        r#"{"id":"a.b","name":"A","version":"1.0.0","platforms":[]}"#,
        r#"{"id":"a.b","name":"A","version":"1.0.0","platforms":["macos","macos"]}"#,
        r#"{"id":"a.b","name":"A","version":"1.0.0","platforms":["bsd"]}"#,
        r#"[]"#,
    ] {
        assert!(Plugin::parse(bad).is_err(), "{bad}");
    }
    let mac = Plugin::parse(r#"{"id":"a.b","name":"A","version":"1.0.0","platforms":["macos"]}"#)
        .unwrap();
    assert!(mac.platforms.contains(Platform::Macos));
    assert!(!mac.platforms.contains(Platform::Linux));
    assert_eq!(
        manifest_version(r#"{"version":"2.0.0-beta.1"}"#).as_deref(),
        Some("2.0.0-beta.1")
    );
}

#[test]
fn manifest_falls_back_per_key_even_for_third_language_only_packages() {
    let mut tables = LocaleTables::default();
    assert!(tables.insert(
        "fr-FR",
        parse_locale_table(r#"{"name":"Carnet","insert":"Ajouter"}"#).unwrap()
    ));
    assert!(tables.insert("en", parse_locale_table(r#"{"name":"Notes"}"#).unwrap()));
    assert!(tables.insert("zh-CN", parse_locale_table(r#"{"name":"笔记"}"#).unwrap()));
    for (tag, name) in [
        ("zh-CN", "笔记"),
        ("en-US", "Notes"),
        ("fr-FR", "Carnet"),
        ("de-DE", "Notes"),
    ] {
        let mut manifest = Plugin::parse(
            r#"{"id":"author.notes","name":"%name%","version":"1.0.0",
          "contributes":{"templates":[{"id":"add","title":"%insert%","path":"note.md"}]}}"#,
        )
        .unwrap();
        manifest.apply_locale_tag(&tables, tag);
        assert_eq!(manifest.name, name);
        assert_eq!(manifest.templates[0].title, "Ajouter");
        assert!(manifest.problems.is_empty(), "{:?}", manifest.problems);
    }
}

#[test]
fn localizes_manifest_fields_with_fallback() {
    let mut manifest = Plugin::parse(
        r#"{
            "id": "acme.i18n",
            "name": "%title%",
            "version": "1.0.0",
            "description": "%desc%",
            "contributes": {
                "iconThemes": [{ "id": "ink", "label": "%missing%", "path": "theme.json" }]
            }
        }"#,
    )
    .unwrap();
    let mut tables = LocaleTables::default();
    assert!(tables.insert(
        "en-US",
        parse_locale_table(r#"{"title":"Ink","desc":"Icons"}"#).unwrap()
    ));
    assert!(tables.insert("zh-CN", parse_locale_table(r#"{"title":"墨迹"}"#).unwrap()));
    manifest.apply_locale_tag(&tables, "zh-CN");
    assert_eq!(manifest.name, "墨迹");
    assert_eq!(manifest.description, "Icons");
    assert_eq!(manifest.icon_themes[0].label, "%missing%");
    assert_eq!(manifest.problems.len(), 1);
}

#[test]
fn checks_missing_files() {
    let text = r#"{
        "id": "acme.files",
        "name": "Files",
        "version": "1.0.0",
        "contributes": {
            "themes": ["a.toml"],
            "styleOverlays": ["b.toml"],
            "iconThemes": [{ "id": "ink", "label": "Ink", "path": "./icons/theme.json" }]
        }
    }"#;
    let missing = authoring::missing_files(text, &|path| path != "a.toml");
    let paths: Vec<&str> = missing.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(paths, vec!["b.toml", "icons/theme.json"]);
}

#[test]
fn manifest_fields_match_the_embedded_schema() {
    let (schema, _) = Json::parse_jsonc_detailed(authoring::SCHEMA).unwrap();
    assert_eq!(
        schema.get("$id").and_then(Json::as_str),
        Some(authoring::SCHEMA_URL)
    );
    let definitions = schema.get("$defs").unwrap();
    for (object, fields) in [
        (&schema, keys::ROOT_FIELDS),
        (
            definitions.get("contributes").unwrap(),
            keys::CONTRIBUTION_FIELDS,
        ),
    ] {
        let properties = object.get("properties").unwrap().as_object().unwrap();
        let actual: BTreeSet<_> = properties.keys().map(String::as_str).collect();
        assert_eq!(actual, fields.iter().copied().collect());
        assert_eq!(
            object.get("additionalProperties").unwrap().as_bool(),
            Some(false)
        );
    }
    let icon_enum = definitions
        .get("contributes")
        .unwrap()
        .get("properties")
        .unwrap()
        .get("panels")
        .unwrap()
        .get("items")
        .unwrap()
        .get("properties")
        .unwrap()
        .get("groups")
        .unwrap()
        .get("items")
        .unwrap()
        .get("properties")
        .unwrap()
        .get("icon")
        .unwrap()
        .get("enum")
        .unwrap()
        .as_array()
        .unwrap();
    let actual_icons: Vec<&str> = icon_enum.iter().filter_map(Json::as_str).collect();
    assert_eq!(actual_icons, keys::PANEL_GROUP_ICONS);
}

#[test]
fn package_check_preserves_manifest_and_missing_file_diagnostics() {
    let text = r#"{
        "id": "acme.paper",
        "name": "简体", "name": "Paper",
        "version": "1.0.0",
        "contributes": {
            "themes": ["纸.toml"],
            "iconThemes": [{"id":"ink","label":"墨","path":"./ink.json"}]
        }
    }"#;
    for input in [
        text.to_owned(),
        text.replace("1.0.0", "bad"),
        text.replace("1.0.0", "x\""),
    ] {
        let mut expected = authoring::check(&input);
        let missing = authoring::missing_files(&input, &|_| true);
        expected.extend(missing.into_iter().map(|(_, p)| p));
        let (parsed, problems) = authoring::analyze_with_files(&input, &|_| true);
        assert_eq!(problems, expected);
        assert_eq!(parsed.is_some(), input == text);
        if input == text {
            assert_eq!(problems.len(), 3);
            assert!(!problems[0].error);
            assert_eq!(problems[0].start.line, 2);
            assert!(problems[1].error && problems[2].error);
            assert_eq!(problems[1].start.line, 5);
            assert_eq!(problems[2].start.line, 6);
        }
    }
}

#[test]
fn template_titles_follow_locales_but_ids_and_paths_do_not() {
    let text = r#"{
        "id":"example.actions","name":"Entry","version":"1.0.0",
        "contributes":{"templates":[
            {"id":"record","title":"%record%","path":"templates/条目.md"},
            {"id":"more","title":"%more%","path":"more.MARKDOWN"}
        ]}
    }"#;
    let mut manifest = Plugin::parse(text).unwrap();
    let mut tables = LocaleTables::default();
    assert!(tables.insert(
        "zh",
        parse_locale_table(r#"{"record":"插入条目","more":"bad\nlabel"}"#).unwrap()
    ));
    manifest.apply_locale_tag(&tables, "zh-CN");
    assert_eq!(manifest.templates[0].id, "record");
    assert_eq!(manifest.templates[0].path, Path::new("templates/条目.md"));
    assert_eq!(manifest.templates[0].title, "插入条目");
    assert_eq!(manifest.templates[1].title, "%more%");
    assert_eq!(manifest.problems.len(), 1);
    let (_, problems) = authoring::analyze_with_files(text, &|name| name == "templates/条目.md");
    assert_eq!(problems.len(), 1);
    assert!(problems[0].error);
    assert!(problems[0].message.contains("record"));
    assert_eq!(problems[0].start.line, 3);
}

#[test]
fn template_commands_are_bounded_and_declarative() {
    let check = |entries: &str| {
        authoring::check(&format!(
            r#"{{"id":"p.t","name":"T","version":"1.0.0","contributes":{{"templates":[{entries}]}}}}"#
        ))
    };
    let one = r#"{"id":"record","title":"Entry","path":"a.md"}"#;
    assert!(check(one).is_empty());
    for bad in [
        String::new(),
        format!("{one},{one}"),
        one.replace("record", "other.record"),
        one.replace("Entry", &"文".repeat(MAX_TITLE + 1)),
        one.replace("Entry", "  "),
        one.replace("a.md", "../secret.md"),
        one.replace("a.md", "/tmp/secret.md"),
        one.replace("a.md", "file.txt"),
        one.replace("a.md", ".hidden/note.md"),
        one.replace("\"path\"", r#""command":"save","path""#),
    ] {
        assert!(check(&bad).iter().any(|p| p.error), "{bad}");
    }
    let many = (0..=MAX_TEMPLATES)
        .map(|n| one.replace("record", &format!("note{n}")))
        .collect::<Vec<_>>();
    assert!(check(&many[..MAX_TEMPLATES].join(",")).is_empty());
    assert!(check(&many.join(",")).iter().any(|p| p.error));
}

const PANEL_MANIFEST: &str = r#"{
    "id":"writer.notes","name":"Notes","version":"1.0.0",
    "contributes":{
        "panels":[{"id":"notes","title":"%title%","description":"%hint%","actions":["more","record"]}],
        "templates":[{"id":"record","title":"Record","path":"a.md"},{"id":"more","title":"More","path":"b.md"}]
    }
}"#;

#[test]
fn panel_labels_follow_locales_without_changing_action_order_or_ids() {
    let mut manifest = Plugin::parse(PANEL_MANIFEST).unwrap();
    let mut tables = LocaleTables::default();
    assert!(tables.insert(
        "zh",
        parse_locale_table(r#"{"title":"条目","hint":"插入模板"}"#).unwrap()
    ));
    manifest.apply_locale_tag(&tables, "zh-CN");
    assert!(manifest.problems.is_empty());
    let panel = &manifest.panels[0];
    assert_eq!(panel.title, "条目");
    assert_eq!(panel.description, "插入模板");
    assert_eq!(panel.id, "notes");
    assert_eq!(panel.actions, ["more", "record"]);

    let mut manifest = Plugin::parse(PANEL_MANIFEST).unwrap();
    assert!(tables.insert(
        "en",
        parse_locale_table(r#"{"title":"bad\nheader","hint":"bad\u202elabel"}"#).unwrap()
    ));
    manifest.apply_locale_tag(&tables, "en-US");
    assert_eq!(manifest.problems.len(), 2);
    assert_eq!(manifest.panels[0].title, "%title%");
    assert_eq!(manifest.panels[0].description, "%hint%");
}

#[test]
fn panels_only_reference_distinct_template_ids_in_the_same_package() {
    let ids = r#"["more","record"]"#;
    let bad_id = PANEL_MANIFEST.replace(ids, r#"["record","other.more"]"#);
    let problems = authoring::check(&bad_id);
    assert_eq!(problems.len(), 1);
    let spot = &problems[0];
    assert!(spot.error && spot.message.contains("other.more"));
    assert_eq!(spot.start.line, 3);
    let line = bad_id.lines().nth(spot.start.line).unwrap();
    assert_eq!(&line[spot.start.column..spot.end.column], r#""other.more""#);
    for bad in [
        PANEL_MANIFEST.replace(ids, r#"["record","record"]"#),
        PANEL_MANIFEST.replace(ids, r#"["missing"]"#),
        PANEL_MANIFEST.replace(ids, r#"[{"command":"save"}]"#),
        PANEL_MANIFEST.replace(ids, "[]"),
        PANEL_MANIFEST.replace(ids, r#""record""#),
        PANEL_MANIFEST.replace(r#""actions""#, r#""onClick":"save","actions""#),
        PANEL_MANIFEST.replace(r#""actions""#, r#""command""#),
        PANEL_MANIFEST.replace(r#""notes""#, r#""other.notes""#),
        PANEL_MANIFEST.replace("%title%", " "),
        PANEL_MANIFEST.replace("%title%", &"文".repeat(MAX_TITLE + 1)),
        PANEL_MANIFEST.replace("%hint%", &"文".repeat(MAX_PANEL_DESCRIPTION + 1)),
        PANEL_MANIFEST.replace("%hint%", r#"a\nb"#),
        PANEL_MANIFEST.replace(
            r#""panels":["#,
            r#""panels":[{"id":"b","title":"B","actions":["record"]},"#,
        ),
    ] {
        assert!(authoring::check(&bad).iter().any(|p| p.error), "{bad}");
        assert!(Plugin::parse(&bad).unwrap().panels.is_empty());
    }
}

#[test]
fn panel_groups_validate_icons_uniqueness_and_localize_titles() {
    let grouped_only = r#"{
        "id":"example.writing-kit","name":"Writing Kit","version":"1.0.0",
        "contributes":{
            "templates":[
                {"id":"daily","title":"Daily","path":"daily.md"},
                {"id":"weekly","title":"Weekly","path":"weekly.md"},
                {"id":"inbox","title":"Inbox","path":"inbox.md"}
            ],
            "panels":[{
                "id":"main","title":"Writing Tools",
                "groups":[
                    {"title":"%cycle%","icon":"calendar","actions":["daily","weekly"]},
                    {"title":"Capture","icon":"list-tree","actions":["inbox"]}
                ]
            }]
        }
    }"#;
    let mut manifest = Plugin::parse(grouped_only).unwrap();
    assert!(manifest.problems.is_empty(), "{:?}", manifest.problems);
    let mut tables = LocaleTables::default();
    assert!(tables.insert("zh", parse_locale_table(r#"{"cycle":"周期记录"}"#).unwrap()));
    manifest.apply_locale_tag(&tables, "zh-CN");
    assert!(manifest.problems.is_empty(), "{:?}", manifest.problems);
    let panel = &manifest.panels[0];
    assert_eq!(panel.groups.len(), 2);
    assert_eq!(panel.groups[0].title, "周期记录");
    assert_eq!(panel.groups[0].icon.as_deref(), Some("calendar"));
    assert_eq!(panel.effective_actions(), ["daily", "weekly", "inbox"]);
    assert!(panel.ungrouped_actions().is_empty());

    // Report manifest style: both actions & groups present (ungrouped + grouped order preserved).
    let mixed = r#"{
        "id":"example.writing-kit","name":"Writing Kit","version":"1.0.0",
        "contributes":{
            "templates":[
                {"id":"quick","title":"Quick","path":"quick.md"},
                {"id":"daily","title":"Daily","path":"daily.md"},
                {"id":"weekly","title":"Weekly","path":"weekly.md"}
            ],
            "panels":[{
                "id":"main","title":"Writing Tools",
                "actions":["quick","daily","weekly"],
                "groups":[{"title":"Cycle","icon":"calendar","actions":["daily","weekly"]}]
            }]
        }
    }"#;
    let panel = &Plugin::parse(mixed).unwrap().panels[0];
    assert_eq!(panel.ungrouped_actions(), ["quick"]);
    assert_eq!(panel.effective_actions(), ["quick", "daily", "weekly"]);

    // Reject unknown icon (with diagnostic), duplicate across groups, empty groups, missing both, >32 groups.
    let too_many_groups = (0..=MAX_PANEL_GROUPS)
        .map(|i| format!(r#"{{"title":"G{i}","actions":["daily"]}}"#))
        .collect::<Vec<_>>()
        .join(",");
    for bad in [
        grouped_only.replace(r#""calendar""#, r#""calender""#),
        grouped_only.replace(r#"["inbox"]"#, r#"["daily"]"#),
        grouped_only.replace(r#"["inbox"]"#, r#"["unknown"]"#),
        grouped_only.replace(r#""groups":[
                    {"title":"%cycle%","icon":"calendar","actions":["daily","weekly"]},
                    {"title":"Capture","icon":"list-tree","actions":["inbox"]}
                ]"#, r#""groups":[]"#),
        r#"{"id":"a.b","name":"A","version":"1.0.0","contributes":{"templates":[{"id":"daily","title":"D","path":"d.md"}],"panels":[{"id":"p","title":"P"}]}}"#.to_owned(),
        format!(r#"{{"id":"a.b","name":"A","version":"1.0.0","contributes":{{"templates":[{{"id":"daily","title":"D","path":"d.md"}}],"panels":[{{"id":"p","title":"P","groups":[{too_many_groups}]}}]}}}}"#),
    ] {
        assert!(authoring::check(&bad).iter().any(|p| p.error), "{bad}");
        assert!(Plugin::parse(&bad).unwrap().panels.is_empty(), "{bad}");
    }
}
