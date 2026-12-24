//! 可编辑 Markdown 的鼠标选区：平台连击、整段拖选和后台解析期间的行为。

use super::*;

#[test]
fn live_selection_only_highlights_overlapping_code_and_table_spans() {
    let source =
        "正文\n\n```rust\nfn main() {}\n```\n\n| A | B |\n| - | - |\n| 左 | 右 |\n\n结尾\n";
    let (mut app, _dir) = live_doc("md-selection-spans", source);
    app.window.focused = true;
    app.focus = Focus::Editor;
    let mut base = app.palette.base;
    base.selection = plinth_render::Color::hex(0xff00ff);
    app.palette =
        crate::theme::Palette::resolve(base, app.theme_variant(), &app.theme.active.layout);

    for selected in ["正文", "main", "右", "结尾"] {
        let start = source[..source.find(selected).unwrap()].chars().count();
        app.select(start, start + selected.chars().count());
        paint(&mut app);

        let md = &app.preview.markdown;
        let laid = md.session.layout.as_ref().unwrap();
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        // 在每个片段开头取样，覆盖同一行内未选中的语法标记和相邻单元格。
        let mut highlighted = Vec::new();
        for word in ["正文", "fn", "main", "左", "右", "结尾"] {
            let (x, y, h) = laid.caret_point(source.find(word).unwrap()).unwrap();
            let x = ((laid.column_bounds().0 + x + 1.0) * SCALE) as usize;
            let y = md.area.y - md.scroll() + y;
            let mut rows = (y * SCALE) as usize..((y + h) * SCALE) as usize;
            if rows.any(|row| image.pixels[row * image.width as usize + x] == 0xffff00ff) {
                highlighted.push(word);
            }
        }
        assert_eq!(highlighted, [selected]);
    }
}

#[test]
fn replacing_a_rendered_link_with_ime_removes_the_whole_link() {
    let source = "前文 [名字](https://a.example) 后文\r\n";
    let (mut app, dir) = live_doc("md-replace-covered-link", source);
    let from = "前文 [".chars().count();
    app.select(from + 2, from);
    settle(&mut app);
    let selected = app.editor.active().unwrap().selection;
    app.on_ime(winit::event::Ime::Preedit("替".into(), Some((3, 3))));
    paint(&mut app);
    assert!(app.ime.cursor.is_some());
    app.on_ime(winit::event::Ime::Commit("替换".into()));
    assert_eq!(doc_text(&app), "前文 替换 后文\r\n");
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), source);
    assert_eq!(app.editor.active().unwrap().selection, selected);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shift_arrows_cross_a_separator_and_ime_replaces_only_the_selection() {
    use plinth_core::Selection;
    use plinth_editor::Command;
    use winit::{
        event::Ime,
        keyboard::{Key, ModifiersState, NamedKey},
    };
    let source = "# 标题\n\n前段👩‍💻\n\n后段e\u{301}\n";
    let at = |text| source[..source.find(text).unwrap()].chars().count();
    let (a, b) = (at("前段"), at("后段"));
    for reverse in [false, true] {
        let (mut app, dir) = live_doc(&format!("md-extend-ime-{reverse}"), source);
        let (from, expected, key) = if reverse {
            ("后段", Selection::new(b, a), NamedKey::ArrowUp)
        } else {
            ("前段", Selection::new(a, b), NamedKey::ArrowDown)
        };
        put_caret(&mut app, from, false);
        app.pointer.modifiers = ModifiersState::SHIFT;
        assert!(app.markdown_key(&Key::Named(key), false));
        paint(&mut app);
        app.pointer.modifiers = ModifiersState::empty();
        assert_eq!(app.editor.active().unwrap().selection, expected);
        app.on_ime(Ime::Preedit("ni".into(), Some((2, 2))));
        paint(&mut app);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.editor.active().unwrap().selection, expected);
        app.on_ime(Ime::Commit("你".into()));
        assert_eq!(doc_text(&app), "# 标题\n\n你后段e\u{301}\n");
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.editor.active().unwrap().selection, expected);
        // Replay multiple commits without allowing a frame or background parse between them.
        for text in ["你好", "👩‍💻", "e\u{301}"] {
            app.on_ime(Ime::Commit(text.into()));
        }
        settle(&mut app);
        assert_eq!(doc_text(&app), "# 标题\n\n你好👩‍💻e\u{301}后段e\u{301}\n");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn replacing_across_blocks_keeps_the_unselected_emphasis_balanced() {
    use plinth_core::Selection;
    use plinth_editor::Command;
    use winit::event::Ime;
    let source = "开头 **保留 删除**\r\n\r\n选中部分 后文";
    let (mut app, dir) = live_doc("md-replace-bold-boundary", source);
    let at = |word| source[..source.find(word).unwrap()].chars().count();
    let selection = Selection::new(at(" 后文"), at("删除"));
    app.editor.active_mut().unwrap().selection = selection;
    settle(&mut app);
    app.on_ime(Ime::Commit("换掉".into()));
    assert_eq!(with_caret(&app), "开头 **保留** 换掉| 后文");
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), source);
    assert_eq!(app.editor.active().unwrap().selection, selection);
    app.run(Command::Redo);
    assert_eq!(with_caret(&app), "开头 **保留** 换掉| 后文");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn copy_in_a_note_offers_text_and_html_or_explicit_markdown() {
    use crate::keymap::Action;
    use plinth_core::Selection;
    let source = "A **重点** 和 [资料](https://example.com)。\n\n```\n**代码原样**\n```\n";
    let (mut app, dir) = live_doc("md-clipboard-copy", source);
    let select = |app: &mut App, needle: &str| {
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        let start = source.find(needle).unwrap();
        doc.selection = Selection::new(
            rope.byte_to_char(start),
            rope.byte_to_char(start + needle.len()),
        );
    };
    select(&mut app, "重点");
    let selection = app.editor.active().unwrap().selection;
    assert!(app.run_action(Action::Copy));
    assert_eq!(app.clipboard.copied.as_deref(), Some("**重点**"));
    assert!(app.clipboard.copied_html.is_none());
    assert!(app.copy_note_selection(false));
    assert_eq!(app.clipboard.copied.as_deref(), Some("重点"));
    assert!(
        app.clipboard
            .copied_html
            .as_deref()
            .unwrap()
            .contains("<strong>重点</strong>")
    );
    assert!(app.run_action(Action::MarkdownCopy));
    assert_eq!(app.clipboard.copied.as_deref(), Some("**重点**"));
    assert!(app.clipboard.copied_html.is_none());
    assert_eq!(app.editor.active().unwrap().selection, selection);
    assert_eq!(doc_text(&app), source);
    select(&mut app, "点");
    assert!(app.copy_note_selection(false));
    assert_eq!(app.clipboard.copied.as_deref(), Some("点"));
    assert_eq!(
        app.clipboard.copied_html.as_deref(),
        Some("<strong>点</strong>")
    );
    select(&mut app, "资料");
    assert!(app.run_action(Action::Copy));
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("[资料](https://example.com)")
    );
    select(&mut app, "**代码原样**");
    assert!(app.run_action(Action::Copy));
    assert_eq!(app.clipboard.copied.as_deref(), Some("**代码原样**"));
    assert!(app.clipboard.copied_html.is_none());
    let _ = std::fs::remove_dir_all(dir);
}
