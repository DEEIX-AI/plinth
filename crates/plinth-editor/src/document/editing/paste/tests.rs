//! 粘贴文件与图片的测试：重名规则、复制目录与符号链接、Markdown 链接、扩展名猜测与 PNG 编码。

use std::fs;

use super::*;
use crate::test_util::scratch;

#[test]
fn image_link_preview_matches_insertion_without_creating_candidate_files() {
    let root = scratch("preview-link");
    let dir = root.join("notes");
    let file = root.join("assets/Travel 1#2.png");
    let outside = root.with_file_name("elsewhere.png");
    for candidate in [file, dir.join("a [b].png"), outside] {
        for style in plinth_config::ImagePathStyle::ALL {
            for bits in 0..8 {
                let options = ImageLinkOptions {
                    style,
                    html: bits & 1 != 0,
                    empty_alt: bits & 2 != 0,
                    escape_url: bits & 4 != 0,
                };
                let example = preview_image_link(Some(&dir), Some(&root), &candidate, options);
                assert_eq!(
                    example,
                    inserted_links(
                        Some(&dir),
                        Some(&root),
                        std::slice::from_ref(&candidate),
                        options
                    )
                    .text
                );
            }
        }
    }
    assert!(!root.join("assets").exists() && !dir.exists());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn saved_images_never_overwrite() {
    let dir = scratch("image");
    let first = save_image(&dir, IMAGE_NAME, b"one").unwrap();
    let second = save_image(&dir, IMAGE_NAME, b"two").unwrap();
    assert_eq!(first, dir.join("image.png"));
    assert_eq!(second, dir.join("image-1.png"));
    assert_eq!(fs::read(&first).unwrap(), b"one");
    assert_eq!(fs::read(&second).unwrap(), b"two");
    // 图片目录不存在时先创建。
    let third = save_image(&dir.join("assets/notes"), "shot.png", b"three").unwrap();
    assert_eq!(third, dir.join("assets/notes/shot.png"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn workspace_metadata_cannot_receive_saved_or_copied_images() {
    let root = scratch("image-metadata");
    let metadata = root.join("sub/.PLINTH");
    fs::create_dir_all(&metadata).unwrap();
    let original = root.join("old.png");
    fs::write(&original, b"original").unwrap();
    let check = |target: &Path| {
        assert!(save_image(target, IMAGE_NAME, b"new").is_err());
        let policy = ImageCopyPolicy {
            home: &root,
            into: target,
            action: plinth_config::ImageInsertAction::CopyAlways,
        };
        assert!(policy.bring_files(std::slice::from_ref(&original)).is_err());
        assert!(!target.exists());
        assert_eq!(fs::read(&original).unwrap(), b"original");
    };
    check(&metadata.join("assets"));
    assert!(save_image(&root, "sub/.PLINTH/image", b"new").is_err());
    assert!(!metadata.join("image").exists());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&metadata, root.join("link")).unwrap();
        check(&root.join("link/assets"));
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn copies_files_and_folders_without_overwriting() {
    let dir = scratch("copy");
    let src = dir.join("src");
    fs::create_dir_all(src.join("folder/inner")).unwrap();
    fs::write(src.join("a.txt"), "a").unwrap();
    fs::write(src.join("folder/inner/b.txt"), "b").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("a.txt", src.join("link")).unwrap();
    let dest = dir.join("dest");
    fs::create_dir(&dest).unwrap();

    let sources = [src.join("a.txt"), src.join("folder")];
    let copied = copy_into(&sources, &dest, &Copying::default()).unwrap();
    assert_eq!(copied, [dest.join("a.txt"), dest.join("folder")]);
    assert_eq!(
        fs::read_to_string(dest.join("folder/inner/b.txt")).unwrap(),
        "b"
    );

    // 再粘贴一次：同名项已存在，按重名规则取名，原有内容不变。
    fs::write(dest.join("a.txt"), "changed").unwrap();
    let again = copy_into(&sources, &dest, &Copying::default()).unwrap();
    assert_eq!(again, [dest.join("a 副本.txt"), dest.join("folder 副本")]);
    assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "changed");
    let third = copy_into(&sources[..1], &dest, &Copying::default()).unwrap();
    assert_eq!(third, [dest.join("a 副本 2.txt")]);

    // 某一项失败时停止，错误中带上之前复制好的各项。
    let missing = src.join("gone.txt");
    let error = copy_into(
        &[sources[0].clone(), missing.clone()],
        &dest,
        &Copying::default(),
    )
    .unwrap_err();
    assert_eq!(error.path, missing);
    assert_eq!(error.done, [dest.join("a 副本 3.txt")]);

    // 粘贴到源文件所在的目录：得到一个副本。
    let beside = copy_into(&sources[..1], &src, &Copying::default()).unwrap();
    assert_eq!(beside, [src.join("a 副本.txt")]);

    // 符号链接复制为链接本身。
    #[cfg(unix)]
    {
        let link = copy_into(&[src.join("link")], &dest, &Copying::default()).unwrap();
        assert_eq!(fs::read_link(&link[0]).unwrap(), Path::new("a.txt"));
    }

    // 目录粘贴到自身：在旁边得到副本；粘贴到自身之内更深的位置则被拒绝。
    let folder = src.join("folder");
    let duplicate = copy_into(std::slice::from_ref(&folder), &folder, &Copying::default()).unwrap();
    assert_eq!(duplicate, [src.join("folder 副本")]);
    assert!(src.join("folder 副本/inner/b.txt").is_file());
    let err = copy_into(
        std::slice::from_ref(&src),
        &src.join("folder"),
        &Copying::default(),
    )
    .unwrap_err();
    assert_eq!(err.error.kind(), io::ErrorKind::InvalidInput);
    // 不存在的源报告是哪一项。
    let missing = src.join("missing.txt");
    let err = copy_into(std::slice::from_ref(&missing), &dest, &Copying::default()).unwrap_err();
    assert_eq!(err.path, missing);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn markdown_links_are_relative_and_escaped() {
    let dir = scratch("links");
    let docs = dir.join("docs");
    fs::create_dir_all(docs.join("img")).unwrap();
    fs::create_dir_all(dir.join("assets")).unwrap();
    for file in [
        "docs/img/a.png",
        "assets/my logo.svg",
        "assets/x(1.pdf",
        "notes.txt",
    ] {
        fs::write(dir.join(file), "").unwrap();
    }

    let one = |file: &str| markdown_links(Some(&docs), Some(&dir), &[dir.join(file)]);
    assert_eq!(
        one("docs/img/a.png"),
        Snippet {
            text: "![a](img/a.png)".into(),
            placeholder: Some(2..3),
        }
    );
    // 空白和不配对的括号用尖括号括起来；文件写成链接，链接文字是完整的文件名。
    assert_eq!(
        one("assets/my logo.svg").text,
        "![my logo](<../assets/my logo.svg>)"
    );
    assert_eq!(one("assets/x(1.pdf").text, "[x(1.pdf](<../assets/x(1.pdf>)");
    assert_eq!(one("notes.txt").placeholder, Some(1..10));

    // 多项之间用空格隔开，不选中占位文字。
    let both = markdown_links(
        Some(&docs),
        Some(&dir),
        &[dir.join("notes.txt"), dir.join("docs/img/a.png")],
    );
    assert_eq!(both.text, "[notes.txt](../notes.txt) ![a](img/a.png)");
    assert_eq!(both.placeholder, None);

    // 项目之外的文件，以及文档尚未保存时，写成绝对路径。
    let outside = std::env::temp_dir().join(format!("plinth-outside-{}.pdf", std::process::id()));
    fs::write(&outside, "").unwrap();
    let text = markdown_links(Some(&docs), Some(&dir), std::slice::from_ref(&outside)).text;
    // 绝对路径：Unix 上以 `/` 开头，Windows 上以盘符开头（`C:/…`）。
    let absolute = if cfg!(windows) { ":/" } else { "](/" };
    assert!(
        text.starts_with("[plinth-outside-") && text.contains(absolute),
        "{text}"
    );
    let unsaved = markdown_links(None, None, &[dir.join("notes.txt")]).text;
    assert!(unsaved.contains(absolute), "{unsaved}");

    let _ = fs::remove_file(&outside);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cross_doc_markdown_rewrites_relative_links_and_preserves_code_and_urls() {
    let dir = std::env::temp_dir().join(format!("plinth-cross-doc-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("a/sub/assets")).unwrap();
    fs::create_dir_all(dir.join("b")).unwrap();
    fs::create_dir_all(dir.join("docs")).unwrap();
    fs::write(dir.join("a/sub/assets/fig.png"), b"png").unwrap();
    fs::write(dir.join("docs/ref note.md"), b"# ref").unwrap();

    let src = dir.join("a/sub/src.md");
    let dst = dir.join("b/dst.md");
    let input = concat!(
        "![图](assets/fig.png)\n",
        "![带锚点](./assets/fig.png#zoom=50)\n",
        "[参考](../../docs/ref%20note.md#sec)\n",
        "[定义]: ../../docs/ref%20note.md\n",
        "<img src=\"assets/fig.png\" width=\"100\">\n",
        "<a href=\"../../docs/ref%20note.md\">html</a>\n",
        "[外链](https://example.com/a/b.png) `![行内代码](assets/fig.png)`\n",
        "```markdown\n",
        "![围栏内](assets/fig.png)\n",
        "```\n",
    );
    let (rewritten, created) =
        rewrite_cross_doc_markdown(input, &src, &dst, None, |_| panic!("unexpected copy"));
    assert!(created.is_empty());
    assert!(
        rewritten.contains("![图](../a/sub/assets/fig.png)"),
        "{rewritten}"
    );
    assert!(
        rewritten.contains("![带锚点](../a/sub/assets/fig.png#zoom=50)"),
        "{rewritten}"
    );
    assert!(
        rewritten.contains("[参考](<../docs/ref note.md#sec>)"),
        "{rewritten}"
    );
    assert!(
        rewritten.contains("[定义]: <../docs/ref note.md>"),
        "{rewritten}"
    );
    assert!(
        rewritten.contains("<img src=\"../a/sub/assets/fig.png\" width=\"100\">"),
        "{rewritten}"
    );
    assert!(
        rewritten.contains("<a href=\"../docs/ref%20note.md\">html</a>"),
        "{rewritten}"
    );
    assert!(rewritten.contains("[外链](https://example.com/a/b.png)"));
    assert!(rewritten.contains("`![行内代码](assets/fig.png)`"));
    assert!(rewritten.contains("```markdown\n![围栏内](assets/fig.png)\n```"));

    // 同一文档内粘贴直接原样返回，不复制也不改写。
    let (same_doc_out, same_doc_created) = rewrite_cross_doc_markdown(
        "![图](assets/fig.png)",
        &src,
        &src,
        Some(ImageCopyPolicy {
            into: &dir.join("a/sub/src.assets"),
            home: &dir,
            action: plinth_config::ImageInsertAction::CopyAlways,
        }),
        |_| true,
    );
    assert_eq!(same_doc_out, "![图](assets/fig.png)");
    assert!(same_doc_created.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn percent_encode_and_markdown_links_with_options_handle_special_chars() {
    assert_eq!(
        percent_encode_link_path("assets/fig (1) #v2 100%.png"),
        "assets/fig%20%281%29%20%23v2%20100%25.png"
    );
    assert_eq!(
        percent_encode_link_path("./assets/中文 截图.png"),
        "./assets/中文%20截图.png"
    );
    assert_eq!(
        percent_encode_link_path("C:/Users/demo/img 1.png"),
        "C:/Users/demo/img%201.png"
    );

    let dir = std::env::temp_dir().join(format!("plinth-paste-escape-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let assets = dir.join("assets");
    fs::create_dir_all(&assets).unwrap();
    let img = assets.join("shot (1) #a.png");
    fs::write(&img, b"png").unwrap();

    let unescaped = markdown_links_with_options(
        Some(&dir),
        Some(&dir),
        std::slice::from_ref(&img),
        plinth_config::ImagePathStyle::Relative,
        false,
    );
    assert_eq!(unescaped.text, "![shot (1) #a](<assets/shot (1) %23a.png>)");

    let escaped = markdown_links_with_options(
        Some(&dir),
        Some(&dir),
        std::slice::from_ref(&img),
        plinth_config::ImagePathStyle::DotSlash,
        true,
    );
    assert_eq!(
        escaped.text,
        "![shot (1) #a](./assets/shot%20%281%29%20%23a.png)"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_across_folders_encodes_the_filename_once_and_preserves_url_suffixes() {
    let root = std::env::temp_dir().join("plinth-paste-encoded");
    let source = concat!(
        "![图](图%23%3F%2520.png?v=1#原图 \"标题\")\n",
        "[图]: 图%23%3F%2520.png#缩略图\n",
        "<img src=\"图%23%3F%2520.png?fit=1\">\n",
    );
    let (rewritten, created) = rewrite_cross_doc_markdown(
        source,
        &root.join("原稿/文档.md"),
        &root.join("发布/文档.md"),
        None,
        |_| panic!("unexpected copy"),
    );
    assert!(created.is_empty());
    assert_eq!(rewritten, source.replace("图%23", "../原稿/图%23"));
}

#[test]
fn moving_and_pasting_use_the_same_destinations_without_editing_examples() {
    let root = std::env::temp_dir().join("plinth-address-spans");
    let src = root.join("原稿/文章.md");
    let dst = root.join("发布/文章.md");
    let source = concat!(
        "[例 `](demo.png)` 文字](a.md&#35;段落) 和 [![图](图.png)](a.md)\n\n",
        "[链接][id]\n\n[id]:\n  &#97;.md?x=1&amp;y=2 \"标题\"\n\n",
        "`[示例](a.md)`\n\n```md\n[id]: a.md\n```\n"
    );
    let expected = concat!(
        "[例 `](demo.png)` 文字](../原稿/a.md&#35;段落) 和 [![图](../原稿/图.png)](../原稿/a.md)\n\n",
        "[链接][id]\n\n[id]:\n  ../原稿/a.md?x=1&amp;y=2 \"标题\"\n\n",
        "`[示例](a.md)`\n\n```md\n[id]: a.md\n```\n"
    );
    let (pasted, created) =
        rewrite_cross_doc_markdown(source, &src, &dst, None, |_| panic!("unexpected copy"));
    assert!(created.is_empty());
    assert_eq!(pasted, expected);
    let (moved, count) = plinth_preview::relocate::rewrite_relocated_note_text(
        source, &root, &dst, &src, &dst, true, false,
    )
    .unwrap();
    assert_eq!(count, 4);
    assert_eq!(moved, expected);
}

#[test]
fn copied_reference_images_and_html_attributes_keep_their_own_targets() {
    let root = std::env::temp_dir().join(format!("plinth-ref-copy-{}", std::process::id()));
    let src = root.join("原稿");
    let dst = root.join("发布");
    let assets = dst.join("assets");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();
    fs::write(src.join("AT&T.png"), b"selected").unwrap();
    let source = concat!(
        "[链接][id] ![图][id] ![重复][id]\n\n[id]: AT&amp;T.png&#63;foo=2\n\n",
        "<a title=\"href='demo'\" href='a.md?x=1&amp;y=2'>详情</a>\n"
    );
    let (pasted, created) = rewrite_cross_doc_markdown(
        source,
        &src.join("a.md"),
        &dst.join("b.md"),
        Some(ImageCopyPolicy {
            into: &assets,
            home: &root,
            action: plinth_config::ImageInsertAction::CopyAlways,
        }),
        |_| true,
    );
    assert_eq!(created.len(), 1);
    assert_eq!(fs::read(&created[0]).unwrap(), b"selected");
    assert_eq!(
        pasted,
        source
            .replace("AT&amp;T.png", "assets/AT%26T.png")
            .replace("href='a.md", "href='../原稿/a.md")
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn image_location_round_trips_templates_without_changing_legacy_bases() {
    use ImageLocation::*;
    let root = Path::new("vault");
    let doc = root.join("notes/随笔.md");
    for (global, project, expected) in [
        ("images", None, "notes/images"),
        ("images", Some("attachments"), "attachments"),
        ("images", Some("  "), "notes/images"),
        ("images", Some("."), "notes"),
        ("images", Some("./attachments"), "notes/attachments"),
        ("images", Some("assets/${filename}"), "notes/assets/随笔"),
        ("images", Some("../attachments"), "notes/../attachments"),
        (
            "images",
            Some("${workspace}/assets/${filename}"),
            "assets/随笔",
        ),
    ] {
        let (location, path) = ImageLocation::parse(project, Some(global));
        assert_eq!(
            location.resolve(Some(root), &doc, path),
            root.join(expected)
        );
    }
    for project in [true, false] {
        for (location, path, expected) in [
            (Document, "", "notes"),
            (DocumentFolder, "images", "notes/images"),
            (Workspace, "", ""),
            (WorkspaceFolder, "assets/${filename}", "assets/随笔"),
            (Custom, "../assets", "notes/../assets"),
        ] {
            let raw = location.setting(path, project).unwrap();
            let (kind, value) = ImageLocation::parse(project.then_some(&raw), Some(&raw));
            assert_eq!((kind, value), (location, path));
            assert_eq!(kind.resolve(Some(root), &doc, value), root.join(expected));
        }
    }
    for path in [
        "",
        "/outside",
        "../outside",
        "a/../b",
        ".plinth",
        "nested/.PLINTH/assets",
        r"nested\.Plinth\assets",
        r"C:\images",
        r"..\outside",
    ] {
        assert!(WorkspaceFolder.setting(path, true).is_none());
    }
}

#[test]
fn image_link_syntax_escapes_attributes_and_preserves_attachments_and_caret() {
    let files = [PathBuf::from("猫 & bird.png"), PathBuf::from("doc.txt")];
    let mut options = ImageLinkOptions {
        html: true,
        ..Default::default()
    };
    let mixed = inserted_links(None, None, &files, options);
    assert_eq!(
        mixed.text,
        r#"<img src="猫 %26 bird.png" alt="猫 &amp; bird"> [doc.txt](doc.txt)"#
    );
    assert!(mixed.placeholder.is_none());
    let html = inserted_links(None, None, &[r#"a"b.png"#.into()], options);
    assert_eq!(html.text, r#"<img src="a&quot;b.png" alt="a&quot;b">"#);
    assert_eq!(&html.text[html.placeholder.unwrap()], "a&quot;b");
    options.empty_alt = true;
    options.escape_url = true;
    let html = inserted_links(None, None, &["a b.png".into()], options);
    assert_eq!(html.text, r#"<img src="a%20b.png" alt="">"#);
    assert!(html.placeholder.unwrap().is_empty());
    options.html = false;
    let markdown = inserted_links(None, None, &["a b.png".into()], options);
    assert_eq!(markdown.text, "![](a%20b.png)");
    assert_eq!(markdown.placeholder, Some(2..2));
}

#[test]
fn generated_html_paths_resolve_to_the_original_file_even_without_optional_escaping() {
    let root = scratch("html-file");
    let dir = root.join("笔记");
    let doc = dir.join("Trip.md");
    let folder = root.join("images #1");
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(&folder).unwrap();
    for name in ["Plan#1.png", "x%20y &amp; 图.png", "name?part.png"] {
        if cfg!(windows) && name.contains('?') {
            continue;
        }
        let file = folder.join(name);
        fs::write(&file, name.as_bytes()).unwrap();
        for style in plinth_config::ImagePathStyle::ALL {
            for escape_url in [true, false] {
                let options = ImageLinkOptions {
                    style,
                    escape_url,
                    html: true,
                    empty_alt: false,
                };
                let text = inserted_links(
                    Some(&dir),
                    Some(&root),
                    std::slice::from_ref(&file),
                    options,
                )
                .text;
                let targets = plinth_preview::note_links::extract_raw_targets(&text);
                let path = plinth_preview::links::local_target(Some(&doc), &targets[0]).unwrap();
                assert_eq!(fs::read(&path).unwrap(), name.as_bytes(), "{text}");
            }
        }
    }
    let _ = fs::remove_dir_all(root);
}
