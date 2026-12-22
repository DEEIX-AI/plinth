//! `plinth-i18n` 的测试：语言包与目录的一致性、各语言的参数相同、消息的格式化，以及 `t!` 调用与
//! 语言包的对应。
//!
//! 语言包的检查直接调用 crate 内的私有函数，因此测试写在 crate 内部。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use fluent_syntax::ast;

use super::*;

/// 一个语言包中每条消息的 id 和它引用的参数名。
type Messages = BTreeMap<String, BTreeSet<String>>;

use super::variables::pattern_vars;

/// 收集 `pattern` 中引用的其他消息（`{ common-trash }` 这样的消息引用）的 id。
fn pattern_references(pattern: &ast::Pattern<&str>, ids: &mut BTreeSet<String>) {
    for element in &pattern.elements {
        if let ast::PatternElement::Placeable { expression } = element {
            expression_references(expression, ids);
        }
    }
}

/// 收集 `expression` 中引用的其他消息的 id，包括选择表达式各分支中的引用。
fn expression_references(expression: &ast::Expression<&str>, ids: &mut BTreeSet<String>) {
    let inline = |inline: &ast::InlineExpression<&str>, ids: &mut BTreeSet<String>| match inline {
        ast::InlineExpression::MessageReference { id, .. } => {
            ids.insert(id.name.to_owned());
        }
        ast::InlineExpression::Placeable { expression } => expression_references(expression, ids),
        _ => {}
    };
    match expression {
        ast::Expression::Select { selector, variants } => {
            inline(selector, ids);
            for variant in variants {
                pattern_references(&variant.value, ids);
            }
        }
        ast::Expression::Inline(expression) => inline(expression, ids),
    }
}

/// 源语言的语言包中被其他消息引用的消息。
fn referenced_messages() -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for (_, source) in catalog::sources(Locale::SOURCE) {
        let resource =
            fluent_syntax::parser::parse(source).unwrap_or_else(|(_, e)| panic!("{e:?}"));
        for entry in resource.body {
            if let ast::Entry::Message(message) = entry
                && let Some(value) = &message.value
            {
                pattern_references(value, &mut ids);
            }
        }
    }
    ids
}

/// 解析 `locale` 的语言包，返回每个文件中的消息。
fn messages(locale: Locale) -> BTreeMap<&'static str, Messages> {
    catalog::sources(locale)
        .map(|(file, source)| {
            let resource = fluent_syntax::parser::parse(source)
                .unwrap_or_else(|(_, errors)| panic!("{}/{file}.ftl：{errors:?}", locale.tag()));
            // 每条消息记录默认值中引用的参数名，选择表达式各分支中的引用也算在内。
            let mut messages = Messages::new();
            for entry in resource.body {
                if let ast::Entry::Message(message) = entry {
                    let mut vars = BTreeSet::new();
                    if let Some(value) = &message.value {
                        pattern_vars(value, &mut vars);
                    }
                    messages.insert(message.id.name.to_owned(), vars);
                }
            }
            (file, messages)
        })
        .collect()
}

/// 返回 `locales/` 目录。
fn locales_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("locales")
}

#[test]
fn each_locale_has_exactly_the_catalog_files() {
    let expected: BTreeSet<String> = catalog::FILES.iter().map(|f| format!("{f}.ftl")).collect();
    for locale in Locale::ALL {
        let found: BTreeSet<String> = std::fs::read_dir(locales_dir().join(locale.tag()))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(found, expected, "{}", locale.tag());
    }
    let dirs: BTreeSet<String> = std::fs::read_dir(locales_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let tags: BTreeSet<String> = Locale::ALL.iter().map(|l| l.tag().to_owned()).collect();
    assert_eq!(dirs, tags);
}

#[test]
fn missing_messages_fall_back_to_the_id() {
    let id = "test-missing-message";
    for locale in Locale::ALL {
        assert_eq!(lookup(locale, id, None), id);
        assert_eq!(lookup(locale, id, Some(&FluentArgs::new())), id);
    }
}

#[test]
fn locales_define_the_same_messages_with_the_same_arguments() {
    let source = messages(Locale::SOURCE);
    for locale in Locale::ALL {
        let other = messages(locale);
        for file in catalog::FILES {
            let (a, b) = (&source[file], &other[file]);
            let missing: Vec<_> = a.keys().filter(|id| !b.contains_key(*id)).collect();
            let extra: Vec<_> = b.keys().filter(|id| !a.contains_key(*id)).collect();
            assert!(
                missing.is_empty(),
                "{}/{file}.ftl 缺少：{missing:?}",
                locale.tag()
            );
            assert!(
                extra.is_empty(),
                "{}/{file}.ftl 多出：{extra:?}",
                locale.tag()
            );
            for (id, vars) in a {
                assert_eq!(vars, &b[id], "{}/{file}.ftl：{id} 的参数", locale.tag());
            }
        }
    }
}

// Direct formatting catches broken references that would otherwise fall back to English.
fn assert_formats(bundle: &Bundle, tag: &str, id: &str, vars: &BTreeSet<String>) {
    let pattern = bundle
        .get_message(id)
        .and_then(|m| m.value())
        .unwrap_or_else(|| panic!("{tag}：{id} 没有值"));
    for n in [0, 1, 2] {
        for platform in ["macos", "windows", "linux"] {
            let mut args = FluentArgs::new();
            for var in vars {
                args.set(var.as_str(), n);
            }
            args.set("platform", platform);
            let mut errors = Vec::new();
            let text = bundle.format_pattern(pattern, Some(&args), &mut errors);
            assert!(
                errors.is_empty(),
                "{tag}：{id} ({platform}, {n})：{errors:?}"
            );
            assert!(!text.trim().is_empty(), "{tag}：{id} 为空");
        }
    }
}

#[test]
fn downloaded_update_waits_for_restart_or_quit_on_both_installers() {
    for (locale, expected) in [
        (Locale::ZhCn, "0.1.0 已下载，重启或退出 Plinth 时安装"),
        (
            Locale::EnUs,
            "Downloaded 0.1.0. Restart or quit Plinth to install.",
        ),
    ] {
        for platform in ["linux", "windows"] {
            let mut args = FluentArgs::new();
            args.set("platform", platform);
            args.set("version", "0.1.0");
            assert_eq!(
                lookup(locale, "settings-updates-ready", Some(&args)),
                expected,
                "{platform} / {locale:?}"
            );
        }
    }
}

#[test]
fn every_message_formats_without_errors() {
    for locale in Locale::ALL {
        let bundle = bundle(locale);
        for messages in messages(locale).values() {
            for (id, vars) in messages {
                assert_formats(bundle, locale.tag(), id, vars);
            }
        }
    }
}

#[path = "../support/calls.rs"]
mod calls;

#[test]
fn source_calls_match_the_catalog() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let catalog: Messages = messages(Locale::SOURCE).into_values().flatten().collect();
    let (used, translatable) = calls::check(crates, &catalog);
    let dir = crates.join("plinth-app/language-packs");
    for entry in std::fs::read_dir(dir).unwrap() {
        let folder = entry.unwrap().path();
        let path = folder.join("ui/main.ftl");
        if !path.is_file() {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let tag = folder.file_name().unwrap().to_str().unwrap();
        let (bundle, coverage) =
            language_pack::checked_bundle(tag, &[("ui/main.ftl", &source)]).unwrap();
        assert!(coverage.unknown.is_empty(), "{tag}: {:?}", coverage.unknown);
        let resource = fluent_syntax::parser::parse(source.as_str()).unwrap();
        let mut referenced = BTreeSet::new();
        for entry in &resource.body {
            if let ast::Entry::Message(msg) = entry
                && let Some(value) = &msg.value
            {
                pattern_references(value, &mut referenced);
            }
        }
        for entry in resource.body {
            if let ast::Entry::Message(msg) = entry {
                let id = msg.id.name;
                if language_pack::RETIRED_MESSAGES.contains(&id) {
                    assert!(!catalog.contains_key(id));
                    continue;
                }
                assert_formats(&bundle, tag, id, &catalog[id]);
                assert!(
                    translatable.contains(id) || referenced.contains(id),
                    "{}: unused external message {id}",
                    path.display()
                );
            }
        }
    }
    // 只在其他消息中引用的（如各系统叫法不同的 `common-trash`）也算用到。
    let referenced = referenced_messages();
    let unused: Vec<_> = catalog
        .keys()
        .filter(|id| !used.contains(id.as_str()) && !referenced.contains(*id))
        .collect();
    assert!(unused.is_empty(), "语言包中有未使用的消息：{unused:?}");
}

#[test]
fn retired_pack_messages_do_not_count_as_translations_or_mask_typos() {
    let retired = "cmd-clean-unused-images = Nettoyer";
    assert!(check_language_pack("fr", &[("ui.ftl", retired)]).is_err());
    let source = format!("{retired}\ncommon-save = Enregistrer\ncmd-typo = Test");
    let coverage = check_language_pack("fr", &[("ui.ftl", &source)]).unwrap();
    assert_eq!(coverage.translated, 1);
    assert_eq!(coverage.unknown, ["cmd-typo"]);
}

#[test]
fn tags_match_the_nearest_supported_locale() {
    assert_eq!(Locale::matching("zh-Hans-CN"), Some(Locale::ZhCn));
    assert_eq!(Locale::matching("zh_TW"), Some(Locale::ZhCn));
    assert_eq!(Locale::matching("en-GB"), Some(Locale::EnUs));
    assert_eq!(Locale::matching("en_US@rg=cnzzzz"), Some(Locale::EnUs));
    assert_eq!(Locale::matching("fr-FR"), None);
    assert_eq!(Locale::matching(""), None);
}

#[test]
fn external_locale_overlay_overrides_falls_back_and_restores_fast_path() {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            clear_external_locale();
        }
    }

    let _lock = LOCK.lock().unwrap();
    let _guard = Guard;

    clear_external_locale();
    let rev0 = locale_rev();
    assert_eq!(external_locale(), None);
    let slot = Slot::new();
    assert_eq!(slot.get("common-cancel"), "取消");

    let sources = [(
        "ui.ftl",
        "common-cancel = Annuler\nsettings-theme-removed = Thème { $id } supprimé\n",
    )];
    set_external_locale("fr", &sources).unwrap();
    let rev1 = locale_rev();
    assert!(rev1 > rev0);
    assert_eq!(external_locale().as_deref(), Some("fr"));
    assert_eq!(slot.get("common-cancel"), "Annuler");

    let mut args = FluentArgs::new();
    args.set("id", "plinth.ash");
    assert_eq!(
        format("settings-theme-removed", &args),
        "Thème plinth.ash supprimé"
    );

    // 外部语言包缺少的键优先使用英语。
    assert_eq!(slot.get("common-save"), "Save");
    assert_eq!(trusted!("common-cancel"), "Cancel");
    assert_eq!(
        trusted!("settings-theme-removed", id = "plinth.ash"),
        lookup(Locale::EnUs, "settings-theme-removed", Some(&args))
    );
    let invalid = [("wrong.ftl", "common-save = Save { $unexpected }")];
    assert!(set_external_locale("fr", &invalid).is_err());
    assert_eq!(locale_rev(), rev1);

    // 非法 FTL 不得覆盖当前正在使用的语言包。
    assert!(set_external_locale("fr", &[("bad.ftl", "broken = {")]).is_err());
    assert_eq!(slot.get("common-cancel"), "Annuler");

    clear_external_locale();
    let rev2 = locale_rev();
    assert!(rev2 > rev1);
    assert_eq!(external_locale(), None);
    assert_eq!(slot.get("common-cancel"), "取消");
}
