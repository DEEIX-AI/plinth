use super::*;

const MINIMAL: &str = r##"
schema_version = 1
id = "test.reading"
name = "Reading"
version = "1.2.0-rc.1"
color_scheme = "light"

[palette]
frame = "#eceee9"
card = "#faf9f5"
text = "#252725"
text_muted = "#535950"
accent = "#29614a"
"##;

#[test]
fn file_icon_recommendation_survives_theme_editing() {
    let source = format!("file_icon_theme = \"example.notes:ink\"\n{MINIMAL}");
    let theme = resolve_theme(parse_manifest(&source).unwrap()).unwrap();
    let draft = ThemeDraft::from_theme(&theme, false);
    let saved = ThemeDraft::from_toml(&draft.to_toml(), false).unwrap();
    assert_eq!(saved.file_icon_theme.as_deref(), Some("example.notes:ink"));
    for invalid in ["ink", "icons:/file", "icons:one:two", "icons:"] {
        let bad = source.replace("example.notes:ink", invalid);
        assert!(resolve_theme(parse_manifest(&bad).unwrap()).is_err());
    }
}

#[test]
fn rejects_unknown_fields_tokens_and_variant_geometry() {
    for (suffix, field) in [
        ("\n[chrome]\nunknown = \"#123456\"", "chrome.unknown"),
        ("\n[syntax]\nkeyword = \"$unknown\"", "syntax.keyword"),
        ("\n[elements.h2]\nscale = 5", "elements.h2.scale"),
        (
            "\n[layout]\ntree_selection_inset = 33",
            "layout.tree_selection_inset",
        ),
        ("\n[elements.underline]", "elements.underline"),
        ("\n[typography]\nfont_size = inf", "typography.font_size"),
    ] {
        let source = format!("{MINIMAL}{suffix}");
        let error = resolve_theme(parse_manifest(&source).unwrap()).unwrap_err();
        assert!(error.to_string().contains(field), "{error}");
    }
    let auto = include_str!("../testdata/plinth.ash/theme.toml");
    let auto = format!("{auto}\n[dark.elements.h3]\nrule = \"double\"");
    assert!(
        resolve_theme(parse_manifest(&auto).unwrap())
            .unwrap_err()
            .to_string()
            .contains("variant overrides")
    );
    assert!(parse_manifest(&MINIMAL.replace("schema_version", "unknown")).is_err());
}

#[test]
fn sidebar_colors_are_independent_of_editor_insets_and_control_selections() {
    let source = format!(
        "{MINIMAL}\n[chrome]\nsidebar_bg = \"#314151\"\ntree_selected_bg = \"#243546\"\nselected = \"#123456\""
    );
    let theme = resolve_theme(parse_manifest(&source).unwrap()).unwrap();
    let light = theme.variant(false).unwrap();
    assert!(light.use_sidebar_bg);
    assert_eq!(light.palette.sidebar_bg, Rgba::hex(0x314151));
    assert_eq!(light.tree_selected_bg, Some(Rgba::hex(0x243546)));
    assert_eq!(light.palette.selected, Rgba::hex(0x123456));
    assert_eq!(theme.layout.surface_inset, None);
}

#[test]
fn schema_element_contract_matches_resolver() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../docs/schemas/theme-v1.schema.json")).unwrap();
    let sections = schema["$defs"]["elements"]["properties"]
        .as_object()
        .unwrap();
    for (section, shape) in sections {
        let fields = shape["properties"].as_object().unwrap();
        for (key, field) in fields {
            let test = |literal: &str| {
                let source = format!("{MINIMAL}\n[elements.{section}]\n{key} = {literal}\n");
                parse_manifest(&source).and_then(resolve_theme)
            };
            if field["type"] == "boolean" {
                test("true").unwrap();
                test("false").unwrap();
                assert!(test("123").is_err());
                continue;
            }
            if let Some(enum_values) = field["enum"].as_array() {
                for value in enum_values {
                    test(&value.to_string()).unwrap();
                }
                assert!(test("\"unlisted\"").is_err(), "{section}.{key}");
            } else if let (Some(min), Some(max)) =
                (field["minimum"].as_f64(), field["maximum"].as_f64())
            {
                test(&min.to_string()).unwrap();
                test(&max.to_string()).unwrap();
                assert!(test(&(min - 1.0).to_string()).is_err(), "{section}.{key}");
                assert!(test(&(max + 1.0).to_string()).is_err(), "{section}.{key}");
            } else if field["type"] == "array" {
                let min = field["minItems"].as_u64().unwrap_or(1) as usize;
                let max = field["maxItems"].as_u64().unwrap_or(min as u64) as usize;
                let item = if let Some(values) = field["items"]["enum"].as_array() {
                    values[0].to_string()
                } else {
                    assert_eq!(field["items"]["$ref"], "#/$defs/color", "{section}.{key}");
                    "\"$text\"".to_owned()
                };
                let array = |n: usize| {
                    let parts = vec![item.as_str(); n];
                    format!("[{}]", parts.join(", "))
                };
                test(&array(min)).unwrap();
                test(&array(max)).unwrap();
                assert!(
                    test(&array(min.saturating_sub(1))).is_err(),
                    "{section}.{key}"
                );
                assert!(test(&array(max + 1)).is_err(), "{section}.{key}");
            } else if field["$ref"] == "#/$defs/box_shadow" {
                test("{ x = 4, y = 4, blur = 0, color = \"$text\" }").unwrap();
                test("{ x = -2, y = 3 }").unwrap();
                assert!(test("{ x = 99, y = 0 }").is_err(), "{section}.{key}");
                assert!(test("\"invalid\"").is_err(), "{section}.{key}");
            } else {
                assert_eq!(field["$ref"], "#/$defs/color", "{section}.{key}");
                test("\"$text\"").unwrap();
                assert!(test("\"$unknown\"").is_err(), "{section}.{key}");
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn checks_font_paths_and_package_size() {
    use std::fs;

    let root = std::env::temp_dir().join(format!("plinth-theme-package-{}", std::process::id()));
    let dir = root.join("test.reading");
    fs::create_dir_all(dir.join("fonts")).unwrap();
    let manifest = dir.join("theme.toml");
    let source = |src: &str| {
        format!(
            "{MINIMAL}\n[typography]\nbody_font = 'Body'\n[[fonts]]\nfamily = 'Body'\nsrc = '{src}'\n"
        )
    };
    let font = dir.join("fonts/regular.ttf");

    for bad in ["../escape.ttf", "/escape.ttf", "fonts/wrong.woff2"] {
        fs::write(&manifest, source(bad)).unwrap();
        assert!(!load_dir(&dir).1.passed(), "{bad}");
    }
    fs::write(&manifest, source("fonts/regular.ttf")).unwrap();
    assert!(!load_dir(&dir).1.passed(), "missing font");
    let absolute = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../plinth-render/testdata/fonts/Inter-Regular.ttf");
    fs::copy(&absolute, &font).unwrap();
    let (theme, report) = load_dir(&dir);
    assert_eq!(theme.unwrap().fonts.assets.len(), 1);
    assert!(
        report
            .warnings
            .iter()
            .any(|warning| warning.starts_with("fonts.license"))
    );

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(absolute, dir.join("another.ttf")).unwrap();
        assert!(load_dir(&dir).1.errors[0].contains("symbolic links"));
        fs::remove_file(dir.join("another.ttf")).unwrap();
    }
    fs::OpenOptions::new()
        .write(true)
        .open(&font)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    assert!(load_dir(&dir).1.errors[0].contains("8 MiB"));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn rejects_control_bidi_metacharacters_and_oversized_fields() {
    for bad_name in [
        "\"Bad\\u001bTheme\"",
        "\"Line1\\nLine2\"",
        "\"Tab\\tName\"",
        "\"BiDi\\u202eName\"",
        &format!("\"{}\"", "a".repeat(129)),
    ] {
        let source = MINIMAL.replace("name = \"Reading\"", &format!("name = {bad_name}"));
        let err = parse_manifest(&source).and_then(resolve_theme).unwrap_err();
        assert!(err.to_string().contains("name:"), "{err}");
    }

    for (field, line) in [
        ("author", "author = \"Evil\\u001bAuthor\""),
        ("description", "description = \"Desc\\u202eSpoof\""),
        ("author", &format!("author = \"{}\"", "x".repeat(129))),
        (
            "description",
            &format!("description = \"{}\"", "x".repeat(513)),
        ),
    ] {
        let source = format!("{MINIMAL}\n{line}");
        let err = parse_manifest(&source).and_then(resolve_theme).unwrap_err();
        assert!(err.to_string().contains(field), "{err}");
    }

    for bad_font in [
        "\"Inter</style><script>\"",
        "\"Inter\\\"; color: red\"",
        "\"Inter\\u001b\"",
        "\"Inter{evil}\"",
        "\"Inter\\\\\"",
    ] {
        let source = format!("{MINIMAL}\n[typography]\nbody_font = {bad_font}");
        let err = parse_manifest(&source).and_then(resolve_theme).unwrap_err();
        assert!(err.to_string().contains("typography.body_font"), "{err}");

        let asset_source = format!(
            "{MINIMAL}\n[typography]\nbody_font = \"Inter\"\n[[fonts]]\nfamily = {bad_font}\nsrc = \"fonts/a.ttf\""
        );
        let err = parse_manifest(&asset_source)
            .and_then(resolve_theme)
            .unwrap_err();
        assert!(err.to_string().contains("fonts.family"), "{err}");
    }

    let too_many_fonts = (0..17)
        .map(|i| format!("\"Font{i}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let source = format!("{MINIMAL}\n[typography]\nbody_font = [{too_many_fonts}]");
    let err = parse_manifest(&source).and_then(resolve_theme).unwrap_err();
    assert!(err.to_string().contains("exceeds 16"), "{err}");

    let bad_license = format!(
        "{MINIMAL}\n[typography]\nbody_font = \"Body\"\n[[fonts]]\nfamily = \"Body\"\nsrc = \"fonts/a.ttf\"\nlicense = \"MIT\\u001b\""
    );
    let err = parse_manifest(&bad_license)
        .and_then(resolve_theme)
        .unwrap_err();
    assert!(err.to_string().contains("fonts.license"), "{err}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn rejects_excessive_package_depth_and_entry_counts() {
    use std::fs;

    let root = std::env::temp_dir().join(format!("plinth-theme-limits-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);

    let deep_pkg = root.join("deep/test.reading");
    fs::create_dir_all(&deep_pkg).unwrap();
    fs::write(deep_pkg.join("theme.toml"), MINIMAL).unwrap();
    let mut nested = deep_pkg.clone();
    for i in 0..9 {
        nested = nested.join(format!("d{i}"));
    }
    fs::create_dir_all(&nested).unwrap();
    let (_, diag) = load_dir(&deep_pkg);
    assert!(
        diag.errors.iter().any(|e| e.contains("depth")),
        "{:?}",
        diag.errors
    );

    let crowded_pkg = root.join("crowded/test.reading");
    fs::create_dir_all(&crowded_pkg).unwrap();
    fs::write(crowded_pkg.join("theme.toml"), MINIMAL).unwrap();
    for i in 0..260 {
        fs::write(crowded_pkg.join(format!("f{i}.txt")), b"").unwrap();
    }
    let (_, diag) = load_dir(&crowded_pkg);
    assert!(
        diag.errors.iter().any(|e| e.contains("256 entries")),
        "{:?}",
        diag.errors
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn all_builtin_themes_pass_wcag_aaa_body_and_validation() {
    let themes = builtin_themes();
    assert_eq!(
        themes
            .iter()
            .map(|t| {
                let colorways = 1 + t.options.labels(ThemeOption::Colorway).len();
                (t.meta.id.as_str(), t.meta.name.as_str(), colorways)
            })
            .collect::<Vec<_>>(),
        [
            ("plinth.default", "Default", 1),
            ("plinth.github", "Compass", 1),
            ("plinth.newsprint", "Type", 1),
            ("plinth.pastel", "Cloud", 4),
            ("plinth.ignorance", "Study", 8),
        ]
    );
    assert!(std::sync::Arc::ptr_eq(&themes[0], default_theme()));
    assert_eq!(themes[0].variant(false).unwrap().palette, PLINTH_DAY);
    assert_eq!(themes[0].variant(true).unwrap().palette, PLINTH_NIGHT);
    for theme in themes {
        assert_eq!(theme.meta.scheme, Scheme::Auto);
        let report = validate(theme);
        assert!(report.passed(), "{}: {:?}", theme.meta.id, report.errors);
        for pair in &report.contrast_ratios {
            if pair.pair.ends_with("inline_code.color/bg") {
                assert!(pair.ratio >= 4.5, "{}: {pair:?}", theme.meta.id);
            }
        }
        let variants = std::iter::once(("base", &theme.light, &theme.dark)).chain(
            theme
                .options
                .colorways
                .iter()
                .map(|c| (c.label.id.as_str(), &c.light, &c.dark)),
        );
        for (id, light, dark) in variants {
            for (night, variant) in [(false, light), (true, dark)] {
                let v = variant.as_ref().unwrap();
                let p = &v.palette;
                assert_eq!(p.dark, night);
                let page = p.editor_surface();
                let quote = v.colors.quote_bg.unwrap_or(page).over(page);
                for (role, fg, bg, min) in [
                    ("body", p.text, page, 7.0),
                    (
                        "quote",
                        v.colors.quote_text.unwrap_or(p.text_muted),
                        quote,
                        4.5,
                    ),
                    ("sidebar", p.text_muted, p.sidebar_bg.over(p.frame_bg), 4.5),
                ] {
                    let ratio = fg.over(bg).contrast(bg);
                    assert!(
                        ratio >= min,
                        "{} {id} dark={night} {role}: {ratio:.2} < {min}",
                        theme.meta.id
                    );
                }
            }
        }
    }
    assert_eq!(STYLE_PRESETS.len(), 6);
    for id in StylePresetId::ALL {
        assert_eq!(style_preset(id).id, id);
    }
}

#[test]
fn backdrop_choices_resolve_all_document_inks_and_keep_geometry() {
    let base = builtin_themes()
        .iter()
        .find(|t| t.meta.id == "plinth.pastel")
        .unwrap();
    assert_eq!(base.options.labels(ThemeOption::Rhythm).len(), 0);
    assert_eq!(&base.customized(Some("removed"), None), base.as_ref());
    for c in base.options.labels(ThemeOption::Colorway) {
        let theme = base.customized(Some(&c.id), None);
        for dark in [false, true] {
            let v = theme.variant(dark).unwrap();
            let old = base.variant(dark).unwrap();
            assert_ne!(v.backdrop, old.backdrop);
            assert_ne!(v.palette.folder, old.palette.folder);
            assert_ne!(v.palette.selection, old.palette.selection);
            assert_ne!(v.colors.quote_bar, old.colors.quote_bar);
            assert_ne!(v.colors.inline_code_text, old.colors.inline_code_text);
            assert_ne!(v.colors.code_bg, old.colors.code_bg);
            assert_eq!(v.style, old.style);
            assert!(v.palette.text.contrast(v.palette.editor_bg) >= 7.0);
        }
    }
}

#[test]
fn option_ids_ranges_schemes_and_hidden_colors_are_checked() {
    let source = include_str!("../themes/pastel.toml");
    for change in [
        source.replace("sky", "mint"),
        source.replace("mint", "Bad ID"),
        source.replace("晴空", "晴\u{202e}空"),
        source.replace("surface_inset = 8", "surface_inset = 90"),
        source.replace("tree_row_height = 34", "tree_row_height = 23"),
        source.replace("angle = 155", "angle = nan"),
        source.replace("reach = 0.65", "reach = 0.0"),
        source.replace("middle = 0.58", "middle = 1.0"),
        source.replace("$ink.inline", "$ink.missing"),
        source.replace("[colorways.dark]", "[colorways.unknown]"),
        source.split("[colorways.dark]").next().unwrap().to_owned(),
        format!("{MINIMAL}\n[[rhythms]]\nid='read'\nname='R'\nline_height=1.3\nparagraph_gap=2.6"),
        format!(
            "{MINIMAL}\n[[rhythms]]\nid='read'\nname='R'\nline_height=1.3\nparagraph_gap=0.6\ncontent_width=40"
        ),
        format!(
            "{MINIMAL}{}",
            (0..9)
                .map(|i| format!(
                    "\n[[rhythms]]\nid='r{i}'\nname='R'\nline_height=1.6\nparagraph_gap=1.0\n"
                ))
                .collect::<String>()
        ),
    ] {
        assert!(
            parse_manifest(&change).and_then(resolve_theme).is_err(),
            "{change}"
        );
    }
    let low = source.replace("#414047", "#ffffff");
    let report = validate(&parse_manifest(&low).and_then(resolve_theme).unwrap());
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.starts_with("colorways.mint.light.text/editor_bg"))
    );
}

#[test]
fn a_single_mode_package_can_offer_one_group_and_studio_forks_the_selection() {
    let source = format!(
        "{MINIMAL}\n[[rhythms]]\nid='reading'\nname='Read'\nline_height=1.8\nparagraph_gap=1.2"
    );
    let base = parse_manifest(&source).and_then(resolve_theme).unwrap();
    assert_eq!(base.options.labels(ThemeOption::Colorway).len(), 0);
    let selected = base.customized(Some("old"), Some("reading"));
    assert!(selected.dark.is_none());
    let style = selected.variant(false).unwrap().style;
    assert_eq!(
        style.content_width,
        base.variant(false).unwrap().style.content_width
    );
    assert_eq!(style.line_height, 1.8);
    let draft = ThemeDraft::from_theme(&selected, false);
    assert_ne!(draft.id, selected.meta.id);
    assert_eq!(draft.line_height, Some(1.8));
    assert!(ThemeDraft::from_toml(&source, false).is_err());
}

#[test]
fn single_mode_drafts_keep_the_selected_builtin_appearance() {
    for theme in builtin_themes() {
        for dark in [false, true] {
            let draft = ThemeDraft::from_theme(theme, dark);
            assert!(!draft.is_adaptive());
            let copy = parse_manifest(&draft.to_toml())
                .and_then(resolve_theme)
                .unwrap();
            assert_eq!(copy.layout, theme.layout, "{}", theme.meta.id);
            let original = theme.variant(dark).unwrap();
            let selected = copy.variant(dark).unwrap();
            assert_eq!(selected.backdrop, original.backdrop);
            assert_eq!(selected.tree_selected_bg, original.tree_selected_bg);
            assert_eq!(selected.tree_selected_text, original.tree_selected_text);
            assert_eq!(selected.palette.selection, original.palette.selection);
            assert_eq!(selected.palette.accent_fill, original.palette.accent_fill);
        }
    }
}

#[test]
fn palette_copies_preserve_builtin_variants_and_selected_backdrops() {
    for base in builtin_themes() {
        let ids = std::iter::once(None).chain(
            base.options
                .labels(ThemeOption::Colorway)
                .map(|label| Some(label.id.as_str())),
        );
        for id in ids {
            let theme = base.customized(id, None);
            let draft =
                ThemeDraft::palette_copy(&theme, true, "custom.palette-test".into(), "Copy".into());
            let (copy, diagnostics) = draft
                .resolve()
                .unwrap_or_else(|e| panic!("{} {id:?}: {e}", base.meta.id));
            assert!(diagnostics.errors.is_empty(), "{:?}", diagnostics.errors);
            assert!(draft.is_adaptive());
            assert!(copy.options.is_empty());
            assert_eq!(copy.layout, theme.layout);
            for dark in [false, true] {
                let orig = theme.variant(dark).unwrap();
                let fork = copy.variant(dark).unwrap();
                assert_eq!(orig.palette.accent, fork.palette.accent);
                assert_eq!(orig.backdrop, fork.backdrop);
                assert_eq!(orig.tree_selected_bg, fork.tree_selected_bg);
                assert_eq!(orig.tree_selected_text, fork.tree_selected_text);
                assert_eq!(orig.use_sidebar_bg, fork.use_sidebar_bg);
                if orig.use_sidebar_bg {
                    assert_eq!(orig.palette.sidebar_bg, fork.palette.sidebar_bg);
                }
            }
        }
    }
}

#[test]
fn extended_m1_fixture_parses_validates_and_round_trips_losslessly() {
    let source = include_str!("../testdata/example.extended/theme.toml");
    let parsed = parse_manifest(source).and_then(resolve_theme).unwrap();
    let diag = validate(&parsed);
    assert!(diag.passed(), "errors: {:?}", diag.errors);
    assert_eq!(parsed.fonts.math, ["STIX Two Math", "Latin Modern Math"]);

    for dark in [false, true] {
        let v = parsed.variant(dark).unwrap();
        assert_eq!(v.style.headings[0].badge, HeadingBadge::Prefix);
        assert_eq!(v.style.headings[1].badge, HeadingBadge::Gutter);
        assert_eq!(v.style.headings[0].letter_spacing, Some(-0.02));
        assert_eq!(v.style.headings[0].rule_width, Some(2.0));
        assert_eq!(v.style.code_header_style, CodeHeaderStyle::MacDots);
        assert_eq!(v.style.table_font, TableFont::Mono);
        assert_eq!(v.style.table_outer_border_width, 2.0);
        assert_eq!(v.style.table_inner_border_width, 0.0);
        assert_eq!(
            v.style.list_bullets,
            Some([ListBullet::Disc, ListBullet::Ring, ListBullet::Diamond])
        );
        assert_eq!(v.style.list_ordered_font, ListNumberFont::Mono);
        assert_eq!(v.style.list_ordered_format, ListNumberFormat::ZeroPad);
        assert_eq!(v.style.mermaid.preset, MermaidPreset::Outline);
        assert_eq!(v.colors.mermaid.custom_palette().len(), 6);
        assert_eq!(v.style.math.scale, 1.15);
        assert_eq!(v.style.math.align, Some(MathAlign::Left));
        assert_eq!(v.style.first_line_indent, Some(2));
        assert_eq!(v.style.focus_dim, Some(0.42));
        // keyword = bold, comment = italic
        assert!(v.syntax_overrides.style(1).bold);
        assert!(v.syntax_overrides.style(7).italic);
        assert!(v.syntax_overrides.style(3).color.is_some()); // type
        assert!(v.syntax_overrides.style(11).color.is_some()); // variable
    }

    // ThemeDraft 往返序列化后不丢失任何 M1 新增字段。
    let draft = ThemeDraft::from_toml(source, false).unwrap();
    let rt_toml = draft.to_toml();
    let rt = parse_manifest(&rt_toml).and_then(resolve_theme).unwrap();
    assert_eq!(rt.fonts.math, parsed.fonts.math);
    for dark in [false, true] {
        let a = parsed.variant(dark).unwrap();
        let b = rt.variant(dark).unwrap();
        assert_eq!(a.style, b.style, "style drift (dark={dark})");
        assert_eq!(a.colors.mermaid, b.colors.mermaid, "mermaid colors drift");
        assert_eq!(a.colors.math, b.colors.math, "math colors drift");
        assert_eq!(a.colors.wikilink, b.colors.wikilink);
        assert_eq!(a.colors.syntax_marker, b.colors.syntax_marker);
        assert_eq!(
            a.syntax_overrides.style(1).bold,
            b.syntax_overrides.style(1).bold
        );
        assert_eq!(
            a.syntax_overrides.style(7).italic,
            b.syntax_overrides.style(7).italic
        );
    }
}

#[test]
fn m1_validation_rejects_bad_variants_and_reports_soft_contrast() {
    // 变体中禁止设置几何字段。
    let bad_variant = format!(
        "{MINIMAL}\n[light]\n[light.palette]\nframe='#fff'\ncard='#fff'\ntext='#000'\ntext_muted='#444'\naccent='#00f'\n[light.elements.math]\nscale=1.2\n"
    );
    assert!(
        parse_manifest(&bad_variant)
            .and_then(resolve_theme)
            .is_err()
    );
    // bullet 与 bullets 互斥。
    let bad_list = format!("{MINIMAL}\n[elements.list]\nbullet='disc'\nbullets=['disc','ring']\n");
    assert!(parse_manifest(&bad_list).and_then(resolve_theme).is_err());
    // 空语法样式对象拒绝加载。
    let bad_syntax = format!("{MINIMAL}\n[syntax]\nkeyword={{}}\n");
    assert!(parse_manifest(&bad_syntax).and_then(resolve_theme).is_err());
    // 严重低对比度数学公式触发 error。
    let low_math = format!("{MINIMAL}\n[elements.math]\ncolor='#ffffff'\nbg='#fafafa'\n");
    let t = parse_manifest(&low_math).and_then(resolve_theme).unwrap();
    let d = validate(&t);
    assert!(d.errors.iter().any(|e| e.contains("math.color/bg")));
}

#[test]
fn default_theme_inline_code_and_validation_pass() {
    let theme = Theme::default();
    let diag = validate(&theme);
    assert!(
        diag.errors.is_empty(),
        "default theme errors: {:?}",
        diag.errors
    );
    assert!(
        diag.warnings.iter().all(|w| !w.contains("contrast")),
        "default theme contrast warnings: {:?}",
        diag.warnings
    );
    for (dark, expected) in [(false, 0x6C6C6C), (true, 0xB8B8B8)] {
        let v = theme.variant(dark).unwrap();
        let fg = v.colors.inline_code_text.expect("default inline_code_text");
        assert_eq!(fg, Rgba::hex(expected));
        let bg = v
            .palette
            .text
            .alpha(if dark { 0.12 } else { 0.06 })
            .over(v.palette.editor_bg);
        let ratio = fg.contrast(bg);
        assert!(ratio >= 4.5, "dark={dark} contrast {ratio:.2} < 4.5");
    }
}

#[test]
fn wikilink_theme_fields_parse_roundtrip_and_validate() {
    let source = r##"
schema_version = 1
id = "test.wikilink"
name = "Wikilink"
version = "1.0.0"
color_scheme = "auto"

[elements.wikilink]
style = "pill"
radius = 8
border_width = 1.5
padding_x = 0.5
padding_y = 0.2

[light.palette]
frame = "#eceee9"
card = "#ffffff"
text = "#252725"
text_muted = "#535950"
accent = "#29614a"

[light.elements.wikilink]
color = "#333333"
bg = "#eeeeee"
border = "#cccccc"
hover_bg = "#dddddd"

[dark.palette]
frame = "#16181d"
card = "#1b1e24"
text = "#d4d8df"
text_muted = "#959ca8"
accent = "#78aef2"

[dark.elements.wikilink]
color = "#e0e0e0"
bg = "#2b303a"
border = "#3d4452"
hover_bg = "#353c48"
"##;
    let parsed = parse_manifest(source).and_then(resolve_theme).unwrap();
    for dark in [false, true] {
        let v = parsed.variant(dark).unwrap();
        assert_eq!(v.style.wikilink_style, WikilinkStyle::Pill);
        assert_eq!(v.style.wikilink_radius, 8.0);
        assert_eq!(v.style.wikilink_border_width, 1.5);
        assert_eq!(v.style.wikilink_padding_x, Some(0.5));
        assert_eq!(v.style.wikilink_padding_y, Some(0.2));
        assert!(v.colors.wikilink.is_some());
        assert!(v.colors.wikilink_bg.is_some());
        assert!(v.colors.wikilink_border.is_some());
        assert!(v.colors.wikilink_hover_bg.is_some());
    }

    let draft = ThemeDraft::from_toml(source, false).unwrap();
    let rt_toml = draft.to_toml();
    let rt = parse_manifest(&rt_toml).and_then(resolve_theme).unwrap();
    for dark in [false, true] {
        let a = parsed.variant(dark).unwrap();
        let b = rt.variant(dark).unwrap();
        assert_eq!(a.style.wikilink_style, b.style.wikilink_style);
        assert_eq!(a.style.wikilink_radius, b.style.wikilink_radius);
        assert_eq!(a.style.wikilink_border_width, b.style.wikilink_border_width);
        assert_eq!(a.style.wikilink_padding_x, b.style.wikilink_padding_x);
        assert_eq!(a.style.wikilink_padding_y, b.style.wikilink_padding_y);
        assert_eq!(a.colors.wikilink, b.colors.wikilink);
        assert_eq!(a.colors.wikilink_bg, b.colors.wikilink_bg);
        assert_eq!(a.colors.wikilink_border, b.colors.wikilink_border);
        assert_eq!(a.colors.wikilink_hover_bg, b.colors.wikilink_hover_bg);
    }

    for geom in [
        "style = 'text'",
        "radius = 6",
        "border_width = 1.0",
        "padding_x = 0.4",
        "padding_y = 0.2",
    ] {
        let bad = source.replace(
            "[light.elements.wikilink]\n",
            &format!("[light.elements.wikilink]\n{geom}\n"),
        );
        assert!(
            parse_manifest(&bad).and_then(resolve_theme).is_err(),
            "variant override should reject {geom}"
        );
    }

    let low = format!("{MINIMAL}\n[elements.wikilink]\ncolor='#ffffff'\nbg='#fafafa'\n");
    let t = parse_manifest(&low).and_then(resolve_theme).unwrap();
    let d = validate(&t);
    assert!(d.errors.iter().any(|e| e.contains("wikilink.color/bg")));
}

#[test]
fn style_preset_inheritance_and_overrides_work() {
    let source = format!(
        "style_preset = 'academic'\n{MINIMAL}\n[typography]\nline_height = 1.85\n[elements.blockquote]\ncolor = '#112233'\n"
    );
    let theme = parse_manifest(&source).and_then(resolve_theme).unwrap();
    let variant = theme.light.as_ref().unwrap();
    let academic = style_preset(StylePresetId::Academic);
    assert_eq!(
        variant.style.headings[0].rule,
        academic.style.headings[0].rule
    );
    assert_eq!(variant.style.line_height, 1.85);
    assert_eq!(variant.style.paragraph_gap, academic.style.paragraph_gap);
    assert_eq!(variant.colors.quote_text, Some(Rgba::hex(0x112233)));
    let expected_bar = if academic.accent_quote_bar {
        variant.palette.accent
    } else {
        variant.palette.border
    };
    assert_eq!(variant.colors.quote_bar, Some(expected_bar));

    let bad = format!("style_preset = 'unknown'\n{MINIMAL}\n");
    assert!(parse_manifest(&bad).and_then(resolve_theme).is_err());
}

#[test]
fn style_overlay_parses_applies_tokens_and_rejects_invalid() {
    let base = parse_manifest(&format!("{MINIMAL}\n[light]\n")).and_then(resolve_theme);
    assert!(base.is_err());

    let theme = parse_manifest(MINIMAL).and_then(resolve_theme).unwrap();
    let accent = theme.light.as_ref().unwrap().palette.accent;

    let overlay_src = r##"
schema_version = 1
id = "example.academic-overlay"
name = "Academic Overlay"
style_preset = "academic"

[typography]
line_height = 1.9
heading_font = ["Georgia"]

[elements.blockquote]
bar_color = "$accent"
style = "tinted"

[syntax]
keyword = { color = "$accent", bold = true }

[light.elements.h1]
color = "#112233"

[dark.elements.h1]
color = "#ddeeff"
"##;
    let overlay = parse_style_overlay(overlay_src).unwrap();
    let overlaid = apply_style_overlays(&theme, &[overlay]);
    let v = overlaid.light.as_ref().unwrap();
    assert_eq!(overlaid.fonts.heading, vec!["Georgia".to_owned()]);
    assert_eq!(v.style.line_height, 1.9);
    assert_eq!(v.style.quote, QuoteStyle::Tinted);
    assert_eq!(v.colors.quote_bar, Some(accent));
    assert_eq!(v.colors.headings[0], Some(Rgba::hex(0x112233)));
    assert_eq!(v.syntax_overrides.style(1).color, Some(accent));
    assert!(v.syntax_overrides.style(1).bold);

    // 变体中禁止设置几何字段。
    let bad_geom = "[light.elements.math]\nscale = 1.2\n";
    assert!(parse_style_overlay(bad_geom).is_err());
    // 未知字段必须拒绝。
    let bad_field = "unknown_key = 1\n";
    assert!(parse_style_overlay(bad_field).is_err());
    // 未知语义令牌必须拒绝。
    let bad_token = "[elements.blockquote]\ncolor = '$does_not_exist'\n";
    assert!(parse_style_overlay(bad_token).is_err());
}

#[test]
fn m3_chrome_layout_tokens_validate_overlay_and_round_trip() {
    let source = format!(
        "{MINIMAL}\n[layout]\ncontrol_radius = 4\ntab_radius = 6\npopup_radius = 14\nselection_radius = 2\ndensity = 'spacious'\nstatus_height = 34\ncard_shadow = 'elevated'\ncard_border_width = 0.0\ntab_style = 'pill'\n"
    );
    let theme = parse_manifest(&source).and_then(resolve_theme).unwrap();
    assert_eq!(theme.layout.control_radius, Some(4));
    assert_eq!(theme.layout.tab_radius, Some(6));
    assert_eq!(theme.layout.popup_radius, Some(14));
    assert_eq!(theme.layout.selection_radius, Some(2));
    assert_eq!(theme.layout.density, Some(ChromeDensity::Spacious));
    assert_eq!(theme.layout.status_height, Some(34));
    assert_eq!(theme.layout.card_shadow, Some(CardShadow::Elevated));
    assert_eq!(theme.layout.card_border_width, Some(0.0));
    assert_eq!(theme.layout.tab_style, Some(ThemeTabStyle::Pill));

    let draft = ThemeDraft::from_toml(&source, false).unwrap();
    let rt = parse_manifest(&draft.to_toml())
        .and_then(resolve_theme)
        .unwrap();
    assert_eq!(rt.layout, theme.layout);

    let overlay = parse_style_overlay("[layout]\ndensity = 'compact'\ntab_radius = 3\n").unwrap();
    let overlaid = apply_style_overlays(&theme, &[overlay]);
    assert_eq!(overlaid.layout.density, Some(ChromeDensity::Compact));
    assert_eq!(overlaid.layout.tab_radius, Some(3));
    assert_eq!(overlaid.layout.popup_radius, Some(14));

    let bad_status = format!("{MINIMAL}\n[layout]\nstatus_height = 80\n");
    assert!(parse_manifest(&bad_status).and_then(resolve_theme).is_err());
    let bad_border = format!("{MINIMAL}\n[layout]\ncard_border_width = 9.0\n");
    assert!(parse_manifest(&bad_border).and_then(resolve_theme).is_err());
}

#[test]
fn m3_backdrop_image_validates_paths_and_sizes() {
    let dir = std::env::temp_dir().join(format!("plinth-m3-backdrop-{}", std::process::id()));
    let pkg = dir.join("example.paper");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(pkg.join("assets")).unwrap();
    std::fs::write(pkg.join("assets/bg.png"), b"tiny-png").unwrap();

    let toml_only_img = r##"
schema_version = 1
id = "example.paper"
name = "Paper"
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
image_opacity = 0.4
image_fit = "tile"
"##;
    std::fs::write(pkg.join("theme.toml"), toml_only_img).unwrap();
    let (loaded, diag) = load_dir(&pkg);
    assert!(diag.passed(), "{:?}", diag.errors);
    let img = loaded
        .unwrap()
        .light
        .unwrap()
        .backdrop_image
        .expect("backdrop_image loaded");
    assert_eq!(img.src, "assets/bg.png");
    assert_eq!(img.fit, BackdropFit::Tile);
    assert!((img.opacity - 0.4).abs() < 0.001);
    assert!(
        img.path
            .as_ref()
            .is_some_and(|p| p.ends_with("assets/bg.png"))
    );

    let draft = ThemeDraft::from_toml(toml_only_img, false).unwrap();
    let rt = parse_manifest(&draft.to_toml())
        .and_then(resolve_theme)
        .unwrap();
    assert_eq!(
        rt.light
            .as_ref()
            .unwrap()
            .backdrop_image
            .as_ref()
            .unwrap()
            .src,
        "assets/bg.png"
    );

    // 路径越界、非法扩展名、超限文件与空 backdrop 都必须被拒绝。
    let bad_empty = toml_only_img.replace(
        "image = \"assets/bg.png\"\nimage_opacity = 0.4\nimage_fit = \"tile\"",
        "",
    );
    assert!(parse_manifest(&bad_empty).and_then(resolve_theme).is_err());

    let bad_ext = toml_only_img.replace("assets/bg.png", "assets/bg.svg");
    assert!(parse_manifest(&bad_ext).and_then(resolve_theme).is_err());

    let bad_trav = toml_only_img.replace("assets/bg.png", "../bg.png");
    assert!(parse_manifest(&bad_trav).and_then(resolve_theme).is_err());

    let big_file = pkg.join("assets/bg.png");
    std::fs::write(&big_file, vec![0u8; 4 * 1024 * 1024 + 1]).unwrap();
    assert!(!load_dir(&pkg).1.passed());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m4_option_groups_toggle_and_select_apply_and_validate() {
    let source = format!(
        "{MINIMAL}\n\
[[option_groups]]\n\
id = 'three-line'\n\
name = 'Three-line tables'\n\
name_zh = '三线表'\n\
default_enabled = false\n\
[option_groups.elements.table]\n\
style = 'horizontal'\n\
inner_border_width = 0.0\n\
\n\
[[option_groups]]\n\
id = 'heading-style'\n\
name = 'Heading style'\n\
name_zh = '标题风格'\n\
default = 'boxed'\n\
[[option_groups.choices]]\n\
id = 'boxed'\n\
name = 'Boxed'\n\
[option_groups.choices.elements.h1]\n\
badge = 'prefix'\n\
badge_color = '$accent'\n\
[option_groups.choices.layout]\n\
card_shadow = 'none'\n\
[[option_groups.choices]]\n\
id = 'plain'\n\
name = 'Plain'\n\
[option_groups.choices.elements.h1]\n\
badge = 'none'\n"
    );
    let theme = parse_manifest(&source).and_then(resolve_theme).unwrap();
    assert_eq!(theme.options.groups().len(), 2);

    // 默认值应生效（heading-style 默认为 boxed，three-line 默认为关闭）。
    let defaulted = theme.customized_with_groups(None, None, None);
    let dv = defaulted.light.as_ref().unwrap();
    assert_eq!(dv.style.headings[0].badge, HeadingBadge::Prefix);
    assert_eq!(dv.colors.heading_badge_colors[0], Some(dv.palette.accent));
    assert_eq!(defaulted.layout.card_shadow, Some(CardShadow::None));
    assert_eq!(dv.style.table_inner_border_width, 1.0);

    // 显式覆盖开关和单选项。
    let values = std::collections::BTreeMap::from([
        ("three-line".to_owned(), "true".to_owned()),
        ("heading-style".to_owned(), "plain".to_owned()),
    ]);
    let custom = theme.customized_with_groups(None, None, Some(&values));
    let cv = custom.light.as_ref().unwrap();
    assert_eq!(cv.style.table, TableStyle::Horizontal);
    assert_eq!(cv.style.table_inner_border_width, 0.0);
    assert_eq!(cv.style.headings[0].badge, HeadingBadge::None);

    // 混用 choices 和 toggle 字段必须拒绝。
    let bad_mix = format!(
        "{MINIMAL}\n[[option_groups]]\nid = 'bad'\nname = 'Bad'\ndefault_enabled = true\n[[option_groups.choices]]\nid = 'a'\nname = 'A'\n"
    );
    assert!(parse_manifest(&bad_mix).and_then(resolve_theme).is_err());

    // default 指向不存在的选项必须拒绝。
    let bad_def = format!(
        "{MINIMAL}\n[[option_groups]]\nid = 'bad'\nname = 'Bad'\ndefault = 'missing'\n[[option_groups.choices]]\nid = 'a'\nname = 'A'\n"
    );
    assert!(parse_manifest(&bad_def).and_then(resolve_theme).is_err());

    // 超过 8 个选项组必须拒绝。
    let too_many: String = (0..9)
        .map(|i| {
            format!("[[option_groups]]\nid = 'g{i}'\nname = 'G{i}'\ndefault_enabled = false\n")
        })
        .collect();
    assert!(
        parse_manifest(&format!("{MINIMAL}\n{too_many}"))
            .and_then(resolve_theme)
            .is_err()
    );
}

#[test]
fn draft_roundtrip_preserves_extensibility_fields() {
    let source = r##"
schema_version = 1
id = "acme.extensibility"
name = "Extensibility"
version = "1.0.0"
color_scheme = "light"

[layout]
window_frame = "classic"
surface_insets = [8, 12, 12, 8]
surface_border_style = "bevel_sunken"
card_shadow = { x = 5, y = 5, blur = 0, color = "#000000" }
sidebar_shadow = { x = 3, y = 4, blur = 2, color = "#112233" }
sidebar_border_width = 2.0
pane_divider_width = 3.0
scrollbar_radius = 0
scrollbar_width = 10
outline_minimap = "hidden"
surface_pattern = "scanlines"
surface_pattern_opacity = 0.12
surface_pattern_scale = 3.0
window_controls = "classic"

[palette]
frame = "#C0C0C0"
card = "#FFFFFF"
text = "#000000"
text_muted = "#484848"
accent = "#000080"

[chrome]
card_border = "#808080"
bevel_light = "#FFFFFF"
bevel_dark = "#404040"
surface_pattern_color = "#102030"

[elements.callout]
style = "bevel"
radius = 2.0
border_width = 2.0
bar_width = 6.0
border_style = "bevel_raised"
shadow = { x = 4, y = 4, blur = 0, color = "#000000" }
bg = "#FFFFE1"
border = "#808080"

[elements.frontmatter]
style = "table"
radius = 0.0
border_width = 2.0
bool_style = "checkbox"
border_style = "bevel_sunken"
bg = "#ECECE6"
border = "#808080"

[elements.table]
header_uppercase = true

[elements.mermaid]
frame_radius = 0.0
frame_border_width = 2.0
"##;

    let draft = ThemeDraft::from_toml(source, false).unwrap();
    let rt_toml = draft.to_toml();
    let rt = parse_manifest(&rt_toml).and_then(resolve_theme).unwrap();

    assert_eq!(rt.layout.window_frame, Some(WindowFrame::Classic));
    assert_eq!(rt.layout.surface_insets, Some([8, 12, 12, 8]));
    assert_eq!(
        rt.layout.surface_border_style,
        Some(BorderStyle::BevelSunken)
    );
    assert_eq!(
        rt.layout.card_shadow,
        Some(CardShadow::Custom(BoxShadow {
            x: 5.0,
            y: 5.0,
            blur: 0.0,
            color: Some(Rgba::hex(0x000000)),
        }))
    );
    assert_eq!(
        rt.layout.sidebar_shadow,
        Some(CardShadow::Custom(BoxShadow {
            x: 3.0,
            y: 4.0,
            blur: 2.0,
            color: Some(Rgba::hex(0x112233)),
        }))
    );
    assert_eq!(rt.layout.sidebar_border_width, Some(2.0));
    assert_eq!(rt.layout.pane_divider_width, Some(3.0));
    assert_eq!(rt.layout.scrollbar_radius, Some(0));
    assert_eq!(rt.layout.scrollbar_width, Some(10));
    assert_eq!(rt.layout.outline_minimap, Some(OutlineMinimap::Hidden));
    assert_eq!(rt.layout.surface_pattern, Some(SurfacePattern::Scanlines));
    assert_eq!(rt.layout.surface_pattern_opacity, Some(0.12));
    assert_eq!(rt.layout.surface_pattern_scale, Some(3.0));
    assert_eq!(
        rt.layout.window_controls,
        Some(WindowControlsStyle::Classic)
    );

    let v = rt.variant(false).unwrap();
    assert_eq!(v.card_border, Some(Rgba::hex(0x808080)));
    assert_eq!(v.bevel_light, Some(Rgba::hex(0xFFFFFF)));
    assert_eq!(v.bevel_dark, Some(Rgba::hex(0x404040)));
    assert_eq!(v.surface_pattern_color, Some(Rgba::hex(0x102030)));

    assert_eq!(v.style.callout.style, CalloutStyle::Bevel);
    assert_eq!(v.style.callout.radius, Some(2.0));
    assert_eq!(v.style.callout.border_width, 2.0);
    assert_eq!(v.style.callout.bar_width, Some(6.0));
    assert_eq!(v.style.callout.border_style, BorderStyle::BevelRaised);
    assert_eq!(
        v.style.callout.shadow,
        Some(BoxShadow {
            x: 4.0,
            y: 4.0,
            blur: 0.0,
            color: Some(Rgba::hex(0x000000)),
        })
    );
    assert_eq!(v.colors.callout_bg, Some(Rgba::hex(0xFFFFE1)));
    assert_eq!(v.colors.callout_border, Some(Rgba::hex(0x808080)));

    assert_eq!(v.style.frontmatter.style, FrontmatterStyle::Table);
    assert_eq!(v.style.frontmatter.radius, Some(0.0));
    assert_eq!(v.style.frontmatter.border_width, 2.0);
    assert_eq!(
        v.style.frontmatter.bool_style,
        FrontmatterBoolStyle::Checkbox
    );
    assert_eq!(v.style.frontmatter.border_style, BorderStyle::BevelSunken);
    assert_eq!(v.colors.frontmatter_bg, Some(Rgba::hex(0xECECE6)));
    assert_eq!(v.colors.frontmatter_border, Some(Rgba::hex(0x808080)));

    assert!(v.style.table_header_uppercase);
    assert_eq!(v.style.mermaid.frame_radius, Some(0.0));
    assert_eq!(v.style.mermaid.frame_border_width, 2.0);

    // ThemeDraft::from_theme should also carry the 4 new chrome keys.
    let from_theme = ThemeDraft::from_theme(&rt, false);
    assert_eq!(
        from_theme.chrome.get("card_border").map(String::as_str),
        Some("#808080")
    );
    assert_eq!(
        from_theme.chrome.get("bevel_light").map(String::as_str),
        Some("#FFFFFF")
    );
    assert_eq!(
        from_theme.chrome.get("bevel_dark").map(String::as_str),
        Some("#404040")
    );
    assert_eq!(
        from_theme
            .chrome
            .get("surface_pattern_color")
            .map(String::as_str),
        Some("#102030")
    );
}

#[test]
fn with_accent_clears_primary_hover_and_pressed_overrides() {
    let mut palette = crate::PLINTH_DAY;
    palette.interaction.primary_hover = Some(Rgba::hex(0x00FF00));
    palette.interaction.primary_pressed = Some(Rgba::hex(0x0000FF));

    let overridden = palette.with_accent(Rgba::hex(0xD95F02));
    assert_eq!(overridden.interaction.primary_hover, None);
    assert_eq!(overridden.interaction.primary_pressed, None);
    let hover = overridden
        .control_colors(overridden.editor_surface())
        .primary
        .hover
        .background;
    assert_ne!(hover, Rgba::hex(0x00FF00));
}

#[test]
fn style_overlay_schema_is_valid_json() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../docs/schemas/style-overlay-v1.schema.json"
    ))
    .unwrap();
    assert_eq!(
        schema.get("$id").and_then(serde_json::Value::as_str),
        Some("urn:plinth:style-overlay-v1.schema.json")
    );
    assert_eq!(
        schema
            .get("additionalProperties")
            .and_then(serde_json::Value::as_bool),
        Some(false)
    );
}

#[test]
fn builder_color_fields_cover_the_v1_schema() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../docs/schemas/theme-v1.schema.json")).unwrap();
    for (section, keys) in [("chrome", &CHROME_KEYS[..]), ("syntax", &SYNTAX_KEYS[..])] {
        let fields = schema["$defs"][section]["properties"].as_object().unwrap();
        assert_eq!(keys.len(), fields.len(), "{section}");
        for key in fields.keys() {
            assert!(keys.contains(&key.as_str()), "{section}.{key}");
        }
    }
}

#[test]
fn resetting_an_imported_syntax_color_keeps_the_font_style() {
    let source = format!("{MINIMAL}\n[syntax]\ntype = {{ color = \"$accent\", italic = true }}");
    let mut draft = ThemeDraft::from_toml(&source, false).unwrap();
    draft.syntax.remove("type");
    let saved = draft.to_toml();
    let light = resolve_theme(parse_manifest(&saved).unwrap())
        .unwrap()
        .light
        .unwrap();
    let style = light
        .syntax_overrides
        .style(SyntaxOverrides::index_of("type").unwrap());
    assert!(style.italic);
    assert_eq!(style.color, None);
}

#[test]
fn every_builder_color_can_be_applied_and_reopened() {
    for (section, keys) in [("chrome", &CHROME_KEYS[..]), ("syntax", &SYNTAX_KEYS[..])] {
        for key in keys {
            let source = format!("{MINIMAL}\n[{section}]\n{key} = \"$accent\"");
            let draft = ThemeDraft::from_toml(&source, false).unwrap();
            let saved = draft.to_toml();
            let reopened = ThemeDraft::from_toml(&saved, false).unwrap();
            let (theme, _) = reopened.resolve().unwrap();
            let v = theme.variant(false).unwrap();
            if section == "chrome" {
                assert_eq!(reopened.chrome[*key], "$accent");
                assert!(v.chrome_color(key, &theme.layout).is_some(), "{key}");
                assert!(v.has_chrome_override(key));
            } else {
                assert_eq!(reopened.syntax[*key], "$accent");
                let i = SyntaxOverrides::index_of(key).unwrap();
                assert_eq!(
                    SyntaxField::ALL[i].color(&v.palette, &v.syntax_overrides),
                    v.palette.accent,
                    "{key}"
                );
            }
        }
    }
}

#[test]
fn tree_and_syntax_swatches_follow_the_active_variant_without_saving_defaults() {
    let source = include_str!("../testdata/plinth.ash/theme.toml");
    let mut draft = ThemeDraft::from_toml(source, false).unwrap();
    let dark = draft.resolve().unwrap().0.dark.unwrap();
    for key in ["tree_selected_bg", "tree_selected_text"] {
        draft.chrome.remove(key);
    }
    draft.syntax.insert("builtin".into(), "$accent".into());
    draft.syntax.remove("type");
    let (theme, _) = draft.resolve().unwrap();
    let light = theme.variant(false).unwrap();
    let row = light
        .workspace_colors(&theme.layout, &light.palette)
        .row
        .selected;
    assert_eq!(
        light.chrome_color("tree_selected_bg", &theme.layout),
        Some(row.background)
    );
    assert_eq!(
        light.chrome_color("tree_selected_text", &theme.layout),
        Some(row.foreground)
    );
    assert_eq!(
        SyntaxField::Type.color(&light.palette, &light.syntax_overrides),
        light.palette.accent
    );
    let mut draft = ThemeDraft::from_toml(&draft.to_toml(), false).unwrap();
    assert!(!draft.chrome.contains_key("tree_selected_bg"));
    assert!(!draft.chrome.contains_key("tree_selected_text"));
    assert!(!draft.syntax.contains_key("type"));
    draft
        .chrome
        .insert("tree_selected_bg".into(), "#102030".into());
    draft
        .chrome
        .insert("tree_selected_text".into(), "#ffffff".into());
    let reopened = ThemeDraft::from_toml(&draft.to_toml(), false).unwrap();
    let (theme, _) = reopened.resolve().unwrap();
    let light = theme.variant(false).unwrap();
    let row = light
        .workspace_colors(&theme.layout, &light.palette)
        .row
        .selected;
    assert_eq!(row.background, Rgba::hex(0x102030));
    assert_eq!(row.foreground, Rgba::hex(0xffffff));
    assert_eq!(theme.dark.as_ref().unwrap(), &dark);
}

#[test]
fn editing_an_installed_theme_keeps_semantic_colors_linked() {
    let source = format!(
        "{MINIMAL}\n[chrome]\ntree_selected_bg = \"$accent\"\n[syntax]\ntype = {{ color = \"$accent\", bold = true }}"
    );
    let original = resolve_theme(parse_manifest(&source).unwrap()).unwrap();
    let mut draft = ThemeDraft::from_theme(&original, false);
    draft.accent = "#127046".into();
    let (updated, _) = draft.resolve().unwrap();
    let v = updated.variant(false).unwrap();
    assert_eq!(v.tree_selected_bg, Some(v.palette.accent));
    let style = v.syntax_overrides.style(SyntaxField::Type as usize);
    assert_eq!(style.color, Some(v.palette.accent));
    assert!(style.bold);
}

#[test]
fn editing_a_palette_keeps_heading_inheritance() {
    let mut paper = ThemeDraft::from_toml(MINIMAL, false).unwrap();
    paper.accent = "#226644".into();
    assert!(!paper.to_toml().contains("[elements."));

    let source = format!(
        "{MINIMAL}\n[elements.headings]\nletter_spacing = 0.0125\n\
        [elements.h1]\nletter_spacing = -0.025\n[elements.h2]\nletter_spacing = 0"
    );
    let saved = ThemeDraft::from_toml(&source, false).unwrap().to_toml();
    let fields: toml::Table = toml::from_str(&saved).unwrap();
    let headings = fields["elements"].as_table().unwrap();
    assert_eq!(headings.len(), 3);
    assert_eq!(
        headings["headings"]["letter_spacing"].as_float(),
        Some(0.0125)
    );
    // H1 explicitly uses the built-in value. It must still beat a new shared value.
    let changed = saved.replace("0.0125", "0.04");
    let theme = resolve_theme(parse_manifest(&changed).unwrap()).unwrap();
    let levels = theme.light.unwrap().style.headings;
    assert_eq!(levels[0].letter_spacing, Some(-0.025));
    assert_eq!(levels[1].letter_spacing, Some(0.0));
    assert_eq!(levels[2].letter_spacing, Some(0.04));
}

#[test]
fn layout_state_matches_the_v1_schema_and_round_trips_all_declarations() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../docs/schemas/theme-v1.schema.json")).unwrap();
    let fields = schema["properties"]["layout"]["properties"]
        .as_object()
        .unwrap();
    let mut values = serde_json::to_value(ThemeLayout::default()).unwrap();
    let layout = values.as_object_mut().unwrap();
    assert_eq!(layout.len(), fields.len());
    for (key, spec) in fields {
        assert_eq!(layout.get(key), Some(&serde_json::Value::Null), "{key}");
        *layout.get_mut(key).unwrap() = match spec["type"].as_str() {
            Some("boolean") => serde_json::json!(false),
            Some("array") => serde_json::json!([0, 32, 1, 2]),
            Some("integer" | "number") => spec["minimum"].clone(),
            _ if spec["enum"].is_array() => spec["enum"][0].clone(),
            _ if key == "surface_border_style" => serde_json::json!("bevel_raised"),
            _ => serde_json::json!({"x": -1, "y": 2, "color": "#22334488"}),
        };
    }
    let mut draft = ThemeDraft::from_toml(MINIMAL, false).unwrap();
    draft.layout = serde_json::from_value(values).unwrap();
    let restored = ThemeDraft::from_toml(&draft.to_toml(), false).unwrap();
    assert_eq!(draft.layout, restored.layout);
}

#[test]
fn explicit_syntax_colors_are_audited_without_rejecting_old_overrides() {
    for field in SyntaxField::ALL {
        let key = SYNTAX_KEYS[field as usize];
        let source = format!("{MINIMAL}\n[syntax]\n{key} = \"$card\"");
        let result = validate(&resolve_theme(parse_manifest(&source).unwrap()).unwrap());
        let pair = format!("syntax.{key}/editor_bg");
        let messages = if field.is_base() {
            &result.errors
        } else {
            &result.warnings
        };
        assert!(messages.iter().any(|s| s.contains(&pair)), "{key}");
        assert_eq!(result.passed(), !field.is_base(), "{key}");
    }
    let source =
        format!("{MINIMAL}\n[syntax]\ntype = \"$text\"\n[elements.code_block]\nbg = \"$text\"");
    let d = validate(&resolve_theme(parse_manifest(&source).unwrap()).unwrap());
    assert!(
        d.warnings
            .iter()
            .any(|s| s.contains("syntax.type/code_block.bg"))
    );
    assert!(
        !d.warnings
            .iter()
            .any(|s| s.contains("syntax.type/editor_bg"))
    );
}

#[test]
fn selection_toolbar_survives_theme_export_and_validates_sizes() {
    let source = format!(
        r##"{MINIMAL}
[chrome]
selection_toolbar_bg = "#203040"
selection_toolbar_border = "#395877"
selection_toolbar_icon = "#ffffff"
selection_toolbar_icon_hover = "#ffeeaa"
selection_toolbar_icon_active = "#73daef"
[layout]
selection_toolbar_radius = 9
selection_toolbar_padding = 6
selection_toolbar_button_size = 32
selection_toolbar_icon_size = 17
selection_toolbar_gap = 3
selection_toolbar_shadow = false
"##
    );
    let draft = ThemeDraft::from_toml(&source, false).unwrap();
    let theme = parse_manifest(&draft.to_toml())
        .and_then(resolve_theme)
        .unwrap();
    let light = theme.variant(false).unwrap();
    assert_eq!(light.selection_toolbar_bg, Some(Rgba::hex(0x203040)));
    assert_eq!(light.selection_toolbar_border, Some(Rgba::hex(0x395877)));
    assert_eq!(light.selection_toolbar_icon, Some(Rgba::hex(0xffffff)));
    assert_eq!(
        light.selection_toolbar_icon_hover,
        Some(Rgba::hex(0xffeeaa))
    );
    assert_eq!(
        light.selection_toolbar_icon_active,
        Some(Rgba::hex(0x73daef))
    );
    assert_eq!(theme.layout.selection_toolbar_shadow, Some(false));
    assert_eq!(theme.layout.selection_toolbar_button_size, Some(32));
    assert_eq!(theme.layout, draft.layout);
    for bad in [
        "button_size = 0",
        "gap = 80",
        "icon_size = 99",
        "padding = 50",
        "radius = 32",
    ] {
        assert!(
            parse_manifest(&format!("{MINIMAL}\n[layout]\nselection_toolbar_{bad}"))
                .and_then(resolve_theme)
                .is_err()
        );
    }
}
