use super::*;
use crate::validate;

#[test]
fn all_color_surfaces_and_accents_pass_contrast_validation() {
    let installed = ["Inter", "PingFang SC", "JetBrains Mono", "Kaiti SC"];
    let fonts = font_pool(&installed);
    for dark in [false, true] {
        let surfaces = if dark {
            DARK_SURFACES.len()
        } else {
            LIGHT_SURFACES.len()
        };
        let accents = if dark {
            DARK_ACCENTS.len()
        } else {
            LIGHT_ACCENTS.len()
        };
        for s in 0..surfaces {
            for a in 0..accents {
                let recipe = ThemeRecipe {
                    dark,
                    surface: s,
                    accent: a,
                    fonts: fonts[0].clone(),
                    heading: (s + a) % HEADING_PRESETS.len(),
                    blocks: (s * 3 + a) % BLOCK_PRESETS.len(),
                    rhythm: (s + a * 2) % RHYTHM_PRESETS.len(),
                    seed: (s * 16 + a) as u64,
                };
                let theme = recipe.build_theme();
                let report = validate(&theme);
                assert!(
                    report.passed(),
                    "dark={dark} surface={s} accent={a}: {:?}",
                    report.errors
                );
            }
        }
    }
}

#[test]
fn randomize_respects_locks_and_avoids_identical_repeats() {
    let installed = [
        "Inter",
        "Georgia",
        "PingFang SC",
        "Songti SC",
        "Kaiti SC",
        "JetBrains Mono",
        "Menlo",
    ];
    let first = randomize(1, false, &ThemeLocks::default(), None, &installed);
    let locks = ThemeLocks {
        color: true,
        fonts: true,
        headings: false,
        blocks: false,
        rhythm: false,
    };
    let second = randomize(2, false, &locks, Some(&first), &installed);
    assert_eq!(
        (second.surface, second.accent),
        (first.surface, first.accent)
    );
    assert_eq!(second.fonts, first.fonts);
    assert_ne!(second.heading, first.heading);
    assert_ne!(second.blocks, first.blocks);
    assert_ne!(second.rhythm, first.rhythm);
}

#[test]
fn empty_installed_fonts_still_builds_valid_theme() {
    let recipe = randomize(42, true, &ThemeLocks::default(), None, &[]);
    let theme = recipe.build_theme();
    assert!(validate(&theme).passed());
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
        let recipe = randomize(seed, false, &ThemeLocks::default(), None, &installed);
        let theme = recipe.build_theme();
        assert!(validate(&theme).passed());
        let raw_toml = recipe.to_toml("custom.test", "Day \"Pine\" \\ \u{0008}\tTest");
        assert!(parse_manifest(&raw_toml).is_ok());
    }
}
