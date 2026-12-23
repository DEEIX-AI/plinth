//! `sparkle` 模块的测试：`键=值` 文本的解析、环境变量优先，以及 `Info.plist` 中的更新键。

use super::*;

const TEXT: &str = r#"
# 注释
PLINTH_UPDATE_CHANNELS="global=https://dl.example.com/plinth/ cn=https://dl.example.cn/plinth"
PLINTH_UPDATE_PUBLIC_KEY="abc+/="
"#;

// `TEXT` 中的地址前缀以 `/` 结尾，解析后必须去掉；两个通道的顺序保持不变。
#[test]
fn channels_and_key_come_from_the_file_unless_the_environment_sets_them() {
    let config = UpdateConfig::parse(TEXT, |_| None);
    assert_eq!(
        config.channels,
        [
            (
                "global".to_owned(),
                "https://dl.example.com/plinth".to_owned()
            ),
            ("cn".to_owned(), "https://dl.example.cn/plinth".to_owned()),
        ]
    );
    assert_eq!(config.public_key, "abc+/=");
    assert!(config.enabled());

    let env =
        |key: &str| (key == "PLINTH_UPDATE_CHANNELS").then(|| "a=http://127.0.0.1:1".to_owned());
    // 环境变量只提供通道，公钥仍然取自文本。
    let config = UpdateConfig::parse(TEXT, env);
    assert_eq!(
        config.channels,
        [("a".to_owned(), "http://127.0.0.1:1".to_owned())]
    );
    assert_eq!(config.public_key, "abc+/=");
}

#[test]
fn info_plist_gets_update_keys_only_when_configured() {
    let empty = UpdateConfig::parse("PLINTH_UPDATE_CHANNELS=\"\"\n", |_| None);
    assert!(!empty.enabled());
    assert_eq!(empty.plist_entries("arm64"), "");
    // 只有通道、没有公钥也不启用：Sparkle 不安装无法校验的更新。
    let no_key = UpdateConfig::parse("PLINTH_UPDATE_CHANNELS=\"a=https://x\"\n", |_| None);
    assert_eq!(no_key.plist_entries("arm64"), "");

    let entries = UpdateConfig::parse(TEXT, |_| None).plist_entries("arm64");
    // 每个通道写一条 `PlinthUpdateFeeds`，地址带本机架构后缀。
    for want in [
        "<string>https://dl.example.com/plinth/appcast-macos-arm64.xml</string>",
        "<string>https://dl.example.cn/plinth/appcast-macos-arm64.xml</string>",
        "<key>SUPublicEDKey</key>\n\t<string>abc+/=</string>",
        "<key>SURequireSignedFeed</key>\n\t<true/>",
        "<key>SUVerifyUpdateBeforeExtraction</key>\n\t<true/>",
        "<key>SUAllowsAutomaticUpdates</key>\n\t<true/>",
        "<key>SUAutomaticallyUpdate</key>\n\t<true/>",
        "<key>SUEnableAutomaticChecks</key>\n\t<false/>",
    ] {
        assert!(entries.contains(want), "{want}\n{entries}");
    }
    assert!(!entries.contains("PlinthUpdateBetaFeeds"));
    // 地址里的 `&` 要转义，否则 Info.plist 不是合法的 XML。
    let amp = UpdateConfig::parse(
        "PLINTH_UPDATE_CHANNELS=\"a=https://x/?a=1&b=2\"\nPLINTH_UPDATE_PUBLIC_KEY=\"k\"\n",
        |_| None,
    );
    assert!(
        amp.plist_entries("arm64")
            .contains("a=1&amp;b=2/appcast-macos-arm64.xml")
    );
}

#[test]
fn info_plist_splits_stable_and_beta_feeds_keeping_primary_su_feed() {
    let stable_first = UpdateConfig::parse(
        "PLINTH_UPDATE_CHANNELS=\"stable=https://dl.example.com/latest beta=https://dl.example.com/beta\"\n\
         PLINTH_UPDATE_PUBLIC_KEY=\"k\"\n",
        |_| None,
    )
    .plist_entries("arm64");
    assert!(stable_first.contains("<key>SUFeedURL</key>\n\t<string>https://dl.example.com/latest/appcast-macos-arm64.xml</string>"));
    assert!(stable_first.contains(
        "<key>PlinthUpdateFeeds</key>\n\t<array>\n\t\t<string>https://dl.example.com/latest/appcast-macos-arm64.xml</string>\n\t</array>"
    ));
    assert!(stable_first.contains(
        "<key>PlinthUpdateBetaFeeds</key>\n\t<array>\n\t\t<string>https://dl.example.com/beta/appcast-macos-arm64.xml</string>\n\t</array>"
    ));

    let beta_first = UpdateConfig::parse(
        "PLINTH_UPDATE_CHANNELS=\"beta=https://dl.example.com/beta stable=https://dl.example.com/latest\"\n\
         PLINTH_UPDATE_PUBLIC_KEY=\"k\"\n",
        |_| None,
    )
    .plist_entries("x86_64");
    assert!(beta_first.contains("<key>SUFeedURL</key>\n\t<string>https://dl.example.com/beta/appcast-macos-x86_64.xml</string>"));
    assert!(beta_first.contains(
        "<key>PlinthUpdateFeeds</key>\n\t<array>\n\t\t<string>https://dl.example.com/latest/appcast-macos-x86_64.xml</string>\n\t</array>"
    ));
    assert!(beta_first.contains(
        "<key>PlinthUpdateBetaFeeds</key>\n\t<array>\n\t\t<string>https://dl.example.com/beta/appcast-macos-x86_64.xml</string>\n\t</array>"
    ));
}

#[test]
fn incomplete_cached_sparkle_directory_is_not_intact() {
    let dir = std::env::temp_dir().join(format!(
        "plinth-xtask-sparkle-incomplete-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Sparkle.framework")).unwrap();
    assert!(!unpacked_intact(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_stable_feed_names_do_not_change_beta_or_legacy_urls() {
    for arch in ["arm64", "x86_64"] {
        let config = UpdateConfig::parse(
            "PLINTH_UPDATE_CHANNELS=\"stable=https://x/unified-{feed} beta=https://x/beta\"\nPLINTH_UPDATE_PUBLIC_KEY=\"k\"\n",
            |_| None,
        );
        let plist = config.plist_entries(arch);
        assert_eq!(
            plist
                .matches(&format!("https://x/unified-appcast-macos-{arch}.xml"))
                .count(),
            2
        );
        assert!(plist.contains(&format!("https://x/beta/appcast-macos-{arch}.xml")));
        assert!(!plist.contains("{feed}"));
        let legacy = UpdateConfig::parse(
            "PLINTH_UPDATE_CHANNELS=\"stable=https://x\"\nPLINTH_UPDATE_PUBLIC_KEY=\"k\"\n",
            |_| None,
        )
        .plist_entries(arch);
        assert_eq!(
            legacy
                .matches(&format!("https://x/appcast-macos-{arch}.xml"))
                .count(),
            2
        );
        assert!(!legacy.contains("PlinthUpdateBetaFeeds"));
    }
}
