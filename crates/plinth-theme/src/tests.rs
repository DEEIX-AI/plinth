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
    let auto = include_str!("../../../examples/themes/plinth.ash/theme.toml");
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
            } else {
                assert_eq!(field["$ref"], "#/$defs/color");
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
        .join("../../testdata/fonts/Inter-Regular.ttf");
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
    assert_eq!(themes[0].variant(false).unwrap().palette, PLINTH_DAY);
    assert_eq!(themes[0].variant(true).unwrap().palette, PLINTH_NIGHT);
    for theme in themes {
        assert_eq!(theme.meta.scheme, Scheme::Auto);
        let report = validate(theme);
        assert!(report.passed(), "{}: {:?}", theme.meta.id, report.errors);
        for dark in [false, true] {
            let p = &theme.variant(dark).unwrap().palette;
            assert_eq!(p.dark, dark);
            let body = contrast(p.text, p.editor_bg);
            assert!(
                body >= 7.0,
                "{} text/editor_bg contrast {body:.2} < 7.0",
                theme.meta.id
            );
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
    let report = validate(base);
    assert!(report.passed(), "{:?}", report.errors);
    assert_eq!(base.meta.scheme, Scheme::Auto);
    assert_eq!(base.options.labels(ThemeOption::Colorway).len(), 3);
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
