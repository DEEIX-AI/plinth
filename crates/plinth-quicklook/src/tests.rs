use super::*;

use base64ct::{Base64, Encoding};
use std::fs;
use std::os::unix::fs::symlink;

const PIXEL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

#[test]
fn renders_gfm_and_unicode_without_writing_to_the_note_folder() {
    let dir = tempfile::tempdir().unwrap();
    let text = "# 标题\n\n- **列表**\n\n|a|b|\n|---|---|\n|1|2|\n\n~~~rust\nx < y\n~~~\n";
    for (name, bytes) in [
        ("note.md", text.as_bytes().to_vec()),
        (
            "中文.markdown",
            format!("\u{feff}{text}")
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect(),
        ),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, &bytes).unwrap();
        let html = render(&path).unwrap();
        for expected in [
            "<h1>标题</h1>",
            "<ul>",
            "<strong>列表</strong>",
            "<table>",
            "<td>2</td>",
            "<pre>",
            "x &lt; y",
            "prefers-color-scheme:dark",
        ] {
            assert!(html.contains(expected), "missing {expected}");
        }
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn never_passes_active_markup_or_url_targets_to_webkit() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.md");
    fs::write(
        &file,
        r#"<script>alert(0)</script>

<img src="https://example.invalid/ping" onerror='doSomething()'>

[link](file:///private/file) [example](custom:example) [test](javascript:alert)
![remote](https://example.invalid/logo.png)
![inline](data:image/svg+xml,markup) ![alt](//example.invalid/pic.png)
"#,
    )
    .unwrap();
    let html = render(&file).unwrap();
    assert!(html.contains("default-src 'none'"));
    for blocked in [
        "example.invalid",
        "javascript:",
        "<script",
        "file://",
        "onerror",
        "custom:",
        "<img",
        "svg+xml",
    ] {
        assert!(!html.contains(blocked), "leaked {blocked}");
    }
    assert!(html.contains("remote") && html.contains("inline"));
}

#[test]
fn images_are_local_bounded_and_never_follow_links() {
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("notes");
    fs::create_dir_all(notes.join("img")).unwrap();
    let png = Base64::decode_vec(PIXEL).unwrap();
    fs::write(dir.path().join("outside.png"), &png).unwrap();
    fs::write(notes.join("img/蓝 天.png"), &png).unwrap();
    fs::write(notes.join("bad.png"), "<svg/>").unwrap();
    symlink(dir.path(), notes.join("link")).unwrap();
    symlink(dir.path().join("outside.png"), notes.join("image.png")).unwrap();
    let file = notes.join("note.md");
    fs::write(&file, "original").unwrap();
    let (_, version) = files::document(&file).unwrap();
    let mut images = files::Images::new(&file, &version);
    for url in [
        "../outside.png",
        "%2E%2E%2Foutside.png",
        "link/outside.png",
        "image.png",
        "bad.png",
        "/outside.png",
        "file:///outside.png",
        "%00.png",
        "missing.png",
        "//remote/img.png",
    ] {
        assert_eq!(images.load(url), None, "{url}");
    }
    fs::write(&file, "![Sea](./img/蓝%20天.png)\n\n".repeat(40)).unwrap();
    let html = render(&file).unwrap();
    assert_eq!(
        html.matches(&format!("data:image/png;base64,{PIXEL}"))
            .count(),
        32
    );
    assert_eq!(html.matches("class=missing").count(), 8);
    assert!(!html.contains("蓝"));
}

#[test]
fn no_partial_preview_for_oversize_or_unreadable_documents() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("large.md");
    fs::File::create(&file)
        .unwrap()
        .set_len((2 << 20) + 1)
        .unwrap();
    assert!(render(&file).is_none());
    assert!(render(dir.path()).is_none());
    assert!(render(Path::new("relative.md")).is_none());
    let link = dir.path().join("link.md");
    fs::write(&file, "private").unwrap();
    symlink(&file, &link).unwrap();
    assert!(render(&link).is_none());
    let mut page = Page(String::new());
    assert!(page.write_str(&"x".repeat((16 << 20) + 1)).is_err());
}

#[test]
fn only_validated_inline_rasters_render_without_any_directory_access() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.md");
    fs::write(&path, "note").unwrap();
    let (_, version) = files::document(&path).unwrap();
    let mut images = files::Images::new(&path, &version);
    fs::remove_file(&path).unwrap();
    for url in [
        format!("data:image/svg+xml;base64,{PIXEL}"),
        format!("data:image/jpeg;base64,{PIXEL}"),
        format!("data:image/xxx;base64,{PIXEL}"),
        "data:image/png;base64,PHN2Zy8+".into(),
        "data:image/png;base64,!".into(),
    ] {
        assert!(images.load(&url).is_none());
    }
    let inline = format!("data:image/png;base64,{PIXEL}");
    assert_eq!(images.load(&inline).as_deref(), Some(inline.as_str()));
    fs::write(&path, format!("![embed]({inline})")).unwrap();
    assert!(render(&path).unwrap().contains(&inline));
}

#[test]
fn front_matter_title_is_visible_and_inert_and_body_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.md");
    fs::write(&path,"---\ntitle: \"A <b>Title</b>\"\nprivate: hidden-marker\n---\n\n## Body\n\nword[^test]\n\n[^test]: note").unwrap();
    let page = render(&path).unwrap();
    assert!(page.contains("A &lt;b&gt;Title&lt;/b&gt;"));
    assert!(!page.contains("hidden-marker"));
    assert!(page.contains("<h2>Body</h2>") && page.contains("note"));
    assert!(!page.contains("href="));
}

#[test]
fn missing_images_without_captions_have_a_safe_file_label() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.md");
    fs::write(&path,"![](assets/blue%20%3Csky%3E.png?private)\n\n![](https://example.invalid/private.png)\n\n![](../private.jpg)").unwrap();
    let page = render(&path).unwrap();
    assert!(page.contains("blue &lt;sky&gt;.png"));
    assert!(!page.contains("assets/") && !page.contains("private"));
}

#[test]
fn image_lookup_stays_bound_to_the_original_directory() {
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("notes");
    fs::create_dir(&notes).unwrap();
    let file = notes.join("note.md");
    fs::write(&file, "original").unwrap();
    let (_, version) = files::document(&file).unwrap();
    let mut images = files::Images::new(&file, &version);
    assert!(images.load("unavailable.png").is_none());
    fs::rename(&notes, dir.path().join("before")).unwrap();
    fs::create_dir(&notes).unwrap();
    fs::write(
        notes.join("replacement.png"),
        Base64::decode_vec(PIXEL).unwrap(),
    )
    .unwrap();
    fs::write(&file, "new note").unwrap();
    assert!(!files::current(&file, &version));
    assert!(images.load("replacement.png").is_none());
    // The folder may already have been replaced before the first local image.
    let mut late = files::Images::new(&file, &version);
    assert!(late.load("replacement.png").is_none());
}

#[test]
fn editor_resized_images_are_rebuilt_from_validated_bytes_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.md");
    fs::write(
        dir.path().join("example.png"),
        Base64::decode_vec(PIXEL).unwrap(),
    )
    .unwrap();
    fs::write(&path, r#"<img src="example.png" alt="x &lt; y" width="240" onload="arbitrary()" srcset="https://example.invalid/ping">

<img src="javascript:alert()" onerror="arbitrary()">

[![**note**](example.png)](https://example.invalid)
"#).unwrap();
    let page = render(&path).unwrap();
    assert_eq!(page.matches("<img ").count(), 2);
    assert!(page.contains("x &lt; y"));
    for rejected in [
        "srcset",
        "arbitrary",
        "javascript:",
        "example.invalid",
        "<figure",
    ] {
        assert!(!page.contains(rejected), "{rejected}");
    }
}

#[test]
fn nested_alt_images_are_just_text_and_never_trigger_reads() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.md");
    fs::write(
        &file,
        "![![hidden](missing.png)](https://example.invalid/img.png)",
    )
    .unwrap();
    let html = render(&file).unwrap();
    assert!(html.contains("hidden"));
    assert!(!html.contains("<aside>"));
    assert_eq!(html.matches("class=missing").count(), 1);
}

#[test]
fn unsuitable_local_files_do_not_block_or_hide_later_images() {
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join("note.md");
    fs::write(
        &note,
        "![fifo](pipe.png)\n![large](large.png)\n![ok](small.png)",
    )
    .unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(dir.path().join("pipe.png"))
            .status()
            .unwrap()
            .success()
    );
    fs::File::create(dir.path().join("large.png"))
        .unwrap()
        .set_len((4 << 20) + 1)
        .unwrap();
    fs::write(
        dir.path().join("small.png"),
        Base64::decode_vec(PIXEL).unwrap(),
    )
    .unwrap();
    let page = render(&note).unwrap();
    assert_eq!(page.matches("class=missing").count(), 2);
    assert_eq!(page.matches("<aside>").count(), 1);
    assert_eq!(page.matches("<img ").count(), 1);
    assert!(page.contains(PIXEL));
}

#[test]
fn reading_matches_the_document_without_running_page_scripts() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("read.md");
    fs::write(
        &file,
        include_str!("../../plinth-preview/testdata/reading.md"),
    )
    .unwrap();
    let page = render(&file).unwrap();
    for expected in [
        "<mark>Visible</mark>",
        "🎉",
        "<msup>",
        "<mfrac>",
        "tok-kw",
        "alert-title",
        "%%literal%%",
        "class=\"diagram\"",
        "data:image/png;base64,",
    ] {
        assert!(page.contains(expected), "missing {expected}");
    }
    for hidden in [
        "draft-only",
        "unread.png",
        "[TOC]",
        "href=",
        "<script",
        "<aside>",
    ] {
        assert!(!page.contains(hidden), "{hidden}");
    }
}

#[test]
fn simple_html_keeps_readable_text_but_no_attributes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("blocks.md");
    fs::write(&file,"a<br>b\n\n<div onclick='bad()'>plain &amp; sound</div>\n\n<details>\n<summary>Title</summary>\nbody-text\n</details>").unwrap();
    let page = render(&file).unwrap();
    for keep in ["a<br>b", "plain &amp; sound", "Title", "body-text"] {
        assert!(page.contains(keep), "missing {keep}: {page}");
    }
    assert!(!page.contains("bad()"));
}
