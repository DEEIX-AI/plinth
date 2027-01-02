//! [`Config`] 的测试：各节的读入、校验、问题报告、序列化，以及写回时保留不认识的键。

use super::*;

#[test]
fn sidebar_tools_merge_old_ids_in_first_seen_order() {
    let raw = r#"{"ui":{"rightSidebarTools":["outgoing","tags","incoming","keys","properties","links","history"]}}"#;
    let (config, problems) = Config::parse(raw);
    assert!(problems.is_empty());
    assert_eq!(
        config.ui_right_sidebar_tools,
        ["links", "tags", "properties", "history"]
    );
}

#[test]
fn sidebar_transparency_accepts_percentages_and_rejects_invalid_values() {
    for value in [0, 100] {
        let raw = format!(r#"{{"ui":{{"sidebarTransparency":{value}}}}}"#);
        let (config, problems) = Config::parse(&raw);
        assert!(problems.is_empty());
        assert_eq!(config.ui_sidebar_transparency, Some(value));
    }
    for value in ["-1", "101", "true"] {
        let raw = format!(r#"{{"ui":{{"sidebarTransparency":{value}}}}}"#);
        let (config, problems) = Config::parse(&raw);
        assert_eq!(problems.len(), 1);
        assert_eq!(config.ui_sidebar_transparency, None);
    }
}

#[test]
fn manual_image_upload_is_user_only_and_ports_are_strict() {
    let raw =
        r#"{"markdown":{"imageUpload":true,"imageUploadKeepLocal":false,"imageUploadPort":36679}}"#;
    let project = Config::parse_project(raw).0;
    assert_eq!(project.markdown_image_upload, None);
    assert_eq!(project.markdown_image_upload_keep_local, None);
    assert_eq!(project.markdown_image_upload_port, None);
    let (config, errors) = Config::parse(raw);
    assert!(errors.is_empty());
    assert_eq!(config.markdown_image_upload, Some(true));
    assert_eq!(config.markdown_image_upload_keep_local, Some(false));
    assert_eq!(config.markdown_image_upload_port, Some(36679));
    for input in ["0", "65536", "-5", "3.01", "false"] {
        let (config, problems) = Config::parse(&raw.replace("36679", input));
        assert!(config.markdown_image_upload_port.is_none());
        assert!(!problems.is_empty());
    }
}

#[test]
fn project_configs_apply_format_and_ignore_legacy_attribution() {
    let (config, problems) = Config::parse_project(
        r#"{
                "format": { "onSave": true, "commands": { "TypeScript": "biome format --stdin-file-path={file}" } },
                "attribution": { "enabled": true, "showHighlights": false },
                "editor": { "size": 30 }
            }"#,
    );
    assert_eq!(config.format_on_save, Some(true));
    assert_eq!(
        config.format_commands.get("typescript").map(String::as_str),
        Some("biome format --stdin-file-path={file}")
    );
    assert_eq!(config.editor_size, None, "项目改不了编辑器的字号");
    assert_eq!(
        problems,
        ["工作区设置仅支持 format 和部分 markdown 附件设置，已忽略 editor。"]
    );
    assert!(!Config::parse_project("[]").1.is_empty());

    let dir = std::env::temp_dir().join(format!("plinth-project-config-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(Config::load_project(&dir).is_none());
    std::fs::create_dir_all(dir.join(".plinth")).unwrap();
    std::fs::write(
        project_config_path(&dir),
        r#"{"format": {"onSave": false}, "attribution": {"enabled": false}}"#,
    )
    .unwrap();
    let (config, problems) = Config::load_project(&dir).unwrap();
    assert_eq!((config.format_on_save, problems.len()), (Some(false), 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn malformed_json_does_not_panic() {
    for text in [
        "",
        "{",
        "[]",
        "null",
        r#"{"a" 1}"#,
        r#"{"a": }"#,
        r#"{"editor": {"size": 14}} 后面还有东西"#,
        // 扁平的点号键不被识别：报告中出现「无法识别 editor.size」。
        r#"{"editor.size": 14}"#,
        "{\"editor.font\": \"Menlo\n\"}",
    ] {
        let (config, problems) = Config::parse(text);
        assert!(!problems.is_empty(), "{text:?} 应该报错");
        assert_eq!(config, Config::default(), "{text:?} 应该退回默认值");
    }
}

#[test]
fn round_trips_through_json() {
    let config = Config {
        editor_font: Some("Menlo".to_string()),
        editor_size: Some(14.0),
        ui_font: Some("「带引号」的字体".to_string()),
        ui_size: Some(12.5),
        ui_zoom: Some(150),
        ui_native_title_bar: Some(true),
        ui_menu_button: Some(false),
        ui_menu_bar: Some(true),
        ui_native_menus: Some(false),
        ui_animations: Some(false),
        ui_motion: {
            let mut motion = MotionPreferences::default();
            for effect in Motion::ALL {
                motion.set(effect, Some(!effect.default_enabled()));
            }
            motion
        },
        ui_sidebar_vibrancy: Some(false),
        ui_sidebar_transparency: Some(67),
        ui_persistent_tabs: Some(true),
        ui_layout_preset: Some(LayoutPreset::Workbench),
        ui_editor_surface: Some(SurfaceStyle::Flat),
        ui_right_sidebar_surface: Some(SurfaceStyle::Flat),
        ui_right_sidebar_tools: vec!["tags".into(), "outline".into()],
        ui_sidebar_surface: Some(SurfaceStyle::Card),
        ui_tab_bar_mode: Some(TabBarMode::Always),
        ui_tab_style: Some(TabStyle::Pill),
        ui_icon_style: Some(IconStyle::Filled),
        ui_file_icons: Some(FileIcons::System),
        ui_show_file_icons: Some(false),
        ui_file_icon_theme: Some("acme.icons:ink".into()),
        ui_hide_markdown_extension: Some(true),
        ui_tree_menu_style: Some(TreeMenuStyle::NoteFirst),
        ui_tree_double_click: Some(TreeDoubleClick::CurrentWindow),
        ui_sidebar_auto_peek: Some(false),
        ui_sidebar_density: Some(UiDensity::Comfortable),
        ui_outline_side: Some(OutlineSide::Right),
        ui_accent_color: Some("#285E50".to_string()),
        ui_word_count_unit: Some(WordCountUnit::Characters),
        ui_developer_mode: Some(true),
        ui_markdown_layout_guides: Some(true),
        ui_markdown_input_trace: Some(true),
        status_bar_show_words: Some(false),
        status_bar_show_lines: Some(false),
        status_bar_show_read_time: Some(false),
        status_bar_show_modified: Some(false),
        status_bar_show_created: Some(true),
        status_bar_date_format: Some(StatusBarDateFormat::FullDateTime),
        status_bar_mode: Some(StatusBarMode::Bar),
        status_bar_show_position: Some(false),
        status_bar_show_save_state: Some(false),
        status_bar_show_spell_check: Some(false),
        status_bar_show_encoding: Some(true),
        status_bar_show_backlinks: Some(true),
        status_bar_show_focus: Some(false),
        status_bar_show_typewriter: Some(false),
        status_bar_show_text_direction: Some(true),
        status_bar_show_selection: Some(false),
        status_bar_auto_fade: Some(true),
        smooth_scrolling: Some(false),
        tab_width: Some(8),
        auto_save: Some(AutoSave::AfterDelay),
        auto_save_delay: Some(1000),
        save_on_switch: Some(true),
        hot_exit: Some(false),
        confirm_close: Some(true),
        restore_folder: Some(false),
        startup_behavior: Some(StartupBehavior::RestoreFolders),
        external_file_open: Some(ExternalFileOpen::NewWindow),
        quit_on_last_window_close: Some(true),
        default_file_location: Some("/tmp/notes".to_string()),
        open_folder_in_new_window: Some(true),
        sticky_scroll: Some(false),
        word_wrap: Some(true),
        whole_lines: Some(true),
        minimap: Some(true),
        outline: Some(false),
        render_whitespace: Some(RenderWhitespace::Trailing),
        diff_inline: Some(true),
        line_numbers: Some(LineNumbers::Off),
        status_bar: Some(false),
        restore_window: Some(false),
        theme: Some(ThemeChoice::Dark),
        light_theme: Some("paper".to_string()),
        dark_theme: Some("ember".to_string()),
        theme_colors: BTreeMap::from([("plinth.pastel.dark.accent".into(), "#98C6FF".into())]),
        theme_colorways: BTreeMap::from([("plinth.pastel".into(), "rose".into())]),
        theme_rhythms: BTreeMap::from([("demo.reading".into(), "dense".into())]),
        theme_options: BTreeMap::from([("demo.reading.three-line".into(), "true".into())]),
        language: Some(LocaleChoice::Fixed(plinth_i18n::Locale::EnUs)),
        markdown_remote_images: Some(false),
        markdown_text_width: Some(TextWidth::Wide),
        markdown_default_view: Some(MarkdownDefaultView::Source),
        ui_advanced_fonts: Some(true),
        ui_latin_font: Some("Avenir Next".to_string()),
        ui_cjk_font: Some("PingFang SC".to_string()),
        editor_latin_font: Some("JetBrains Mono".to_string()),
        editor_cjk_font: Some("Sarasa Mono SC".to_string()),
        markdown_latin_font: Some("Inter".to_string()),
        markdown_cjk_font: Some("Source Han Sans SC".to_string()),
        markdown_body_font: Some("PingFang SC".to_string()),
        markdown_heading_font: Some("Noto Serif CJK SC".to_string()),
        markdown_custom_font_size: Some(true),
        markdown_font_size: Some(18.0),
        markdown_font_weight: Some(450),
        markdown_line_height: Some(1.7),
        markdown_content_width: Some(800),
        markdown_paragraph_spacing: Some(1.25),
        markdown_first_line_indent: Some(2),
        markdown_text_direction: Some(TextDirection::Rtl),
        markdown_letter_spacing: Some(-0.02),
        markdown_line_numbers: Some(false),
        markdown_outline: Some(false),
        markdown_code_line_numbers: Some(true),
        markdown_shortcuts: Some(false),
        markdown_focus: Some(FocusMode::Paragraph),
        markdown_typewriter: Some(true),
        markdown_typewriter_sync_focus: Some(true),
        markdown_auto_space_cjk: Some(true),
        markdown_auto_pair_cjk: Some(false),
        markdown_corner_quotes: Some(true),
        markdown_cjk_shortcuts: Some(false),
        markdown_smart_quotes: Some(true),
        markdown_smart_dashes: Some(true),
        markdown_text_replacements: Some(true),
        markdown_link_click: Some(LinkClickBehavior::Open),
        markdown_copy_as_markdown: Some(false),
        markdown_paste_html_as_markdown: Some(false),
        markdown_spell_check: Some(true),
        markdown_spell_auto_correct: Some(true),
        markdown_spell_check_dictionary: Some(vec!["Plinth".to_owned()]),
        markdown_preserve_line_breaks: Some(true),
        markdown_strict_mode: Some(false),
        markdown_front_matter_view: Some(FrontMatterView::Source),
        markdown_hide_empty_front_matter: Some(true),
        markdown_bullet_marker: Some(BulletMarker::Asterisk),
        markdown_indent_size: Some(MarkdownIndentSize::Four),
        markdown_ext_highlight: Some(false),
        markdown_ext_super_sub: Some(true),
        markdown_ext_wiki_links: Some(false),
        markdown_ext_footnotes: Some(false),
        markdown_ext_callouts: Some(false),
        markdown_ext_comments: Some(false),
        markdown_code_word_wrap: Some(false),
        markdown_math_enabled: Some(true),
        markdown_math_single_dollar: Some(false),
        markdown_math_latex_delimiters: Some(false),
        markdown_task_strikethrough: Some(false),
        markdown_ext_emoji: Some(false),
        markdown_ext_autolink: Some(false),
        markdown_ext_toc: Some(false),
        markdown_table_horizontal_scroll: Some(false),
        markdown_math_align: Some(MathAlign::Left),
        markdown_mermaid_enabled: Some(false),
        markdown_diagram_collapse_tall: Some(false),
        markdown_new_doc_default_h1: Some(true),
        markdown_collapse_tall_blocks: Some(true),
        markdown_heading_shortcuts_typora: Some(true),
        markdown_collapsible_headings: Some(true),
        markdown_drag_heading_section: Some(true),
        markdown_selection_toolbar: Some(false),
        markdown_hide_syntax: Some(true),
        markdown_auto_pair: Some(false),
        markdown_tab_escape: Some(false),
        markdown_prose_tab_ascii: Some(true),
        markdown_ask_image_name: Some(true),
        markdown_image_html: Some(true),
        markdown_image_empty_alt: Some(true),
        markdown_image_folder: Some("${filename}.assets".to_string()),
        markdown_image_name: Some("${date}".to_string()),
        markdown_image_insert_action: Some(ImageInsertAction::CopyAlways),
        markdown_image_path_style: Some(ImagePathStyle::DotSlash),
        markdown_escape_image_url: Some(true),
        markdown_image_localize_remote: Some(true),
        markdown_image_upload: Some(true),
        markdown_image_upload_keep_local: Some(false),
        markdown_image_upload_port: Some(37899),
        markdown_drop_file_action: Some(DropFileAction::InsertLink),
        update_auto_check: Some(false),
        telemetry_enabled: Some(false),
        confirm_drag_and_drop: Some(false),
        compact_folders: Some(false),
        preview_on_click: Some(true),
        external_terminal: Some("test-terminal".to_string()),
        terminal_enabled: Some(true),
        terminal_font: Some("Menlo".to_owned()),
        terminal_size: Some(12.0),
        terminal_scrollback: Some(5000),
        option_as_meta: Some(OptionAsMeta::Both),
        terminal_minimum_contrast: Some(4.5),
        terminal_shell: Some("wsl.exe -d Ubuntu".to_owned()),
        terminal_shell_integration: Some(false),
        terminal_confirm_close: Some(false),
        terminal_prompt: Some(false),
        terminal_copy_on_select: Some(true),
        terminal_bold_is_bright: Some(true),
        terminal_right: Some(true),
        terminal_vertical_tabs: Some(true),
        terminal_application_priority: Some(true),
        drop_folder: Some(FolderDrop::Add),
        system_proxy: Some(false),
        network_proxy: Some("http://127.0.0.1:7890".to_owned()),
        shortcuts: [
            ("quickOpen".to_owned(), vec!["cmd+p".to_owned()]),
            ("format".to_owned(), Vec::new()),
        ]
        .into(),
        format_on_save: Some(false),
        format_on_save_exclude: vec!["markdown".to_string(), "yaml".to_string()],
        files_exclude: vec!["**/generated".to_owned(), "*.trace".to_owned()],
        templates_folder: Some("meta/templates".to_owned()),
        template_date_format: Some("YYYY/MM/DD".to_owned()),
        template_time_format: Some("HH:mm:ss".to_owned()),
        remember_recent_files: Some(false),
        files_visibility: Some(FileTreeVisibility::SupportedOnly),
        files_show_hidden: Some(true),
        files_respect_gitignore: Some(true),
        files_filter_mode: Some(FileFilterMode::Whitelist),
        files_show_notes: Some(true),
        files_show_attachments: Some(false),
        files_show_config: Some(false),
        files_show_code: Some(true),
        files_custom_formats: vec!["excalidraw".to_owned(), "csv".to_owned()],
        default_line_ending: Some(DefaultEol::CrLf),
        insert_final_newline: Some(true),
        trim_trailing_whitespace: Some(true),
        confirm_delete: Some(false),
        trash_destination: Some(TrashDestination::WorkspaceTrash),
        default_file_extension: Some(DefaultNoteExt::Markdown),
        default_file_name: Some(DefaultFileName::FirstHeading),
        file_tree_sort_order: Some(FileTreeSortOrder::ModifiedDesc),
        auto_update_links_on_rename: Some(LinkUpdatePolicy::Ask),
        format_commands: BTreeMap::from([(
            "python".to_string(),
            "sh -c 'ruff format - | cat'".to_string(),
        )]),
        fix_on_save: Some(true),
        fix_commands: BTreeMap::from([("python".to_string(), "ruff check --fix -".to_string())]),
        experimental_extensions: Some(true),
        import_localize_images: Some(false),
        import_open_after: Some(false),
        export_pdf_page_size: Some(PdfPageSize::A5),
        export_pdf_include_outline: Some(false),
        export_pdf_header_footer: Some(false),
        export_image_scale: Some(ExportImageScale::ThreeX),
        export_html_inline_assets: Some(false),
        export_html_include_outline: Some(false),
        export_markdown_front_matter: Some(FrontMatterExport::Strip),
        export_markdown_wikilinks_to_relative: Some(false),
        export_after_action: Some(ExportAfterAction::RevealInFolder),
        export_pandoc_path: Some("/usr/local/bin/pandoc".to_string()),
        sync_conflict_policy: Some(SyncConflictPolicy::AlwaysAsk),
    };

    let (parsed, problems) = Config::parse(&config.to_json());
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(parsed, config);

    // 手写的小数写回后保持原样：`f32` 按最短十进制写法输出，不补成 `12.300000190734863`。
    let odd = Config {
        editor_size: Some(12.3),
        ..Config::default()
    };
    assert!(
        odd.to_json().contains("\"size\": 12.3\n"),
        "{}",
        odd.to_json()
    );

    let (legacy, problems) = Config::parse(r#"{"ui": {"tabStyle": "inside"}}"#);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(legacy.ui_tab_style, Some(TabStyle::Joined));

    let (invalid, problems) = Config::parse(r#"{"ui": {"tabStyle": "bogus"}}"#);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(invalid.ui_tab_style, None);

    let (bad_filter, problems) = Config::parse(r#"{"files": {"filterMode": "unknown"}}"#);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(bad_filter.files_filter_mode, None);
}

#[test]
fn saving_keeps_keys_this_version_does_not_know() {
    let dir = std::env::temp_dir().join(format!("plinth-config-merge-{}", std::process::id()));
    let path = dir.join("config.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        &path,
        r#"{"editor": {"size": 99, "font": "Menlo", "future": [1]}, "ui": 3, "later": {"a": 1}}"#,
    )
    .unwrap();

    let (mut config, problems) = Config::load_from(&path);
    assert_eq!(problems.len(), 4, "{problems:?}");
    let base = config.clone();
    config.editor_font = None;
    config.tab_width = Some(2);
    assert_eq!(config.save_to(&path, &base).unwrap().backup, None);

    let text = std::fs::read_to_string(&path).unwrap();
    let root = Json::parse(&text).unwrap();
    let root = root.as_object().unwrap();
    let editor = root["editor"].as_object().unwrap();
    // 不认识的键原样保留。修改过的项以内存中的设置为准：改了值的写新值，清除的不再写出。
    // 读入时忽略的值（`size: 99`）没有修改，原样保留，下次启动时仍然报告。
    assert_eq!(editor["future"], Json::Array(vec![Json::Number(1.0)]));
    assert_eq!(editor["tabWidth"], Json::Number(2.0));
    assert!(!editor.contains_key("font"));
    assert_eq!(editor["size"], Json::Number(99.0));
    assert_eq!(root["ui"], Json::Number(3.0));
    assert_eq!(root["later"], Json::object([("a", Json::Number(1.0))]));
    assert!(!path.with_extension("json.bak").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_writes_only_what_changed_and_keeps_edits_made_meanwhile() {
    let dir = std::env::temp_dir().join(format!("plinth-config-edits-{}", std::process::id()));
    let path = dir.join("config.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&path, r#"{"editor": {"size": 13, "font": "Menlo"}}"#).unwrap();
    let (mut config, _) = Config::load_from(&path);
    let base = config.clone();

    // 程序运行期间，用户在其他位置修改了文件：改了字号，删除了字体，增加了主题。
    let edited = r#"{"editor": {"size": 16}, "theme": "dark", "ui": {"size": 14}}"#;
    std::fs::write(&path, edited).unwrap();
    // 设置页同时修改了自动换行和界面字号：只写入这两项，手动修改的项保留。
    // 两边都修改的项（界面字号）以设置页的值为准。
    config.word_wrap = Some(true);
    config.ui_size = Some(12.0);
    let saved = config.save_to(&path, &base).unwrap();

    let expected = Config {
        editor_size: Some(16.0),
        ui_size: Some(12.0),
        word_wrap: Some(true),
        theme: Some(ThemeChoice::Dark),
        ..Config::default()
    };
    assert_eq!(
        saved,
        Saved {
            config: expected.clone(),
            backup: None
        }
    );
    assert_eq!(Config::load_from(&path), (expected, Vec::new()));

    // 文件已被删除：只写入修改的那一项，内存中的其余设置不再写回。
    std::fs::remove_file(&path).unwrap();
    let mut config = saved.config.clone();
    config.tab_width = Some(4);
    let saved = config.save_to(&path, &saved.config).unwrap();
    let expected = Config {
        tab_width: Some(4),
        ..Config::default()
    };
    assert_eq!(saved.config, expected);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected.to_json());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_over_an_unreadable_file_backs_it_up_first() {
    let dir = std::env::temp_dir().join(format!("plinth-config-backup-{}", std::process::id()));
    let path = dir.join("config.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // 缺少右括号：整份文件无法解析，读入时退回默认设置。
    let broken = "{\"editor\": {\"font\": \"Menlo\"}";
    std::fs::write(&path, broken).unwrap();

    let (mut config, problems) = Config::load_from(&path);
    assert_eq!(config, Config::default());
    assert_eq!(problems.len(), 1);
    let base = config.clone();
    config.word_wrap = Some(true);
    // 新备份应作为独立文件发布，不能截断仍由另一个名字保留的上次备份。
    let previous = dir.join("previous");
    std::fs::write(&previous, b"previous settings").unwrap();
    let backup_path = path.with_extension("json.bak");
    std::fs::hard_link(&previous, &backup_path).unwrap();
    let backup = config.save_to(&path, &base).unwrap().backup.unwrap();
    assert_eq!(std::fs::read(&previous).unwrap(), b"previous settings");

    assert_eq!(backup.path, path.with_extension("json.bak"));
    assert!(!backup.comments);
    assert_eq!(std::fs::read_to_string(&backup.path).unwrap(), broken);
    assert_eq!(Config::load_from(&path), (config.clone(), Vec::new()));
    // 新文件能读懂，之后的保存不再备份。
    assert_eq!(config.save_to(&path, &config).unwrap().backup, None);

    // 只有空白的文件没有可丢的内容，不备份。
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&path, " \n").unwrap();
    assert_eq!(config.save_to(&path, &base).unwrap().backup, None);
    assert!(!path.with_extension("json.bak").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn schema_field_is_accepted_and_preserved() {
    let dir = std::env::temp_dir().join(format!("plinth-config-schema-key-{}", std::process::id()));
    let path = dir.join("config.json");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let raw = r#"{"$schema": "https://plinth.dev/schemas/config-v1.schema.json", "markdown": {"firstLineIndent": 4}}"#;
    std::fs::write(&path, raw).unwrap();

    let (mut config, problems) = Config::load_from(&path);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(config.markdown_first_line_indent, Some(4));

    let base = config.clone();
    config.word_wrap = Some(true);
    config.save_to(&path, &base).unwrap();
    let saved_text = std::fs::read_to_string(&path).unwrap();
    let saved_json = Json::parse(&saved_text).unwrap();
    assert_eq!(
        saved_json
            .as_object()
            .and_then(|o| o.get("$schema"))
            .and_then(Json::as_str),
        Some("https://plinth.dev/schemas/config-v1.schema.json")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn generated_json_schema_covers_all_config_fields_and_matches_committed_file() {
    let entries = config_schema_entries();
    let schema = config_json_schema();
    let props = schema
        .as_object()
        .and_then(|o| o.get("properties"))
        .and_then(Json::as_object)
        .expect("schema must have top-level properties");

    for &(sec, fields) in Config::SECTIONS {
        let sec_props = props
            .get(sec)
            .and_then(Json::as_object)
            .and_then(|o| o.get("properties"))
            .and_then(Json::as_object)
            .unwrap_or_else(|| panic!("missing schema section {sec}"));
        for field in fields {
            assert!(
                sec_props.contains_key(field.key),
                "schema missing field {sec}.{}",
                field.key
            );
            assert!(
                entries
                    .iter()
                    .any(|e| e.section == Some(sec) && e.key == field.key),
                "entries missing field {sec}.{}",
                field.key
            );
        }
    }
    for field in Config::TOP_LEVEL {
        assert!(
            props.contains_key(field.key),
            "schema missing top-level field {}",
            field.key
        );
        assert!(
            entries
                .iter()
                .any(|e| e.section.is_none() && e.key == field.key),
            "entries missing top-level field {}",
            field.key
        );
    }
    assert!(props.contains_key("$schema"));

    let committed = include_str!("../../../../docs/schemas/config-v1.schema.json");
    let generated = format!("{}\n", schema.write(0));
    assert_eq!(
        committed, generated,
        "docs/schemas/config-v1.schema.json is out of date with Config schema"
    );

    let auto_save_entry = entries
        .iter()
        .find(|e| e.section == Some("editor") && e.key == "autoSave")
        .expect("editor.autoSave schema entry");
    assert_eq!(
        auto_save_entry.default_value,
        Some(Json::String("afterDelay".into()))
    );
}

#[test]
fn schema_bounds_match_the_decimals_written_to_config() {
    let entries = config_schema_entries();
    for (key, min, max) in [("lineHeight", 1.0, 2.8), ("letterSpacing", -0.05, 0.2)] {
        let field = entries
            .iter()
            .find(|e| e.section == Some("markdown") && e.key == key)
            .unwrap();
        for (value, bound) in [(min, field.minimum), (max, field.maximum)] {
            let raw = format!(r#"{{"markdown":{{"{key}":{value}}}}}"#);
            let (config, problems) = Config::parse(&raw);
            assert!(problems.is_empty(), "{raw}: {problems:?}");
            let saved = Json::parse(&config.to_json()).unwrap();
            let written = saved.get("markdown").unwrap().get(key).unwrap().as_number();
            assert_eq!(written, Some(value), "{raw}");
            assert_eq!(bound, written, "Schema disagrees with {raw}");
        }
    }
}

#[test]
fn schema_accepts_legacy_flags_and_numeric_export_scales() {
    let entries = config_schema_entries();
    for path in [
        "editor.autoSave",
        "markdown.focusMode",
        "editor.lineNumbers",
    ] {
        let field = entries.iter().find(|e| e.path == path).unwrap();
        assert_eq!(
            field.kind,
            ConfigValueKind::StringWithBooleanAlias,
            "{path}"
        );
    }
    let scale = entries
        .iter()
        .find(|e| e.path == "export.imageScale")
        .unwrap();
    assert_eq!(scale.kind, ConfigValueKind::StringWithScaleAlias);

    let raw =
        r#"{"editor":{"autoSave":true},"markdown":{"focusMode":false},"export":{"imageScale":2}}"#;
    let (config, problems) = Config::parse(raw);
    assert!(problems.is_empty(), "{problems:?}");
    let expected = r#"{"editor":{"autoSave":"onFocusChange"},"markdown":{"focusMode":"off"},"export":{"imageScale":"2x"}}"#;
    assert_eq!(Json::parse(&config.to_json()), Json::parse(expected));
}

#[test]
fn schema_leaves_conditional_defaults_unset() {
    let entries = config_schema_entries();
    for path in [
        "editor.wordWrap",
        "editor.openFolderInNewWindow",
        "editor.restoreFolder",
        "editor.saveOnSwitch",
        "export.pdfPageSize",
        "export.pdfIncludeOutline",
        "export.pdfHeaderFooter",
        "export.htmlInlineAssets",
        "export.htmlIncludeOutline",
        "export.imageScale",
        "export.markdownFrontMatter",
        "export.markdownWikilinksToRelative",
    ] {
        let entry = entries.iter().find(|e| e.path == path).unwrap();
        assert_eq!(entry.default_value, None, "{path}");
    }
}

#[test]
fn legacy_import_image_preference_round_trips_without_a_download_default() {
    let entries = config_schema_entries();
    let images = entries
        .iter()
        .find(|e| e.path == "import.localizeImages")
        .unwrap();
    assert!(images.deprecated);
    assert_eq!(images.default_value, None);
    for enabled in [true, false] {
        let raw = format!(r#"{{"import":{{"localizeImages":{enabled}}}}}"#);
        let (config, problems) = Config::parse(&raw);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(config.import_localize_images, Some(enabled));
        assert_eq!(Json::parse(&config.to_json()), Json::parse(&raw));
    }
}

#[test]
fn explicit_startup_behavior_overrides_the_legacy_folder_flag() {
    let raw = r#"{"editor":{"restoreFolder":true,"startupBehavior":"new-file"}}"#;
    let (config, problems) = Config::parse(raw);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        config.effective_startup_behavior(),
        StartupBehavior::StartPage
    );
    assert_eq!(Json::parse(&config.to_json()), Json::parse(raw));
}

#[test]
fn extension_default_is_left_to_the_application_build() {
    let entries = config_schema_entries();
    let extensions = entries
        .iter()
        .find(|entry| entry.path == "experimental.extensions")
        .expect("experimental.extensions schema entry");
    assert_eq!(extensions.default_value, None);
    assert_eq!(Config::default().experimental_extensions, None);
}

#[test]
fn auto_save_delay_accepts_only_whole_milliseconds_in_range() {
    for input in [
        "10",
        "100",
        "1000",
        "600000",
        "9",
        "600001",
        "1.5",
        "600000.01",
        "true",
        r#""1000""#,
    ] {
        let raw = format!(r#"{{"editor":{{"autoSaveDelay":{input}}}}}"#);
        let (config, problems) = Config::parse(&raw);
        if let Ok(ms @ 10..=600_000) = input.parse::<u32>() {
            assert!(problems.is_empty(), "{input}: {problems:?}");
            assert_eq!(config.auto_save_delay_ms(), ms);
        } else {
            assert!(!problems.is_empty(), "{input}");
            assert_eq!(config.auto_save_delay, None);
            assert_eq!(config.auto_save_delay_ms(), 10);
        }
    }
}

#[test]
fn auto_save_preserves_legacy_choices_and_omits_implicit_defaults() {
    assert!(!Config::default().to_json().contains("autoSave"));
    for (value, mode) in [
        ("false", AutoSave::Off),
        ("true", AutoSave::OnFocusChange),
        (r#""off""#, AutoSave::Off),
        (r#""onFocusChange""#, AutoSave::OnFocusChange),
        (r#""afterDelay""#, AutoSave::AfterDelay),
    ] {
        let raw = format!(r#"{{"editor":{{"autoSave":{value}}}}}"#);
        let (config, problems) = Config::parse(&raw);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(config.auto_save, Some(mode));
        assert_eq!(config.save_after_idle(), mode == AutoSave::AfterDelay);
        assert_eq!(config.save_on_switch(), mode == AutoSave::OnFocusChange);
        assert_eq!(config.legacy_focus_save(), mode == AutoSave::OnFocusChange);
        assert_eq!(Config::parse(&config.to_json()).0.auto_save, Some(mode));
    }
}

#[test]
fn legacy_agent_settings_are_inert_and_preserved_on_save() {
    let dir = std::env::temp_dir().join(format!("plinth-legacy-config-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    let text = r#"{"attribution":{"enabled":true,"showHighlights":true,"extra":1},"experimental":{"agent":true}}"#;
    std::fs::write(&path, text).unwrap();
    let (base, problems) = Config::load_from(&path);
    assert!(problems.is_empty());
    assert_eq!(base, Config::default());
    let mut config = base.clone();
    config.format_on_save = Some(true);
    config.save_to(&path, &base).unwrap();
    let saved = Json::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for (k, v) in Json::parse(text).unwrap().as_object().unwrap() {
        assert_eq!(saved.as_object().unwrap().get(k), Some(v));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn legacy_update_channel_is_ignored_without_resetting_auto_check() {
    let (config, problems) = Config::parse(r#"{"update":{"channel":"beta","autoCheck":false}}"#);
    assert!(problems.is_empty());
    assert_eq!(
        config,
        Config {
            update_auto_check: Some(false),
            ..Config::default()
        }
    );
    assert!(
        config_schema_entries()
            .iter()
            .any(|e| e.path == "update.channel" && e.deprecated)
    );
}

#[test]
fn legacy_perf_hud_does_not_opt_in_to_developer_mode() {
    let (config, problems) = Config::parse(r#"{"ui":{"perfHud":true}}"#);
    assert!(problems.is_empty());
    assert_eq!(config.ui_developer_mode, None);
    assert_eq!(config.ui_markdown_input_trace, None);
}

#[test]
fn project_edits_keep_legacy_keys_and_back_up_comments_only_locally() {
    let dir = std::env::temp_dir().join(format!("plinth-project-backup-{}", std::process::id()));
    let root = dir.join("notes");
    let history = dir.join("history");
    let layout = crate::WorkspaceLayout::new(&root);
    layout.ensure_initialized().unwrap();
    let path = layout.config_path();
    let old = r#"{/* old */"attribution":{"enabled":true}}"#;
    std::fs::write(&path, old).unwrap();
    Config::save_project_image_folder_at(&root, Some("images"), Some(&history)).unwrap();
    let backup = crate::local_history::snapshot_dir(&history, &path).join("config.json.bak");
    assert_eq!(std::fs::read_to_string(backup).unwrap(), old);
    assert_eq!(std::fs::read_dir(layout.plinth_dir()).unwrap().count(), 2);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("attribution") && saved.contains("images"));
    std::fs::write(&path, "broken").unwrap();
    assert!(Config::save_project_image_folder_at(&root, None, Some(&history)).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "broken");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn project_image_folder_rejects_metadata_but_legacy_values_can_be_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let layout = crate::WorkspaceLayout::new(root);
    for folder in [
        " .plinth ",
        "${workspace}/nested/.PLINTH/assets",
        r"notes\.Plinth\assets",
    ] {
        let error = Config::save_project_image_folder(root, Some(folder)).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        assert!(!layout.plinth_dir().exists());
    }
    layout.ensure_initialized().unwrap();
    let old = r#"{"markdown":{"imageFolder":".plinth/assets"}}"#;
    std::fs::write(layout.config_path(), old).unwrap();
    let read = || Config::load_project(root).unwrap().0.markdown_image_folder;
    assert_eq!(read().as_deref(), Some(".plinth/assets"));
    assert!(Config::save_project_image_folder(root, Some(".plinth/new")).is_err());
    assert_eq!(std::fs::read_to_string(layout.config_path()).unwrap(), old);
    Config::save_project_image_folder(root, Some(".plinth-copy")).unwrap();
    assert_eq!(read().as_deref(), Some(".plinth-copy"));
}

#[test]
fn image_settings_preserve_unrecognized_workspace_sections() {
    let dir = std::env::temp_dir().join(format!("plinth-project-section-{}", std::process::id()));
    let layout = crate::WorkspaceLayout::new(&dir);
    layout.ensure_initialized().unwrap();
    let path = layout.config_path();
    for old in [r#"{"markdown":"legacy"}"#, r#"{"markdown":["unknown"]}"#] {
        std::fs::write(&path, old).unwrap();
        assert!(Config::save_project_image_folder_at(&dir, Some("assets"), None).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        assert!(Config::save_project_image_name(&dir, Some("shot")).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn line_numbers_supports_modes_and_legacy_booleans() {
    for (raw, expected) in [
        (
            r#"{"editor":{"lineNumbers":"sparse"}}"#,
            Some(LineNumbers::Sparse),
        ),
        (
            r#"{"editor":{"lineNumbers":"all"}}"#,
            Some(LineNumbers::All),
        ),
        (
            r#"{"editor":{"lineNumbers":"off"}}"#,
            Some(LineNumbers::Off),
        ),
        (r#"{"editor":{"lineNumbers":true}}"#, Some(LineNumbers::All)),
        (
            r#"{"editor":{"lineNumbers":false}}"#,
            Some(LineNumbers::Off),
        ),
    ] {
        let (config, problems) = Config::parse(raw);
        assert!(problems.is_empty(), "{raw}: {problems:?}");
        assert_eq!(config.line_numbers, expected, "{raw}");
    }
    let (config, problems) = Config::parse(r#"{"editor":{"lineNumbers":"bogus"}}"#);
    assert_eq!(config.line_numbers, None);
    assert_eq!(problems.len(), 1);
}

#[test]
fn projects_cannot_enable_usage_reporting() {
    let text = r#"{"telemetry":{"enabled":true}}"#;
    assert_eq!(Config::parse_project(text).0.telemetry_enabled, None);
    assert_eq!(Config::parse(text).0.telemetry_enabled, Some(true));
}

#[test]
fn markdown_indent_size_accepts_two_or_four_and_warns_otherwise() {
    for (raw, want) in [
        (
            r#"{"markdown":{"indentSize":2}}"#,
            Some(MarkdownIndentSize::Two),
        ),
        (
            r#"{"markdown":{"indentSize":4}}"#,
            Some(MarkdownIndentSize::Four),
        ),
    ] {
        let (cfg, problems) = Config::parse(raw);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(cfg.markdown_indent_size, want);
        assert_eq!(Json::parse(&cfg.to_json()), Json::parse(raw));
    }
    for bad in ["1", "3", "8", "\"4\"", "true"] {
        let raw = format!(r#"{{"markdown":{{"indentSize":{bad}}}}}"#);
        let (cfg, problems) = Config::parse(&raw);
        assert_eq!(cfg.markdown_indent_size, None, "{bad}");
        assert!(!problems.is_empty(), "{bad}");
    }
    let schema = config_json_schema();
    let prop = schema
        .as_object()
        .and_then(|o| o.get("properties"))
        .and_then(Json::as_object)
        .and_then(|o| o.get("markdown"))
        .and_then(Json::as_object)
        .and_then(|o| o.get("properties"))
        .and_then(Json::as_object)
        .and_then(|o| o.get("indentSize"))
        .and_then(Json::as_object)
        .expect("markdown.indentSize schema");
    assert_eq!(
        prop.get("enum").and_then(Json::as_array),
        Some([Json::Number(2.0), Json::Number(4.0)].as_slice())
    );
}
