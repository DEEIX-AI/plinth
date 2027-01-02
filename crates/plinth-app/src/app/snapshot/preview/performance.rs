use super::*;

#[test]
fn preview_reuses_opaque_paper_without_changing_pixels() {
    let (mut app, _dir) = live_doc("preview-paper", "# 预览\n\n正文");
    for mode in [PreviewMode::Preview, PreviewMode::Split] {
        app.set_preview_mode(mode);
        paint(&mut app);
        let mut renderer = app.frame.renderer.take().unwrap();
        let split = mode == PreviewMode::Split;
        let area = if split {
            app.layout.split
        } else {
            app.layout.editor
        };
        assert!(area.w > 0.0 && area.h > 0.0);
        let original = app.palette.clone();
        let opaque = original.editor_bg;
        for (target, color, needs_fill) in [
            (area, opaque, false),
            (area, opaque.alpha(0.5), true),
            (
                plinth_render::Rect {
                    w: area.w / 2.0,
                    ..area
                },
                opaque,
                true,
            ),
        ] {
            let mut base = original.base;
            base.editor_bg = color;
            app.palette =
                crate::theme::Palette::resolve(base, app.theme_variant(), &app.theme.active.layout);
            let mut draw = |reference: bool| {
                app.declare_base(&mut renderer);
                renderer.draw(|frame| {
                    frame.base(&crate::view::base(&app));
                    if split {
                        frame.rect(area, app.palette.editor_bg);
                    }
                    if reference {
                        frame.rect(target, color);
                    } else {
                        assert_eq!(
                            crate::view::preview::background(&app, frame, target),
                            needs_fill
                        );
                    }
                });
                renderer.image().unwrap().pixels.clone()
            };
            assert!(draw(true) == draw(false));
        }
        app.palette = original;
        app.frame.renderer = Some(renderer);
    }
}

#[test]
fn oversized_markdown_edit_defers_full_parse_even_if_the_last_parse_was_fast() {
    let text = "- 一段常见的 Markdown 列表内容\n".repeat(4_000);
    let (mut app, dir) = live_doc("md-inline-budget", &text);
    put_caret(&mut app, "列表", true);
    let revision = app.preview.markdown.session.checked_revision;
    app.preview.markdown.cost = Some(std::time::Duration::ZERO);

    app.run(plinth_editor::Command::Insert("字".into()));
    let edited = app.editor.active().unwrap().revision;
    assert_ne!(revision, Some(edited));
    assert!(!app.parse_markdown_inline());
    assert_eq!(app.preview.markdown.session.checked_revision, revision);

    app.wait_for_markdown();
    assert_eq!(app.preview.markdown.session.checked_revision, Some(edited));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 保持段落长度、换行和最后一段可预测，覆盖十进制 18 MB 和二进制 32 MiB。
fn prose_app(name: &str, size: usize) -> (App, PathBuf, std::time::Instant) {
    let dir = empty_folder(name);
    let path = dir.join("book.md");
    let body = "沿途的观察与记录，整理成普通正文。".repeat(14);
    let mut text = String::with_capacity(size);
    for i in 1.. {
        // 避免所有段落完全相同而只测到缓存命中。
        let paragraph = if i % 20 == 0 {
            format!("## 章节 {i}\n\n")
        } else {
            format!("{body}{i}\n\n")
        };
        if text.len() + paragraph.len() > size {
            break;
        }
        text.push_str(&paragraph);
    }
    text.push_str(&"x".repeat(size - text.len()));
    std::fs::write(&path, text).unwrap();
    let started = std::time::Instant::now();
    let mut app = app_with(&path, false);
    app.set_preview_mode(PreviewMode::Preview);
    (app, dir, started)
}

#[test]
fn large_markdown_edits_obey_the_same_mark_limit_as_reopening() {
    use plinth_editor::Command;
    let dir = empty_folder("markdown-edit-budget");
    let path = dir.join("note.md");
    // 17,301,504 字节，距全文标记上限只差一个冒号。
    let mut source = format!("{}::\n\n", "a".repeat(260)).repeat(65_536);
    source.replace_range(260..261, "a");
    std::fs::write(&path, &source).unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(PreviewMode::Preview);
    app.wait_for_markdown();
    for text in ["字", ":"] {
        app.editor
            .active_mut()
            .unwrap()
            .execute(Command::Insert(text.into()), 10, 4);
        assert!(app.parse_markdown_inline(), "ordinary input stays local");
    }
    app.editor
        .active_mut()
        .unwrap()
        .execute(Command::Insert(":".into()), 10, 4);
    assert!(!app.parse_markdown_inline());
    app.wait_for_markdown();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.preview_mode(), PreviewMode::Source);
    assert!(doc.is_dirty());
    assert_eq!(doc.text_range(0, 3).unwrap(), "字::");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn large_markdown_rejection_preserves_edits_undo_and_view_preference() {
    use plinth_editor::Command;

    let (mut app, dir, _) = prose_app("markdown-budget", 18_000_000);
    let preferred = app.preferred_markdown_mode();
    app.wait_for_markdown();
    assert!(app.markdown_live());
    assert_eq!(
        app.preview.markdown.session.parsed.as_ref().unwrap().len,
        18_000_000
    );

    // 小改动仍然允许编辑。随后粘贴一行超长内容，不能沿用旧版的准入结果。
    let doc = app.editor.active_mut().unwrap();
    doc.execute(Command::Insert("新".into()), 10, 4);
    doc.execute(Command::Paste("x".repeat(20_000)), 10, 4);
    let revision = doc.revision;
    app.wait_for_markdown();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.preview_mode(), PreviewMode::Source);
    assert_eq!(doc.revision, revision);
    assert!(doc.is_dirty() && doc.shows_text());
    assert_eq!(doc.text().rope().unwrap().len_bytes(), 18_020_003);
    assert_eq!(app.preferred_markdown_mode(), preferred);
    app.editor
        .active_mut()
        .unwrap()
        .execute(Command::Undo, 10, 4);
    let doc = app.editor.active().unwrap();
    assert!(doc.is_dirty());
    assert_eq!(doc.text().rope().unwrap().len_bytes(), 18_000_003);
    assert_eq!(doc.text_range(0, 2).unwrap(), "新沿");

    // 在后台复核途中撤销粘贴，旧修订的拒绝结果不能关闭当前预览。
    app.editor
        .active_mut()
        .unwrap()
        .execute(Command::Redo, 10, 4);
    app.set_preview_mode(PreviewMode::Preview);
    app.advance_markdown();
    app.editor
        .active_mut()
        .unwrap()
        .execute(Command::Undo, 10, 4);
    app.wait_for_markdown();
    assert!(app.markdown_live());
    assert!(
        app.preview
            .markdown
            .is_checked(app.editor.active().unwrap())
    );

    // 用户切回源码时立即停止等待，迟到的结果也不能恢复预览。
    app.editor
        .active_mut()
        .unwrap()
        .execute(Command::Redo, 10, 4);
    app.advance_markdown();
    assert!(app.preview.markdown.pending.is_some());
    app.set_preview_mode(PreviewMode::Source);
    app.advance_markdown();
    assert!(app.preview.markdown.pending.is_none());
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Source
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn first_edit_reuses_repeated_offscreen_prose_without_losing_scroll_targets() {
    let source = "# Section\n\nA **bold** word.\n\n".repeat(plinth_richtext::SHED_BLOCKS);
    let (mut app, dir) = live_doc("first-edit-offscreen", &source);
    let middle = plinth_richtext::SHED_BLOCKS;
    let layout = markdown_layout(&app);
    for i in [middle, middle + 1] {
        let block = layout.block_at(i).unwrap();
        assert!(block.is_shed());
        assert!(std::ptr::eq(block, layout.block_at(i + 2).unwrap()));
    }
    app.start_live_editing();
    app.run(plinth_editor::Command::Insert("x".into()));
    settle(&mut app);
    assert_eq!(doc_text(&app), format!("x{source}"));
    let top = markdown_layout(&app).top(middle);
    app.scroll_markdown_to(top);
    settle(&mut app);
    let layout = markdown_layout(&app);
    for i in [middle, middle + 1] {
        assert!(!layout.block_at(i).unwrap().is_shed());
        assert!(layout.block_at(i + 100).unwrap().is_shed());
    }
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn long_prose_yields_on_open_and_preserves_layout_after_edit() {
    let (mut app, dir, _) = prose_app("markdown-prose-first-layout", 1024 * 1024);
    app.wait_for_markdown();
    app.frame.dirty = false;
    paint_once(&mut app);
    assert!(app.frame.dirty);
    assert!(app.preview.markdown.building.is_some());
    assert!(app.preview.markdown.session.layout.is_none());
    while let Some(building) = &app.preview.markdown.building {
        let completed = building.completed_blocks();
        app.frame.dirty = false;
        paint_once(&mut app);
        if let Some(next) = &app.preview.markdown.building {
            assert!(next.completed_blocks() > completed);
            assert!(app.frame.dirty);
        }
    }
    let md = &app.preview.markdown;
    let layout = md.session.layout.as_ref().unwrap();
    assert_eq!(
        layout.block_count(),
        md.session.parsed.as_ref().unwrap().blocks.len()
    );
    let middle = layout.block_count() / 2;
    let tops = layout.tops().to_vec();
    let text = md.full_text().unwrap();
    assert!(layout.block_at(middle).unwrap().is_shed());
    app.scroll_markdown_to(tops[middle]);
    paint_once(&mut app);
    let md = &app.preview.markdown;
    let layout = md.session.layout.as_ref().unwrap();
    assert!(!layout.block_at(middle).unwrap().is_shed());
    assert_eq!(layout.tops(), tops);
    assert!(md.full_text().as_deref() == Some(text.as_str()));
    app.scroll_markdown_to(0.);
    paint_once(&mut app);
    app.run(plinth_editor::Command::Insert("新".into()));
    app.wait_for_markdown();
    paint_once(&mut app);
    assert!(app.preview.markdown.session.layout.is_some());
    assert!(app.preview.markdown.building.is_none());
    assert_eq!(
        app.editor.active().unwrap().text_range(0, 2).unwrap(),
        "新沿"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "manual large-document offscreen layout and input benchmark"]
fn large_markdown_offscreen_layout_and_edit() {
    use std::time::Instant;
    for size in [18_000_000, plinth_editor::markdown_budget::MAX_BYTES] {
        let (mut app, dir, start) = prose_app("markdown-first-layout", size);
        app.wait_for_markdown();
        let parsed = start.elapsed();
        let mut frames = Vec::new();
        loop {
            let tick = Instant::now();
            paint_once(&mut app);
            frames.push(tick.elapsed());
            if app.preview.markdown.building.is_none() {
                break;
            }
            assert!(frames.len() < 10_000, "layout did not converge");
        }
        let md = &app.preview.markdown;
        assert_eq!(
            md.session.layout.as_ref().unwrap().tops().len(),
            md.session.parsed.as_ref().unwrap().blocks.len()
        );
        assert!(frames.len() > 1);
        let drawn = start.elapsed();
        frames.sort_unstable();
        let edit = Instant::now();
        app.run(plinth_editor::Command::Insert("新".into()));
        app.wait_for_markdown();
        let doc = app.editor.active().unwrap();
        assert!(doc.is_dirty());
        assert_eq!(doc.text().rope().unwrap().len_bytes(), size + 3);
        if size == plinth_editor::markdown_budget::MAX_BYTES {
            assert_eq!(doc.preview_mode(), PreviewMode::Source);
        } else {
            assert!(app.markdown_live());
            paint_once(&mut app);
        }
        eprintln!(
            "size={size} parsed={parsed:?} drawn={drawn:?} frames={} p95={:?} max={:?} edit={:?}",
            frames.len(),
            frames[frames.len() * 95 / 100],
            frames.last().unwrap(),
            edit.elapsed()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// 不变量 18：全格式实战样稿（`crates/plinth-markdown/testdata/epidemic-modeling/index.md`，只读副本）
/// 必须覆盖全部核心 Markdown 格式，并在完整滚动与点击/光标查询下零崩溃、几何稳定。
#[test]
fn invariant_18_showcase_document_format_coverage_and_stability() {
    use plinth_preview::markdown::{Block, Style, parse};

    let showcase = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/plinth-markdown/testdata/epidemic-modeling/index.md");
    let content = std::fs::read_to_string(&showcase)
        .unwrap_or_else(|err| panic!("无法读取回归样稿 {}: {err}", showcase.display()));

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

fn image_pixels(app: &App) -> &[u32] {
    &app.frame.renderer.as_ref().unwrap().image().unwrap().pixels
}

#[test]
fn markdown_preview_scroll_blitting_matches_full_redraw_across_triple_buffers() {
    use plinth_config::StatusBarMode;

    let mut body = String::from("# Scroll Blit Test\n\n");
    for i in 0..40 {
        body.push_str(&format!(
            "## Section {i}\n\nParagraph {i} with **bold**, *italic*, `inline_code`, 中文混排内容，and [link](https://example.com/{i}).\n\n> Quote block {i} across multiple words for wrapping coverage.\n\n- List item A ({i})\n- List item B ({i})\n\n```rust\nfn step_{i}() -> usize {{ {i} }}\n```\n\n"
        ));
    }
    let dir = sample_folder("md-scroll-blit-triple");
    let path = dir.join("SCROLL.md");
    std::fs::write(&path, &body).unwrap();

    for mode in [StatusBarMode::Floating, StatusBarMode::Bar] {
        for scale in [SCALE, 1.5f32] {
            let setup = |dir_path: &Path| {
                let mut app = app_with(dir_path, false);
                app.panels.sidebar.legacy_chrome = false;
                app.config.status_bar_mode = Some(mode);
                let palette = app.palette.clone();
                app.frame.renderer = Some(
                    Renderer::offscreen_with_glyphs(
                        SIZE.0,
                        SIZE.1,
                        scale,
                        palette.frame_bg,
                        shared_default_glyphs(),
                    )
                    .with_buffers(3),
                );
                app.pointer.mouse = (-10.0, -10.0);
                app.set_preview_mode(PreviewMode::Preview);
                app.wait_for_markdown();
                app.redraw();
                app.wait_for_markdown();
                app.redraw();
                app
            };

            let mut blitted = setup(&path);
            let mut reference = setup(&path);
            assert_eq!(
                image_pixels(&blitted),
                image_pixels(&reference),
                "initial frame mismatch for mode {mode:?} scale {scale}"
            );

            let mut moved_frames = 0usize;
            for (step, delta) in [-60.0f32, -48.0, -120.0, 36.0, 72.0, -60.0]
                .into_iter()
                .enumerate()
            {
                blitted.scroll_markdown(delta);
                blitted.redraw();
                assert!(
                    matches!(
                        blitted.frame.scroll_snapshot,
                        Some(crate::app::lifecycle::ScrollSnapshot::Markdown(_))
                    ),
                    "expected markdown scroll snapshot at step {step} ({mode:?}, scale {scale})"
                );
                let moved = blitted.frame.renderer.as_ref().unwrap().last_frame_moved();
                if moved {
                    moved_frames += 1;
                }
                if step >= 2 {
                    assert!(
                        moved,
                        "expected scroll blit to execute on step {step} ({mode:?}, scale {scale})"
                    );
                }

                reference.scroll_markdown(delta);
                reference.frame.renderer.as_mut().unwrap().invalidate();
                reference.redraw();

                assert_eq!(
                    image_pixels(&blitted),
                    image_pixels(&reference),
                    "scroll blit mismatch at step {step} delta {delta} ({mode:?}, scale {scale})"
                );
            }
            assert!(
                moved_frames >= 4,
                "expected at least 4 moved frames for {mode:?} scale {scale}, got {moved_frames}"
            );
        }
    }

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn markdown_scroll_blit_invalidates_on_mark_decorations_view_flags_and_property_hover() {
    use plinth_preview::markdown::properties::control::{PropertyControl, RowAction};
    use plinth_richtext::overlay::ControlHandle;
    use plinth_richtext::{ByteOffset, Decoration, DecorationId, DecorationLayer, MarkStyle};

    let mut body = String::from(
        "---\ntitle: Blit Review Test\nstatus: draft\ntags:\n  - rust\n  - perf\n---\n\n",
    );
    for i in 0..35 {
        body.push_str(&format!(
            "## Heading {i}\n\nParagraph {i} with scrollable content and `code_{i}()`.\n\n```rust\nfn item_{i}() -> usize {{ {i} }}\n```\n\n"
        ));
    }
    let dir = sample_folder("md-scroll-blit-invalidation");
    let path = dir.join("REVIEW.md");
    std::fs::write(&path, &body).unwrap();

    let setup = |dir_path: &Path| {
        let mut app = app_with(dir_path, false);
        app.panels.sidebar.legacy_chrome = false;
        app.config.status_bar_mode = Some(plinth_config::StatusBarMode::Floating);
        let palette = app.palette.clone();
        app.frame.renderer = Some(
            Renderer::offscreen_with_glyphs(
                SIZE.0,
                SIZE.1,
                SCALE,
                palette.frame_bg,
                shared_default_glyphs(),
            )
            .with_buffers(3),
        );
        app.pointer.mouse = (-10.0, -10.0);
        app.set_preview_mode(PreviewMode::Preview);
        app.toggle_property_panel();
        app.wait_for_markdown();
        app.redraw();
        app.wait_for_markdown();
        app.redraw();
        app
    };

    let mut blitted = setup(&path);
    let mut reference = setup(&path);

    assert!(
        !blitted.hits.markdown_property_rows.is_empty(),
        "live preview with YAML frontmatter should record markdown_property_rows"
    );
    assert!(
        !blitted.hits.markdown_links.iter().any(|(_, h)| matches!(
            h,
            crate::app::hits::MarkdownHit::Control(ControlHandle::Property(PropertyControl::Row(
                _,
                RowAction::Highlight
            )))
        )),
        "RowAction::Highlight must not register into hits.markdown_links"
    );

    let prime_scroll = |blitted: &mut App, reference: &mut App, deltas: &[f32]| {
        for &delta in deltas {
            blitted.scroll_markdown(delta);
            blitted.redraw();
            reference.scroll_markdown(delta);
            reference.frame.renderer.as_mut().unwrap().invalidate();
            reference.redraw();
        }
        assert!(
            blitted.frame.renderer.as_ref().unwrap().last_frame_moved(),
            "warmed up scroll should execute scroll blit"
        );
    };

    prime_scroll(&mut blitted, &mut reference, &[-8.0, -8.0, -8.0]);

    // 1. Non-widget DecorationKind::Mark mutation must invalidate scroll blitting.
    let p1 = body.find("Paragraph 1").unwrap();
    let mark = Decoration::mark(
        DecorationId(9_001),
        DecorationLayer::Annotation,
        ByteOffset::range(p1..p1 + 11),
        MarkStyle::Background(plinth_render::Color::hex(0x3366ff)),
    );
    blitted
        .preview
        .markdown
        .session
        .decorations
        .upsert(mark.clone());
    reference.preview.markdown.session.decorations.upsert(mark);
    blitted.scroll_markdown(-24.0);
    blitted.redraw();
    reference.scroll_markdown(-24.0);
    reference.frame.renderer.as_mut().unwrap().invalidate();
    reference.redraw();
    assert!(
        !blitted.frame.renderer.as_ref().unwrap().last_frame_moved(),
        "mark decoration change must suppress scroll blit"
    );
    assert_eq!(
        image_pixels(&blitted),
        image_pixels(&reference),
        "pixels after mark decoration + scroll must match full redraw"
    );

    // 2. Markdown view flag change must invalidate scroll blitting.
    prime_scroll(&mut blitted, &mut reference, &[-8.0, -8.0, -8.0]);
    blitted.config.markdown_code_line_numbers = Some(true);
    reference.config.markdown_code_line_numbers = Some(true);
    blitted.scroll_markdown(-24.0);
    blitted.redraw();
    reference.scroll_markdown(-24.0);
    reference.frame.renderer.as_mut().unwrap().invalidate();
    reference.redraw();
    assert!(
        !blitted.frame.renderer.as_ref().unwrap().last_frame_moved(),
        "layout flag change must suppress scroll blit"
    );
    assert_eq!(
        image_pixels(&blitted),
        image_pixels(&reference),
        "pixels after view flag change + scroll must match full redraw"
    );

    // 3. Hovering inside a YAML property row must prevent stale hover highlight across scroll blit.
    prime_scroll(&mut blitted, &mut reference, &[32.0, 24.0, 24.0]);
    let row_rect = blitted
        .hits
        .markdown_property_rows
        .first()
        .copied()
        .expect("property row visible after scrolling back near top");
    let hover_pt = (row_rect.x + row_rect.w * 0.5, row_rect.y + row_rect.h * 0.5);
    blitted.pointer.mouse = hover_pt;
    reference.pointer.mouse = hover_pt;
    blitted.scroll_markdown(-16.0);
    blitted.redraw();
    reference.scroll_markdown(-16.0);
    reference.frame.renderer.as_mut().unwrap().invalidate();
    reference.redraw();
    assert!(
        !blitted.frame.renderer.as_ref().unwrap().last_frame_moved(),
        "hovering property row before/after scroll must suppress scroll blit"
    );
    assert_eq!(
        image_pixels(&blitted),
        image_pixels(&reference),
        "pixels after property row hover + scroll must match full redraw"
    );

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn first_open_markdown_note_renders_local_images_on_initial_frame_without_blank_gap() {
    use crate::app::preview::markdown::ImageSlot;

    let dir = sample_folder("md-first-frame-images");
    let blue_bytes = [20u8, 90, 220, 255].repeat(240 * 140);
    let green_bytes = [30u8, 170, 70, 255].repeat(240 * 140);
    let first_png = plinth_editor::paste::encode_png(240, 140, &blue_bytes).unwrap();
    let second_png = plinth_editor::paste::encode_png(240, 140, &green_bytes).unwrap();
    let first_path = dir.join("first.png");
    let second_path = dir.join("second.png");
    std::fs::write(&first_path, first_png).unwrap();
    std::fs::write(&second_path, second_png).unwrap();

    let md_path = dir.join("FIRST.md");
    std::fs::write(
        &md_path,
        "# First Frame\n\n![one](first.png)\n\nBetween images.\n\n![two](second.png)\n",
    )
    .unwrap();

    let mut app = app_with(&md_path, false);
    app.panels.sidebar.legacy_chrome = false;
    let palette = app.palette.clone();
    app.frame.renderer = Some(Renderer::offscreen_with_glyphs(
        SIZE.0,
        SIZE.1,
        SCALE,
        palette.frame_bg,
        shared_default_glyphs(),
    ));
    app.pointer.mouse = (-10.0, -10.0);
    app.set_preview_mode(PreviewMode::Preview);
    // Single frame only — no background settle loop.
    app.redraw();

    assert_eq!(app.hits.markdown_images.len(), 2);
    for img in &app.hits.markdown_images {
        assert!(
            img.rect.w > 50.0 && img.rect.h > 50.0,
            "expected preprobed image bounds on first frame, got {:?}",
            img.rect
        );
    }

    for path in [&first_path, &second_path] {
        let canon = plinth_editor::canonical_path(path);
        assert!(
            matches!(
                app.preview.markdown.images.get(&canon),
                Some(ImageSlot::Ready { pixels, .. }) if !pixels.is_empty()
            ),
            "expected resident pixels on initial frame for {}",
            canon.display()
        );
    }

    // Verify rendered framebuffer pixels inside both images are blue/green (0xAARRGGBB), not paper background.
    let renderer = app.frame.renderer.as_ref().unwrap();
    let frame = renderer.image().unwrap();
    for (img_idx, (exp_r, exp_g, exp_b)) in [(20u32, 90u32, 220u32), (30, 170, 70)]
        .into_iter()
        .enumerate()
    {
        let img_rect = app.hits.markdown_images[img_idx].rect;
        let px = ((img_rect.x + img_rect.w * 0.5) * SCALE).round() as usize;
        let py = ((img_rect.y + img_rect.h * 0.5) * SCALE).round() as usize;
        let argb = frame.pixels[py * frame.width as usize + px];
        let (r, g, b) = ((argb >> 16) & 0xff, (argb >> 8) & 0xff, argb & 0xff);
        assert!(
            r.abs_diff(exp_r) <= 2 && g.abs_diff(exp_g) <= 2 && b.abs_diff(exp_b) <= 2,
            "expected first-frame image {img_idx} color ~({exp_r}, {exp_g}, {exp_b}) at ({px}, {py}), got ({r}, {g}, {b}) [0x{argb:08x}]"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scrolling_across_markdown_images_retains_lru_pixels_and_keeps_scroll_blitting_active() {
    use crate::app::preview::markdown::ImageSlot;

    let dir = sample_folder("md-scroll-images-lru");
    let mut img_paths = Vec::new();
    for (idx, color) in [
        [200u8, 60, 60, 255],
        [60, 180, 75, 255],
        [50, 120, 215, 255],
        [190, 140, 40, 255],
    ]
    .into_iter()
    .enumerate()
    {
        let raw = color.repeat(320 * 220);
        let png = plinth_editor::paste::encode_png(320, 220, &raw).unwrap();
        let path = dir.join(format!("img_{idx}.png"));
        std::fs::write(&path, png).unwrap();
        img_paths.push(plinth_editor::canonical_path(&path));
    }

    let mut body = String::from("# Scroll Images Test\n\n");
    for i in 0..16 {
        body.push_str(&format!(
            "Paragraph {i} with steady prose for scroll height and stationary cursor coverage.\n\n"
        ));
        if i % 4 == 2 {
            let img_idx = i / 4;
            body.push_str(&format!("![img_{img_idx}](img_{img_idx}.png)\n\n"));
        }
    }
    let path = dir.join("IMAGES.md");
    std::fs::write(&path, &body).unwrap();

    let setup = |dir_path: &Path| {
        let mut app = app_with(dir_path, false);
        app.panels.sidebar.legacy_chrome = false;
        let palette = app.palette.clone();
        app.frame.renderer = Some(
            Renderer::offscreen_with_glyphs(
                SIZE.0,
                SIZE.1,
                SCALE,
                palette.frame_bg,
                shared_default_glyphs(),
            )
            .with_buffers(3),
        );
        app.set_preview_mode(PreviewMode::Preview);
        app.toggle_property_panel();
        app.wait_for_markdown();
        app.redraw();
        app.wait_for_markdown();
        app.redraw();
        let area = app.preview.markdown.area;
        let hover_pt = (area.x + area.w * 0.5, area.y + area.h * 0.5);
        app.pointer.cursor_inside = true;
        app.on_mouse_move(hover_pt.0, hover_pt.1);
        app.redraw();
        app.wait_for_markdown();
        app.redraw();
        app
    };

    let mut blitted = setup(&path);
    let mut reference = setup(&path);

    let mut moved_frames = 0usize;
    let steps = [
        -90.0f32, -90.0, -90.0, -90.0, -90.0, -90.0, -90.0, -90.0, -90.0, -90.0, -90.0, -90.0,
        90.0, 90.0, 90.0, 90.0,
    ];
    for (step, delta) in steps.into_iter().enumerate() {
        blitted.scroll_markdown(delta);
        blitted.redraw();
        assert!(
            matches!(
                blitted.frame.scroll_snapshot,
                Some(crate::app::lifecycle::ScrollSnapshot::Markdown(_))
            ),
            "expected markdown scroll snapshot across images at step {step}"
        );
        let moved = blitted.frame.renderer.as_ref().unwrap().last_frame_moved();
        if moved {
            moved_frames += 1;
        }
        if step >= 2 {
            assert!(
                moved,
                "expected scroll blit to execute across images on step {step}"
            );
        }

        reference.scroll_markdown(delta);
        reference.frame.renderer.as_mut().unwrap().invalidate();
        reference.redraw();

        assert_eq!(
            image_pixels(&blitted),
            image_pixels(&reference),
            "scroll blit mismatch across images at step {step} delta {delta}"
        );

        blitted.wait_for_markdown();
        reference.wait_for_markdown();
    }

    assert!(
        moved_frames >= 13,
        "expected >= 13 moved frames across 16 scroll steps, got {moved_frames}"
    );
    assert!(
        matches!(
            blitted.preview.markdown.images.get(&img_paths[0]),
            Some(ImageSlot::Ready { pixels, .. }) if !pixels.is_empty()
        ),
        "expected LRU-cached pixels retained after scrolling past img_0"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn developer_mode_tracks_ime_commits_but_excludes_preedit_and_panel_refreshes() {
    use winit::event::Ime;
    let (mut app, _dir) = live_doc("developer-ime", "# Performance\n\nText");
    app.config.ui_developer_mode = Some(true);
    app.redraw();
    app.track_editor_input(|app| app.on_ime(Ime::Preedit("zi".into(), None)));
    app.redraw();
    assert_eq!(app.frame.monitor.as_ref().unwrap().input(), None);
    app.track_editor_input(|app| app.on_ime(Ime::Commit("字".into())));
    app.redraw();
    let monitor = app.frame.monitor.as_ref().unwrap();
    assert!(monitor.input().is_some());
    let count = monitor.samples().len();
    app.request_damage_redraw(app.performance_bounds().unwrap());
    app.redraw();
    assert_eq!(app.frame.monitor.as_ref().unwrap().samples().len(), count);
}

#[test]
fn developer_mode_does_not_leave_panel_pixels_behind_when_scrolling() {
    let dir = sample_folder("developer-scroll");
    let path = dir.join("perf.md");
    std::fs::write(
        &path,
        "## Scroll test\n\nReadable Markdown content.\n\n".repeat(80),
    )
    .unwrap();
    let mut app = app_with(&path, true);
    app.panels.sidebar.legacy_chrome = false;
    app.frame.renderer = Some(
        Renderer::offscreen_with_glyphs(
            SIZE.0,
            SIZE.1,
            SCALE,
            app.palette.frame_bg,
            shared_default_glyphs(),
        )
        .with_buffers(3),
    );
    app.config.ui_developer_mode = Some(true);
    app.pointer.mouse = (-10.0, -10.0);
    app.set_preview_mode(PreviewMode::Preview);
    app.wait_for_markdown();
    app.redraw();
    app.wait_for_markdown();
    app.redraw();
    let panel = app.performance_bounds().unwrap();
    for delta in [-60.0, -48.0, -120.0, 36.0, 72.0, 60.0] {
        app.scroll_markdown(delta);
        app.redraw();
    }
    let renderer = app.frame.renderer.as_mut().unwrap();
    assert!(renderer.last_frame_moved());
    let monitor = app.frame.monitor.as_ref().unwrap();
    assert!(monitor.reused > 0 && monitor.reused <= monitor.scroll_frames);
    let scrolled = renderer.image().unwrap().pixels.clone();
    renderer.invalidate();
    app.redraw();
    let full = app.frame.renderer.as_ref().unwrap().image().unwrap();
    let width = full.width as usize;
    for (index, (actual, expected)) in scrolled.iter().zip(&full.pixels).enumerate() {
        if actual != expected {
            let x = (index % width) as f32 / SCALE;
            let y = (index / width) as f32 / SCALE;
            assert!(
                panel.inset(-1.0, -1.0).contains(x, y),
                "unexpected pixel at ({x}, {y})"
            );
        }
    }
    shoot(&mut app, "developer-mode-markdown");
}

#[test]
fn developer_mode_cached_pixels_match_the_original_and_expire_on_idle() {
    use crate::frame_log::{FramePhases, monitor::Monitor};
    use web_time::{Duration, Instant};

    let (mut app, dir) = live_doc("developer-cache", "# Performance\n\nScroll and type.");
    app.config.ui_developer_mode = Some(true);
    app.redraw();
    let panel = app.performance_bounds().unwrap();
    let mut monitor = Monitor::default();
    // 固定样本覆盖长间隔、慢帧、合并输入与像素复用，截图不依赖测试机的速度。
    let us = Duration::from_micros;
    let mut at = Instant::now();
    for i in 0..=90 {
        at += if i == 58 { us(16_666) } else { us(8_333) };
        if i <= 5 {
            monitor.edited(at - us(1_900 + i * 240));
        }
        let draw = us(if i == 74 {
            10_720
        } else {
            960 + (i * 1379) % 3200
        });
        let phases = FramePhases {
            draw,
            total: draw,
            ..Default::default()
        };
        monitor.presented(at, phases, us(8_333), i as f64, i % 5 != 0);
    }
    app.frame.monitor = Some(Box::new(monitor));
    let pixels = |app: &App| {
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let x = (panel.x * SCALE) as usize;
        let w = (panel.w * SCALE) as usize;
        image
            .pixels
            .chunks_exact(image.width as usize)
            .skip((panel.y * SCALE) as usize)
            .take((panel.h * SCALE) as usize)
            .flat_map(|row| row[x..x + w].iter().copied())
            .collect::<Vec<_>>()
    };
    paint_once(&mut app);
    let fresh = pixels(&app);
    let reuses = app.frame.panel_cache.reuses();
    paint_once(&mut app);
    assert_eq!(app.frame.panel_cache.reuses(), reuses + 1);
    assert!(
        fresh == pixels(&app),
        "restoring the cache changed the panel"
    );
    shoot(&mut app, "developer-mode-active");
    let reuses = app.frame.panel_cache.reuses();
    app.select_theme(true);
    paint_once(&mut app);
    assert_eq!(app.frame.panel_cache.reuses(), reuses);
    let dark = pixels(&app);
    assert!(fresh != dark, "theme switch restored the old panel");
    shoot(&mut app, "developer-mode-active-dark");
    let idle = at + Duration::from_secs(1);
    assert!(app.frame.monitor.as_mut().unwrap().idle_tick(idle).0);
    paint_once(&mut app);
    assert!(dark != pixels(&app), "idle badge was not repainted");
    app.config.ui_developer_mode = Some(false);
    app.redraw();
    assert!(app.frame.monitor.is_none() && !app.frame.panel_cache.is_valid());
    std::fs::remove_dir_all(dir).unwrap();
}
