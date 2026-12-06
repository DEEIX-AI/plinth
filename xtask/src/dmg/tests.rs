//! `dmg` 的测试：`Info.plist` 中的「在 Plinth 中打开」服务和 `plinth` 协议的声明，以及各语言的服务名。

use super::*;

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

/// `Info.plist` 声明 `plinth` 协议，`plinth://` 链接交给 Plinth 打开。
#[test]
fn info_plist_declares_the_plinth_url_scheme() {
    let plist = info_plist("1.2.3", &sparkle::UpdateConfig::default(), "arm64");
    let start = plist
        .find("<key>CFBundleURLTypes</key>")
        .expect("声明了协议");
    let types = &plist[start..];
    let types = &types[..types.find("</array>\n\t<key>").unwrap()];
    assert!(types.contains("<string>plinth</string>"), "{types}");
    assert!(
        types.contains(&format!("<string>{BUNDLE_ID}</string>")),
        "{types}"
    );
}

#[test]
fn info_plist_declares_markdown_document_type() {
    let plist = info_plist("1.2.3", &sparkle::UpdateConfig::default(), "arm64");
    let doc_start = plist
        .find("<key>CFBundleDocumentTypes</key>")
        .expect("声明了文档类型");
    let doc_types = &plist[doc_start..];
    let doc_types = &doc_types[..doc_types.find("</array>\n\t<key>").unwrap()];
    assert!(
        doc_types.contains("<string>net.daringfireball.markdown</string>"),
        "{doc_types}"
    );
    assert!(
        doc_types.contains("<string>Markdown Document</string>"),
        "{doc_types}"
    );

    let uti_start = plist
        .find("<key>UTImportedTypeDeclarations</key>")
        .expect("声明了导入 UTI");
    let uti = &plist[uti_start..];
    let uti = &uti[..uti.find("</array>\n\t<key>").unwrap()];
    for want in [
        "<string>net.daringfireball.markdown</string>",
        "<string>md</string>",
        "<string>markdown</string>",
    ] {
        assert!(uti.contains(want), "{want}\n{uti}");
    }
}

#[test]
fn services_menu_titles_are_written_for_each_language() {
    let dir = std::env::temp_dir().join(format!("plinth-services-menu-{}", std::process::id()));
    write_services_menu(&dir).unwrap();
    let read = |language: &str| {
        std::fs::read_to_string(dir.join(format!("{language}.lproj/ServicesMenu.strings"))).unwrap()
    };
    assert_eq!(read("en"), "\"Open in Plinth\" = \"Open in Plinth\";\n");
    assert_eq!(
        read("zh-Hans"),
        "\"Open in Plinth\" = \"在 Plinth 中打开\";\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn info_plist_declares_icloud_ubiquitous_container() {
    let plist = info_plist("1.2.3", &sparkle::UpdateConfig::default(), "arm64");
    for want in [
        "<key>NSUbiquitousContainers</key>",
        "<key>iCloud.io.github.loosand.plinth</key>",
        "<key>NSUbiquitousContainerIsDocumentScopePublic</key>",
        "<string>Any</string>",
    ] {
        assert!(plist.contains(want), "{want}\n{plist}");
    }
}
