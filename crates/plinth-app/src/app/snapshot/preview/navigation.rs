//! 预览中滚动、选择、查找以及与源代码相互定位的测试。

use super::*;

#[test]
fn switching_modes_keeps_the_place() {
    let text: String = (0..60)
        .map(|i| format!("## 第 {i} 节\n\n第 {i} 节的正文。\n\n"))
        .collect();
    let (mut app, dir) = live_doc("md-switch", &text);
    // 预览滚动到第 30 节：切换为源代码后文字顶部是第 30 节的标题（第 120 行）。
    let y = app.preview.markdown.anchor_top("第-30-节").unwrap();
    app.scroll_markdown_to(y);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Source);
    paint(&mut app);
    let line = app.editor.active().unwrap().scroll_line;
    assert!((line - 120.0).abs() < 2.0, "{line}");
    // 文字滚动到第 10 节，切换回只看预览：预览顶部是第 10 节，光标所在的块不显示原文。
    app.editor.active_mut().unwrap().scroll_line = 40.0;
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let y = app.preview.markdown.anchor_top("第-10-节").unwrap();
    // 差值来自预览顶部的留白，分栏同步滚动的映射同样包含这段留白。
    let pad = app.preview.markdown.scroll() - y;
    assert!((0.0..=40.0).contains(&pad), "{pad}");
    assert!(!app.preview.markdown.full_text().unwrap().contains("## "));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn command_f_searches_the_rendered_preview() {
    // 分栏时点击了预览：查找排版后的文字。
    let (mut app, dir) = readme("md-find", false, PreviewMode::Split);
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(SIZE.0, 440.0, SCALE, app.palette.frame_bg, None, None)
            .unwrap(),
    );
    app.relayout();
    paint(&mut app);
    let area = app.preview.markdown.area;
    super::click(&mut app, (area.x + 5.0, area.bottom() - 5.0));
    assert!(app.markdown_focused());
    app.open_search(false);
    assert!(app.bars.find.open);
    app.bars.find.input.set_text("预览");
    app.bars.search.set_query("预览");
    app.search_changed();
    paint(&mut app);
    // 「预览」在渲染后的文字里出现两次（表格一格、提示块一句），源码中的写法不计入。
    assert_eq!(app.bars.search.matches().len(), 2);
    assert_eq!(app.markdown_selected_text().as_deref(), Some("预览"));
    let first = app.preview.markdown.selection;
    app.find_next(false);
    assert_ne!(app.preview.markdown.selection, first);
    // 第二处在表格里，预览滚动到它的位置。
    assert!(app.preview.markdown.scroll() > 0.0);
    app.find_next(false);
    assert_eq!(app.preview.markdown.selection, first);
    // 预览没有「行」的概念：「只显示匹配的行」不生效。
    app.press_search_button(crate::layout::SearchButton::Filter);
    assert!(!app.bars.find.filter_lines);
    // 排版后的文字不可修改：不展开替换。
    app.close_search();
    app.open_search(true);
    assert!(!app.bars.find.replace_open);
    app.close_search();

    // 点击左侧文字后查找文字。
    let text = app.layout.text;
    super::click(&mut app, (text.x + 40.0, text.y + 5.0));
    assert!(!app.markdown_focused());
    app.open_search(false);
    app.search_changed();
    assert_eq!(
        app.bars.search.document(),
        app.editor.active().map(|d| d.id)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn arrow_keys_on_blank_line_between_list_and_heading_move_adjacent_not_doc_edges() {
    use winit::keyboard::{Key, NamedKey};

    let filler = "\n\n占位段落用于验证不会跳回首尾。\n".repeat(12);
    let doc = format!(
        "# 顶部标题\n{filler}\n+ 第三项\n  - 123\n    - 13\n\n\n#### 有序列表\n\n1. 第一项\n{filler}\n## 文末脚注\n"
    );
    let (mut app, dir) = live_doc("md-blank-arrows", &doc);
    let list_end = doc.find("- 13\n").unwrap() + "- 13\n".len();
    let heading_at = doc.find("#### 有序列表").unwrap();
    assert!(list_end + 1 < heading_at);

    // 将光标放到列表与小标题之间的多空行区间上，分别按 ↑ 与 ↓。
    {
        let active = app.editor.active_mut().unwrap();
        let ch = active.text().rope().unwrap().byte_to_char(list_end);
        active.collapse_selections();
        active.selection = plinth_core::Selection::point(ch);
    }
    settle(&mut app);

    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowUp), false));
    settle(&mut app);
    let after_up = app.live_caret_source().unwrap();
    assert!(
        after_up > 100 && after_up <= list_end,
        "从空行按 ↑ 应落在上方列表附近，不应跳回文档顶部: after_up={after_up}, list_end={list_end}"
    );

    // 回到空行再连续按 ↓，应顺次落入空行第二行与下方「有序列表」标题，而不是跳到文末。
    {
        let active = app.editor.active_mut().unwrap();
        let ch = active.text().rope().unwrap().byte_to_char(list_end);
        active.collapse_selections();
        active.selection = plinth_core::Selection::point(ch);
    }
    settle(&mut app);

    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
    settle(&mut app);
    let step1 = app.live_caret_source().unwrap();
    assert!(
        step1 >= list_end && step1 < heading_at + "#### 有序列表".len(),
        "从空行第 1 行按 ↓ 不应跳到底部: step1={step1}"
    );

    assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
    settle(&mut app);
    let step2 = app.live_caret_source().unwrap();
    assert!(
        step2 > list_end && step2 <= heading_at + "#### 有序列表".len(),
        "继续按 ↓ 应落在「有序列表」附近而非文末: step2={step2}, heading_at={heading_at}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
