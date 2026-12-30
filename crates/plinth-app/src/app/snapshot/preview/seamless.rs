//! 无语法标记（纯净写作）模式的端到端应用层快照测试。

use super::*;
use crate::keymap::Action;
use winit::keyboard::NamedKey;

fn click_raw(app: &mut App, raw_byte: usize) {
    let area = app.preview.markdown.area;
    let scroll = app.preview.markdown.scroll();
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let (cx, cy, ch) = laid
        .caret_point(raw_byte)
        .unwrap_or_else(|| panic!("no caret_point for byte {raw_byte}"));
    let left = laid.column_bounds().0;
    let origin_y = area.y - scroll;
    super::click(app, (left + cx + 1.0, origin_y + cy + ch / 2.0));
}
#[test]
fn toggle_hide_syntax_hides_markers_and_preserves_lossless_markdown() {
    let source = "# 标题\n\n正文有 **粗体** 和 [官网](https://example.com)。\n";
    let (mut app, dir) = live_doc("seamless-toggle", source);

    // 默认关闭隐藏语法时，点击「粗体」仍揭示 `**粗体**` 标记。
    assert!(!app.markdown_hide_syntax());
    let shown = app.preview.markdown.full_text().unwrap();
    let bold_at = shown[..shown.find("粗体").unwrap()].chars().count();
    let pt = point_of(&app, bold_at);
    super::click(&mut app, pt);
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .full_text()
            .unwrap()
            .contains("**粗体**")
    );

    // 通过命令切换开启「隐藏 Markdown 语法标记」：渲染文本立即隐去 `# `、`**` 和 `](url)`。
    app.run_action(Action::ToggleHideMarkdownSyntax);
    assert!(app.markdown_hide_syntax());
    assert_eq!(app.config.markdown_hide_syntax, Some(true));
    settle(&mut app);

    let shown = app.preview.markdown.full_text().unwrap();
    assert!(!shown.contains("**"), "{shown}");
    assert!(!shown.contains("# "), "{shown}");
    assert!(!shown.contains("https://example.com"), "{shown}");

    // 点击标题「标题」开头，也不再揭示 `# `；光标直接落在可见文字「标题」前。
    let title_at = shown[..shown.find("标题").unwrap()].chars().count();
    let pt = point_of(&app, title_at);
    super::click(&mut app, pt);
    settle(&mut app);
    let shown_after = app.preview.markdown.full_text().unwrap();
    assert!(!shown_after.contains("# "), "{shown_after}");
    assert_eq!(after_caret(&app, 2), "标题");

    // 底层 Rope 原文始终保持完整无损的 Markdown。
    let doc_text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert_eq!(doc_text, source);

    // 切换到源码模式可完整查看/编辑原文，再切回预览仍恢复纯净渲染。
    app.run_action(Action::MarkdownSourceMode);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Source
    );
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        source
    );
    app.run_action(Action::MarkdownSourceMode);
    settle(&mut app);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Preview
    );
    assert!(!app.preview.markdown.full_text().unwrap().contains("**"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pending_bold_typing_boundary_exit_and_backspace_cleanup() {
    let (mut app, dir) = live_doc("seamless-edit", "# 标题\n\nhello world\n");
    app.run_action(Action::ToggleHideMarkdownSyntax);
    settle(&mut app);

    // 点击 "world" 开头（即 "hello " 之后，不改动原文）。
    let raw = doc_text(&app);
    let at_world = raw.find("world").unwrap();
    click_raw(&mut app, at_world);
    settle(&mut app);

    let rev_before = app.editor.active().unwrap().revision;
    // 无选区按 ⌘B 记录待输入格式，不向原文写空 `****`。
    app.live_format("**");
    assert_eq!(app.editor.active().unwrap().revision, rev_before);

    // 键入 "hi" 后自动生成 `**hi**`，渲染文本看不到 `**` 且光标停在闭合定界符前。
    app.run(plinth_editor::Command::Insert("hi".into()));
    settle(&mut app);
    let raw = doc_text(&app);
    assert!(raw.contains("hello **hi**world"), "{raw}");
    assert!(!app.preview.markdown.full_text().unwrap().contains("**"));

    // 再按一次 ⌘B 从闭合 `**` 内侧跳出到末尾，继续输入 "!" 不带粗体。
    app.live_format("**");
    app.run(plinth_editor::Command::Insert("!".into()));
    settle(&mut app);
    let raw = doc_text(&app);
    assert!(raw.contains("**hi**!world"), "{raw}");

    // 在 `# 标题` 标题文字开头退格：降级移除 `# ` 前缀变成普通段落「标题」。
    let title_at = raw.find("标题").unwrap();
    click_raw(&mut app, title_at);
    settle(&mut app);
    named_key(&mut app, NamedKey::Backspace);
    settle(&mut app);
    let raw = doc_text(&app);
    assert!(raw.starts_with("标题\n"), "{raw}");

    // 删空 `**hi**` 中仅剩的字符，不留下孤立的 `****`。
    let after_hi = raw.find("**hi**").unwrap() + "**hi".len();
    click_raw(&mut app, after_hi);
    settle(&mut app);
    named_key(&mut app, NamedKey::Backspace);
    named_key(&mut app, NamedKey::Backspace);
    settle(&mut app);
    let raw = doc_text(&app);
    assert!(!raw.contains("****"), "{raw}");
    assert!(raw.contains("hello !world"), "{raw}");

    let _ = std::fs::remove_dir_all(&dir);
}

fn hover_first_link(app: &mut App) -> Rect {
    let anchor = app.hits.markdown_links[0].0;
    app.on_mouse_move(anchor.x + anchor.w / 2.0, anchor.y + anchor.h / 2.0);
    paint(app);
    assert_eq!(
        app.preview.markdown.link_hover.as_ref().unwrap().anchor,
        anchor
    );
    anchor
}

#[test]
fn scrolling_dismisses_link_hover_until_the_pointer_moves_again() {
    let source = format!("开头\n\n[文档](./guide.md)\n\n{}", "正文\n\n".repeat(50));
    let (mut app, _dir) = live_doc("seamless-link-scroll", &source);
    app.run_action(Action::ToggleHideMarkdownSyntax);
    settle(&mut app);
    let anchor = hover_first_link(&mut app);

    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -80.0,
    )));
    assert!(app.preview.markdown.scroll() > 0.0);
    paint(&mut app);
    assert!(app.preview.markdown.link_hover.is_none());

    let moved = hover_first_link(&mut app);
    assert!(moved.y < anchor.y);
}

#[test]
fn horizontal_table_scroll_dismisses_link_hover() {
    let source = format!(
        "| [文档](./guide.md) |{}\n| - |{}\n\n尾声",
        " column |".repeat(24),
        " - |".repeat(24)
    );
    let (mut app, _dir) = live_doc("seamless-table-link-scroll", &source);
    app.run_action(Action::ToggleHideMarkdownSyntax);
    settle(&mut app);
    hover_first_link(&mut app);
    let bar = app.hits.markdown_table_bar.unwrap();
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        -80.0, 0.0,
    )));
    let offset = app.markdown_table_scroll(bar.key);
    assert!(offset > 0.0);
    paint(&mut app);
    assert!(app.preview.markdown.link_hover.is_none());
    // 正文拆成两段会重建顶层块，第一块宽表格的水平位置仍应保留。
    set_caret(&mut app, "尾", true);
    app.run(plinth_editor::Command::Insert("\n\n".into()));
    settle(&mut app);
    assert!(doc_text(&app).ends_with("尾\n\n声"));
    assert_eq!(app.markdown_table_scroll(bar.key), offset);
}

#[test]
fn link_and_math_popovers_edit_and_unlink_cleanly() {
    use crate::app::preview::markdown::seamless::LinkHoverAction;

    let source = "看 [文档](https://a.test) 和公式 $x^2$ 结尾。\n";
    let (mut app, dir) = live_doc("seamless-popovers", source);
    app.run_action(Action::ToggleHideMarkdownSyntax);
    settle(&mut app);

    // 1. 普通单击链接文字只定位光标，不主动弹出双输入框表单。
    let raw = doc_text(&app);
    let doc_at = raw.find("文档").unwrap() + "文".len();
    click_raw(&mut app, doc_at);
    settle(&mut app);
    assert!(app.preview.markdown.link_popover.is_none());

    // 2. 鼠标悬停到链接上浮出轻量操作胶囊，且传统深色只读 link tooltip 不重复出现；
    //    同时确认硬件光标层在悬停卡/浮层显示时自动让位。
    let (anchor, _) = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, hit)| {
            matches!(
                hit,
                crate::app::hits::MarkdownHit::Link(
                    plinth_preview::note_links::LinkTarget::External(u)
                ) if u == "https://a.test"
            )
        })
        .cloned()
        .expect("link hit rect present");
    app.on_mouse_move(anchor.x + anchor.w * 0.5, anchor.y + anchor.h * 0.5);
    paint(&mut app);
    assert!(app.overlays.tooltip.link.borrow().is_none());
    let edit_btn = {
        let hover = app
            .preview
            .markdown
            .link_hover
            .as_ref()
            .expect("hovering link shows LinkHoverCard");
        assert_eq!(hover.label, "文档");
        assert_eq!(hover.url, "https://a.test");
        assert!(!app.hardware_caret_eligible());
        hover
            .buttons
            .iter()
            .find(|(_, a)| *a == LinkHoverAction::Edit)
            .map(|(r, _)| (r.x + r.w * 0.5, r.y + r.h * 0.5))
            .expect("Edit button rendered")
    };

    // 3. 点击悬停条上的「编辑」展开 LinkPopover；此时硬件光标层仍被禁用以避免穿帮。
    super::click(&mut app, edit_btn);
    settle(&mut app);
    assert!(app.preview.markdown.link_hover.is_none());
    assert!(!app.hardware_caret_eligible());
    {
        let pop = app
            .preview
            .markdown
            .link_popover
            .as_mut()
            .expect("clicking Edit opens LinkPopover");
        assert_eq!(pop.label.text(), "文档");
        assert_eq!(pop.url.text(), "https://a.test");
        pop.label.set_text("指南");
        pop.url.set_text("https://b.test/guide");
    }
    named_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert!(app.preview.markdown.link_popover.is_none());
    let raw = doc_text(&app);
    assert!(raw.contains("[指南](https://b.test/guide)"), "{raw}");

    // 4. ⌘K 直接对当前链接/选区打开编辑浮层；验证 Esc 关闭与取消链接。
    let guide_at = raw.find("指南").unwrap() + "指".len();
    click_raw(&mut app, guide_at);
    settle(&mut app);
    app.markdown_link(false);
    settle(&mut app);
    assert!(app.preview.markdown.link_popover.is_some());
    named_key(&mut app, NamedKey::Escape);
    settle(&mut app);
    assert!(app.preview.markdown.link_popover.is_none());

    // 5. 悬停点击 Copy 与 Unlink。
    let (anchor, _) = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, hit)| {
            matches!(
                hit,
                crate::app::hits::MarkdownHit::Link(
                    plinth_preview::note_links::LinkTarget::External(u)
                ) if u == "https://b.test/guide"
            )
        })
        .cloned()
        .expect("updated link hit rect present");
    app.on_mouse_move(anchor.x + anchor.w * 0.5, anchor.y + anchor.h * 0.5);
    paint(&mut app);
    let copy_btn = app
        .preview
        .markdown
        .link_hover
        .as_ref()
        .unwrap()
        .buttons
        .iter()
        .find(|(_, a)| *a == LinkHoverAction::Copy)
        .map(|(r, _)| (r.x + r.w * 0.5, r.y + r.h * 0.5))
        .expect("Copy button rendered");
    super::click(&mut app, copy_btn);
    settle(&mut app);
    assert_eq!(
        app.clipboard_text().as_deref(),
        Some("https://b.test/guide")
    );

    app.on_mouse_move(anchor.x + anchor.w * 0.5, anchor.y + anchor.h * 0.5);
    paint(&mut app);
    let unlink_btn = app
        .preview
        .markdown
        .link_hover
        .as_ref()
        .unwrap()
        .buttons
        .iter()
        .find(|(_, a)| *a == LinkHoverAction::Unlink)
        .map(|(r, _)| (r.x + r.w * 0.5, r.y + r.h * 0.5))
        .expect("Unlink button rendered");
    super::click(&mut app, unlink_btn);
    settle(&mut app);
    let raw = doc_text(&app);
    assert!(raw.contains("看 指南 和公式 $x^2$ 结尾。"), "{raw}");

    // 6. 单击公式 `$x^2$` 直接弹出 MathPopover，修改 LaTeX 为 `a + b` 并回车应用。
    let math_at = raw.find("$x^2$").unwrap() + 2;
    click_raw(&mut app, math_at);
    settle(&mut app);
    assert!(!app.hardware_caret_eligible());
    {
        let pop = app
            .preview
            .markdown
            .math_popover
            .as_mut()
            .expect("clicking inline math opens MathPopover");
        assert_eq!(pop.tex.text(), "x^2");
        pop.tex.set_text("a + b");
    }
    named_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert!(app.preview.markdown.math_popover.is_none());
    let raw = doc_text(&app);
    assert!(raw.contains("$a + b$"), "{raw}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn math_popover_keeps_latex_when_single_dollars_are_disabled() {
    let source = r"前 \(x^2\)2 后";
    let (mut app, dir) = live_doc("math-parens-no-dollars", source);
    app.config.markdown_math_single_dollar = Some(false);
    app.set_preview_mode(PreviewMode::Source);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    app.run_action(Action::ToggleHideMarkdownSyntax);
    settle(&mut app);
    click_raw(&mut app, source.find("x^2").unwrap() + 1);
    settle(&mut app);
    app.preview
        .markdown
        .math_popover
        .as_mut()
        .unwrap()
        .tex
        .set_text("y^3");
    named_key(&mut app, NamedKey::Enter);
    settle(&mut app);
    assert_eq!(doc_text(&app), r"前 \(y^3\)2 后");
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

mod ime;
