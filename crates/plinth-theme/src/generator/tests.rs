use super::*;
use crate::{ThemeEntry, validate};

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
            latin: true,
        },
        FontCandidate {
            name: "Source Han Sans SC",
            localized_name: Some("思源黑体"),
            cjk: true,
            monospace: false,
            latin: true,
        },
        FontCandidate {
            name: "Maple Mono",
            localized_name: None,
            cjk: false,
            monospace: true,
            latin: true,
        },
        FontCandidate {
            name: "LXGW WenKai",
            localized_name: Some("霞鹜文楷"),
            cjk: true,
            monospace: false,
            latin: true,
        },
    ];
    for dark in [false, true] {
        for seed in 0..64 {
            let mut draft = ThemeDraft::from_theme(
                &Theme::builtin(&ThemeEntry {
                    id: if dark { "plinth-night" } else { "plinth-day" },
                    canonical_id: if dark { "plinth.night" } else { "plinth.day" },
                    name: if dark { "Plinth Night" } else { "Plinth Day" },
                    palette: if dark {
                        &crate::PLINTH_NIGHT
                    } else {
                        &crate::PLINTH_DAY
                    },
                }),
                dark,
            );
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
            latin: true,
        },
        FontCandidate {
            name: "Maple Mono",
            localized_name: None,
            cjk: false,
            monospace: true,
            latin: true,
        },
    ];
    let mut base = ThemeDraft::from_theme(&Theme::builtin(&crate::LIGHT_THEMES[0]), false);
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
    let mut draft = ThemeDraft::from_theme(&Theme::builtin(&crate::DARK_THEMES[3]), true);
    draft.apply_style_preset(crate::StylePresetId::Academic);
    let toml = draft.to_toml();
    let parsed = ThemeDraft::from_toml(&toml, true).expect("round-trip TOML parses");
    assert_eq!(parsed.id, draft.id);
    assert_eq!(parsed.card, draft.card);
    assert_eq!(parsed.headings[0].rule, Some(crate::HeadingRule::Double));
    let (_, diag) = parsed.resolve().expect("parsed draft resolves");
    assert!(diag.passed(), "{:?}", diag.errors);
}
