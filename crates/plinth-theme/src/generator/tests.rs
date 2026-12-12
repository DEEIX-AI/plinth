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
