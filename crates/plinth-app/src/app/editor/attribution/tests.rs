//! 编辑器 AI 内容归属生命周期、粘贴链路、高亮同步与重映射测试。

#[cfg(feature = "experimental-modules")]
use std::path::PathBuf;

use plinth_config::Config;
#[cfg(feature = "experimental-modules")]
use plinth_config::WorkspaceLayout;
#[cfg(feature = "experimental-modules")]
use plinth_core::Selection;
#[cfg(feature = "experimental-modules")]
use plinth_editor::PreviewMode;
use plinth_editor::{Command, Editor};
#[cfg(feature = "experimental-modules")]
use plinth_richtext::DecorationLayer;

use super::*;
use crate::keymap::Action;

#[cfg(feature = "experimental-modules")]
fn test_app() -> App {
    let config = Config {
        experimental_agent: Some(true),
        ..Config::default()
    };
    let mut app = App::new(Editor::default(), None, Bench::from_env(), config);
    app.focus = Focus::Editor;
    app
}

#[cfg(feature = "experimental-modules")]
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("plinth-attr-test-{}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(feature = "experimental-modules")]
#[test]
fn paste_as_ai_records_span_and_manual_edit_splits_into_human() {
    let mut app = test_app();
    app.new_file();
    app.run(Command::Insert("Hello World".to_owned()));
    app.clipboard.copied = Some(" AI Text".to_owned());

    assert!(app.run_action(Action::PasteAsAi));
    assert!(app.attribution_enabled());

    let doc = app.editor.active().unwrap();
    let text = doc.text_range(0, usize::MAX).unwrap();
    assert_eq!(text, "Hello World AI Text");
    assert_eq!(doc.attribution.spans().len(), 1);
    assert_eq!(doc.attribution.spans()[0].start, 11);
    assert_eq!(doc.attribution.spans()[0].end, 19);

    // 在 AI 段落中间手动输入人类文本：归属区间应即时拆成两段，新输入部分为人类撰写。
    app.editor.active_mut().unwrap().selection = Selection::point(15);
    app.run(Command::Insert("MY ".to_owned()));

    let doc = app.editor.active().unwrap();
    let updated = doc.text_range(0, usize::MAX).unwrap();
    assert_eq!(updated, "Hello World AI MY Text");
    let spans: Vec<(usize, usize)> = doc
        .attribution
        .spans()
        .iter()
        .map(|s| (s.start, s.end))
        .collect();
    assert_eq!(spans, vec![(11, 15), (18, 22)]);
}

#[cfg(feature = "experimental-modules")]
#[test]
fn paste_edits_from_ai_only_marks_rewritten_words() {
    let mut app = test_app();
    app.new_file();
    app.run(Command::Insert("The quick brown fox jumps.".to_owned()));
    app.editor.active_mut().unwrap().selection = Selection::new(0, 26);
    app.clipboard.copied = Some("The fast brown wolf jumps.".to_owned());

    assert!(app.run_action(Action::PasteEditsFromAi));

    let doc = app.editor.active().unwrap();
    let text = doc.text_range(0, usize::MAX).unwrap();
    assert_eq!(text, "The fast brown wolf jumps.");
    let marked: Vec<String> = doc
        .attribution
        .spans()
        .iter()
        .map(|s| text.chars().skip(s.start).take(s.end - s.start).collect())
        .collect();
    assert_eq!(marked, vec!["fast".to_owned(), "wolf".to_owned()]);
}

#[cfg(feature = "experimental-modules")]
#[test]
fn mark_selection_and_clear_attribution_support_selection_and_last_paste() {
    let mut app = test_app();
    app.new_file();
    app.run(Command::Insert("Lead: ".to_owned()));
    app.clipboard.copied = Some("Snippet".to_owned());

    // 普通粘贴默认是人类文本，但记录了 `last_paste`，可用「将刚粘贴内容标为 AI」一键转换。
    assert!(app.run_action(Action::Paste));
    let doc = app.editor.active().unwrap();
    assert!(doc.attribution.is_empty());

    assert!(app.run_action(Action::MarkSelectionAsAi));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.attribution.spans().len(), 1);
    assert_eq!(doc.attribution.spans()[0].start, 6);
    assert_eq!(doc.attribution.spans()[0].end, 13);

    // 选中前 4 个字符标记回人类写作。
    app.editor.active_mut().unwrap().selection = Selection::new(6, 10);
    assert!(app.run_action(Action::ClearSelectionAttribution));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.attribution.spans().len(), 1);
    assert_eq!(doc.attribution.spans()[0].start, 10);
    assert_eq!(doc.attribution.spans()[0].end, 13);

    // 无选区且无有效 last_paste 时提示需要选区，不改动归属。
    app.editor.active_mut().unwrap().selection = Selection::point(0);
    app.attribution.last_paste = None;
    assert!(app.run_action(Action::MarkSelectionAsAi));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.attribution.spans().len(), 1);
}

#[test]
fn detect_clipboard_ai_hint_checks_bundle_html_and_transcript_without_guessing() {
    assert_eq!(
        detect_clipboard_ai_hint(Some("com.openai.chat"), None, "hello"),
        Some("ChatGPT")
    );
    assert_eq!(
        detect_clipboard_ai_hint(Some("com.anthropic.claudefordesktop"), None, "hello"),
        Some("Claude")
    );
    assert_eq!(
        detect_clipboard_ai_hint(Some("com.todesktop.230313mzl4w4u92"), None, "hello"),
        Some("Cursor")
    );
    assert_eq!(
        detect_clipboard_ai_hint(
            None,
            Some("<!--SourceURL:https://claude.ai/chat/123-->"),
            "hello"
        ),
        Some("Claude")
    );
    assert_eq!(
        detect_clipboard_ai_hint(None, Some("https://gemini.google.com/app"), "hello"),
        Some("Gemini")
    );
    assert_eq!(
        detect_clipboard_ai_hint(None, None, "You\nHi there\n\nChatGPT\nHello!"),
        Some("ChatGPT")
    );
    assert_eq!(
        detect_clipboard_ai_hint(
            Some("com.apple.Safari"),
            Some("<!--SourceURL:https://example.com-->"),
            "Regular copied markdown paragraph."
        ),
        None
    );
}

#[cfg(feature = "experimental-modules")]
#[test]
#[allow(clippy::disallowed_methods)]
fn sidecar_saves_and_remaps_after_external_edit() {
    let dir = temp_dir("remap");
    let plinth_dir = dir.join(".plinth");
    std::fs::create_dir_all(&plinth_dir).unwrap();
    std::fs::write(
        plinth_dir.join("config.json"),
        "{\"attribution\":{\"enabled\":true,\"showHighlights\":true}}\n",
    )
    .unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "Human head. ").unwrap();

    let mut app = test_app();
    app.open_path(&dir);
    app.open_path(&note);
    assert!(app.attribution_enabled());

    let doc_id = app.editor.active().unwrap().id;
    app.editor.document_mut(doc_id).unwrap().selection = Selection::point(12);
    app.clipboard.copied = Some("AI tail.".to_owned());
    assert!(app.run_action(Action::PasteAsAi));
    app.save_active();

    let layout = WorkspaceLayout::new(&dir);
    let sidecar_path = layout.attribution_path("note.md").unwrap();
    assert!(sidecar_path.is_file());
    let loaded =
        AttributionDocument::load_for_file(&layout, "note.md", "Human head. AI tail.").unwrap();
    assert_eq!(loaded.map.spans().len(), 1);

    // 模拟外部工具直接修改文件开头并重新打开：应借助基线 / Quote 重映射平滑平移。
    let updated = "Intro paragraph.\n\nHuman head. AI tail.";
    std::fs::write(&note, updated).unwrap();

    let mut app2 = test_app();
    app2.open_path(&dir);
    app2.open_path(&note);
    let reopened = app2.editor.active().unwrap();
    assert_eq!(reopened.attribution.spans().len(), 1);
    let span = &reopened.attribution.spans()[0];
    let slice: String = updated
        .chars()
        .skip(span.start)
        .take(span.end - span.start)
        .collect();
    assert_eq!(slice, "AI tail.");

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "experimental-modules")]
#[test]
#[allow(clippy::disallowed_methods)]
fn toggle_attribution_and_preview_decorations_sync_cleanly() {
    let dir = temp_dir("preview-deco");
    let note = dir.join("doc.md");
    std::fs::write(&note, "# Title\n\nParagraph written by AI.\n").unwrap();

    let mut app = test_app();
    app.open_path(&dir);
    app.open_path(&note);
    app.set_preview_mode(PreviewMode::Preview);

    let doc_id = app.editor.active().unwrap().id;
    app.editor.document_mut(doc_id).unwrap().selection = Selection::new(9, 33);
    assert!(app.run_action(Action::MarkSelectionAsAi));

    let ai_widget_id = plinth_richtext::DecorationId(99);
    app.preview
        .markdown
        .session
        .decorations
        .upsert(plinth_richtext::Decoration::inline_widget(
            ai_widget_id,
            DecorationLayer::AiPreview,
            plinth_richtext::ByteOffset(0),
            " ghost",
            plinth_richtext::WidgetStyle {
                color: plinth_render::Color::hex(0x888888),
                background: None,
                italic: true,
            },
        ));

    app.sync_markdown_decorations();
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .layer_len(DecorationLayer::Attribution),
        1
    );
    assert!(
        app.preview
            .markdown
            .session
            .decorations
            .get(ai_widget_id)
            .is_some(),
        "同步归属层不得清空 AiPreview 挂件"
    );

    assert!(app.run_action(Action::ToggleAttribution));
    assert!(!app.attribution_highlights_visible(doc_id));
    app.sync_markdown_decorations();
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .layer_len(DecorationLayer::Attribution),
        0
    );
    assert!(
        app.preview
            .markdown
            .session
            .decorations
            .get(ai_widget_id)
            .is_some(),
        "关闭归属高亮不得清空 AiPreview 挂件"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "experimental-modules")]
#[test]
fn attribution_byte_ranges_refresh_on_same_char_len_utf8_edit_and_annotation_survives_undo_redo() {
    let dir = temp_dir("utf8-undo-redo-deco");
    let plinth_dir = dir.join(".plinth");
    std::fs::create_dir_all(&plinth_dir).unwrap();
    std::fs::write(
        plinth_dir.join("config.json"),
        "{\"attribution\":{\"enabled\":true,\"showHighlights\":true}}\n",
    )
    .unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "abcd tail").unwrap();

    let mut app = test_app();
    app.open_path(&dir);
    app.open_path(&note);
    app.set_preview_mode(PreviewMode::Preview);

    let doc_id = app.editor.active().unwrap().id;
    app.editor.document_mut(doc_id).unwrap().selection = Selection::new(5, 9);
    assert!(app.run_action(Action::MarkSelectionAsAi));

    let ann_id = plinth_richtext::DecorationId(77);
    app.preview
        .markdown
        .session
        .decorations
        .upsert(plinth_richtext::Decoration::mark(
            ann_id,
            DecorationLayer::Annotation,
            plinth_richtext::ByteOffset::range(5..9),
            plinth_richtext::MarkStyle::SolidUnderline(plinth_render::Color::hex(0x3366ff)),
        ));
    app.sync_markdown_decorations();

    // 用等字符数但更长 UTF-8 字节的中文替换前 4 字符：归属与批注字节区间都应右移到 9..13。
    {
        let doc = app.editor.document_mut(doc_id).unwrap();
        doc.selection = Selection::new(0, 4);
        doc.execute(Command::Insert("甲乙".to_owned()), 10, 4);
        doc.selection = Selection::point(2);
        doc.execute(Command::Insert("丙丁".to_owned()), 10, 4);
    }
    app.sync_markdown_decorations();
    let attr_dec = app
        .preview
        .markdown
        .session
        .decorations
        .in_layer(DecorationLayer::Attribution)
        .next()
        .expect("attribution mark");
    assert_eq!(attr_dec.range, plinth_richtext::ByteOffset::range(13..17));
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .get(ann_id)
            .unwrap()
            .range,
        plinth_richtext::ByteOffset::range(13..17)
    );

    // 连续 Undo / Redo 后，批注装饰仍能精确随文本回到旧位置再前进。
    app.editor
        .document_mut(doc_id)
        .unwrap()
        .execute(Command::Undo, 10, 4);
    app.sync_markdown_decorations();
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .get(ann_id)
            .unwrap()
            .range,
        plinth_richtext::ByteOffset::range(7..11)
    );

    app.editor
        .document_mut(doc_id)
        .unwrap()
        .execute(Command::Undo, 10, 4);
    app.sync_markdown_decorations();
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .get(ann_id)
            .unwrap()
            .range,
        plinth_richtext::ByteOffset::range(5..9)
    );

    app.editor
        .document_mut(doc_id)
        .unwrap()
        .execute(Command::Redo, 10, 4);
    app.sync_markdown_decorations();
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .get(ann_id)
            .unwrap()
            .range,
        plinth_richtext::ByteOffset::range(7..11)
    );

    app.editor
        .document_mut(doc_id)
        .unwrap()
        .execute(Command::Redo, 10, 4);
    app.sync_markdown_decorations();
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .get(ann_id)
            .unwrap()
            .range,
        plinth_richtext::ByteOffset::range(13..17)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "experimental-modules")]
#[test]
#[allow(clippy::disallowed_methods)]
fn app_new_with_preopened_workspace_loads_project_attribution_and_spans() {
    let dir = temp_dir("startup-load");
    let plinth_dir = dir.join(".plinth");
    std::fs::create_dir_all(&plinth_dir).unwrap();
    std::fs::write(
        plinth_dir.join("config.json"),
        "{\"attribution\":{\"enabled\":true,\"showHighlights\":true}}\n",
    )
    .unwrap();
    let note = dir.join("note.md");
    let content = "Human head. AI tail.";
    std::fs::write(&note, content).unwrap();

    let initial_map = plinth_core::attribution::AttributionMap::new(vec![
        plinth_core::attribution::AttributionSpan {
            start: 12,
            end: 20,
            contributor: Contributor {
                kind: ContributorKind::Ai,
                agent: Some("claude-code".to_owned()),
                model: Some("claude-sonnet-4-5".to_owned()),
                vendor: Some("anthropic".to_owned()),
            },
            quote: None,
            conversation_id: None,
            updated_at: None,
        },
    ]);
    let layout = WorkspaceLayout::new(&dir);
    AttributionDocument::save_for_file(&layout, "note.md", content, &initial_map).unwrap();

    let mut editor = Editor::default();
    editor.open_folder(&dir).unwrap();
    let idx = editor.open(&note);
    editor.active = Some(idx);
    let config = Config {
        experimental_agent: Some(true),
        ..Config::default()
    };
    let app = App::new(editor, None, Bench::from_env(), config);

    assert!(app.attribution_enabled());
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.attribution.spans().len(), 1);
    assert_eq!(doc.attribution.spans()[0].start, 12);
    assert_eq!(doc.attribution.spans()[0].end, 20);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn experimental_gate_disables_attribution_when_off() {
    let config = Config {
        attribution_enabled: Some(true),
        ..Config::default()
    };
    let mut app = App::new(Editor::default(), None, Bench::from_env(), config);
    app.focus = Focus::Editor;
    app.new_file();
    app.run(Command::Insert("Hello".to_owned()));
    app.clipboard.copied = Some(" AI".to_owned());

    assert!(!app.agent_enabled());
    assert!(!app.attribution_enabled());
    assert!(!app.action_available(Action::PasteAsAi));
    assert!(!app.action_available(Action::ToggleAttribution));
    assert!(!app.action_available(Action::MarkSelectionAsAi));
    assert!(!app.run_action(Action::PasteAsAi));

    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text_range(0, usize::MAX).as_deref(), Some("Hello"));
    assert!(doc.attribution.is_empty());
}
