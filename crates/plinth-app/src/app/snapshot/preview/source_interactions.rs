//! 源码模式 6 项增强交互的端到端测试：
//! 1. 长表格滚动吸顶表头 + 列名胶囊与一键对齐
//! 2. 表格 `Tab` / `Shift+Tab` 跳格、末格补行与 `Action::MarkdownTableFormat` 格式化对齐
//! 3. 任务复选框 `[ ]` / `[x]` 原地点击切换并保留选区
//! 4. 围栏代码块悬停操作条（复制正文、全屏预览 Mermaid）
//! 5. 公式、Mermaid、本地图片与 `#heading` 锚点轻量悬浮预览及 `Esc` 收起
//! 6. Frontmatter / 代码块折叠、折叠摘要与专注模式悬停恢复段落亮度

use plinth_editor::PreviewMode;
use winit::keyboard::{Key, KeyCode, NamedKey};

use super::*;
use crate::app::hits::{SourceFenceAction, SourceTableAction};
use crate::keymap::Action;

fn source_app(name: &str, text: &str) -> App {
    let dir = sample_folder(name);
    let path = dir.join("note.md");
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    app.panels.sidebar.legacy_chrome = false;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(1400.0, 820.0, SCALE);
    app.set_preview_mode(PreviewMode::Source);
    app.focus = Focus::Editor;
    app.relayout();
    paint(&mut app);
    app
}

fn press_named(app: &mut App, key: NamedKey, code: KeyCode, shift: bool) {
    let mut mods = winit::keyboard::ModifiersState::empty();
    if shift {
        mods |= winit::keyboard::ModifiersState::SHIFT;
    }
    app.pointer.modifiers = mods;
    let press = crate::app::input::keyboard::KeyPress {
        logical_key: Key::Named(key),
        physical_key: winit::keyboard::PhysicalKey::Code(code),
        text: None,
        repeat: false,
        location: winit::keyboard::KeyLocation::Standard,
        state: winit::event::ElementState::Pressed,
    };
    app.on_key_press(&press, "", None);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
}

fn sel_text(app: &App) -> String {
    let doc = app.editor.active().unwrap();
    doc.text()
        .rope()
        .unwrap()
        .slice(doc.selection.from()..doc.selection.to())
        .to_string()
}

#[test]
fn table_format_preserves_text_with_only_escaped_or_inline_code_pipes() {
    for (i, trailing) in ["甲\\|乙", "`甲|乙`"].into_iter().enumerate() {
        let md = format!("|A|B|\n|---|---|\n{trailing}\n\n后文\n");
        let mut app = source_app(&format!("md-src-table-tail-{i}"), &md);
        set_caret(&mut app, "A", false);
        let doc = app.editor.active().unwrap();
        let before = (doc.revision, doc.selection);
        app.run_action(Action::MarkdownTableFormat);
        assert_eq!(doc_text(&app), md);
        let doc = app.editor.active().unwrap();
        assert_eq!((doc.revision, doc.selection), before);
    }
}

#[test]
fn table_format_preserves_line_endings_and_undo_restores_the_original_selection() {
    for (i, (first, second)) in [
        ("\n", "\n"),
        ("\r\n", "\r\n"),
        ("\r\n", "\n"),
        ("\n", "\r\n"),
    ]
    .into_iter()
    .enumerate()
    {
        let md = format!("|A|B|{first}|---|---|{second}|x|y|{second}{second}后文{second}");
        let mut app = source_app(&format!("md-src-table-eol-{i}"), &md);
        set_caret(&mut app, "y", false);
        let before = app.editor.active().unwrap().selection;
        assert!(app.run_action(Action::MarkdownTableFormat));
        assert_eq!(
            doc_text(&app),
            format!(
                "| A   | B   |{first}| --- | --- |{second}| x   | y   |{second}{second}后文{second}"
            )
        );
        assert_eq!(sel_text(&app), "y");
        app.run(plinth_editor::Command::Undo);
        assert_eq!(doc_text(&app), md);
        assert_eq!(app.editor.active().unwrap().selection, before);
    }
}

#[test]
fn table_tab_navigation_append_row_and_format_action() {
    let md = "| 名称 | 数量 |\n| :--- | ---: |\n| 苹果 | 2 |\n";
    let mut app = source_app("md-src-table-tab", md);
    {
        let doc = app.editor.active_mut().unwrap();
        let pos = doc.text().line_start(0) + 2;
        doc.selection = plinth_core::Selection::point(pos);
    }
    paint(&mut app);
    assert!(!app.hits.source_table_actions.is_empty());

    // Tab: col 0 -> col 1 (header)
    press_named(&mut app, NamedKey::Tab, KeyCode::Tab, false);
    assert_eq!(sel_text(&app), "数量");

    // Tab: header last col skips delimiter row -> body row 0 col 0 ("苹果")
    press_named(&mut app, NamedKey::Tab, KeyCode::Tab, false);
    assert_eq!(sel_text(&app), "苹果");

    // Tab -> "2"
    press_named(&mut app, NamedKey::Tab, KeyCode::Tab, false);
    assert_eq!(sel_text(&app), "2");

    // Tab on last cell appends a new empty row
    press_named(&mut app, NamedKey::Tab, KeyCode::Tab, false);
    {
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().line_count(), 5);
        assert_eq!(doc.text().line_content(3).slice().to_string(), "|  |  |");
    }

    // Shift+Tab jumps back to previous row's last cell ("2")
    press_named(&mut app, NamedKey::Tab, KeyCode::Tab, true);
    assert_eq!(sel_text(&app), "2");

    // Format action aligns CJK widths cleanly and is undoable
    assert!(app.run_action(Action::MarkdownTableFormat));
    let aligned = app
        .editor
        .active()
        .unwrap()
        .text()
        .line_content(2)
        .slice()
        .to_string();
    assert_eq!(aligned, "| 苹果 |    2 |");

    // Clicking the pill's Align button also works
    paint(&mut app);
    let align_rect = app
        .hits
        .source_table_actions
        .rect_of(&SourceTableAction::Align)
        .expect("align button should be drawn");
    let c = (
        align_rect.x + align_rect.w * 0.5,
        align_rect.y + align_rect.h * 0.5,
    );
    app.on_mouse_move(c.0, c.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .line_content(2)
            .slice()
            .to_string(),
        "| 苹果 |    2 |"
    );
}

#[test]
fn sticky_table_header_pins_while_scrolling_tall_table() {
    let mut md = String::from("# Big Table\n\n| Col A | Col B |\n| --- | --- |\n");
    for i in 0..40 {
        md.push_str(&format!("| row-{i} | val-{i} |\n"));
    }
    let mut app = source_app("md-src-sticky-table", &md);
    {
        let doc = app.editor.active_mut().unwrap();
        doc.scroll_line = 8.0;
        let pos = doc.text().line_start(10) + 10;
        doc.selection = plinth_core::Selection::point(pos);
    }
    paint(&mut app);
    let sticky = app.sticky_rows();
    assert!(
        sticky.iter().any(|r| r.line == 2),
        "expected table header line 2 pinned, got {sticky:?}"
    );
}

#[test]
fn task_checkbox_click_toggles_inplace_and_preserves_selection() {
    let md = "- [ ] Buy milk\n- [x] Ship PR\n";
    let mut app = source_app("md-src-task-click", md);
    let original_sel =
        plinth_core::Selection::point(app.editor.active().unwrap().text().line_start(1) + 8);
    app.editor.active_mut().unwrap().selection = original_sel;
    paint(&mut app);
    let first_pos = app.editor.active().unwrap().text().line_start(0) + 3;
    let rect = app
        .hits
        .source_tasks
        .rect_of(&first_pos)
        .expect("task checkbox hit should be recorded");
    let c = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    app.on_mouse_move(c.0, c.1);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Pointer);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.text().line_content(0).slice().to_string(),
        "- [x] Buy milk"
    );
    assert_eq!(doc.selection, original_sel);
}

#[test]
fn fence_hover_actions_copy_and_preview_mermaid_in_source_mode() {
    let md = "```mermaid\nflowchart LR\n  A --> B\n```\n";
    let mut app = source_app("md-src-fence-mermaid", md);
    let block_rect = app
        .hits
        .source_fence_blocks
        .rect_of(&0)
        .expect("mermaid fence block hit should exist");
    app.on_mouse_move(block_rect.x + 12.0, block_rect.y + 12.0);
    paint(&mut app);

    let copy_rect = app
        .hits
        .source_fence_actions
        .rect_of(&SourceFenceAction::Copy(0))
        .expect("copy action should render on hover");
    let preview_rect = app
        .hits
        .source_fence_actions
        .rect_of(&SourceFenceAction::PreviewMermaid(0))
        .expect("preview action should render on mermaid fence");

    app.on_mouse_move(copy_rect.x + 4.0, copy_rect.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(
        app.clipboard.text().as_deref(),
        Some("flowchart LR\n  A --> B")
    );

    app.on_mouse_move(preview_rect.x + 4.0, preview_rect.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.preview.markdown.diagram.is_some());
    paint(&mut app);
    assert!(
        app.preview.markdown.diagram.is_some(),
        "DiagramView should remain open in source mode"
    );
}

#[test]
fn source_preview_popover_shows_math_mermaid_anchor_and_esc_dismisses() {
    let md = "Inline $E=mc^2$\nLink [jump](#intro)\n\n# Intro\nWelcome here\n\n```mermaid\nflowchart LR\n  A-->B\n```\n";
    let mut app = source_app("md-src-preview-pop", md);
    // Caret inside inline math
    {
        let doc = app.editor.active_mut().unwrap();
        doc.selection = plinth_core::Selection::point(10);
    }
    paint(&mut app);
    assert!(app.caches.source_preview.last_visible);

    // Esc dismisses popover for current line
    press_named(&mut app, NamedKey::Escape, KeyCode::Escape, false);
    paint(&mut app);
    assert!(!app.caches.source_preview.last_visible);

    // Moving to #intro link on next line shows anchor snippet again
    {
        let doc = app.editor.active_mut().unwrap();
        let pos = doc.text().line_start(1) + 12;
        doc.selection = plinth_core::Selection::point(pos);
    }
    paint(&mut app);
    assert!(app.caches.source_preview.last_visible);

    // Caret inside mermaid block shows diagram card
    {
        let doc = app.editor.active_mut().unwrap();
        let pos = doc.text().line_start(7) + 2;
        doc.selection = plinth_core::Selection::point(pos);
    }
    paint(&mut app);
    assert!(app.caches.source_preview.last_visible);
}

#[test]
fn frontmatter_and_fence_fold_and_focus_hover_peek_updates() {
    let md = "---\ntitle: Demo\ntags: [a]\n---\n\n# Section\nFirst paragraph.\n\nSecond paragraph.\n\n```rust\nfn main() {}\n```\n";
    let mut app = source_app("md-src-fold-focus", md);
    app.config.markdown_focus = Some(plinth_config::FocusMode::Paragraph);
    app.click_fold(0);
    paint(&mut app);
    assert!(app.editor.active().unwrap().folds().is_collapsed(0));
    assert!(app.hits.folded.rect_of(&0).is_some());

    // Hovering a paragraph line updates focus_hover_line
    let lh = app.editor_line_height();
    let y = app.layout.text.y + lh * 3.5;
    app.on_mouse_move(app.layout.text.x + TEXT_PAD + 10.0, y);
    assert!(app.motion.focus_hover_line.is_some());
    paint(&mut app);
}

#[test]
fn source_fence_copy_stops_at_the_closer_across_the_scan_limit() {
    for rows in [2046, 2047, 2048] {
        let body = "x\n".repeat(rows);
        let text = format!("前言\n```rust\n{body}```\n后面的笔记");
        let mut app = source_app(&format!("source-copy-{rows}"), &text);
        assert!(app.copy_source_fence(1));
        assert_eq!(
            app.clipboard.copied.as_deref(),
            Some(body.trim_end()),
            "{rows}"
        );
    }
}

#[test]
fn source_fence_copy_checks_marker_length_suffix_and_end_of_file() {
    let body = "line\r\n".repeat(2048) + "~~~\r\n````\r\n~~~~ extra\r\n尾行";
    let expected = body.replace("\r\n", "\n");
    for (case, end) in [("closed", "\r\n  ~~~~~ \t\r\n后文"), ("open", "")] {
        let text = format!("~~~~text\r\n{body}{end}");
        let mut app = source_app(&format!("source-copy-{case}"), &text);
        assert!(app.copy_source_fence(0));
        assert_eq!(app.clipboard.copied.as_deref(), Some(expected.as_str()));
    }
}
