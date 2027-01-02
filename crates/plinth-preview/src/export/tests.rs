use super::html::{HtmlExportOptions, HtmlTheme, render_html, write_html_export};
use super::markdown::{MarkdownExportOptions, bundle_markdown, write_markdown_bundle};
use super::pdf::{PdfOutlineEntry, PdfPage, write_pdf};
use super::rich_html::{RichStyle, render_rich_html};

fn sample_theme<'a>() -> HtmlTheme<'a> {
    HtmlTheme {
        bg: "#ffffff",
        fg: "#1f2328",
        muted: "#656d76",
        accent: "#0969da",
        border: "#d0d7de",
        code_bg: "#f6f8fa",
        quote_bg: "#f6f8fa",
        body_font: "system-ui, sans-serif",
        code_font: "ui-monospace, monospace",
        base_size: 16.0,
        line_height: 1.65,
        letter_spacing: 0.0,
        first_line_indent: 0,
        text_direction: "auto",
        content_width: 760.0,
        page_size_css: "A4",
        style: super::html::HtmlDocumentStyle::default(),
    }
}

fn sample_rich_style() -> RichStyle<'static> {
    let theme = sample_theme();
    RichStyle {
        fg: theme.fg,
        muted: theme.muted,
        accent: theme.accent,
        code_bg: theme.code_bg,
        quote_bg: theme.quote_bg,
        border: theme.border,
        body_font: theme.body_font,
        code_font: theme.code_font,
    }
}

fn sample_file_html(source: &str, parse_options: crate::markdown::ParseOptions) -> String {
    render_html(
        source,
        "out",
        &HtmlExportOptions {
            title: "",
            source_dir: None,
            workspace_root: None,
            inline_assets: false,
            include_outline: false,
            preserve_line_breaks: false,
            parse_options,
            theme: sample_theme(),
        },
    )
    .html
}

#[test]
fn cjk_emphasis_survives_file_and_portable_html() {
    let style = sample_rich_style();
    for (source, expected, visible) in [
        (
            "在**《红楼梦》**里",
            "在<strong>《红楼梦》</strong>里",
            "在《红楼梦》里",
        ),
        ("前*“重点”*后", "前<em>“重点”</em>后", "前“重点”后"),
        (
            "これは**「本」**です",
            "これは<strong>「本」</strong>です",
            "これは「本」です",
        ),
        ("첫**“책”**끝", "첫<strong>“책”</strong>끝", "첫“책”끝"),
        (
            "前**“外 *内* 文”**后",
            "前<strong>“外 <em>内</em> 文”</strong>后",
            "前“外 内 文”后",
        ),
        ("前**“未闭合", "前**“未闭合", "前**“未闭合"),
        (r"前\*\*“原文”\*\*后", "前**“原文”**后", "前**“原文”**后"),
    ] {
        let html = sample_file_html(source, Default::default());
        let (plain, rich) = render_rich_html(source, &style);
        assert!(html.contains(expected), "{source}");
        assert!(rich.contains(expected), "{rich}");
        assert_eq!(plain.trim(), visible);
    }
}

#[test]
fn cjk_emphasis_respects_literal_text_links_and_strict_export() {
    let style = sample_rich_style();
    let source = "前**“看[这里](/page)”**后 和 [前**“链接”**后](/other)";
    let html = sample_file_html(source, Default::default());
    let (plain, rich) = render_rich_html(source, &style);
    assert_eq!(plain.trim(), "前“看这里”后 和 前“链接”后");
    for output in [html, rich] {
        assert!(output.contains("<strong>“看<a "), "{source}");
        assert!(output.contains("</a>”</strong>后"));
        assert!(output.contains("前<strong>“链接”</strong>后</a>"));
    }
    for literal in [
        "`前**“代码”**后`",
        "前&#42;&#42;“实体”&#42;&#42;后",
        "前**“跨\n\n段”**后",
        "前**“跨[链接”**后](/page)",
        "前 <code>甲**“代码”**乙</code> 后",
        "前**“注释%%隐藏”**%%后",
    ] {
        let html = sample_file_html(literal, Default::default());
        let (_, rich) = render_rich_html(literal, &style);
        assert!(!html.contains("<strong>"), "{literal}");
        assert!(!rich.contains("<strong>"), "{literal}");
    }
    let strict = crate::markdown::ParseOptions {
        strict_mode: true,
        ..Default::default()
    };
    let raw = "前**“严格”**后";
    let (plain, rich) = super::rich_html::render_rich_html_with_options(raw, &style, strict);
    assert!(sample_file_html(raw, strict).contains(raw));
    assert!(rich.contains(raw));
    assert_eq!(plain.trim(), raw);
}

#[test]
fn portable_and_file_html_agree_on_compact_scripts_and_strict_mode() {
    let style = sample_rich_style();
    let source = "x^2^ H~2~O";
    for (strict_mode, expected) in [(false, "x<sup>2</sup> H<sub>2</sub>O"), (true, source)] {
        let parse_options = crate::markdown::ParseOptions {
            strict_mode,
            ..Default::default()
        };
        let html = sample_file_html(source, parse_options);
        let (_, rich) =
            super::rich_html::render_rich_html_with_options(source, &style, parse_options);
        assert!(html.contains(expected), "{html}");
        assert!(rich.contains(expected), "{rich}");
    }
}

#[test]
fn html_export_supports_inline_base64_and_external_asset_dir() {
    let dir = std::env::temp_dir().join(format!("plinth-export-html-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let img = dir.join("diagram.png");
    let png_stub = [137u8, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 0];
    std::fs::write(&img, png_stub).unwrap();

    let source = "---\ntitle: Spec Doc\n---\n\n# Heading\n\n![Pic](./diagram.png)\n\n[Bad](javascript:alert(1))\n";

    let inline = render_html(
        source,
        "out",
        &HtmlExportOptions {
            title: "Fallback",
            source_dir: Some(&dir),
            workspace_root: None,
            inline_assets: true,
            include_outline: false,
            preserve_line_breaks: false,
            parse_options: Default::default(),
            theme: sample_theme(),
        },
    );
    assert!(inline.html.contains("<title>Spec Doc</title>"));
    assert!(!inline.html.contains("title: Spec Doc"));
    assert!(inline.html.contains("data:image/png;base64,"));
    assert!(!inline.html.contains("javascript:"));
    assert_eq!(inline.inlined_images, 1);
    assert!(inline.assets.is_empty());

    let out_file = dir.join("dist/spec.html");
    let count = write_html_export(
        source,
        &out_file,
        &HtmlExportOptions {
            title: "Fallback",
            source_dir: Some(&dir),
            workspace_root: None,
            inline_assets: false,
            include_outline: false,
            preserve_line_breaks: false,
            parse_options: Default::default(),
            theme: sample_theme(),
        },
    )
    .unwrap();
    assert_eq!(count, 1);
    let written = std::fs::read_to_string(&out_file).unwrap();
    assert!(written.contains("./spec_files/diagram.png"));
    assert!(dir.join("dist/spec_files/diagram.png").is_file());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn markdown_bundle_rewrites_wikilinks_strips_yaml_and_copies_assets() {
    let dir = std::env::temp_dir().join(format!("plinth-export-md-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("imgs")).unwrap();
    std::fs::write(dir.join("imgs/shot.png"), [1u8, 2, 3, 4]).unwrap();

    let source = "---\ntags: [a, b]\n---\n\nSee [[Target Note|Alias]] and [[Plain]].\n\n```md\n[[KeepInsideCode]]\n```\n\n![Shot](imgs/shot.png)\n";
    let bundled = bundle_markdown(
        source,
        &MarkdownExportOptions {
            source_dir: Some(&dir),
            workspace_root: None,
            strip_front_matter: true,
            rewrite_wikilinks: true,
            assets_dir_name: "note.assets",
        },
    );
    assert!(!bundled.markdown.contains("tags:"));
    assert!(bundled.markdown.contains("[Alias](./Target%20Note.md)"));
    assert!(bundled.markdown.contains("[Plain](./Plain.md)"));
    assert!(bundled.markdown.contains("[[KeepInsideCode]]"));
    assert!(bundled.markdown.contains("![Shot](./note.assets/shot.png)"));

    let out_md = dir.join("out/note.md");
    let written = write_markdown_bundle(
        source,
        &out_md,
        &MarkdownExportOptions {
            source_dir: Some(&dir),
            workspace_root: None,
            strip_front_matter: false,
            rewrite_wikilinks: true,
            assets_dir_name: "note.assets",
        },
    )
    .unwrap();
    assert!(written.markdown.starts_with("---\ntags: [a, b]"));
    assert!(dir.join("out/note.assets/shot.png").is_file());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pdf_writer_builds_valid_pdf_with_pages_and_outlines() {
    let bytes = write_pdf(
        "测试标题",
        &[
            PdfPage {
                width_pt: 595.28,
                height_pt: 841.89,
                pixel_width: 2,
                pixel_height: 2,
                rgb: vec![255; 2 * 2 * 3],
            },
            PdfPage {
                width_pt: 595.28,
                height_pt: 841.89,
                pixel_width: 2,
                pixel_height: 2,
                rgb: vec![240; 2 * 2 * 3],
            },
        ],
        &[
            PdfOutlineEntry {
                title: "Chapter 1".to_owned(),
                page_index: 0,
                top_pt: 780.0,
            },
            PdfOutlineEntry {
                title: "Chapter 2".to_owned(),
                page_index: 1,
                top_pt: 780.0,
            },
        ],
    );
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.starts_with("%PDF-1.4\n"));
    assert!(text.contains("/Type /Catalog"));
    assert!(text.contains("/Count 2"));
    assert!(text.contains("/Type /Outlines"));
    assert!(text.contains("/PageMode /UseOutlines"));
    assert!(text.contains("/FlateDecode"));
    assert!(text.contains("xref\n"));
    assert!(text.ends_with("%%EOF\n"));
}

#[test]
fn html_and_rich_html_sanitize_css_injection_and_style_breakout() {
    let malicious_font = "Inter\"; }</style><script>alert(1)</script><style>, sans-serif";
    let malicious_color = "#ffffff; background: url(https://evil.example/a.png)";
    let rendered = render_html(
        "# Clean",
        "out",
        &HtmlExportOptions {
            title: "Safe",
            source_dir: None,
            workspace_root: None,
            inline_assets: true,
            include_outline: false,
            preserve_line_breaks: false,
            parse_options: Default::default(),
            theme: HtmlTheme {
                bg: malicious_color,
                fg: "</style><script>alert(2)</script>",
                muted: "red; expression(alert(3))",
                accent: "#0969da",
                border: "#d0d7de",
                code_bg: "#f6f8fa",
                quote_bg: "#f6f8fa",
                body_font: malicious_font,
                code_font: "Mono</style><img src=x onerror=alert(4)>",
                base_size: f32::NAN,
                line_height: 1.5,
                letter_spacing: 0.0,
                first_line_indent: 0,
                text_direction: "auto",
                content_width: 720.0,
                page_size_css: "A4; } </style><script>alert(5)</script>",
                style: super::html::HtmlDocumentStyle::default(),
            },
        },
    );
    assert!(
        !rendered.html.contains("</style><script>"),
        "{}",
        rendered.html
    );
    assert!(!rendered.html.contains("<script>"), "{}", rendered.html);
    assert!(!rendered.html.contains("url("), "{}", rendered.html);
    assert!(!rendered.html.contains("expression("), "{}", rendered.html);
    assert!(rendered.html.contains("<style>"), "{}", rendered.html);
    assert!(
        rendered.html.contains("--bg: #ffffff;"),
        "{}",
        rendered.html
    );

    let mut indented_theme = sample_theme();
    indented_theme.first_line_indent = 2;
    indented_theme.text_direction = "rtl";
    let indented = render_html(
        "正文第一段。\n\n![img](a.png)\n",
        "indent",
        &HtmlExportOptions {
            title: "Indent",
            source_dir: None,
            workspace_root: None,
            inline_assets: false,
            include_outline: false,
            preserve_line_breaks: false,
            parse_options: Default::default(),
            theme: indented_theme,
        },
    );
    for expected in [
        "--base-size: 16.0px;",
        "margin-top: calc(var(--base-size) * 2);",
        "margin-top: calc(var(--base-size) * 1.75);",
        "margin-top: calc(var(--base-size) * 1.5);",
        "main > p { text-indent: 2em; }",
        "<main dir=\"rtl\">",
        "border-inline-start: 3px solid var(--accent);",
        "main > p:has(> img:only-child) { text-indent: 0; }",
    ] {
        assert!(
            indented.html.contains(expected),
            "missing {expected:?} in {}",
            indented.html
        );
    }

    let (_, rich) = render_rich_html(
        "# Clean",
        &RichStyle {
            fg: malicious_color,
            muted: "#666666",
            accent: "#0066cc",
            code_bg: "#f5f5f5",
            quote_bg: "#fafafa",
            border: "#dddddd",
            body_font: malicious_font,
            code_font: "Mono\"; background: url(https://evil.example); \"",
        },
    );
    assert!(!rich.contains("<script>"), "{rich}");
    assert!(!rich.contains("url("), "{rich}");
    assert!(rich.contains("color:#111111;"), "{rich}");
}

#[test]
fn file_html_applies_gfm_tag_filter_to_raw_tags_only() {
    let source = "甲 <strong>乙</strong> <TITLE>题</TITLE> <style>边</style> `<script>`\n\n\
                  <blockquote>\n<XMP>文字</xmp> <iFrame src=\"/\"/> <textarea>字</textarea>\n\
                  <noembed> <noframes> <PLAINTEXT> <scripture> <title-data>\n</blockquote>\n\n\
                  <script type=\"module\">\n</script>\n";
    let options = HtmlExportOptions {
        title: "文档",
        source_dir: None,
        workspace_root: None,
        inline_assets: false,
        include_outline: false,
        preserve_line_breaks: false,
        parse_options: Default::default(),
        theme: sample_theme(),
    };
    let rendered = render_html(source, "test", &options);
    let html = rendered.html;
    for expected in [
        "<title>文档</title>",
        "<style>",
        "<strong>乙</strong>",
        "&lt;TITLE>题&lt;/TITLE>",
        "&lt;style>边&lt;/style>",
        "<code>&lt;script&gt;</code>",
        "&lt;XMP>文字&lt;/xmp>",
        "&lt;iFrame src=\"/\"/>",
        "&lt;textarea>字&lt;/textarea>",
        "&lt;noembed> &lt;noframes> &lt;PLAINTEXT> <scripture> <title-data>",
        "&lt;script type=\"module\">",
        "&lt;/script>",
    ] {
        assert!(html.contains(expected), "missing {expected}");
    }
    // 语法层保留正文 HTML，导出策略不回写原文或修改公共事件。
    let mut raw = String::new();
    pulldown_cmark::html::push_html(
        &mut raw,
        super::html::document_events(source, options.parse_options).1,
    );
    assert!(raw.contains("<TITLE>题</TITLE>"));
}

#[test]
fn html_tables_keep_the_cell_after_absolute_value_formulas() {
    for formula in [r"$|A| + |B| = |C|$", r"\(|x|\)"] {
        let source =
            format!("| 量 | 判定 | 结果 |\n| --- | --- | --- |\n| 位移 | {formula} | 通过 |");
        let rendered = render_html(
            &source,
            "out",
            &HtmlExportOptions {
                title: "",
                source_dir: None,
                workspace_root: None,
                inline_assets: false,
                include_outline: false,
                preserve_line_breaks: false,
                parse_options: Default::default(),
                theme: sample_theme(),
            },
        );
        let body = rendered.html.split_once("<main").unwrap().1;
        assert!(body.contains("<td>通过</td>"), "{body}");
        assert!(
            body.contains(if formula.starts_with('$') {
                "|A| + |B| = |C|"
            } else {
                "|x|"
            }),
            "{body}"
        );
    }
}

#[test]
fn export_workspace_metadata_allows_only_explicit_legacy_images() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("plinth-export-metadata-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let metadata = root.join("nested/.PLINTH");
    fs::create_dir_all(metadata.join("assets")).unwrap();
    fs::create_dir_all(metadata.join("history")).unwrap();
    let mut png = Vec::new();
    {
        let encoder = png::Encoder::new(&mut png, 1, 1);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[0]).unwrap();
    }
    fs::write(metadata.join("config.json"), b"private config").unwrap();
    fs::write(metadata.join("history/old.png"), &png).unwrap();
    fs::write(metadata.join("assets/old.png"), &png).unwrap();
    fs::write(metadata.join("assets/fake.png"), b"private config").unwrap();
    fs::write(root.join("public.png"), &png).unwrap();
    let out = root.join("dist");
    let md_path = out.join("note.md");
    let html_path = out.join("note.html");
    let md = |source: &str| {
        write_markdown_bundle(
            source,
            &md_path,
            &MarkdownExportOptions {
                source_dir: Some(&root),
                workspace_root: Some(&root),
                strip_front_matter: false,
                rewrite_wikilinks: true,
                assets_dir_name: "note.assets",
            },
        )
    };
    let html = |source: &str, inline_assets| {
        write_html_export(
            source,
            &html_path,
            &HtmlExportOptions {
                title: "Example",
                source_dir: Some(&root),
                workspace_root: Some(&root),
                inline_assets,
                include_outline: false,
                preserve_line_breaks: false,
                parse_options: Default::default(),
                theme: sample_theme(),
            },
        )
    };
    let source = "![old](nested/%2EPLINTH/assets/old.png)\n![ok](public.png)";
    assert_eq!(md(source).unwrap().copied_assets.len(), 2);
    assert_eq!(fs::read(out.join("note.assets/old.png")).unwrap(), png);
    assert_eq!(
        md("![[nested/.PLINTH/assets/old.png]]")
            .unwrap()
            .copied_assets
            .len(),
        1
    );
    assert_eq!(html(source, false).unwrap(), 2);
    assert_eq!(fs::read(out.join("note_files/old.png")).unwrap(), png);
    assert_eq!(html(source, true).unwrap(), 2);
    assert!(
        fs::read_to_string(&html_path)
            .unwrap()
            .contains("data:image/png;base64,")
    );
    fs::write(&md_path, "existing").unwrap();
    fs::write(&html_path, "existing").unwrap();
    let md_asset = out.join("note.assets/public.png");
    let html_asset = out.join("note_files/public.png");
    fs::write(&md_asset, b"previous").unwrap();
    fs::write(&html_asset, b"previous").unwrap();
    let blocked = |url: &str| {
        let source = format!("![ok](public.png)\n![bad]({url})");
        assert!(md(&source).is_err(), "{url}");
        assert!(html(&source, false).is_err(), "{url}");
        assert!(html(&source, true).is_err(), "{url}");
        assert_eq!(fs::read(&md_path).unwrap(), b"existing");
        assert_eq!(fs::read(&html_path).unwrap(), b"existing");
        assert_eq!(fs::read(&md_asset).unwrap(), b"previous");
        assert_eq!(fs::read(&html_asset).unwrap(), b"previous");
    };
    for url in [
        "nested/.PLINTH/config.json",
        "nested/.PLINTH/assets/fake.png",
        "nested/.PLINTH/history/old.png",
        "nested/.PLINTH/assets/missing.png",
    ] {
        blocked(url);
    }
    assert!(md("![[nested/.PLINTH/config.json]]").is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(metadata.join("assets/old.png"), root.join("alias.png"))
            .unwrap();
        std::os::unix::fs::symlink(root.join("public.png"), metadata.join("assets/link.png"))
            .unwrap();
        std::fs::hard_link(root.join("public.png"), metadata.join("assets/hard.png")).unwrap();
        blocked("alias.png");
        blocked("nested/.PLINTH/assets/link.png");
        blocked("nested/.PLINTH/assets/hard.png");
    }
    assert_eq!(fs::read(metadata.join("assets/old.png")).unwrap(), png);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn export_blocks_absolute_paths_parent_traversal_and_symlink_escapes() {
    let base = std::env::temp_dir().join(format!("plinth-export-sec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let outside = base.join("outside.png");
    let ws = base.join("ws");
    let notes = ws.join("notes");
    let assets = ws.join("assets");
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::create_dir_all(&assets).unwrap();

    let png_stub = [137u8, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 0];
    std::fs::write(&outside, png_stub).unwrap();
    std::fs::write(assets.join("ok.png"), png_stub).unwrap();

    #[cfg(unix)]
    let _ = std::os::unix::fs::symlink(&outside, notes.join("escape-link.png"));

    let outside_svg = base.join("outside.svg");
    std::fs::write(&outside_svg, r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#).unwrap();
    assert!(
        super::load_illustration(&outside_svg, Some(&notes), Some(&ws), || {
            panic!("an out-of-workspace SVG must not be decoded")
        })
        .is_err()
    );

    let outside_abs = outside.to_string_lossy().replace('\\', "/");
    let source = format!(
        "![Abs]({outside_abs})\n![File](file://{outside_abs})\n![Up](../../outside.png)\n![Js](javascript:alert(1))\n![Link](escape-link.png)\n![Ok](../assets/ok.png)\n![Remote](https://example.com/a.png)\n"
    );

    // 1. With workspace_root = Some(&ws): sibling ../assets/ok.png is allowed; absolute / traversal / escaping symlink / unsafe schemes are blocked and stripped from HTML.
    let html_inline = render_html(
        &source,
        "sec",
        &HtmlExportOptions {
            title: "Sec",
            source_dir: Some(&notes),
            workspace_root: Some(&ws),
            inline_assets: true,
            include_outline: false,
            preserve_line_breaks: false,
            parse_options: Default::default(),
            theme: sample_theme(),
        },
    );
    assert_eq!(html_inline.inlined_images, 1);
    assert!(html_inline.assets.is_empty());
    assert!(
        !html_inline.html.contains("outside.png"),
        "{}",
        html_inline.html
    );
    assert!(
        !html_inline.html.contains("file://"),
        "{}",
        html_inline.html
    );
    assert!(
        !html_inline.html.contains("javascript:"),
        "{}",
        html_inline.html
    );
    assert!(html_inline.html.contains("https://example.com/a.png"));

    let options = HtmlExportOptions {
        title: "Sec",
        source_dir: Some(&notes),
        workspace_root: Some(&ws),
        inline_assets: false,
        include_outline: false,
        preserve_line_breaks: false,
        parse_options: Default::default(),
        theme: sample_theme(),
    };
    std::fs::write(assets.join("Route.md"), "# Route").unwrap();
    let shared = base.join("shared.html");
    write_html_export("[[Route]]", &shared, &options).unwrap();
    let html = std::fs::read_to_string(shared).unwrap();
    assert!(!html.contains("assets/Route.md"));

    let html_ext = render_html(&source, "sec", &options);
    assert_eq!(html_ext.assets.len(), 1);
    assert!(html_ext.assets[0].0.ends_with("ok.png"));
    assert!(!html_ext.html.contains("outside.png"), "{}", html_ext.html);
    assert!(!html_ext.html.contains("file://"), "{}", html_ext.html);
    assert!(!html_ext.html.contains("javascript:"), "{}", html_ext.html);

    let md_bundle = bundle_markdown(
        &source,
        &MarkdownExportOptions {
            source_dir: Some(&notes),
            workspace_root: Some(&ws),
            strip_front_matter: false,
            rewrite_wikilinks: true,
            assets_dir_name: "sec.assets",
        },
    );
    assert_eq!(md_bundle.copied_assets.len(), 1);
    assert!(md_bundle.copied_assets[0].0.ends_with("ok.png"));

    // 2. Without workspace_root (standalone file): even ../assets/ok.png is blocked.
    let standalone = render_html(
        &source,
        "sec",
        &HtmlExportOptions {
            title: "Sec",
            source_dir: Some(&notes),
            workspace_root: None,
            inline_assets: false,
            include_outline: false,
            preserve_line_breaks: false,
            parse_options: Default::default(),
            theme: sample_theme(),
        },
    );
    assert!(standalone.assets.is_empty());

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn markdown_bundle_encodes_spaces_in_image_links_and_resolves_cross_dir_wikilinks() {
    let base = std::env::temp_dir().join(format!(
        "plinth-export-md-spaces-wiki-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    let site_dir = base.join("现场");
    let task_dir = base.join("任务");
    std::fs::create_dir_all(&site_dir).unwrap();
    std::fs::create_dir_all(&task_dir).unwrap();
    std::fs::write(site_dir.join("南桥 示意图.png"), [137u8, 80, 78, 71]).unwrap();
    std::fs::write(site_dir.join("同目录.md"), "# 同目录\n").unwrap();
    std::fs::write(task_dir.join("印刷清单.md"), "# 印刷清单\n").unwrap();
    std::fs::write(task_dir.join("带 空格.md"), "# 带空格\n").unwrap();

    let source = "\
![图](南桥%20示意图.png)
![[南桥 示意图.png|内嵌]]
行内代码 `![不要改](南桥 示意图.png)`。
```markdown
![围栏内不要改](南桥 示意图.png)
```
参见 [[印刷清单]]、[[任务/印刷清单#准备|准备清单]]、[[带 空格]] 与 [[同目录]]。
";
    let out_md = site_dir.join("guide.md");
    let opts = MarkdownExportOptions {
        source_dir: Some(&site_dir),
        workspace_root: Some(&base),
        strip_front_matter: false,
        rewrite_wikilinks: true,
        assets_dir_name: "guide.assets",
    };
    let written = write_markdown_bundle(source, &out_md, &opts).unwrap();

    // 磁盘文件名保留真实空格，Markdown 链接路径编码为 `%20`。
    assert!(site_dir.join("guide.assets/南桥 示意图.png").is_file());
    assert!(
        written
            .markdown
            .contains("![图](./guide.assets/南桥%20示意图.png)"),
        "{}",
        written.markdown
    );
    assert!(
        written
            .markdown
            .contains("![内嵌](./guide.assets/南桥%20示意图.png)"),
        "{}",
        written.markdown
    );
    // 行内代码与围栏代码块中的图片语法不被改写。
    assert!(written.markdown.contains("`![不要改](南桥 示意图.png)`"));
    assert!(
        written
            .markdown
            .contains("```markdown\n![围栏内不要改](南桥 示意图.png)\n```")
    );
    // 同目录二次覆盖导出不得把第 1 步生成的 `./guide.assets/...` 重复打包成 `-2.png`。
    let second = write_markdown_bundle(source, &out_md, &opts).unwrap();
    assert!(!site_dir.join("guide.assets/南桥 示意图-2.png").exists());
    assert_eq!(second.markdown, written.markdown);
    // 跨目录双链准确计算相对路径。
    assert!(
        written.markdown.contains("[印刷清单](../任务/印刷清单.md)"),
        "{}",
        written.markdown
    );
    assert!(
        written
            .markdown
            .contains("[准备清单](../任务/印刷清单.md#准备)"),
        "{}",
        written.markdown
    );
    assert!(
        written.markdown.contains("[带 空格](../任务/带%20空格.md)"),
        "{}",
        written.markdown
    );
    assert!(
        written.markdown.contains("[同目录](./同目录.md)"),
        "{}",
        written.markdown
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn html_export_emits_custom_document_style_css() {
    use super::html::*;
    let mut style = HtmlDocumentStyle {
        custom: true,
        heading_font: Some("\"Georgia\", serif".into()),
        quote_style: HtmlQuoteStyle::Tinted,
        table_style: HtmlTableStyle::Horizontal,
        table_outer_border_width: 2.0,
        table_header_border_width: 1.0,
        table_inner_border_width: 0.0,
        list_bullet: HtmlListBullet::Ring,
        list_ordered_mono: true,
        inline_code_border_width: 1.0,
        inline_code_border: Some("#cbd5e1".into()),
        mark_bg: Some("#fef08a".into()),
        mark_color: Some("#1f2328".into()),
        ..HtmlDocumentStyle::default()
    };
    style.headings[0].badge = HtmlHeadingBadge::Prefix;
    style.headings[0].badge_bg = Some("#dbeafe".into());
    style.headings[0].letter_spacing = Some(0.05);

    let mut theme = sample_theme();
    theme.style = style;
    let rendered = render_html(
        "# Title\n\n> Quote\n\n| A | B |\n| - | - |\n| 1 | 2 |\n",
        "styled",
        &HtmlExportOptions {
            title: "Styled",
            source_dir: None,
            workspace_root: None,
            inline_assets: true,
            include_outline: false,
            preserve_line_breaks: false,
            parse_options: Default::default(),
            theme,
        },
    );
    let html = rendered.html;
    assert!(
        html.contains("--heading-font: \"Georgia\", serif;"),
        "{html}"
    );
    assert!(html.contains("h1::before { content: \"H1\";"), "{html}");
    assert!(html.contains("letter-spacing: 0.050em;"), "{html}");
    assert!(html.contains("border-top: 2.0px solid"), "{html}");
    assert!(html.contains("border-bottom: 1.0px solid"), "{html}");
    assert!(html.contains("ul { list-style-type: circle; }"), "{html}");
    assert!(
        html.contains("ol > li::marker { font-family: var(--code-font); }"),
        "{html}"
    );
    assert!(html.contains("border: 1.0px solid #cbd5e1;"), "{html}");
    assert!(html.contains("background: #fef08a;"), "{html}");
    assert!(
        html.contains("text-decoration: underline;"),
        "default HTML link style should underline links: {html}"
    );
}

#[test]
fn document_structure_survives_preview_and_export() {
    use crate::markdown::{Block, ParseOptions, parse_with_options};
    use pulldown_cmark::{Event, Tag, TagEnd};
    let opts = ParseOptions::default();
    let empty_map = "---\n{}\n---\n正文";
    assert!(parse_with_options(empty_map, opts).properties.is_some());
    for (src, rules) in [("---\n---\n", 2), ("---\nFoo\n---\nBar\n---\nBaz\n", 1)] {
        let md = parse_with_options(src, opts);
        assert!(md.properties.is_none());
        let (title, events) = super::html::document_events(src, opts);
        assert!(title.is_none());
        assert_eq!(events.filter(|e| matches!(e, Event::Rule)).count(), rules);
    }
    let (title, events) = super::html::document_events("---\ntitle: 计划\n---\n正文", opts);
    assert_eq!(title.as_deref(), Some("计划"));
    assert!(
        events
            .filter_map(|e| match e {
                Event::Text(t) => Some(t.to_string()),
                _ => None,
            })
            .eq(["正文"])
    );

    let src = "1. ```\n   foo\n   ```\n\n   bar\n";
    let md = parse_with_options(src, opts);
    assert!(matches!(md.blocks.as_slice(), [Block::List(Some(1), _)]));
    let (_, events) = super::html::document_events(src, opts);
    let mut item = false;
    let mut body = Vec::new();
    for event in events {
        match event {
            Event::Start(Tag::Item) => item = true,
            Event::End(TagEnd::Item) => item = false,
            Event::Text(t) => {
                assert!(item);
                body.push(t.trim().to_owned());
            }
            _ => {}
        }
    }
    assert_eq!(body, ["foo", "bar"]);
}

#[test]
fn disabled_callouts_preserve_the_marker_in_the_source_and_in_html() {
    use crate::markdown::{Block, ParseOptions, parse_with_options};
    let src = "> [!NOTE]\n> 说明\n";
    for opts in [
        ParseOptions {
            strict_mode: true,
            ..Default::default()
        },
        ParseOptions {
            callouts: false,
            ..Default::default()
        },
    ] {
        let md = parse_with_options(src, opts);
        let [Block::Quote(None, blocks)] = md.blocks.as_slice() else {
            panic!("{:?}", md.blocks)
        };
        assert!(matches!(blocks.first(), Some(Block::Paragraph(p)) if p.text.contains("[!NOTE]")));
        let (_, events) = super::html::document_events(src, opts);
        let mut html = String::new();
        pulldown_cmark::html::push_html(&mut html, events);
        assert!(html.contains("[!NOTE]"), "{html}");
    }
}

#[test]
fn body_rules_after_a_header_are_exported_as_markdown_content() {
    let style = sample_rich_style();
    for prefix in ["", "\n引言\n\n"] {
        let src =
            format!("---\ntitle: 文件属性\n---\n{prefix}---\ntitle: 正文中的键值对\n\n---\n尾声");
        let (title, events) = super::html::document_events(&src, Default::default());
        assert_eq!(title.as_deref(), Some("文件属性"));
        let mut html = String::new();
        pulldown_cmark::html::push_html(&mut html, events);
        let (plain, rich) = render_rich_html(&src, &style);
        for output in [&html, &rich, &plain] {
            assert!(output.contains("正文中的键值对"), "{output}");
            assert!(!output.contains("文件属性"));
        }
        assert_eq!(html.matches("<hr").count(), 2, "{html}");
    }
}

#[test]
fn body_rules_opened_with_a_blank_line_keep_fields_in_the_body() {
    for nl in ["\n", "\r\n"] {
        for gap in ["", "  ", "\t"] {
            let src = format!("---\n{gap}\ntitle: 普通文字\n\n---\n\n收尾").replace('\n', nl);
            let (title, events) = super::html::document_events(&src, Default::default());
            assert!(title.is_none());
            let mut html = String::new();
            pulldown_cmark::html::push_html(&mut html, events);
            assert!(html.contains("title: 普通文字"));
            assert_eq!(html.matches("<hr").count(), 2);
            assert_eq!(super::split_front_matter(&src).1, src);
            assert!(crate::markdown::parse(&src).properties.is_none());
        }
    }
}

#[test]
fn portable_and_file_html_agree_on_bare_links_and_email_boundaries() {
    let style = sample_rich_style();
    let source = "联系a.b+tag@host.test，或 <explicit@example.net>。mailto:editor@host.test，xmpp:reader@lab.test/desk@lab.test。\n\n见www.example.net?a=1&lang; 和 https://localhost:8080/?x=y&k=3。\n\n`hidden@site.test` [www.wrapped.test](/go) $math@mail.test$\n\n```\nwww.code.example\n```\n";
    for autolink in [true, false] {
        let parse_options = crate::markdown::ParseOptions {
            autolink,
            ..Default::default()
        };
        let html = sample_file_html(source, parse_options);
        let (plain, rich) =
            super::rich_html::render_rich_html_with_options(source, &style, parse_options);
        assert!(plain.contains("a.b+tag@host.test"));
        for out in [&html, &rich] {
            for target in [
                "mailto:a.b+tag@host.test",
                "mailto:editor@host.test",
                "http://www.example.net?a=1",
                "https://localhost:8080/?x=y&amp;k=3",
            ] {
                assert_eq!(
                    out.matches(&format!("href=\"{target}\"")).count(),
                    usize::from(autolink),
                    "{target} {autolink}"
                );
            }
            assert!(out.contains("xmpp:reader@lab.test/desk@lab.test"));
            for target in ["/go", "mailto:explicit@example.net"] {
                assert_eq!(
                    out.matches(&format!("href=\"{target}\"")).count(),
                    1,
                    "{target}"
                );
            }
            for bad in [
                "http://www.code.example",
                "http://www.wrapped.test",
                "mailto:hidden",
                "mailto:math",
                "mailto:mailto:",
                "href=\"xmpp:",
                "mailto:reader@",
                "mailto:desk@",
            ] {
                assert!(!out.contains(bad), "{bad}");
            }
        }
    }
}

#[test]
fn autolink_respects_existing_markup_and_literal_angle_pairs() {
    let input = r#"<test\+word@domain.test> < https://abc.example > <a href="/note">www.nested.example</a> <https://ok.test> outside@example.test"#;
    let mut out = String::new();
    pulldown_cmark::html::push_html(
        &mut out,
        super::html::document_events(input, Default::default()).1,
    );
    assert_eq!(out.matches("href=").count(), 3, "{out}");
    assert!(out.contains("href=\"/note\">www.nested.example</a>"));
    assert!(out.contains("mailto:outside@example.test"));
    assert!(out.contains("href=\"https://ok.test\""));
}

#[test]
fn html_export_outline_generates_nested_sidebar_deduplicated_anchors_and_responsive_print_css() {
    let source = "\
[TOC]

# Guide

### Skipped Detail

## Setup

## Setup

## 🎉

## 🎉

## `Vec<T>` & $x_1$ <script>

~~~md
# Not a heading
~~~

> # Quoted heading

## %%hidden%%
";
    let mut theme = sample_theme();
    theme.style.custom = true;
    theme.style.list_bullet = super::html::HtmlListBullet::Diamond;
    let rendered = render_html(
        source,
        "guide",
        &HtmlExportOptions {
            title: "Guide",
            source_dir: None,
            workspace_root: None,
            inline_assets: true,
            include_outline: true,
            preserve_line_breaks: false,
            parse_options: Default::default(),
            theme,
        },
    );
    let html = &rendered.html;
    assert!(html.contains("<body class=\"has-toc\">"), "{html}");
    assert!(html.contains("<nav class=\"toc\""), "{html}");
    assert!(html.contains("id=\"plinth-toc-toggle\""), "{html}");
    assert!(!html.contains("<script>"), "{html}");

    for id in [
        "guide",
        "skipped-detail",
        "setup",
        "setup-1",
        "section",
        "section-1",
    ] {
        assert!(html.contains(&format!("id=\"{id}\"")), "missing id {id}");
        assert!(
            html.contains(&format!("href=\"#{id}\"")),
            "missing toc href #{id}"
        );
    }

    // Inline [TOC] and left sidebar share the exact same deduplicated anchor IDs.
    let (before_main, after_main) = html.split_once("<main").unwrap();
    let nav = before_main.split_once("<nav class=\"toc\"").unwrap().1;
    assert!(nav.contains("href=\"#setup-1\""), "{nav}");
    assert!(after_main.contains("href=\"#setup-1\""), "{after_main}");
    assert!(after_main.contains("href=\"#section-1\""), "{after_main}");

    // Fenced code, blockquote headings and comment-only headings are excluded from TOC.
    assert!(!nav.contains("Not a heading"), "{nav}");
    assert!(!nav.contains("Quoted heading"), "{nav}");
    assert!(!nav.contains("hidden"), "{nav}");

    // Special characters in headings are escaped in TOC text and raw tags are excluded.
    assert!(nav.contains("Vec&lt;T&gt; &amp; x_1"), "{nav}");
    assert!(!nav.contains("<script>"), "{nav}");

    // Custom theme bullets are overridden by `.toc ul` rules defined after custom_css.
    let diamond_pos = html.find("list-style-type: \"◆ \"").unwrap();
    let toc_reset_pos = html.find(".toc ul {\n  list-style: none;").unwrap();
    assert!(toc_reset_pos > diamond_pos, "{html}");

    // Narrow-screen collapse and print hiding rules exist.
    assert!(html.contains("@media (max-width: 900px)"), "{html}");
    assert!(
        html.contains(".toc-toggle:checked ~ .toc-list { display: block; }"),
        "{html}"
    );
    assert!(
        html.contains(".toc { display: none !important; }"),
        "{html}"
    );
}

#[test]
fn html_export_outline_keeps_single_column_layout_without_headings() {
    let source = "Paragraph only.\n\n```md\n# Fake heading\n```\n\n> # Quoted\n\n## %%draft%%\n";
    let rendered = render_html(
        source,
        "plain",
        &HtmlExportOptions {
            title: "Plain",
            source_dir: None,
            workspace_root: None,
            inline_assets: true,
            include_outline: true,
            preserve_line_breaks: false,
            parse_options: Default::default(),
            theme: sample_theme(),
        },
    );
    assert!(
        !rendered.html.contains("class=\"has-toc\""),
        "{}",
        rendered.html
    );
    assert!(
        !rendered.html.contains("class=\"toc\""),
        "{}",
        rendered.html
    );
    assert!(
        rendered.html.contains("<body>\n<main dir=\"auto\">"),
        "{}",
        rendered.html
    );
}

#[test]
fn html_does_not_assume_english_for_unlabelled_notes() {
    let html = sample_file_html("# 周报", Default::default());
    assert!(html.contains("<html>"));
}
