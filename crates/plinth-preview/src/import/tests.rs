use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::zip;

use super::{ImportOptions, ImportSource, import_path};

static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(name: &str) -> PathBuf {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "plinth-import-test-{}-{}-{seq}",
        name,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn notion_zip_strips_ids_decodes_cjk_links_merges_csv_and_normalizes_blocks() {
    let dir = temp_dir("notion");
    let png_bytes = b"\x89PNG\r\n\x1a\nfake-png";
    let main_md = "# Home\n\n\
        <aside>Important tip</aside>\n\n\
        <details><summary>Toggle</summary>Inside details</details>\n\n\
        See [Child Note](Projects%200123456789abcdef0123456789abcdef/%E4%B8%AD%E6%96%87%E7%AC%94%E8%AE%B0%20fedcba9876543210fedcba9876543210.md#part-1) \
        and ![Cover](%E5%B0%81%E9%9D%A2%E5%9B%BE.png).\n";
    let child_md = "# 中文笔记\n\nBack to [Home](../Home%20aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.md).\n";
    let db_csv = "Name,Status,Owner\n\"中文笔记\",In Progress,\"Alice, B.\"\n";

    let inner_zip = zip::build(
        &[
            (
                "Home aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.md",
                main_md.as_bytes(),
            ),
            ("封面图.png", png_bytes),
            (
                "Projects 0123456789abcdef0123456789abcdef.csv",
                db_csv.as_bytes(),
            ),
            (
                "Projects 0123456789abcdef0123456789abcdef/中文笔记 fedcba9876543210fedcba9876543210.md",
                child_md.as_bytes(),
            ),
        ],
        true,
    );
    // Simulate Notion wrapping Export-*.zip inside outer zip + malicious traversal entry
    let outer_zip = zip::build(&[("Export-block-123.zip", &inner_zip)], false);
    let zip_path = dir.join("notion-export.zip");
    std::fs::write(&zip_path, &outer_zip).unwrap();

    let dest = dir.join("out");
    let report = import_path(&zip_path, &dest, &ImportOptions::default(), None)
        .expect("notion import succeeds");

    assert_eq!(report.source_kind, ImportSource::Notion);
    assert_eq!(report.documents_imported, 2);
    assert_eq!(report.assets_copied, 1);
    assert_eq!(report.front_matter_injected, 1);
    assert!(report.links_rewritten >= 3);

    let home = std::fs::read_to_string(dest.join("Home.md")).unwrap();
    assert!(home.contains("> [!NOTE]\n> Important tip"));
    assert!(home.contains("<details>\n<summary>Toggle</summary>\nInside details</details>"));
    assert!(home.contains("(Projects/中文笔记.md#part-1)"), "{home}");
    assert!(home.contains("(assets/封面图.png)"), "{home}");

    let child = std::fs::read_to_string(dest.join("Projects/中文笔记.md")).unwrap();
    assert!(child.starts_with("---\n"));
    assert!(child.contains("status: In Progress"), "{child}");
    assert!(child.contains("owner: Alice, B."), "{child}");
    assert!(child.contains("[Home](../Home.md)"), "{child}");

    assert!(dest.join("assets/封面图.png").is_file());
    assert!(dest.join("import-report.md").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

fn minimal_docx(doc_xml: &str, media: &[(&str, &[u8])]) -> Vec<u8> {
    let mut rels = String::from(
        "<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for (idx, (name, _)) in media.iter().enumerate() {
        rels.push_str(&format!(
            "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/{name}\"/>",
            idx + 1
        ));
    }
    rels.push_str("</Relationships>");
    let root_rels = "<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";

    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("_rels/.rels".into(), root_rels.as_bytes().to_vec()),
        ("word/document.xml".into(), doc_xml.as_bytes().to_vec()),
        ("word/_rels/document.xml.rels".into(), rels.into_bytes()),
    ];
    for (name, bytes) in media {
        files.push((format!("word/media/{name}"), bytes.to_vec()));
    }
    let borrowed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    zip::build(&borrowed, true)
}

#[test]
fn feishu_mixed_pack_extracts_docx_images_cleans_tags_and_warns_raw_tables() {
    let dir = temp_dir("feishu");
    let doc_xml = r#"<?xml version="1.0"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">
  <w:body>
    <w:p><w:r><w:t>Hello from Feishu docx</w:t></w:r></w:p>
    <w:p><w:r><w:drawing><wp:inline><wp:docPr id="1" name="Diagram"/><a:graphic><a:graphicData><pic:pic><pic:blipFill><a:blip r:embed="rId1"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>
    <w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
  </w:body>
</w:document>"#;
    let png = b"\x89PNG\r\n\x1a\nfeishu-pic";
    let docx_bytes = minimal_docx(doc_xml, &[("pic.png", png)]);
    let md_bytes = b"<callout type=\"info\">Heads up</callout>\n\n<span style=\"color:red\">Text</span>\n\n<table><tr><td>Cell</td></tr></table>\n\n![Shot](images/shot.png)\n";

    let archive = zip::build(
        &[
            ("Spec.docx", &docx_bytes),
            ("Notes.md", md_bytes),
            ("images/shot.png", png),
        ],
        true,
    );
    let zip_path = dir.join("feishu-export.zip");
    std::fs::write(&zip_path, &archive).unwrap();

    let dest = dir.join("imported");
    let report = import_path(&zip_path, &dest, &ImportOptions::default(), None).unwrap();

    assert_eq!(report.source_kind, ImportSource::Feishu);
    assert_eq!(report.documents_imported, 2);
    assert_eq!(report.assets_copied, 2);
    assert!(!report.warnings.is_empty());

    let spec_md = std::fs::read_to_string(dest.join("Spec.md")).unwrap();
    assert!(spec_md.contains("Hello from Feishu docx"), "{spec_md}");
    assert!(spec_md.contains("| A | B |"), "{spec_md}");
    assert!(spec_md.contains("assets/Spec-pic.png"), "{spec_md}");

    let notes_md = std::fs::read_to_string(dest.join("Notes.md")).unwrap();
    assert!(notes_md.contains("> [!NOTE]\n> Heads up"), "{notes_md}");
    assert!(notes_md.contains("Text"), "{notes_md}");
    assert!(!notes_md.contains("<span"), "{notes_md}");
    assert!(notes_md.contains("(assets/shot.png)"), "{notes_md}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn generic_import_handles_html_remote_images_zip_slip_and_non_destructive_dir() {
    let dir = temp_dir("generic");
    let src_dir = dir.join("source");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::write(
        src_dir.join("post.md"),
        "# Post\n\n![ok](https://example.com/a.png)\n\n![fail](https://example.com/missing.jpg)\n\n```md\n![skip](https://example.com/code.png)\n```\n",
    )
    .unwrap();

    let dest = dir.join("target");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("existing.md"), "Do not touch").unwrap();

    let fetcher = |url: &str| -> Result<Vec<u8>, String> {
        if url.ends_with("a.png") {
            Ok(b"\x89PNG\r\n\x1a\nok".to_vec())
        } else {
            Err("404 Not Found".to_owned())
        }
    };

    let report = import_path(
        &src_dir,
        &dest,
        &ImportOptions {
            source: ImportSource::Markdown,
            assets_dir: "media".to_owned(),
            localize_images: true,
            normalize_wikilinks: false,
        },
        Some(&fetcher),
    )
    .unwrap();

    // Existing non-empty destination stays untouched; new sibling directory allocated.
    assert_ne!(report.output_dir, dest);
    assert_eq!(
        std::fs::read_to_string(dest.join("existing.md")).unwrap(),
        "Do not touch"
    );
    assert_eq!(report.remote_images_localized, 1);
    assert_eq!(report.warnings.len(), 1);

    let imported = std::fs::read_to_string(report.output_dir.join("post.md")).unwrap();
    assert!(imported.contains("(media/remote-1.png)"), "{imported}");
    assert!(
        imported.contains("(https://example.com/missing.jpg)"),
        "{imported}"
    );
    assert!(
        imported.contains("(https://example.com/code.png)"),
        "{imported}"
    );

    // Also test standalone HTML import and zip-slip rejection
    let html_file = dir.join("article.html");
    std::fs::write(&html_file, "<h1>Title</h1><p>Hello <b>World</b></p>").unwrap();
    let html_report = import_path(
        &html_file,
        &dir.join("html-out"),
        &ImportOptions::default(),
        None,
    )
    .unwrap();
    assert_eq!(html_report.source_kind, ImportSource::Html);
    let article = std::fs::read_to_string(Path::new(&dir).join("html-out/article.md")).unwrap();
    assert!(
        article.contains("# Title") && article.contains("**World**"),
        "{article}"
    );

    let evil_zip = zip::build(&[("../escape.md", b"evil"), ("safe.md", b"# Safe")], false);
    let evil_path = dir.join("evil.zip");
    std::fs::write(&evil_path, &evil_zip).unwrap();
    let evil_report = import_path(
        &evil_path,
        &dir.join("safe-out"),
        &ImportOptions::default(),
        None,
    )
    .unwrap();
    assert_eq!(evil_report.documents_imported, 1);
    assert!(!dir.join("escape.md").exists());
    assert!(
        evil_report
            .warnings
            .iter()
            .any(|w| w.message.contains("unsafe archive path"))
    );

    // EPUB single file import
    let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><manifest><item id="c1" href="chap1.xhtml" media-type="application/xhtml+xml"/><item id="img1" href="fig.png" media-type="image/png"/></manifest><spine><itemref idref="c1"/></spine></package>"#;
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let chap1 = r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><body><h1>Chapter 1</h1><p>EPUB body</p><img src="fig.png" alt="Figure"/></body></html>"#;
    let epub_bytes = zip::build(
        &[
            ("mimetype", b"application/epub+zip"),
            ("META-INF/container.xml", container.as_bytes()),
            ("OEBPS/content.opf", opf.as_bytes()),
            ("OEBPS/chap1.xhtml", chap1.as_bytes()),
            ("OEBPS/fig.png", b"\x89PNG\r\n\x1a\nepub"),
        ],
        true,
    );
    let epub_path = dir.join("book.epub");
    std::fs::write(&epub_path, &epub_bytes).unwrap();
    let epub_report = import_path(
        &epub_path,
        &dir.join("epub-out"),
        &ImportOptions::default(),
        None,
    )
    .unwrap();
    assert_eq!(epub_report.source_kind, ImportSource::Epub);
    assert_eq!(epub_report.documents_imported, 1);
    assert_eq!(epub_report.assets_copied, 1);
    let epub_md = std::fs::read_to_string(dir.join("epub-out/book.md")).unwrap();
    assert!(
        epub_md.contains("Chapter 1") && epub_md.contains("EPUB body"),
        "{epub_md}"
    );
    assert!(epub_md.contains("assets/book-fig.png"), "{epub_md}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn validate_remote_image_url_allows_public_and_blocks_ssrf() {
    for allowed in [
        "https://example.com/images/pic.png",
        "http://93.184.216.34:8080/pic.jpg",
        "https://[2606:2800:220:1:248:1893:25c8:1946]/pic.webp",
    ] {
        assert!(
            super::validate_remote_image_url(allowed).is_ok(),
            "expected allowed URL {allowed}"
        );
    }

    for blocked in [
        "file:///etc/passwd",
        "ftp://example.com/a.png",
        "http://localhost/a.png",
        "http://sub.localhost./a.png",
        "http://service.internal/a.png",
        "http://metadata.google.internal/computeMetadata/v1/",
        "http://printer.local/a.png",
        "http://127.0.0.1/a.png",
        "http://127.1/a.png",
        "http://2130706433/a.png",
        "http://0x7f000001/a.png",
        "http://0177.0.0.1/a.png",
        "http://10.0.0.1/a.png",
        "http://172.16.0.1/a.png",
        "http://192.168.1.1/a.png",
        "http://169.254.169.254/latest/meta-data",
        "http://100.64.0.1/a.png",
        "http://0.0.0.0/a.png",
        "http://[::1]/a.png",
        "http://[::ffff:127.0.0.1]/a.png",
        "http://[fe80::1]/a.png",
        "http://[fc00::1]/a.png",
        "http://[2002:7f00:0001::]/a.png",
        "http://public.example.com@127.0.0.1/a.png",
        "https://example.com\\@127.0.0.1/a.png",
    ] {
        assert!(
            super::validate_remote_image_url(blocked).is_err(),
            "expected blocked SSRF URL {blocked}"
        );
    }
}

#[test]
fn html_import_preserves_relative_and_inline_images_without_decoding_binary_notes() {
    let root = temp_dir("html-assets");
    let src = root.join("src");
    std::fs::create_dir(&src).unwrap();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    std::fs::write(src.join("route.png"), b"\x89PNG\r\n\x1a\nlocal").unwrap();
    std::fs::write(src.join("page.html"),format!(r#"<p><img src="route.png"><img src="data:image/png;base64,{png}"><img src="data:image/png;base64,{png}"></p>"#)).unwrap();
    let report = import_path(
        &src,
        &root.join("out"),
        &ImportOptions {
            source: ImportSource::Html,
            localize_images: false,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(report.documents_imported, 1);
    assert_eq!(report.assets_copied, 2);
    let body = std::fs::read_to_string(report.entry_document.unwrap()).unwrap();
    assert_eq!(body.matches("assets/").count(), 3, "{body}");
    assert!(!report.output_dir.join("route.md").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn polish_import_protects_late_files_and_rejects_unsafe_image_paths() {
    let root = temp_dir("late-image");
    let mut plan = super::ImportPlan::default();
    plan.assets.insert("assets/a.png".into(), b"new".to_vec());
    plan.documents
        .insert("A.md".into(), "![](assets/a.png)".into());
    let outputs = super::plan_image_paths(&mut plan, &|_, _| Some("../outside.png".into()));
    assert_eq!(plan.documents["A.md"], "![](assets/a.png)");
    assert_eq!(plan.warnings.len(), 1);
    std::fs::create_dir(root.join("assets")).unwrap();
    let late = root.join("assets/a.png");
    std::fs::write(&late, b"existing").unwrap();
    assert!(super::write_plan(&root, &plan, &outputs).is_err());
    assert_eq!(std::fs::read(late).unwrap(), b"existing");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn polish_localized_downloads_preserve_anchors_extensions_and_code() {
    let root = temp_dir("downloads");
    let src = root.join("src");
    std::fs::create_dir(&src).unwrap();
    std::fs::write(src.join("shared.jpg"), b"shared").unwrap();
    for name in ["A", "B"] {
        std::fs::write(src.join(format!("{name}.md")),"![src](shared.jpg#part)\n![web](https://example.org/other.jpg)\n`![literal](shared.jpg)`\n").unwrap();
    }
    let report = super::import_path_with_images(
        &src,
        &root.join("out"),
        &ImportOptions::default(),
        Some(&|_| Ok(b"\xff\xd8\xff".to_vec())),
        &|doc, asset| {
            Some(
                Path::new("images")
                    .join(doc.file_stem()?)
                    .join("photo")
                    .with_extension(asset.extension()?),
            )
        },
    )
    .unwrap();
    assert_eq!(report.assets_copied, 4);
    for name in ["A", "B"] {
        let text = std::fs::read_to_string(report.output_dir.join(format!("{name}.md"))).unwrap();
        assert!(
            text.contains(&format!("![src](images/{name}/photo.jpg#part)")),
            "{text}"
        );
        assert!(text.contains(&format!("![web](images/{name}/photo-2.jpg)")));
        assert!(text.contains("`![literal](shared.jpg)`"));
        assert_eq!(
            std::fs::read(report.output_dir.join(format!("images/{name}/photo.jpg"))).unwrap(),
            b"shared"
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}
