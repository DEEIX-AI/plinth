//! `dmg` 的测试：`Info.plist` 中的「在 Plinth 中打开」服务和 `plinth` 协议的声明，以及各语言的服务名。

use super::*;

#[test]
fn open_with_only_offers_markdown_text_and_folders_as_alternates() {
    let plist = info_plist("1.2.3", &sparkle::UpdateConfig::default(), "arm64");
    let document = roxmltree::Document::parse_with_options(
        &plist,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .unwrap();
    let types = document
        .descendants()
        .find(|n| n.has_tag_name("key") && n.text() == Some("CFBundleDocumentTypes"))
        .unwrap()
        .next_sibling_element()
        .unwrap();
    let mut declared = Vec::new();
    for entry in types.children().filter(|n| n.has_tag_name("dict")) {
        let value = |key| {
            entry
                .children()
                .find(|n| n.has_tag_name("key") && n.text() == Some(key))
                .unwrap()
                .next_sibling_element()
                .unwrap()
        };
        assert_eq!(value("LSHandlerRank").text(), Some("Alternate"));
        declared.extend(
            value("LSItemContentTypes")
                .children()
                .filter(|n| n.has_tag_name("string"))
                .map(|n| n.text().unwrap()),
        );
    }
    assert_eq!(
        declared,
        [
            "net.daringfireball.markdown",
            "public.text",
            "public.folder"
        ]
    );
}

#[test]
fn info_plist_declares_the_open_service_for_text_files_and_folders() {
    let plist = info_plist("1.2.3", &sparkle::UpdateConfig::default(), "arm64");
    let start = plist.find("<key>NSServices</key>").expect("声明了服务");
    let service = &plist[start..];
    let service = &service[..service.find("</array>\n\t<key>").unwrap()];
    for want in [
        "<string>Open in Plinth</string>",
        "<key>NSMessage</key>\n\t\t\t<string>openInPlinth</string>",
        // 声明了 `NSRequiredContext` 的服务安装后即启用。
        "<key>NSRequiredContext</key>\n\t\t\t<dict/>",
        "<string>public.text</string>",
        "<string>public.folder</string>",
    ] {
        assert!(service.contains(want), "{want}\n{service}");
    }
    // 只针对文本文件和文件夹，不出现在图片、压缩包等其他文件上。
    assert!(!service.contains("public.data") && !service.contains("public.item"));

    // 整个文件是合法的属性列表。
    if cfg!(target_os = "macos") {
        let file = std::env::temp_dir().join(format!("plinth-info-{}.plist", std::process::id()));
        std::fs::write(&file, &plist).unwrap();
        let lint = Command::new("plutil")
            .arg("-lint")
            .arg(&file)
            .output()
            .unwrap();
        let _ = std::fs::remove_file(&file);
        assert!(
            lint.status.success(),
            "{}",
            String::from_utf8_lossy(&lint.stdout)
        );
    }
}

#[test]
fn info_plist_lists_supported_localizations() {
    let plist = info_plist("1.2.3", &sparkle::UpdateConfig::default(), "arm64");
    let document = roxmltree::Document::parse_with_options(
        &plist,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .unwrap();
    let array = document
        .descendants()
        .find(|n| n.has_tag_name("key") && n.text() == Some("CFBundleLocalizations"))
        .expect("CFBundleLocalizations key")
        .next_sibling_element()
        .unwrap();
    let tags: Vec<&str> = array
        .children()
        .filter(|n| n.has_tag_name("string"))
        .filter_map(|n| n.text())
        .collect();
    for expected in [
        "en", "zh-Hans", "zh-Hant", "de", "es", "fr", "hi", "it", "ja", "ko", "nl", "pl", "pt-BR",
        "sv",
    ] {
        assert!(tags.contains(&expected), "missing {expected} in {tags:?}");
    }
}
