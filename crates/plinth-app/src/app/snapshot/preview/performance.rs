use super::*;

#[test]
fn oversized_markdown_edit_defers_full_parse_even_if_the_last_parse_was_fast() {
    let text = "- 一段常见的 Markdown 列表内容\n".repeat(4_000);
    let (mut app, dir) = live_doc("md-inline-budget", &text);
    put_caret(&mut app, "列表", true);
    let revision = app.preview.markdown.parsed_revision();
    app.preview.markdown.cost = Some(std::time::Duration::ZERO);

    app.run(plinth_editor::Command::Insert("字".into()));
    let edited = app.editor.active().unwrap().revision;
    assert_ne!(revision, Some(edited));
    assert!(!app.parse_markdown_inline());
    assert_eq!(app.preview.markdown.parsed_revision(), revision);

    app.wait_for_markdown();
    assert_eq!(app.preview.markdown.parsed_revision(), Some(edited));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 不变量 18：全格式实战样稿（`testdata/markdown/epidemic-modeling/index.md`，只读副本）
/// 必须覆盖全部核心 Markdown 格式，并在完整滚动与点击/光标查询下零崩溃、几何稳定。
#[test]
fn invariant_18_showcase_document_format_coverage_and_stability() {
    use plinth_preview::markdown::{Block, Style, parse};

    let showcase = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/markdown/epidemic-modeling/index.md");
    let Ok(content) = std::fs::read_to_string(&showcase) else {
        return;
    };

    let parsed = parse(&content);
    assert!(
        parsed.properties.is_some(),
        "样稿应包含 YAML frontmatter 属性"
    );

    #[derive(Default)]
    struct Seen {
        headings: u8,
        tables: usize,
        code: usize,
        mermaid: usize,
        display_math: usize,
        inline_math: usize,
        quotes: usize,
        lists: usize,
        footnotes: usize,
        links: usize,
        images: usize,
    }
    fn scan_inline(inline: &plinth_preview::markdown::Inline, seen: &mut Seen) {
        if !inline.links.is_empty() {
            seen.links += inline.links.len();
        }
        if !inline.images.is_empty() {
            seen.images += inline.images.len();
        }
        if inline.runs.iter().any(|r| r.style.has(Style::MATH)) {
            seen.inline_math += 1;
        }
    }
    fn walk(blocks: &[Block], seen: &mut Seen) {
        for b in blocks {
            match b {
                Block::Heading(lvl, inline) => {
                    seen.headings |= 1u8 << (*lvl).clamp(1, 6);
                    scan_inline(inline, seen);
                }
                Block::Paragraph(inline) => scan_inline(inline, seen),
                Block::Table(_, rows, _) => {
                    seen.tables += 1;
                    for r in rows {
                        for c in r {
                            scan_inline(c, seen);
                        }
                    }
                }
                Block::Code { lang, .. } => {
                    seen.code += 1;
                    if lang == "mermaid" {
                        seen.mermaid += 1;
                    }
                }
                Block::Math(..) => seen.display_math += 1,
                Block::Quote(_, inner) => {
                    seen.quotes += 1;
                    walk(inner, seen);
                }
                Block::List(_, items) => {
                    seen.lists += 1;
                    for it in items {
                        walk(&it.blocks, seen);
                    }
                }
                Block::Footnote(_, inner) => {
                    seen.footnotes += 1;
                    walk(inner, seen);
                }
                Block::Details {
                    summary, blocks, ..
                } => {
                    scan_inline(summary, seen);
                    walk(blocks, seen);
                }
                Block::Rule(_) => {}
            }
        }
    }
    let mut seen = Seen::default();
    walk(&parsed.blocks, &mut seen);
    assert!(seen.headings.count_ones() >= 3, "样稿应覆盖至少 3 级标题");
    assert!(seen.tables >= 1, "样稿应包含表格");
    assert!(
        seen.code >= 1 && seen.mermaid >= 1,
        "样稿应包含代码块与 Mermaid 图"
    );
    assert!(
        seen.display_math >= 1 && seen.inline_math >= 1,
        "样稿应包含块级与行内公式"
    );
    assert!(seen.quotes >= 1, "样稿应包含引用/提示块");
    assert!(seen.lists >= 1, "样稿应包含列表");
    assert!(seen.footnotes >= 1, "样稿应包含脚注");
    assert!(seen.links >= 1, "样稿应包含链接");

    let (mut app, dir) = live_doc("inv-18-showcase", &content);
    settle(&mut app);
    let height = app.preview.markdown.height;
    assert!(height > 1000.0, "样稿排版高度过小: {height}");
    let step = (app.preview.markdown.area.h * 0.8).max(300.0);
    let mut y = 0.0;
    while y < height {
        app.scroll_markdown_to(y);
        paint(&mut app);
        y += step;
    }
    app.scroll_markdown_to(0.0);
    paint(&mut app);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(
        !laid.anchor_positions().is_empty(),
        "样稿排版应生成标题锚点表"
    );
    if let Some(at) = content.find("仓室模型（compartmental model）") {
        assert!(
            laid.caret_point(at).is_some(),
            "样稿正文中西文混排处应可定位光标"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}
