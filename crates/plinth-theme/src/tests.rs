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
    assert_eq!(LIGHT_THEMES.len(), 6);
    assert_eq!(DARK_THEMES.len(), 6);
    for entry in LIGHT_THEMES.iter().chain(&DARK_THEMES) {
        let theme = Theme::builtin(entry);
        let report = validate(&theme);
        assert!(report.passed(), "{}: {:?}", entry.id, report.errors);
        let body = contrast(entry.palette.text, entry.palette.editor_bg);
        assert!(
            body >= 7.0,
            "{} text/editor_bg contrast {body:.2} < 7.0",
            entry.id
        );
    }
    assert_eq!(STYLE_PRESETS.len(), 6);
    for id in StylePresetId::ALL {
        assert_eq!(style_preset(id).id, id);
    }
}
