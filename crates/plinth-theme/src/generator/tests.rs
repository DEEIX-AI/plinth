use super::*;
use crate::validate;

#[test]
fn unsafe_installed_font_names_are_sanitized_before_toml_build() {
    let installed = [
        "Inter\u{001b}\";",
        "PingFang SC<script>",
        "JetBrains Mono\n",
        "Kaiti SC\u{202e}",
    ];
    for seed in 0..16 {
        let recipe = randomize(seed, false, &ThemeLocks::default(), None, &installed);
        let theme = recipe.build_theme();
        assert!(validate(&theme).passed());
        let raw_toml = recipe.to_toml("custom.test", "Day \"Pine\" \\ \u{0008}\tTest");
        assert!(parse_manifest(&raw_toml).is_ok());
    }
}

#[test]
fn all_64_light_and_dark_seeds_pass_strict_wcag_validation() {
    let candidates = [
        FontCandidate {
            name: "Inter",
            localized_name: None,
            cjk: false,
            monospace: false,
            code_rank: None,
            latin: true,
        },
        FontCandidate {
            name: "Source Han Sans SC",
            localized_name: Some("思源黑体"),
            cjk: true,
            monospace: false,
            code_rank: None,
            latin: true,
        },
        FontCandidate {
            name: "Maple Mono",
            localized_name: None,
            cjk: false,
            monospace: true,
            code_rank: Some(0),
            latin: true,
        },
        FontCandidate {
            name: "LXGW WenKai",
            localized_name: Some("霞鹜文楷"),
            cjk: true,
            monospace: false,
            code_rank: None,
            latin: true,
        },
    ];
    for dark in [false, true] {
        for seed in 0..64 {
            let mut draft = ThemeDraft::from_theme(&Theme::default(), dark);
            draft.randomize_layers(seed * 97 + 13, &ThemeLocks::default(), &candidates);
            let (theme, diag) = draft.resolve().expect("draft resolves cleanly");
            assert!(
                diag.passed(),
                "dark={dark} seed={seed} failed WCAG: {:?}",
                diag.errors
            );
            assert!(!theme.fonts.mono.is_empty());
        }
    }
}

#[test]
fn locking_individual_dimensions_preserves_locked_layers_across_rerolls() {
    let candidates = [
        FontCandidate {
            name: "Inter",
            localized_name: None,
            cjk: false,
            monospace: false,
            code_rank: None,
            latin: true,
        },
        FontCandidate {
            name: "Maple Mono",
            localized_name: None,
            cjk: false,
            monospace: true,
            code_rank: Some(0),
            latin: true,
        },
    ];
    let mut base = ThemeDraft::from_theme(&Theme::default(), false);
    base.randomize_layers(101, &ThemeLocks::default(), &candidates);

    for dim in ThemeDimension::ALL {
        let mut locks = ThemeLocks::default();
        locks.toggle(dim);
        let mut next = base.clone();
        next.randomize_layers(999, &locks, &candidates);
        match dim {
            ThemeDimension::Surface => {
                assert_eq!(next.card, base.card);
                assert_eq!(next.frame, base.frame);
                assert_eq!(next.text, base.text);
            }
            ThemeDimension::Accent => {
                assert_eq!(next.accent_fill, base.accent_fill);
            }
            ThemeDimension::Syntax => {
                assert_eq!(next.syntax, base.syntax);
                assert_eq!(next.alerts, base.alerts);
            }
            ThemeDimension::Fonts => {
                assert_eq!(next.body_font, base.body_font);
                assert_eq!(next.mono_font, base.mono_font);
            }
            ThemeDimension::Headings => {
                assert_eq!(next.headings, base.headings);
            }
            ThemeDimension::Blocks => {
                assert_eq!(next.blockquote, base.blockquote);
                assert_eq!(next.code_block, base.code_block);
                assert_eq!(next.list, base.list);
            }
            ThemeDimension::Rhythm => {
                assert_eq!(next.line_height, base.line_height);
                assert_eq!(next.content_width, base.content_width);
            }
            ThemeDimension::Chrome => {
                assert_eq!(next.chrome, base.chrome);
                assert_eq!(next.tinted_tab, base.tinted_tab);
            }
        }
    }
}

#[test]
fn draft_round_trips_through_toml_and_style_presets() {
    let newsprint = crate::builtin_themes()
        .iter()
        .find(|theme| theme.meta.id == "plinth.newsprint")
        .unwrap();
    let mut draft = ThemeDraft::from_theme(newsprint, true);
    draft.apply_style_preset(crate::StylePresetId::Academic);
    let toml = draft.to_toml();
    let parsed = ThemeDraft::from_toml(&toml, true).expect("round-trip TOML parses");
    assert_eq!(parsed.id, draft.id);
    assert_eq!(parsed.card, draft.card);
    assert_eq!(parsed.headings[0].rule, Some(crate::HeadingRule::Double));
    let (_, diag) = parsed.resolve().expect("parsed draft resolves");
    assert!(diag.passed(), "{:?}", diag.errors);
}

#[test]
fn paired_recipes_roundtrip_preserve_modes_geometry_and_local_edits() {
    let fonts = ["Inter", "PingFang SC", "Georgia", "Songti SC", "Menlo"];
    for seed in 0..48 {
        let recipe = |dark| randomize(seed, dark, &ThemeLocks::default(), None, &fonts);
        let light = recipe(false);
        let dark = recipe(true);
        let source = light.draft.to_toml();
        assert_eq!(source, dark.draft.to_toml(), "seed {seed}");
        let mut draft = ThemeDraft::from_toml(&source, true).unwrap();
        assert_eq!(source, draft.to_toml(), "roundtrip seed {seed}");
        let theme = draft.resolve().unwrap().0;
        assert_eq!(theme, light.build_theme());
        assert_eq!(theme.meta.scheme, crate::Scheme::Auto);
        let day = theme.variant(false).unwrap();
        let night = theme.variant(true).unwrap();
        assert_eq!(day.style, night.style);
        assert_ne!(day.palette.editor_bg, night.palette.editor_bg);
        assert_eq!(day.backdrop.is_some(), night.backdrop.is_some());
        assert!(
            day.backdrop.is_none()
                || (theme.layout.surface_inset.unwrap() > 0
                    && theme.layout.sidebar_inset.is_none()
                    && draft.headings[0].rule == Some(crate::HeadingRule::None))
        );
        let old_day = light.draft.accent.clone();
        draft
            .chrome
            .insert("primary_hover".into(), "#356098".into());
        draft.accent = "#B3DEFF".into();
        draft.content_width = Some(740);
        draft.select_variant(false);
        assert_eq!(draft.accent, old_day);
        assert!(!draft.chrome.contains_key("primary_hover"));
        assert_eq!(draft.content_width, Some(740));
        let changed = ThemeDraft::from_toml(&draft.to_toml(), true).unwrap();
        assert_eq!(changed.accent, "#B3DEFF");
        assert_eq!(changed.chrome["primary_hover"], "#356098");
        assert_eq!(changed.content_width, Some(740));
    }
}

#[test]
fn generated_pairs_stay_readable_with_independent_locks_and_across_rerolls() {
    let mut previous = None;
    let mut washes = 0;
    for seed in 0..512 {
        let fresh = randomize(seed, false, &ThemeLocks::default(), None, &[]);
        let mut locks = ThemeLocks::default();
        locks.toggle(ThemeDimension::ALL[seed as usize % 8]);
        let locked = randomize(seed, seed % 2 == 1, &locks, previous.as_ref(), &[]);
        for recipe in [&fresh, &locked] {
            let theme = recipe.build_theme();
            let report = validate(&theme);
            assert!(
                report.passed(),
                "seed {seed} locks {locks:?} {:?}",
                report.errors
            );
            for dark in [false, true] {
                let variant = theme.variant(dark).unwrap();
                let p = variant.palette;
                assert!(p.text.contrast(p.editor_bg) >= 7.0);
                assert_eq!(p.interaction, crate::InteractionOverrides::default());
                if let Some(bg) = variant.backdrop {
                    assert!(bg.stops.iter().all(|stop| p.text.contrast(*stop) >= 7.0));
                }
            }
        }
        washes += usize::from(fresh.draft.backdrop.is_some());
        previous = Some(locked);
    }
    assert!((55..115).contains(&washes), "gradient count {washes}");
}

#[test]
fn font_selection_respects_reading_styles_and_keeps_decorative_faces_out() {
    let fonts = [
        "Georgia",
        "Songti SC",
        "Inter",
        "PingFang SC",
        "JetBrains Mono",
        "Party Display",
    ];
    for (seed, latin, cjk, title) in [
        (4, "Georgia", "Songti SC", "Songti SC"),
        (1, "Inter", "PingFang SC", "PingFang SC"),
        (0, "Inter", "PingFang SC", "Songti SC"),
    ] {
        let d = randomize(seed, false, &ThemeLocks::default(), None, &fonts).draft;
        assert_eq!(d.body_font, [latin]);
        assert_eq!(d.body_cjk_font, [cjk]);
        assert_eq!(d.heading_cjk_font, [title]);
        assert_eq!(d.mono_font, ["JetBrains Mono"]);
    }
    let d = randomize(1, false, &ThemeLocks::default(), None, &["Party Display"]).draft;
    assert!(d.body_font.is_empty());
}

#[test]
fn single_reroll_preserves_other_dimensions_and_all_locked_is_a_noop() {
    let mut draft = randomize(3, false, &ThemeLocks::default(), None, &[]).draft;
    let original = draft.clone();
    let mut locks = ThemeLocks::default();
    for dim in ThemeDimension::ALL {
        locks.toggle(dim);
    }
    draft.randomize_layers(9, &locks, &[]);
    assert_eq!(draft, original);
    draft.reroll_layer(ThemeDimension::Accent, 0, &[]);
    let before = original.resolve().unwrap().0;
    let after = draft.resolve().unwrap().0;
    for dark in [false, true] {
        let old = before.variant(dark).unwrap();
        let new = after.variant(dark).unwrap();
        assert_eq!(old.style, new.style);
        assert_eq!(old.backdrop, new.backdrop);
        assert_eq!(old.palette.editor_bg, new.palette.editor_bg);
        assert_ne!(old.palette.accent, new.palette.accent);
    }
}

#[test]
fn departure_is_available_for_code_but_never_suggested_for_prose() {
    let fonts = ["Inter", "PingFang SC", "Departure Mono"];
    let recipe = randomize(1, false, &ThemeLocks::default(), None, &fonts);
    assert_eq!(recipe.draft.mono_font, ["Departure Mono"]);
    assert_eq!(recipe.draft.body_font, ["Inter"]);
}
