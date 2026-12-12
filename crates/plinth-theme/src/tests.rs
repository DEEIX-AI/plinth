use super::*;

#[test]
fn light_syntax_colors_stand_out_from_the_card() {
    for theme in &LIGHT_THEMES {
        let p = theme.palette;
        for (name, color) in [
            ("keyword", p.syntax_keyword),
            ("builtin", p.syntax_builtin),
            ("string", p.syntax_string),
            ("number", p.syntax_number),
            ("function", p.syntax_function),
            ("decorator", p.syntax_decorator),
            ("property", p.syntax_property),
        ] {
            let ratio = contrast(color, p.editor_bg);
            assert!(ratio >= 5.95, "{} {name}: {ratio:.2}", theme.id);
        }
        let ratio = contrast(p.syntax_comment, p.editor_bg);
        assert!(ratio >= 4.45, "{} comment: {ratio:.2}", theme.id);
    }
}

#[test]
fn terminal_colors_stand_out_from_the_card() {
    for theme in LIGHT_THEMES.iter().chain(&DARK_THEMES) {
        let p = theme.palette;
        for (i, &color) in p.ansi.iter().enumerate() {
            // 深色主题的黑、浅色主题的亮白本来就接近底色（程序拿它们铺底），不要求。
            if (p.dark && i == 0) || (!p.dark && i == 15) {
                continue;
            }
            let ratio = contrast(color, p.editor_bg);
            assert!(ratio >= 3.0, "{} ansi {i}: {ratio:.2}", theme.id);
        }
    }
}

#[test]
fn unreadable_colors_get_just_enough_contrast() {
    let dark_bg = PLINTH_NIGHT.editor_bg;
    // 深蓝字在深色底上：调亮到刚好 3:1，色相不变（还是蓝的）。
    let navy = Rgba::hex(0x000080);
    let fixed = readable(navy, dark_bg, 3.0);
    assert!((contrast(fixed, dark_bg) - 3.0).abs() < 0.1);
    assert!(fixed.b > fixed.r && fixed.b > fixed.g);
    // 本来就够的不动；同色（用来藏字）不动；最低对比度为 0 时不动。
    let white = Rgba::hex(0xFFFFFF);
    assert_eq!(readable(white, dark_bg, 3.0), white);
    assert_eq!(readable(dark_bg, dark_bg, 3.0), dark_bg);
    assert_eq!(readable(navy, dark_bg, 0.0), navy);
    // 浅色底上调暗。
    let pale = Rgba::hex(0xFFFF99);
    let fixed = readable(pale, Rgba::hex(0xFFFFFF), 3.0);
    assert!(contrast(fixed, Rgba::hex(0xFFFFFF)) >= 2.9);
    // 终端程序常在绿底上写黑字：底色按明度算偏深，黑字也只往更黑调，不翻成白字。
    let (black, green) = (PLINTH_DAY.ansi[0], PLINTH_DAY.ansi[2]);
    let fixed = readable(black, green, 3.0);
    assert!(contrast(fixed, green) >= 2.9);
    assert!(luminance(fixed) < luminance(black));
    // 往本来那头到底也不够时翻到另一头：中灰底上的浅灰字，要 4.5:1 只能用黑字。
    let gray = Rgba::hex(0x777777);
    let fixed = readable(Rgba::hex(0x888888), gray, 4.5);
    assert!(contrast(fixed, gray) >= 4.4);
    assert!(luminance(fixed) < luminance(gray));
}

#[test]
fn plinth_themes_are_comfortable_and_readable() {
    for (id, p) in [
        ("plinth-night", &PLINTH_NIGHT),
        ("plinth-slate", &PLINTH_SLATE),
        ("plinth-ink", &PLINTH_INK),
        ("plinth-day", &PLINTH_DAY),
        ("plinth-paper", &PLINTH_PAPER),
        ("plinth-mist", &PLINTH_MIST),
    ] {
        // 设置里选得到。
        assert!(themes(p.dark).iter().any(|t| t.id == id), "{id}");
        // 底色不用纯黑纯白。
        let bg = luminance(p.editor_bg);
        assert!(bg > 0.005 && bg < 0.97, "{id} card: {bg:.3}");
        let ratio = |c| contrast(c, p.editor_bg);
        assert!(ratio(p.text) >= 7.0, "{id} text: {:.2}", ratio(p.text));
        assert!(ratio(p.syntax_text) >= 7.0, "{id} syntax text");
        assert!(ratio(p.text_muted) >= 4.5, "{id} muted");
        assert!(ratio(p.syntax_comment) >= 4.5, "{id} comment");
        assert!(
            contrast(p.text_on_accent, p.accent_fill) >= 4.5,
            "{id} accent fill"
        );
        assert!(contrast(p.text, p.selection) >= 4.5, "{id} selection");
        let syntax = [
            p.syntax_keyword,
            p.syntax_builtin,
            p.syntax_string,
            p.syntax_number,
            p.syntax_function,
            p.syntax_decorator,
            p.syntax_property,
        ];
        for (i, &c) in syntax.iter().enumerate() {
            assert!(ratio(c) >= 5.9, "{id} syntax {i}: {:.2}", ratio(c));
            // 每种语法色各不相同，也不和正文同色。
            assert!(
                c != p.syntax_text && !syntax[i + 1..].contains(&c),
                "{id} {i}"
            );
        }
    }
    for entry in LIGHT_THEMES.iter().chain(&DARK_THEMES) {
        let report = validate(&Theme::builtin(entry));
        assert!(report.passed(), "{}: {:?}", entry.id, report.errors);
    }
}

#[test]
fn flipped_colors_go_all_the_way() {
    // 深色主题的 ANSI 白写在 ANSI 蓝上：纯白也只有约 2.5:1。
    let (white, blue) = (Rgba::hex(0xC9CED6), Rgba::hex(0x6FA6EE));
    assert!(contrast(Rgba::hex(0xFFFFFF), blue) < 3.0);
    assert_eq!(readable(white, blue, 3.0), Rgba::hex(0x000000));
}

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
fn parses_five_colors_and_resolves_semantic_references() {
    let theme = resolve_theme(parse_manifest(MINIMAL).unwrap()).unwrap();
    let p = theme.light.unwrap().palette;
    assert_eq!(p.popup_bg, p.editor_bg);
    assert_eq!(p.selection.a, 0.24);
    assert!(contrast(p.text_on_accent, p.accent_fill) >= 4.5);

    let example = include_str!("../../../examples/themes/plinth.ash/theme.toml");
    let theme = resolve_theme(parse_manifest(example).unwrap()).unwrap();
    for variant in [&theme.light.unwrap(), &theme.dark.unwrap()] {
        assert_eq!(variant.colors.quote_bar, Some(variant.palette.accent));
        assert_eq!(variant.style.table, TableStyle::Striped);
        assert_eq!(variant.style.link_underline, LinkUnderline::Hover);
    }
}

#[test]
fn rejects_unknown_fields_tokens_and_variant_geometry() {
    for (suffix, field) in [
        ("\n[chrome]\nunknown = \"#123456\"", "chrome.unknown"),
        ("\n[syntax]\nkeyword = \"$unknown\"", "syntax.keyword"),
        ("\n[elements.h2]\nscale = 5", "elements.h2.scale"),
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
fn contrast_validation_accounts_for_transparency() {
    let source = MINIMAL.replace("#252725", "#25272508");
    let t = resolve_theme(parse_manifest(&source).unwrap()).unwrap();
    let diagnostics = validate(&t);
    assert!(
        diagnostics
            .errors
            .iter()
            .any(|err| err.contains("text/editor_bg"))
    );
    assert!(
        diagnostics
            .contrast_ratios
            .iter()
            .all(|item| (1.0..=21.0).contains(&item.ratio))
    );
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
fn all_builtin_aliases_resolve_to_the_same_palette() {
    for dark in [false, true] {
        for (index, entry) in themes(dark).iter().enumerate() {
            assert_eq!(theme_index(dark, Some(entry.id)), index);
            assert_eq!(theme_index(dark, Some(entry.canonical_id)), index);
            assert_eq!(
                Theme::builtin(entry).variant(dark).unwrap().palette,
                *entry.palette
            );
        }
    }
}

#[test]
fn builtin_themes_keep_clean_default_typography_and_aliases() {
    for entry in LIGHT_THEMES.iter().chain(&DARK_THEMES) {
        let theme = Theme::builtin(entry);
        assert_eq!(theme.fonts, ThemeFonts::default(), "{}", entry.id);
        let variant = theme.variant(entry.palette.dark).unwrap();
        assert_eq!(variant.style, TypesetStyle::BUILTIN, "{}", entry.id);
    }
    assert_eq!(theme_index(false, Some("plinth.plinth-paper")), 1);
    assert_eq!(theme_index(false, Some("paper")), 1);
    assert_eq!(theme_index(false, Some("vermilion")), 2);
    assert_eq!(theme_index(true, Some("dusk")), 1);
    assert_eq!(theme_index(true, Some("ink")), 2);
    assert_eq!(theme_index(true, Some("unknown-theme")), 0);
}

#[test]
fn resolves_extended_fine_grained_typography_and_elements() {
    let source = format!(
        r##"{MINIMAL}
[typography]
body_latin_font = "Georgia"
body_cjk_font = "Songti SC"
heading_latin_font = ["Inter", "Helvetica Neue"]
heading_cjk_font = "PingFang SC"
mono_latin_font = "JetBrains Mono"
mono_cjk_font = "PingFang SC"
letter_spacing = 0.03

[elements.headings]
align = "left"

[elements.h1]
align = "center"
rule = "left_bar"
line_height = 1.15

[elements.h2]
rule = "left_bar"

[elements.blockquote]
radius = 8

[elements.inline_code]
scale = 0.9

[elements.table]
style = "grid_striped"
header_color = "$accent"
stripe_bg = "#f7f7f7"

[elements.list]
bullet = "dash"
color = "$accent"
indent = 2.4
gap = 0.45
"##
    );
    let theme = parse_manifest(&source).and_then(resolve_theme).unwrap();
    assert_eq!(theme.fonts.body, vec!["Georgia"]);
    assert_eq!(theme.fonts.body_cjk, vec!["Songti SC"]);
    assert_eq!(theme.fonts.heading, vec!["Inter", "Helvetica Neue"]);
    assert_eq!(theme.fonts.heading_cjk, vec!["PingFang SC"]);
    assert_eq!(theme.fonts.mono, vec!["JetBrains Mono"]);
    assert_eq!(theme.fonts.mono_cjk, vec!["PingFang SC"]);

    let v = theme.variant(false).unwrap();
    assert!((v.style.letter_spacing - 0.03).abs() < f32::EPSILON);
    assert_eq!(v.style.headings[0].align, HeadingAlign::Center);
    assert_eq!(v.style.headings[0].rule, HeadingRule::LeftBar);
    assert!((v.style.headings[0].line_height - 1.15).abs() < f32::EPSILON);
    assert_eq!(v.style.headings[1].align, HeadingAlign::Left);
    assert_eq!(v.style.headings[1].rule, HeadingRule::LeftBar);
    assert!((v.style.quote_radius - 8.0).abs() < f32::EPSILON);
    assert!((v.style.inline_code_scale - 0.9).abs() < f32::EPSILON);
    assert_eq!(v.style.table, TableStyle::GridStriped);
    assert_eq!(v.colors.table_head_text, Some(v.palette.accent));
    assert_eq!(v.colors.table_stripe, Some(Rgba::hex(0xf7f7f7)));
    assert_eq!(v.style.list_bullet, ListBullet::Dash);
    assert_eq!(v.colors.list_marker, Some(v.palette.accent));
    assert_eq!(v.style.list_indent, Some(2.4));
    assert_eq!(v.style.list_gap, Some(0.45));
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
fn unsafe_installed_font_names_are_sanitized_before_toml_build() {
    let installed = [
        "Inter\u{001b}\";",
        "PingFang SC<script>",
        "JetBrains Mono\n",
        "Kaiti SC\u{202e}",
    ];
    for seed in 0..16 {
        let recipe = generator::randomize(seed, false, &ThemeLocks::default(), None, &installed);
        let theme = recipe.build_theme();
        assert!(validate(&theme).passed());
        let raw_toml = recipe.to_toml("custom.test", "Day \"Pine\" \\ \u{0008}\tTest");
        assert!(parse_manifest(&raw_toml).is_ok());
    }
}

#[test]
fn fine_grained_chrome_ui_font_and_accent_override_work() {
    let manifest = format!(
        r##"{MINIMAL}
[typography]
ui_font = ["Inter"]
ui_cjk_font = ["PingFang SC"]

[[fonts]]
family = "Inter"
src = "fonts/Inter.ttf"

[chrome]
top_bar_bg = "#EAEAEA"
status_bar_bg = "#E5E5E5"
group_bg = "#ECECEC"
group_border = "$border"
separator = "#CCCCCC"
control_bg = "#FFFFFF"
control_border = "#BBBBBB"
switch_off = "#D0D0D0"
switch_knob = "#FAFAFA"
folder = "$accent"
"##
    );
    let (theme, _fonts) = manifest::resolve(
        parse_manifest(&manifest).expect("fine-grained chrome and ui_font should parse"),
    )
    .expect("manifest should resolve");
    assert_eq!(theme.fonts.ui, ["Inter"]);
    assert_eq!(theme.fonts.ui_cjk, ["PingFang SC"]);
    let light = theme.light.as_ref().unwrap();
    assert_eq!(light.palette.top_bar_bg, Rgba::hex(0xEAEAEA));
    assert_eq!(light.palette.status_bar_bg, Rgba::hex(0xE5E5E5));
    assert_eq!(light.palette.group_bg, Rgba::hex(0xECECEC));
    assert_eq!(light.palette.control_bg, Rgba::hex(0xFFFFFF));
    assert_eq!(light.palette.control_border, Rgba::hex(0xBBBBBB));
    assert_eq!(light.palette.folder, light.palette.accent);
    assert!(validate(&theme).passed());

    assert_eq!(parse_hex_rgb("285e50"), Some(Rgba::hex(0x285E50)));
    assert_eq!(parse_hex_rgb(" #3975b1 "), Some(Rgba::hex(0x3975B1)));
    assert_eq!(parse_hex_rgb("#12345"), None);
    assert_eq!(format_hex_rgb(Rgba::hex(0x285E50)), "#285E50");

    let overridden = light.palette.with_accent(Rgba::hex(0x285E50));
    assert_eq!(overridden.accent, Rgba::hex(0x285E50));
    assert!(contrast(overridden.text_on_accent, overridden.accent_fill) >= 4.5);

    let low_group = manifest.replace("group_bg = \"#ECECEC\"", "group_bg = \"#202020\"");
    let (bad, _) = manifest::resolve(parse_manifest(&low_group).unwrap()).unwrap();
    let diag = validate(&bad);
    assert!(!diag.passed());
    assert!(diag.errors.iter().any(|e| e.contains("text/group_bg")));
}
