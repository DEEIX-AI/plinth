use std::fs;
use std::path::PathBuf;

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plinth-ext-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn sha256_matches_fips_vector() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn package_safety_and_localization_loading() {
    let root = scratch("validate");
    let ext = root.join("user.pack");
    fs::create_dir_all(ext.join("ui")).unwrap();
    fs::write(ext.join("ui/main.ftl"), "menu-file = Fichier\n").unwrap();

    let mut diag = Diagnostics::default();
    assert!(check_package_tree(&ext, &mut diag));
    assert!(diag.passed());

    assert!(resolve_safe_file(&ext, "ui/main.ftl").is_ok());
    assert!(resolve_safe_file(&ext, "../escape").is_err());
    assert!(relative_path("a\\b").is_err());
    assert!(relative_path("/abs").is_err());

    let loc = load_localization(&ext, "fr-FR", "Français", "ui").unwrap();
    assert_eq!(loc.locale, "fr-FR");
    assert_eq!(loc.name, "Français");
    assert_eq!(loc.sources.len(), 1);
    assert!(load_localization(&ext, "fr-FR", "Français", "../escape").is_err());

    #[cfg(unix)]
    {
        let link_ext = root.join("user.sym");
        fs::create_dir_all(&link_ext).unwrap();
        std::os::unix::fs::symlink(ext.join("ui"), link_ext.join("ui")).unwrap();
        let mut sym_diag = Diagnostics::default();
        assert!(!check_package_tree(&link_ext, &mut sym_diag));
        assert!(!sym_diag.passed());
        assert!(load_localization(&link_ext, "fr-FR", "Français", "ui").is_err());
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn install_enables_only_unrecorded_extensions() {
    let mut state = ExtensionsState::default();
    assert!(!state.is_enabled("manually.copied"));
    assert!(state.enable_on_install("paper.icons"));
    assert!(state.is_enabled("paper.icons"));
    assert!(!state.enable_on_install("paper.icons"));
    state.set_enabled("paper.icons", false);
    let mut restored = ExtensionsState::parse(&state.to_json_pretty().unwrap());
    assert!(!restored.enable_on_install("paper.icons"));
    assert_eq!(restored, state);
    assert!(!restored.is_enabled("paper.icons"));
    assert!(!restored.is_enabled("manually.copied"));
}

#[test]
fn state_round_trip_and_legacy_unknown_fields() {
    let mut state = ExtensionsState::default();
    assert!(!state.is_enabled("user.pack"));
    state.set_enabled("user.pack", false);
    state.active_locale = Some("plinth.locale-ja-jp:ja-JP".into());
    let json = state.to_json_pretty().unwrap();
    let parsed = ExtensionsState::parse(&json);
    assert_eq!(parsed, state);
    assert!(!parsed.is_enabled("user.pack"));

    let legacy = r#"{
        "schema_version": 1,
        "enabled": { "plinth.locale-ja-jp": true },
        "grants": { "old.tool": { "permissions_hash": "abc" } },
        "config": { "old.tool": { "flag": true } },
        "active_locale": "plinth.locale-ja-jp:ja-JP",
        "active_keymap": "old.km:vim"
    }"#;
    let parsed_legacy = ExtensionsState::parse(legacy);
    assert!(parsed_legacy.is_enabled("plinth.locale-ja-jp"));
    assert!(!parsed_legacy.is_enabled("old.tool"));
    assert_eq!(
        parsed_legacy.active_locale.as_deref(),
        Some("plinth.locale-ja-jp:ja-JP")
    );
}
