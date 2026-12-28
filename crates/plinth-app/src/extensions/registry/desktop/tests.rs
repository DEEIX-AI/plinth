use super::ExtensionRegistry;
use plinth_config::files::{extensions_dir, extensions_state_path};
use plinth_i18n::{Locale, LocaleChoice};
use std::{fs, path::Path};

const ID: &str = "plinth.locale-ja-jp";
const MANIFEST: &str = r#"{
    "id":"plinth.locale-ja-jp","name":"日本語","version":"1.0.0",
    "contributes":{"localizations":[{"locale":"ja-JP","name":"日本語","dir":"ui"}]}
}"#;

fn install_language(root: &Path) {
    plinth_plugin::install_language(root, ID, "ja-JP", MANIFEST, "common-save = 保存\n").unwrap();
}

#[test]
fn language_registration_requires_an_enabled_valid_package_in_its_own_folder() {
    let root = extensions_dir().unwrap();
    install_language(&root);
    let mut registry = ExtensionRegistry::default();
    registry.state.active_locale = Some(format!("{ID}:ja-JP"));
    registry.scan_dir(&root);
    assert!(registry.entries[0].is_valid());
    assert!(!registry.entries[0].enabled);
    assert!(registry.localizations.is_empty());

    for enabled in [true, false, true] {
        registry.state.set_enabled(ID, enabled);
        registry.scan_dir(&root);
        assert_eq!(registry.entries.len(), 1);
        assert_eq!(registry.entries[0].enabled, enabled);
        assert_eq!(registry.localizations.len(), usize::from(enabled));
        assert_eq!(registry.active_localization().is_some(), enabled);
    }

    let dir = root.join(ID);
    let other = root.join("other.pack");
    fs::rename(&dir, &other).unwrap();
    registry.state.set_enabled("other.pack", true);
    registry.scan_dir(&root);
    assert!(!registry.entries[0].is_valid());
    assert!(!registry.entries[0].enabled);
    assert!(registry.localizations.is_empty());

    fs::rename(&other, &dir).unwrap();
    let path = dir.join("plugin.json");
    let invalid = MANIFEST.replace("\"localizations\"", "\"commands\":[],\"localizations\"");
    fs::write(&path, invalid).unwrap();
    registry.scan_dir(&root);
    assert!(!registry.entries[0].is_valid());
    assert!(registry.localizations.is_empty());
    fs::write(path, MANIFEST).unwrap();
    registry.scan_dir(&root);
    assert!(registry.active_localization().is_some());

    plinth_plugin::remove(ID, &root).unwrap();
    registry.scan_dir(&root);
    assert!(registry.entries.is_empty());
    assert!(registry.localizations.is_empty());
    assert!(registry.active_localization().is_none());
}

#[test]
fn damaged_state_is_reported_and_cannot_be_overwritten_by_a_reload() {
    let root = extensions_dir().unwrap();
    install_language(&root);
    let path = extensions_state_path().unwrap();
    let mut registry = ExtensionRegistry::default();
    let locale = LocaleChoice::Fixed(Locale::EnUs);
    assert!(registry.update_state(&path, |s| s.set_enabled(ID, true)));
    registry.reload(locale).unwrap();
    assert_eq!(registry.localizations.len(), 1);
    let before = fs::read(&path).unwrap();

    fs::write(&path, b"{broken").unwrap();
    assert_eq!(
        registry.reload(locale).unwrap_err(),
        plinth_i18n::t!("plugin-state-read-failed")
    );
    assert!(registry.localizations.is_empty());
    assert!(!registry.entries[0].enabled);
    assert!(!registry.state.is_enabled(ID));
    assert!(!registry.update_state(&path, |s| s.set_enabled(ID, true)));
    assert_eq!(fs::read(&path).unwrap(), b"{broken");

    fs::write(&path, before).unwrap();
    registry.reload(locale).unwrap();
    assert!(registry.entries[0].enabled);
    assert_eq!(registry.localizations.len(), 1);
}
