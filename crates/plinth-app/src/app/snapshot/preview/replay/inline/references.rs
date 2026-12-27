//! 引用定义可在编辑窗口之外。分别核对首帧的解析版本和追平后的链接。
use super::*;
use plinth_core::Selection;
use plinth_preview::note_links::LinkTarget;

fn check_frame(app: &App, text: &str, caret: usize, settled: bool) {
    let doc = app.editor.active().unwrap();
    assert_eq!(doc_text(app), text);
    assert_eq!(doc.selection, Selection::point(caret));
    if !app.preview.markdown.is_checked(doc) {
        assert!(!settled, "修订 {:?} 未追平", doc.revision);
        assert!(!app.markdown_hits_current() || app.hits.markdown_links.is_empty());
        return;
    }
    let parsed = app.preview.markdown.session.parsed.as_deref().unwrap();
    // links_with_text 返回可见文字的原文范围，不含两侧方括号。
    let label = if text.starts_with('中') { 4..7 } else { 1..4 };
    assert_eq!(
        parsed.links_with_text(),
        [(label, LinkTarget::LocalPath("/url".into()), "foo")],
        "修订 {:?} 已追平，{text:?}, settled={settled}",
        doc.revision
    );
    assert_parsed_matches_full(app);
}

#[test]
fn quoted_reference_survives_typing_commit_undo_and_redo() {
    for eol in ["\n", "\r\n"] {
        for prefix in [
            "", "> ", "> - ", "- ", "- > ", "> 10. ", "> > ", ">>", ">\t", "   > ", ">",
        ] {
            let source = format!("[foo]{eol}{eol}{prefix}[foo]: /url{eol}");
            for anchor in ["", "[foo]"] {
                let at = anchor.len();
                let mut edited = source.clone();
                edited.insert(at, '中');
                for input in [Type("中"), Commit("中")] {
                    let (mut app, dir) = live_editing_doc("md-ref", &source, anchor, |app| {
                        app.config.ui_animations = Some(false);
                    });
                    check_frame(&app, &source, at, true);
                    for (action, text, caret) in [
                        (input, &edited, at + 1),
                        (Undo, &source, at),
                        (Redo, &edited, at + 1),
                    ] {
                        let before = app.editor.active().unwrap().revision;
                        action.apply(&mut app);
                        paint_once(&mut app);
                        let revision = app.editor.active().unwrap().revision;
                        assert_ne!(revision, before, "{action:?}");
                        check_frame(&app, text, caret, false);
                        assert_live_settled(&mut app);
                        assert_eq!(app.editor.active().unwrap().revision, revision);
                        check_frame(&app, text, caret, true);
                    }
                    std::fs::remove_dir_all(dir).unwrap();
                }
            }
        }
    }
}

#[test]
fn quoted_reference_tracks_definition_edits() {
    let source = "[foo]\n\n> [foo]: /url\n";
    for (old, new, target) in [("foo", "bar", None), ("/url", "/new", Some("/new"))] {
        let (mut app, dir) = live_editing_doc("md-ref-def", source, "", |_| {});
        let at = source.rfind(old).unwrap();
        app.editor.active_mut().unwrap().selection = Selection::new(at, at + old.len());
        Type(new).apply(&mut app);
        assert_live_settled(&mut app);
        assert_eq!(
            doc_text(&app),
            format!("{}{}{}", &source[..at], new, &source[at + old.len()..])
        );
        let full = assert_parsed_matches_full(&app);
        let expected = target.map(|url| (1..4, LinkTarget::LocalPath(url.into()), "foo"));
        assert_eq!(full.links_with_text(), expected.as_slice());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn quoted_reference_click_opens_the_local_note_after_typing() {
    for background in [false, true] {
        let (mut app, dir) = live_editing_doc(
            "md-ref-click",
            "[foo]\n\n> [foo]: target.md\n",
            "target.md",
            |app| {
                app.config.markdown_link_click = Some(plinth_config::LinkClickBehavior::Open);
            },
        );
        std::fs::write(dir.join("target.md"), "目标笔记").unwrap();
        let original = app.editor.active().unwrap().id;
        let rect = app.hits.markdown_links[0].0;
        set_caret(&mut app, "", false);
        app.preview.markdown.background_only = background;
        Type("中").apply(&mut app);
        paint_once(&mut app);
        if background {
            assert!(
                !app.preview
                    .markdown
                    .is_checked(app.editor.active().unwrap())
            );
            click(&mut app, (rect.x + rect.w / 2., rect.y + rect.h / 2.));
            assert_eq!(app.editor.active().unwrap().id, original);
        }
        put_caret(&mut app, "target.md", true);
        assert_parsed_matches_full(&app);
        // 按新原文的字节位置点击 foo 中间，避免沿用旧帧矩形。
        click_at(&mut app, "中[f".len());
        assert_eq!(doc_text(&app), "目标笔记");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn quoted_reference_still_points_across_a_half_typed_fence() {
    for eol in ["\n", "\r\n"] {
        for mark in ["```", "~~~"] {
            let original = format!("文中 [Foo]{eol}{eol}{eol}{eol}> - [foo]: /url{eol}");
            let prefix = format!("文中 [Foo]{eol}{eol}");
            let at = prefix.len();
            let mut draft = original.clone();
            draft.insert_str(at, mark);
            for background in [false, true] {
                let (mut app, dir) = live_editing_doc("md-ref-fence", &original, &prefix, |app| {
                    app.config.ui_animations = Some(false);
                });
                app.preview.markdown.background_only = background;
                let label = "文中 [".len();
                for (action, open) in [(Type(mark), true), (Undo, false), (Redo, true)] {
                    action.apply(&mut app);
                    paint_once(&mut app);
                    let expected = if open { &draft } else { &original };
                    assert_eq!(&doc_text(&app), expected);
                    let end = if open { at + mark.len() } else { at };
                    assert_eq!(
                        app.editor.active().unwrap().selection,
                        Selection::point(expected[..end].chars().count())
                    );
                    assert_live_settled(&mut app);
                    let full = assert_parsed_for_editing(&app, plinth_richtext::ByteOffset(end));
                    assert_eq!(full.has_transient_blocks, open);
                    assert_eq!(
                        full.links_with_text(),
                        [(
                            label..label + 3,
                            LinkTarget::LocalPath("/url".into()),
                            "Foo"
                        )]
                    );
                }
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }
}
