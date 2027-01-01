use crate::{
    ThemeDraft,
    cascade::{Layer, Source},
    parse_manifest, resolve_theme,
};

const PAPER: &str = r##"
schema_version = 2
id = "test.shapes"
name = "Shapes"
version = "1.0.0"
color_scheme = "light"

[palette]
frame = "#E8E4D8"
card = "#FFFCF3"
text = "#292C26"
text_muted = "#606258"
accent = "#23614F"
"##;

#[test]
fn five_colors_do_not_opt_into_geometry() {
    let v1 = PAPER.replace("schema_version = 2", "schema_version = 1");
    let baseline = resolve_theme(parse_manifest(&v1).unwrap()).unwrap();
    let paper = resolve_theme(parse_manifest(PAPER).unwrap()).unwrap();
    assert_eq!(paper.layout, baseline.layout);
    let v = paper.variant(false).unwrap();
    let old = baseline.variant(false).unwrap();
    assert_eq!(v.style, old.style);
    assert_eq!(v.palette, old.palette);
    // 即使没有布局覆盖，也只能以副本进入旧工作室。
    assert_ne!(ThemeDraft::from_theme(&paper, false).id, paper.meta.id);
    assert!(ThemeDraft::from_toml(&v1, false).is_ok());
    // 源码导入不能把继承关系隐式展开成 V1。
    let classic = format!("{PAPER}\n[shape]\nradius = 0");
    let draft = ThemeDraft::from_toml(&classic, false).unwrap();
    assert_eq!(draft.resolve().unwrap().0.layout.control_radius, Some(0));
    assert_eq!(
        draft.to_toml().parse::<toml::Table>().unwrap()["shape"]["radius"].as_integer(),
        Some(0)
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn standalone_and_bundled_themes_apply_the_same_radii_without_rewriting() {
    use crate::{load_dir, load_file_in_dir};
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/test.shapes");
    let file = dir.join("theme.toml");
    let before = std::fs::read(&file).unwrap();
    let (package, report) = load_dir(&dir);
    assert!(report.passed(), "{:?}", report.errors);
    let (bundled, report) = load_file_in_dir(&file, &dir);
    assert!(report.passed(), "{:?}", report.errors);
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert_eq!(package, bundled);
    let theme = package.unwrap();
    let l = theme.layout;
    assert_eq!(
        [
            l.surface_radius,
            l.sidebar_radius,
            l.control_radius,
            l.popup_radius,
            l.tab_radius,
            l.tree_radius,
            l.selection_radius
        ],
        [Some(0); 7]
    );
    assert_eq!(l.scrollbar_radius, Some(2));
    assert_eq!(l.tree_selection_inset, None);
    assert_eq!(l.tree_selection_shadow, None);
    let v = theme.variant(false).unwrap();
    assert!(!v.legacy_tree_selection(&l));
    let s = v.style;
    assert_eq!(
        [
            s.inline_code_radius,
            s.code_radius,
            s.table_radius,
            s.checkbox.radius,
            s.mark_radius
        ],
        [0.0; 5]
    );
}

#[test]
fn local_overrides_survive_appearance_and_colorway_changes() {
    let palette = PAPER.split_once("[palette]").unwrap().1;
    let night = palette
        .replace("#FFFCF3", "#242820")
        .replace("#292C26", "#FFFCF3");
    let source = format!(
        r#"
schema_version = 2
id = "test.adaptive"
name = "Adaptive"
version = "1.0.0"
color_scheme = "auto"
[shape]
radius = 6
[components.file_tree.selected]
radius = 0
[components.settings.sidebar]
bg = "$card"
[components.table]
radius = 2.5
[layout]
tree_selection_shadow = true
[light.palette]
{palette}
[dark.palette]
{night}
[[colorways]]
id = "alt"
name = "Alternate"
[colorways.light]
{palette}
[colorways.dark]
{night}
"#
    );
    let manifest = parse_manifest(&source).unwrap();
    let theme = resolve_theme(manifest).unwrap();
    let r = theme
        .variant(false)
        .unwrap()
        .declared_styles
        .as_deref()
        .unwrap();
    assert_eq!(
        r.radii.table.unwrap().source,
        Source::Component(Layer::Theme)
    );
    assert_eq!(
        r.radii.file_tree_selected.unwrap().source,
        Source::State(Layer::Theme)
    );
    assert_eq!(theme.layout.tree_radius, Some(0));
    assert_eq!(theme.layout.tree_selection_shadow, Some(true));
    for index in 0..=1 {
        for dark in [false, true] {
            let variant = theme.colorway_variant(index, dark).unwrap();
            assert_eq!(variant.declared_styles.as_deref(), Some(r));
            let nav = variant.settings_sidebar_style(&theme.layout, &variant.palette);
            assert_eq!(
                crate::format_hex_rgb(nav.background),
                crate::format_hex_rgb(variant.palette.editor_bg)
            );
            assert_eq!(nav.radius, Some(6));
            let s = variant.style;
            assert_eq!((s.code_radius, s.table_radius), (6.0, 2.5));
        }
    }
}

#[test]
fn settings_sidebar_inherits_per_property_without_changing_workspace_rows() {
    use crate::Rgba;
    let source = format!(
        r##"{PAPER}
[components.sidebar]
radius = 8
[chrome]
sidebar_bg = "#C0C0C0"
sidebar_hover = "#DFE7F2"
tree_selected_bg = "#000080"
tree_selected_text = "#FFFFFF"
"##
    );
    let theme = parse_manifest(&source).and_then(resolve_theme).unwrap();
    let v = theme.variant(false).unwrap();
    let workspace = v.workspace_colors(&theme.layout, &v.palette);
    let nav = v.settings_sidebar_style(&theme.layout, &v.palette);
    assert_eq!(nav.background, Rgba::hex(0xC0C0C0));
    assert_eq!(nav.radius, Some(8));
    assert_eq!(nav.hover, workspace.row.hover);
    assert_eq!(nav.selected, workspace.row.selected);

    let local = format!(
        r##"{source}
[components.settings.sidebar]
bg = "$card"
text = "#292C26"
icon = "$accent"
selected_bg = "$accent"
radius = 0
"##
    );
    let changed = parse_manifest(&local).and_then(resolve_theme).unwrap();
    let v = changed.variant(false).unwrap();
    let nav = v.settings_sidebar_style(&changed.layout, &v.palette);
    assert_eq!(nav.background, v.palette.editor_bg);
    assert_eq!(nav.text, v.palette.text);
    assert_eq!(nav.section_text, v.palette.text);
    assert_eq!(nav.icon, v.palette.accent);
    assert_eq!(nav.radius, Some(0));
    assert_eq!(nav.hover, workspace.row.hover);
    assert_eq!(nav.selected.background, v.palette.accent);
    assert_eq!(nav.selected.foreground, crate::WHITE);
    assert_eq!(theme.layout, changed.layout);
    assert_eq!(workspace, v.workspace_colors(&changed.layout, &v.palette));

    // 只替换底板时，原本适用于纸面的深色文字也要在新底板上可读。
    let dark = format!(
        "{PAPER}\n[components.settings.sidebar]\nbg = '#111111'\nhover_bg = '#444444'\nhover_text = '$card'"
    );
    let theme = parse_manifest(&dark).and_then(resolve_theme).unwrap();
    let v = theme.variant(false).unwrap();
    let nav = v.settings_sidebar_style(&theme.layout, &v.palette);
    for ink in [nav.text, nav.icon, nav.section_text] {
        assert!(ink.contrast(nav.background) >= crate::CONTROL_CONTRAST);
    }
    assert_eq!(nav.hover.background, Rgba::hex(0x444444));
    assert_eq!(nav.hover.foreground, v.palette.editor_bg);
    assert!(nav.selected.contrast_on(nav.background) >= crate::CONTROL_CONTRAST);
}

#[test]
fn reject_ambiguous_or_invalid_paths_before_loading() {
    let old = PAPER.replace("schema_version = 2", "schema_version = 1");
    let original = format!("{old}\n[layout]\ncontrol_radius = 1\ntree_radius = 0");
    let v1 = parse_manifest(&original).and_then(resolve_theme).unwrap();
    assert!(v1.variant(false).unwrap().legacy_tree_selection(&v1.layout));
    assert_eq!(v1.layout.surface_radius, None);
    let old_export = format!("{old}\n[layout]\ncompact_search = true");
    assert!(ThemeDraft::from_toml(&old_export, false).is_ok());
    for (source, path) in [
        (
            format!("{PAPER}\n[layout]\ncompact_search = true"),
            "compact_search",
        ),
        (
            format!("{old}\n[layout]\ncompact_search = 1"),
            "compact_search",
        ),
        (
            format!("{old}\n[components.settings.sidebar]\nradius = 0"),
            "components",
        ),
        (
            format!("{PAPER}\n[components.settings.sidebar]\nradius = 21"),
            "components.settings.sidebar.radius",
        ),
        (
            format!("{PAPER}\n[components.settings.sidebar]\nhover_text = '$missing'"),
            "components.settings.sidebar.hover_text",
        ),
        (format!("{old}\n[shape]\nradius = 0"), "shape"),
        (format!("{old}\n[components.tab]\nradius = 0"), "components"),
        (
            PAPER.replace("schema_version = 2", "schema_version = 3"),
            "schema_version",
        ),
        (
            format!("{PAPER}\n[layout]\ncontrol_radius = 2"),
            "components.control.radius",
        ),
        (
            format!("{PAPER}\n[elements.table]\nradius = 4"),
            "elements.table.radius",
        ),
        (
            format!(
                "{PAPER}\n[[option_groups]]\nid='density'\nname='Density'\n[option_groups.layout]\ntree_radius=0"
            ),
            "option_groups.density",
        ),
        (
            format!(
                "{PAPER}\n[[option_groups]]\nid='density'\nname='Density'\n[[option_groups.choices]]\nid='flat'\nname='Flat'\n[option_groups.choices.elements.mark]\nradius=0"
            ),
            "option_groups.density.choices.flat",
        ),
        (format!("{PAPER}\n[shape]\nradius = 11"), "shape.radius"),
        (
            format!("{PAPER}\n[components.scrollbar]\nradius = 13"),
            "components.scrollbar.radius",
        ),
    ] {
        let err = parse_manifest(&source).and_then(resolve_theme).unwrap_err();
        assert!(err.to_string().contains(path), "{err}");
    }
}

#[test]
fn workspace_defaults_do_not_change_document_borders_or_reading_size() {
    let baseline = parse_manifest(PAPER).and_then(resolve_theme).unwrap();
    let source = format!(
        "{PAPER}
[border]
style = 'bevel_sunken'
width = 2
[components.editor]
radius = 7
[components.sidebar]
border_width = 0
[typography.ui]
size = 16
[layout]
pane_divider_width = 1.5
"
    );
    let theme = parse_manifest(&source).and_then(resolve_theme).unwrap();
    assert_eq!(theme.layout.card_border_width, Some(2.0));
    assert_eq!(theme.layout.sidebar_border_width, Some(0.0));
    assert_eq!(theme.layout.surface_radius, Some(7));
    assert_eq!(theme.layout.pane_divider_width, Some(1.5));
    assert_eq!(
        theme.layout.surface_border_style,
        Some(crate::BorderStyle::BevelSunken)
    );
    let v = theme.variant(false).unwrap();
    assert_eq!(v.style, baseline.variant(false).unwrap().style);
    let declared = v.declared_styles.as_ref().unwrap();
    assert_eq!(declared.ui_size.unwrap().value, 16);
    assert_eq!(
        declared.sidebar_border_width.unwrap().source,
        Source::Component(Layer::Theme)
    );
    assert_eq!(
        declared.editor_border_width.unwrap().source,
        Source::Global(Layer::Theme)
    );
    assert_eq!(baseline.layout.sidebar_border_width, None);
}

#[test]
fn reject_mixed_border_fields_and_invalid_ui_sizes() {
    for (section, path) in [
        ("[border]\nwidth = nan", "border.width"),
        (
            "[components.editor]\nborder_width = 6.5",
            "components.editor.border_width",
        ),
        (
            "[components.sidebar]\nborder_width = -1",
            "components.sidebar.border_width",
        ),
        ("[typography.ui]\nsize = 11", "typography.ui.size"),
        ("[typography.ui]\nsize = 17", "typography.ui.size"),
        (
            "[layout]\ncard_border_width = 2",
            "layout.card_border_width",
        ),
        (
            "[layout]\nsidebar_border_width = 1",
            "layout.sidebar_border_width",
        ),
        (
            "[layout]\nsurface_border_style = 'solid'",
            "layout.surface_border_style",
        ),
    ] {
        let err = parse_manifest(&format!("{PAPER}\n{section}"))
            .and_then(resolve_theme)
            .unwrap_err();
        assert!(err.to_string().contains(path), "{err}");
    }
    let old = PAPER.replace("schema_version = 2", "schema_version = 1");
    for section in ["[border]\nwidth = 1", "[typography.ui]\nsize = 14"] {
        assert!(
            parse_manifest(&format!("{old}\n{section}"))
                .and_then(resolve_theme)
                .is_err()
        );
    }
    assert!(crate::parse_style_overlay("[typography.ui]\nsize = 14").is_err());
    assert!(
        parse_manifest(&format!("{PAPER}\n[components.mark]\nborder_width = 2"))
            .and_then(resolve_theme)
            .is_err()
    );
}

#[test]
fn studio_preserves_declarations_and_only_overrides_the_edited_leaf() {
    let source = format!(
        r#"{PAPER}
[shape]
radius = 6
[border]
style = "solid"
width = 1.5
[typography.ui]
size = 15
[components.file_tree]
radius = 2
[components.file_tree.selected]
radius = 0
[components.settings.sidebar]
bg = "$card"
text = "$text"
[components.inline_code]
radius = 2.25
"#
    );
    let mut draft = ThemeDraft::from_toml(&source, false).unwrap();
    let original = source.parse::<toml::Table>().unwrap();
    assert_eq!(draft.to_toml().parse::<toml::Table>().unwrap(), original);
    assert_eq!(draft.inline_code.radius, Some(2.25));
    assert_eq!(draft.table.radius, Some(6.));
    draft.name = "Daylight".into();
    draft.table.radius = Some(0.);
    draft.layout.sidebar_border_width = Some(0.);
    let saved = draft.to_toml();
    let edited = saved.parse::<toml::Table>().unwrap();
    assert!(!edited.contains_key("layout"));
    assert!(!edited.contains_key("elements"));
    assert_eq!(
        edited["components"]["file_tree"],
        original["components"]["file_tree"]
    );
    assert_eq!(
        edited["components"]["settings"],
        original["components"]["settings"]
    );
    let mut reopened = ThemeDraft::from_toml(&saved, false).unwrap();
    assert_eq!(reopened.to_toml(), saved);
    assert_eq!(reopened.table.radius, Some(0.));
    assert_eq!(reopened.layout.sidebar_border_width, Some(0.));
    reopened.table.radius = None;
    reopened.inline_code.radius = Some(3.25);
    let (theme, _) = reopened.resolve().unwrap();
    let v = theme.variant(false).unwrap();
    assert_eq!(v.style.table_radius, 6.);
    assert_eq!(v.style.inline_code_radius, 3.25);
    assert_eq!(theme.layout.tree_radius, Some(0));
    assert_eq!(theme.layout.card_border_width, Some(1.5));
    assert_eq!(theme.meta.name, "Daylight");
}

#[test]
fn studio_replaces_and_clears_combined_font_lists_without_touching_other_slots() {
    let source = format!(
        "{PAPER}\n[typography]\nbody_latin_font = 'Old'\nbody_font = 'Fallback'\nui_latin_font = 'Menu'"
    );
    let mut draft = ThemeDraft::from_toml(&source, false).unwrap();
    assert_eq!(draft.body_font, ["Old", "Fallback"]);
    assert_eq!(
        draft.to_toml().parse::<toml::Table>().unwrap(),
        source.parse::<toml::Table>().unwrap()
    );
    for fonts in [vec!["New".to_owned()], vec![]] {
        draft.body_font.clone_from(&fonts);
        let saved = draft.try_to_toml().unwrap();
        let typography = &saved.parse::<toml::Table>().unwrap()["typography"];
        assert_eq!(typography["ui_latin_font"].as_str(), Some("Menu"));
        assert!(
            !typography
                .as_table()
                .unwrap()
                .contains_key("body_latin_font")
        );
        assert_eq!(
            ThemeDraft::from_toml(&saved, false).unwrap().body_font,
            fonts
        );
    }
}

#[test]
fn studio_switches_variants_without_flattening_a_component_reference() {
    let (meta, palette) = PAPER.split_once("[palette]").unwrap();
    let source = format!(
        "{}\n[light.palette]{palette}\n[dark.palette]{palette}\n[components.settings.sidebar]\nbg = '$card'\n",
        meta.replace("light", "auto")
    );
    let mut draft = ThemeDraft::from_toml(&source, false).unwrap();
    draft.select_variant(true);
    draft.accent = "#ffaaaa".into();
    let saved = draft.to_toml();
    let parsed = saved.parse::<toml::Table>().unwrap();
    assert_eq!(
        parsed["light"]["palette"]["accent"].as_str(),
        Some("#23614F")
    );
    assert_eq!(
        parsed["dark"]["palette"]["accent"].as_str(),
        Some("#ffaaaa")
    );
    assert_eq!(
        parsed["components"]["settings"]["sidebar"]["bg"].as_str(),
        Some("$card")
    );
    assert!(ThemeDraft::from_toml(&saved, true).unwrap().is_adaptive());
}

#[test]
fn v2_schema_excludes_migrated_paths_and_lists_their_replacements() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/schemas/theme-v2.schema.json"
    ))
    .unwrap();
    let shared = &schema["$defs"]["shared"]["properties"];
    for &(field, path) in super::LAYOUT_PATHS {
        assert_eq!(shared["layout"]["properties"][field], false);
        let mut rule = &schema;
        for part in path.split('.') {
            rule = &rule["properties"][part];
        }
        assert!(rule.is_object(), "{path}");
    }
    for &name in super::components::ELEMENT_RADII {
        assert_eq!(
            shared["elements"]["properties"][name]["properties"]["radius"],
            false
        );
        assert_eq!(
            schema["properties"]["components"]["properties"][name]["properties"]["radius"]["type"],
            "number"
        );
    }
}
