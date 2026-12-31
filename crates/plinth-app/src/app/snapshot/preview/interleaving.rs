//! 在解析、排版、输入不同步的窗口执行真实键盘和指针操作。
use super::*;
use plinth_editor::Command;
use winit::{event::Ime, keyboard::NamedKey};

mod plugin_templates;
mod tables_and_overlays;
mod tasks_and_lists;
mod wiki_and_images;

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn first_task(app: &App) -> (f32, f32) {
    center(
        app.hits
            .markdown_links
            .iter()
            .find(|(_, hit)| matches!(hit, crate::app::hits::MarkdownHit::Task(_)))
            .unwrap()
            .0,
    )
}

pub(super) fn character_key(
    app: &mut App,
    text: &str,
    code: winit::keyboard::KeyCode,
    command: bool,
) {
    use crate::app::input::keyboard::KeyPress;
    use winit::keyboard::{Key, KeyLocation, PhysicalKey};
    if command {
        app.pointer.modifiers = command_modifiers();
    }
    let key = KeyPress {
        state: winit::event::ElementState::Pressed,
        logical_key: Key::Character(text.into()),
        physical_key: PhysicalKey::Code(code),
        location: KeyLocation::Standard,
        text: (!command).then(|| text.to_owned()),
        repeat: false,
    };
    app.on_key_press(&key, text, None);
    app.pointer.modifiers = Default::default();
}

#[test]
fn live_input_waits_for_ime_and_preserves_a_concurrent_disk_edit() {
    let (mut app, dir) = live_doc("live-save-concurrent-edit", "起");
    app.panels.sidebar.legacy_chrome = false;
    app.config.auto_save = Some(plinth_config::AutoSave::AfterDelay);
    app.config.insert_final_newline = Some(true);
    app.focus = Focus::Editor;
    put_caret(&mut app, "起", true);
    let path = dir.join("LIVE.md");
    let now = web_time::Instant::now();
    app.on_ime(Ime::Commit("风".into()));
    let due = app.auto_save_tick(now).unwrap();
    app.on_ime(Ime::Preedit("le".into(), Some((2, 2))));
    app.auto_save_tick(due);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "起");
    app.on_ime(Ime::Commit("了".into()));
    let next = app.auto_save_tick(due).unwrap();
    assert!(next > due);
    app.auto_save_tick(next);
    app.wait_for_saves();
    settle(&mut app);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "起风了\n");
    assert_eq!(with_caret(&app), "起风了|\n");
    assert_parsed_matches_full(&app);

    app.on_ime(Ime::Commit("。".into()));
    let due = app.auto_save_tick(next).unwrap();
    std::fs::write(&path, "external change\n").unwrap();
    app.auto_save_tick(due);
    app.wait_for_saves();
    app.save_active();
    app.wait_for_saves();
    assert!(app.active_conflict().is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "external change\n");
    assert_eq!(with_caret(&app), "起风了。|\n");
}

#[test]
fn save_tidy_keeps_live_typing_on_the_same_line_during_ime_composition() {
    use web_time::Instant;
    use winit::keyboard::KeyCode;

    let (mut app, dir) = live_doc("live-save-ime", "按");
    app.panels.sidebar.legacy_chrome = false;
    app.config.insert_final_newline = Some(true);
    app.config.auto_save = Some(plinth_config::AutoSave::AfterDelay);
    app.focus = Focus::Editor;
    put_caret(&mut app, "按", true);
    let read = || std::fs::read_to_string(dir.join("LIVE.md")).unwrap();

    app.on_ime(Ime::Commit("键".into()));
    app.on_ime(Ime::Preedit("hui".into(), Some((3, 3))));
    // Force a save during composition independently of the automatic save policy.
    app.save_active();
    app.wait_for_saves();
    settle(&mut app);
    assert_eq!(read(), "按键\n");
    assert_eq!(app.ime.preedit, "hui");
    assert_eq!(with_caret(&app), "按键|\n");

    app.on_ime(Ime::Preedit(String::new(), None));
    app.on_ime(Ime::Commit("会".into()));
    character_key(&mut app, "a", KeyCode::KeyA, false);
    let due = app.auto_save_tick(Instant::now()).unwrap();
    app.auto_save_tick(due);
    app.wait_for_saves();
    assert_eq!(read(), "按键会a\n");
    assert_eq!(with_caret(&app), "按键会a|\n");

    // 删除末尾换行后再保存，取消的组字不能写入正文，后续按键仍落在上一行。
    app.run(Command::Delete { word: false });
    assert_eq!(doc_text(&app), "按键会a");
    app.on_ime(Ime::Preedit("qu".into(), Some((2, 2))));
    app.save_active();
    app.on_ime(Ime::Preedit(String::new(), None));
    character_key(&mut app, "b", KeyCode::KeyB, false);
    assert_eq!(read(), "按键会a\n");
    assert_eq!(with_caret(&app), "按键会ab|\n");
}

#[test]
fn source_round_trip_resumes_typing_at_the_source_caret() {
    use winit::keyboard::KeyCode;
    let (mut app, _dir) = live_doc("live-source-focus", "开头\n\n甲乙丙\n");
    app.window.focused = true;
    put_caret(&mut app, "甲", true);
    character_key(&mut app, "/", KeyCode::Slash, true);
    settle(&mut app);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Source
    );
    named_key(&mut app, NamedKey::ArrowRight);
    settle(&mut app);
    character_key(&mut app, "/", KeyCode::Slash, true);
    settle(&mut app);
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.live_caret_shown());
    assert!(app.ime.cursor.is_some());
    assert_eq!(with_caret(&app), "开头\n\n甲乙|丙\n");
    app.on_ime(Ime::Preedit("xin".into(), Some((3, 3))));
    app.on_ime(Ime::Commit("新".into()));
    assert_eq!(doc_text(&app), "开头\n\n甲乙新丙\n");
}

#[test]
fn forward_delete_undo_shows_the_restored_text_after_scrolling_away() {
    let text = format!("开头正文\n\n{}", "下方正文\n\n".repeat(60));
    let (mut app, _dir) = live_doc("undo-delete-in-place", &text);
    put_caret(&mut app, "开头", true);
    named_key(&mut app, NamedKey::Delete);
    settle(&mut app);
    assert_eq!(doc_text(&app), text.replacen("开头正文", "开头文", 1));
    app.scroll_markdown_to(app.preview.markdown.max_scroll());
    settle(&mut app);
    assert!(app.preview.markdown.scroll() > app.preview.markdown.area.h);
    character_key(&mut app, "z", winit::keyboard::KeyCode::KeyZ, true);
    settle(&mut app);
    assert_eq!(doc_text(&app), text);
    assert!(app.preview.markdown.scroll() < app.preview.markdown.area.h);
}

#[test]
fn leaving_split_source_with_escape_preserves_edit_focus() {
    let (mut app, _dir) = live_doc("split-source-focus", "甲乙丙\n");
    app.window.focused = true;
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    put_caret(&mut app, "甲", true);
    named_key(&mut app, NamedKey::Escape);
    settle(&mut app);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Preview
    );
    assert!(app.live_caret_shown());
    assert!(app.ime.cursor.is_some());
}

/// 不假定一次按键等于一次撤销。按编辑器的实际分组记录每一步，包括替换为相同文本的事务。
fn check_history(app: &mut App, original: &str, seed: u64) {
    let mut states = Vec::new();
    loop {
        let doc = app.editor.active().unwrap();
        let before = doc.text().rope().unwrap().clone();
        let revision = doc.revision;
        app.run(Command::Undo);
        if app.editor.active().unwrap().revision == revision {
            break;
        }
        states.push(before);
        assert!(states.len() < 1024, "撤销未收敛 seed={seed:#x}");
    }
    assert!(!states.is_empty());
    assert_eq!(doc_text(app), original, "撤销 seed={seed:#x}");
    settle(app);
    assert_parsed_matches_full(app);
    for (step, expected) in states.iter().rev().enumerate() {
        app.run(Command::Redo);
        assert_eq!(
            app.editor.active().unwrap().text().rope().unwrap(),
            expected,
            "重做 seed={seed:#x} step={step}"
        );
    }
    assert!(app.editor.active().unwrap().redo_origin().is_none());
    settle(app);
    assert_parsed_matches_full(app);
}

#[test]
fn burst_editing_roundtrips_history_and_matches_full_parse() {
    for (seed, original, anchor) in [
        (
            0xd119_1357_u64,
            "# 标题\r\n\r\n- 起点**粗体**👨‍👩‍👧‍👦\r\n- [ ] 任务\r\n",
            "起点",
        ),
        (
            0x7025_abcd,
            "> 引用\n\n| 左 | 右 |\n| --- | --- |\n| 甲 | 乙 |\n\n尾段\n",
            "甲",
        ),
        (
            0x594b_2468,
            "开头\n\n段落 ![图](missing.png) [链接](#标题)\n\n结尾",
            "段落 ",
        ),
    ] {
        let (mut app, dir) = live_doc(&format!("md-burst-{seed:x}"), original);
        put_caret(&mut app, anchor, true);
        app.start_live_editing();
        for (index, action) in replay::generated(seed).take(192).enumerate() {
            let step = index + 1;
            action.apply(&mut app);
            let doc = app.editor.active().unwrap();
            let len = doc.text().rope().unwrap().len_chars();
            assert!(
                doc.selection.head <= len && doc.selection.anchor <= len,
                "seed={seed:#x} step={step} action={action:?}"
            );
            if step % 32 == 0 {
                settle(&mut app);
                assert_parsed_matches_full(&app);
            } else if step % 7 == 0 {
                paint_once(&mut app);
            }
        }
        check_history(&mut app, original, seed);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn matching_revisions_do_not_make_a_previous_tabs_preview_current() {
    let dir = sample_folder("md-preview-identity");
    let mut app = app_with(&dir, false);
    app.editor.new_untitled_note();
    settle(&mut app);
    let first = app.editor.active().unwrap();
    let (id, revision) = (first.id, first.revision);
    assert!(app.markdown_caret_source().is_some());

    // 只切换编辑器标签，保留上一帧的预览，覆盖调度器尚未运行的间隙。
    app.editor.new_untitled_note();
    let other = app.editor.active().unwrap();
    assert_ne!(other.id, id);
    assert_eq!(other.revision, revision);
    assert_eq!(app.markdown_caret_source(), None);

    settle(&mut app);
    assert_eq!(app.markdown_caret_source(), Some(0));
    assert_parsed_matches_full(&app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn changing_line_breaks_replaces_the_preview_without_editing_the_document() {
    let (mut app, dir) = live_doc("md-preview-options", "甲\n乙");
    let before = app.preview.markdown.parsed_version().unwrap();
    let revision = app.editor.active().unwrap().revision;
    let keep = app.markdown_preserve_line_breaks();
    app.config.markdown_preserve_line_breaks = Some(!keep);
    settle(&mut app);
    assert_eq!(app.editor.active().unwrap().revision, revision);
    assert_ne!(app.preview.markdown.parsed_version(), Some(before));
    assert_parsed_matches_full(&app);

    let version = app.preview.markdown.parsed_version().unwrap();
    app.preview.markdown.invalidate_math_caches();
    assert!(app.preview.markdown.parsed_version().is_none());
    settle(&mut app);
    assert_ne!(app.preview.markdown.parsed_version(), Some(version));
    assert_parsed_matches_full(&app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn delayed_parses_cannot_replace_a_newer_result_or_consume_its_request() {
    let (mut app, dir) = live_doc("md-parse-order", "旧版\n");
    let old = app.editor.active().unwrap().revision;
    app.run(Command::Paste("新版".into()));
    let doc = app.editor.active().unwrap();
    let (id, rev) = (doc.id, doc.revision);
    let opts = app.markdown_parse_options();
    let mut other = opts;
    other.strict_mode = !opts.strict_mode;
    let md = &mut app.preview.markdown;
    md.pending = Some(rev);
    let serial = md.session.parse_serial;
    md.queue_parse_result(plinth_editor::DocumentId(id.0 + 1), rev, opts, "其他文档");
    md.queue_parse_result(id, rev, other, "不同选项");
    md.queue_parse_result(id, old, opts, "旧版\n");
    app.poll_markdown();
    assert_eq!(app.preview.markdown.pending, Some(rev));
    assert_eq!(app.preview.markdown.session.parse_serial, serial);

    let md = &app.preview.markdown;
    md.queue_parse_result(id, rev, opts, &doc_text(&app));
    md.queue_parse_result(id, old, opts, "旧版\n");
    app.poll_markdown();
    assert_eq!(app.preview.markdown.pending, None);
    assert_eq!(app.preview.markdown.session.parse_serial, serial + 1);
    assert_parsed_matches_full(&app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn inline_format_history_restores_the_original_selection_and_planned_landing() {
    use plinth_core::Selection;
    for eol in ["\n", "\r\n"] {
        for before in [Selection::point(1), Selection::new(2, 0)] {
            let original = format!("甲乙{eol}");
            let (mut app, dir) = live_doc("format-selection-history", &original);
            app.editor.active_mut().unwrap().selection = before;
            app.live_format_pair("<u>", "</u>");
            let formatted = doc_text(&app);
            let after = app.editor.active().unwrap().selection;
            assert!(
                formatted.contains("<u>") && formatted.contains("</u>"),
                "{formatted}"
            );
            app.run(Command::Undo);
            assert_eq!(doc_text(&app), original);
            assert_eq!(app.editor.active().unwrap().selection, before);
            app.run(Command::Redo);
            assert_eq!(doc_text(&app), formatted);
            assert_eq!(app.editor.active().unwrap().selection, after);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn clear_formatting_on_visible_text_preserves_selection_and_history() {
    use crate::keymap::Action;
    use plinth_core::Selection;
    for eol in ["\n", "\r\n"] {
        let prefix = format!("开头{eol}正文 ");
        let at = prefix.chars().count();
        for (left, right) in [("**", "**"), ("==", "=="), ("<u>", "</u>"), ("***", "***")] {
            let source = format!("{prefix}{left}旅行{right} **保留**{eol}");
            let (mut app, dir) = live_doc("clear-visible", &source);
            let start = at + left.len();
            let before = Selection::new(start + 2, start);
            app.editor.active_mut().unwrap().selection = before;
            settle(&mut app);
            assert!(app.run_action(Action::MarkdownClearFormatting));
            let expected = format!("{prefix}旅行 **保留**{eol}");
            assert_eq!(doc_text(&app), expected);
            assert_eq!(
                app.editor.active().unwrap().selection,
                Selection::new(at + 2, at)
            );
            app.run(Command::Undo);
            assert_eq!(doc_text(&app), source);
            assert_eq!(app.editor.active().unwrap().selection, before);
            app.run(Command::Redo);
            assert_eq!(doc_text(&app), expected);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn entering_over_a_reversed_selection_restores_its_direction_on_undo() {
    use plinth_core::Selection;
    for eol in ["\n", "\r\n"] {
        let source = format!("甲乙丙丁{eol}");
        let (mut app, dir) = live_doc("enter-direction-history", &source);
        let before = Selection::new(3, 1);
        app.editor.active_mut().unwrap().selection = before;
        named_key(&mut app, NamedKey::Enter);
        let entered = doc_text(&app);
        let doc = app.editor.active().unwrap();
        let after = (doc.selection, doc.paragraph_starts().to_vec());
        assert_ne!(entered, source);
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.editor.active().unwrap().selection, before);
        app.run(Command::Redo);
        let doc = app.editor.active().unwrap();
        assert_eq!(doc_text(&app), entered);
        assert_eq!(
            (doc.selection, doc.paragraph_starts()),
            (after.0, after.1.as_slice())
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn inline_snippet_replaces_trigger_and_restores_the_placeholder_in_one_step() {
    use plinth_core::Selection;
    for eol in ["\r\n", "\n"] {
        let original = format!("首段{eol}甲/kw乙");
        let (mut app, dir) = live_doc("snippet-history", &original);
        put_caret(&mut app, "/kw", true);
        let before = app.editor.active().unwrap().selection;
        let revision = app.editor.active().unwrap().revision;
        assert!(app.apply_snippet("上\n下$0尾", true, before.head - 3));
        let expected = format!("首段{eol}甲上{eol}下尾乙");
        let after = Selection::point(expected.chars().count() - 2);
        assert_eq!(doc_text(&app), expected);
        assert_eq!(app.editor.active().unwrap().selection, after);
        assert_eq!(app.editor.active().unwrap().revision, revision + 1);
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), original);
        assert_eq!(app.editor.active().unwrap().selection, before);
        app.run(Command::Redo);
        assert_eq!(doc_text(&app), expected);
        assert_eq!(app.editor.active().unwrap().selection, after);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn automatic_separator_owns_only_its_second_undo_step() {
    use plinth_core::Selection;
    for eol in ["\n", "\r\n"] {
        let source = format!("正文{eol}{eol}***");
        let raw = format!("{source}{eol}");
        let transformed = format!("{raw}{eol}");
        let (mut app, dir) = live_doc("rule-paragraph-history", &source);
        put_caret(&mut app, "***", true);
        app.start_live_editing();
        named_key(&mut app, NamedKey::Enter);
        let check = |app: &App, text: &str, starts: &[usize]| {
            let doc = app.editor.active().unwrap();
            assert_eq!(doc_text(app), text);
            assert_eq!(doc.selection, Selection::point(text.chars().count()));
            assert_eq!(doc.paragraph_starts(), starts);
        };
        check(&app, &transformed, &[transformed.len()]);
        for (command, text) in [
            (Command::Undo, &raw),
            (Command::Undo, &source),
            (Command::Redo, &raw),
        ] {
            app.run(command);
            check(&app, text, &[]);
        }
        app.run(Command::Redo);
        check(&app, &transformed, &[transformed.len()]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn ordinary_typing_undo_stops_at_the_paragraph_break() {
    for eol in ["\n", "\r\n"] {
        let source = format!("甲{eol}{eol}乙");
        let (mut app, dir) = live_doc("typing-after-enter", &source);
        put_caret(&mut app, "甲", true);
        named_key(&mut app, NamedKey::Enter);
        let entered = doc_text(&app);
        let doc = app.editor.active().unwrap();
        let caret = doc.selection;
        let starts = doc.paragraph_starts().to_vec();
        assert!(!starts.is_empty());
        for text in ["a", "b"] {
            app.run(Command::Insert(text.into()));
        }
        let typed = doc_text(&app);
        assert!(typed.contains("ab"));
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), entered);
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.selection, caret);
        assert_eq!(doc.paragraph_starts(), starts);
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), source);
        app.run(Command::Redo);
        app.run(Command::Redo);
        assert_eq!(doc_text(&app), typed);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn structural_keys_defer_to_multiple_cursors() {
    use plinth_core::Selection;
    use winit::keyboard::Key;

    let source = "甲\n乙";
    let (mut app, dir) = live_doc("multi-structural-keys", source);
    let cursors = vec![Selection::point(1), Selection::point(3)];
    app.editor
        .active_mut()
        .unwrap()
        .set_selections(cursors.clone(), 0);
    for key in [
        NamedKey::Enter,
        NamedKey::Tab,
        NamedKey::Backspace,
        NamedKey::Delete,
    ] {
        assert!(!app.markdown_key(&Key::Named(key), false), "{key:?}");
        assert_eq!(doc_text(&app), source);
        assert_eq!(
            app.editor.active().unwrap().selections(),
            (cursors.clone(), 0)
        );
    }
    named_key(&mut app, NamedKey::Enter);
    assert_eq!(doc_text(&app), "甲\n\n乙\n");
    assert!(app.editor.active().unwrap().has_cursors());
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn alternating_cjk_quotes_after_keyboard_exit() {
    for (exit, open, close, gap) in [
        (NamedKey::Tab, "“", "”", ""),
        (NamedKey::ArrowRight, "‘", "’", "又说"),
    ] {
        let (mut app, dir) = live_doc("md-cjk-exit", "说");
        put_caret(&mut app, "说", true);
        app.on_ime(Ime::Commit(open.into()));
        app.on_ime(Ime::Commit("甲".into()));
        named_key(&mut app, exit);
        if !gap.is_empty() {
            app.on_ime(Ime::Commit(gap.into()));
        }
        let prefix = format!("说{open}甲{close}{gap}");
        app.on_ime(Ime::Commit(close.into()));
        assert_eq!(with_caret(&app), format!("{prefix}{open}|{close}"));
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), format!("{prefix}{close}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn structural_keys_leave_the_source_intact_until_ime_commit() {
    let source = "前文\n\n```rust\n\n后文\n";
    let (mut app, dir) = live_doc("ime-fence-enter", source);
    put_caret(&mut app, "```rust", true);
    let before = app.editor.active().unwrap().selection;
    app.on_ime(Ime::Preedit("kong".into(), Some((4, 4))));
    for key in [
        NamedKey::Enter,
        NamedKey::Tab,
        NamedKey::Backspace,
        NamedKey::Delete,
    ] {
        named_key(&mut app, key);
        assert_eq!(doc_text(&app), source, "{key:?}");
        assert_eq!(app.editor.active().unwrap().selection, before);
    }
    app.on_ime(Ime::Commit("空".into()));
    assert_eq!(doc_text(&app), source.replace("rust", "rust空"));
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), source);

    // 取消组字后下一个真实回车仍应触发围栏补全。
    app.on_ime(Ime::Preedit("qu".into(), Some((2, 2))));
    app.on_ime(Ime::Preedit(String::new(), None));
    named_key(&mut app, NamedKey::Enter);
    assert_eq!(with_caret(&app), "前文\n\n```rust\n|\n```\n\n后文\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cross_container_replace_undo_redo_and_line_breaks_toggle() {
    use plinth_richtext::{ByteOffset, Decoration, DecorationId, DecorationLayer, MarkStyle};

    let initial = "> quote start\n> quote end\n\n- list one\n- list two\n\nTail\n";
    let (mut app, dir) = live_doc("matrix-m5", initial);
    settle(&mut app);

    // Register a persistent decoration on `Tail` and verify it maps + survives line-break toggle.
    let tail_start = initial.find("Tail").unwrap();
    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::mark(
            DecorationId(901),
            DecorationLayer::Annotation,
            ByteOffset::range(tail_start..tail_start + "Tail".len()),
            MarkStyle::SolidUnderline(plinth_render::Color::hex(0x44aa88)),
        ));

    // 1. Cross-container selection replace (from `quote end` across blank gap into `list one`).
    let from = initial.find("quote end").unwrap();
    let to = initial.find("list one").unwrap() + "list one".len();
    {
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        doc.selection = plinth_core::Selection::new(rope.byte_to_char(from), rope.byte_to_char(to));
    }
    app.start_live_editing();
    app.run(plinth_editor::Command::Insert("merged line".into()));
    settle(&mut app);
    assert!(doc_text(&app).contains("merged line"));
    assert_parsed_matches_full(&app);

    let new_tail_start = doc_text(&app).find("Tail").unwrap();
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .get(DecorationId(901))
            .map(|d| d.range.clone()),
        Some(ByteOffset::range(
            new_tail_start..new_tail_start + "Tail".len()
        ))
    );

    // 2. Toggle MarkdownPreserveLineBreaks off & on while keeping decoration & live editing active.
    app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
    settle(&mut app);
    assert!(!app.markdown_preserve_line_breaks());
    assert!(app.live_editing());
    assert!(
        app.preview
            .markdown
            .session
            .decorations
            .get(DecorationId(901))
            .is_some()
    );
    assert_parsed_matches_full(&app);

    app.settings_toggle(crate::layout::Setting::MarkdownPreserveLineBreaks);
    settle(&mut app);
    assert!(app.markdown_preserve_line_breaks());
    assert_parsed_matches_full(&app);

    // 3. Undo and Redo restore exact cross-container source and decoration anchor.
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), initial);
    assert_parsed_matches_full(&app);

    app.run(plinth_editor::Command::Redo);
    settle(&mut app);
    assert!(doc_text(&app).contains("merged line"));
    assert_parsed_matches_full(&app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[inline(never)]
fn unmapped_reload_sanitizes_decorations_and_search_hash_tracks_middle_matches() {
    use plinth_richtext::{
        ByteOffset, Decoration, DecorationId, DecorationLayer, MarkStyle, WidgetStyle,
    };

    let md = "xyz AAA xyz BBB xyz\n";
    let (mut app, dir) = live_doc("ch05-08-deco-search", md);
    let pt = point_of(&app, 1);
    super::click(&mut app, pt);
    paint(&mut app);

    // 1. Search decoration key detects changes in middle matches even when endpoints & count match.
    app.open_search(false);
    app.bars.find.input.set_text("xyz");
    app.bars.search.set_query("xyz");
    app.search_changed();
    paint(&mut app);
    let middle_before: Vec<usize> = app
        .preview
        .markdown
        .session
        .decorations
        .in_layer(DecorationLayer::Search)
        .map(|d| d.range.start.0)
        .collect();
    assert_eq!(middle_before.len(), 3);

    // Shift only the middle match ("AAA xyz BBB" -> "AA xyz BBBB"): count, first, last, and current match stay equal.
    let mid_start = md.find("AAA xyz BBB").unwrap();
    let mid_end = mid_start + "AAA xyz BBB".len();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(mid_start, mid_end);
    app.run(plinth_editor::Command::Insert("AA xyz BBBB".into()));
    settle(&mut app);
    app.search_changed();
    paint(&mut app);
    let middle_after: Vec<usize> = app
        .preview
        .markdown
        .session
        .decorations
        .in_layer(DecorationLayer::Search)
        .map(|d| d.range.start.0)
        .collect();
    assert_eq!(middle_after.len(), 3);
    assert_eq!(middle_before[0], middle_after[0]);
    assert_eq!(middle_before[2], middle_after[2]);
    assert_ne!(middle_before[1], middle_after[1]);

    // 2. Unmapped revision jump (> EDIT_LOG sealed edits) clears AiPreview and clamps Annotation.
    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::inline_widget(
            DecorationId(50),
            DecorationLayer::AiPreview,
            ByteOffset(16),
            "ghost",
            WidgetStyle {
                color: plinth_render::Color::hex(0x888888),
                background: None,
                italic: true,
            },
        ));
    let len_now = doc_text(&app).len();
    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::mark(
            DecorationId(51),
            DecorationLayer::Annotation,
            ByteOffset::range(4..len_now - 1),
            MarkStyle::SolidUnderline(plinth_render::Color::hex(0x3366ff)),
        ));
    app.sync_markdown_decorations();

    // Perform 70 sealed edits (> EDIT_LOG=64) so byte_changes_since(prev_rev) returns None.
    for _ in 0..70 {
        app.editor.active_mut().unwrap().history.seal();
        app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
        app.run(plinth_editor::Command::Insert("a".into()));
    }
    app.editor.active_mut().unwrap().history.seal();
    app.run(plinth_editor::Command::SelectAll);
    app.run(plinth_editor::Command::Insert("abc 中文\n".into()));
    settle(&mut app);
    app.sync_markdown_decorations();

    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .layer_len(DecorationLayer::AiPreview),
        0
    );
    let clamped = app
        .preview
        .markdown
        .session
        .decorations
        .get(DecorationId(51))
        .unwrap()
        .range
        .clone();
    let new_text = doc_text(&app);
    assert!(new_text.is_char_boundary(clamped.start.0));
    assert!(new_text.is_char_boundary(clamped.end.0));
    assert!(clamped.end.0 <= new_text.len());

    let _ = std::fs::remove_dir_all(&dir);
}
