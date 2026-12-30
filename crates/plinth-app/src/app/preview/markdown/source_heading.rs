//! 源码视图下的跨笔记标题定位。只在点击标题链接时按需核对原文。

use super::*;
use plinth_editor::markdown_budget;

/// 源码模式没有预览帧。后台只返回目标行，换文档、改字或移动选区后作废。
pub(super) struct SourceHeading {
    point: plinth_richtext::lifecycle::EditPoint<DocumentId>,
    options: markdown::ParseOptions,
    scroll: (f64, f32),
    reply: mpsc::Receiver<Result<Option<usize>, ()>>,
}

fn heading_line(parsed: &Markdown, anchor: &str) -> Option<usize> {
    let key = markdown::slug(anchor);
    let mut fallback = None;
    for ((block, line), slug) in parsed
        .blocks
        .iter()
        .zip(&parsed.lines)
        .zip(parsed.heading_keys())
    {
        let markdown::Block::Heading(_, inline) = block else {
            continue;
        };
        if inline.ids.iter().any(|id| id.eq_ignore_ascii_case(anchor))
            || slug.as_deref() == Some(anchor)
        {
            return Some(*line);
        }
        // 先找完整锚点，例如 a.b 不能被靠前的 ab 抢走。
        if slug.as_deref() == Some(key.as_str()) {
            fallback.get_or_insert(*line);
        }
    }
    fallback
}

impl MarkdownPreview {
    /// 主动导航、组字或换窗格时，迟到的标题定位不能替用户挪动光标。
    pub(in crate::app) fn cancel_source_heading(&mut self) {
        self.source_heading = None;
    }
}

impl App {
    pub(super) fn open_source_heading(&mut self, anchor: &str) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let target = percent_decode(anchor).to_lowercase();
        let options = self.markdown_parse_options();
        let md = &mut self.preview.markdown;
        md.pending_anchor = None;
        if md.is_checked(doc)
            && md.session.parse_options() == options
            && let Some(parsed) = md.parsed_for(doc.id)
            && !parsed.has_transient_blocks
        {
            let line = heading_line(parsed, &target);
            self.finish_source_heading(Ok(line));
            return;
        }

        let Some(rope) = doc.text().rope().cloned() else {
            return;
        };
        let bytes = markdown_budget::disk_bytes(rope.len_bytes(), doc.encoding);
        if bytes > markdown_budget::MAX_BYTES {
            self.flash(t!("preview-markdown-large-source"));
            return;
        }
        let (send, reply) = mpsc::channel();
        md.source_heading = Some(SourceHeading {
            point: crate::app::editor::edit_point(doc, false),
            options,
            scroll: (doc.scroll_line, doc.scroll_x),
            reply,
        });
        // 以已打开的缓冲区为准，不重新读盘。大文档沿用预览的解析前预算。
        let encoding = doc.encoding;
        self.spawn_then(crate::app::BackgroundJob::SourceHeadingLocated, move || {
            let text = rope.to_string();
            let result = if bytes as u64 > plinth_editor::LARGE_FILE
                && markdown_budget::Budget::scan(&text, encoding, || false).is_none()
            {
                Err(())
            } else {
                let parsed = markdown::parse_with_options(&text, options);
                Ok(heading_line(&parsed, &target))
            };
            let _ = send.send(result);
        });
    }

    pub(in crate::app) fn poll_source_heading(&mut self) {
        // 完成通知属于窗口。切到别的窗格后，旧请求也要失效，避免下次通知误用它。
        for pane in self.parked_previews_mut() {
            pane.markdown.cancel_source_heading();
        }
        let Some(jump) = self.preview.markdown.source_heading.take() else {
            return;
        };
        if !self.editor.active().is_some_and(|doc| {
            doc.preview_kind() == Some(PreviewKind::Markdown)
                && doc.preview_mode() == PreviewMode::Source
                && crate::app::editor::edit_point(doc, false) == jump.point
                && (doc.scroll_line, doc.scroll_x) == jump.scroll
        }) || self.markdown_parse_options() != jump.options
        {
            return;
        }
        match jump.reply.try_recv() {
            Ok(result) => self.finish_source_heading(result),
            Err(mpsc::TryRecvError::Empty) => self.preview.markdown.source_heading = Some(jump),
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
    }

    fn finish_source_heading(&mut self, result: Result<Option<usize>, ()>) {
        match result {
            Ok(Some(line)) => self.go_to(line, 0, 0),
            Ok(None) => self.flash(t!("preview-markdown-heading-not-found")),
            Err(()) => self.flash(t!("preview-markdown-large-source")),
        }
    }
}

// 主动控制通知顺序，不依赖线程调度和机器快慢。
#[cfg(test)]
fn delayed(app: &mut App) -> mpsc::Sender<Result<Option<usize>, ()>> {
    let (send, reply) = mpsc::channel();
    let doc = app.editor.active().unwrap();
    app.preview.markdown.source_heading = Some(SourceHeading {
        point: crate::app::editor::edit_point(doc, false),
        options: app.markdown_parse_options(),
        scroll: (doc.scroll_line, doc.scroll_x),
        reply,
    });
    send
}

#[test]
fn source_heading_yields_to_a_pending_ime_commit() {
    use crate::app::{BackgroundJob, snapshot};
    use winit::event::Ime;

    let dir = snapshot::empty_folder("source-heading-input");
    let path = dir.join("note.md");
    std::fs::write(&path, "首段\n\n## 目标\n").unwrap();
    for clear in [false, true] {
        let mut app = snapshot::blank_app(false);
        app.open_path(&path);
        app.set_preview_mode(PreviewMode::Source);
        app.focus = Focus::Editor;
        app.go_to(0, 0, 0);
        delayed(&mut app).send(Ok(Some(2))).unwrap();
        app.on_ime(Ime::Preedit("pin".into(), Some((3, 3))));
        if clear {
            app.on_ime(Ime::Preedit(String::new(), None));
        }
        app.finished(BackgroundJob::SourceHeadingLocated);
        app.on_ime(Ime::Commit("拼".into()));
        let doc = app.editor.active().unwrap();
        assert_eq!(
            doc.text().substring(0, doc.text().end_pos()),
            "拼首段\n\n## 目标\n"
        );
        assert_eq!(doc.selection.head, 1);
        app.run(plinth_editor::Command::Undo);
        let doc = app.editor.active().unwrap();
        assert_eq!(
            doc.text().substring(0, doc.text().end_pos()),
            "首段\n\n## 目标\n"
        );
        assert_eq!(doc.selection.head, 0);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn late_source_heading_cannot_override_a_newer_navigation() {
    use crate::app::{BackgroundJob, snapshot};
    let dir = snapshot::empty_folder("source-heading-delivery");
    let path = dir.join("target.md");
    std::fs::write(&path, format!("{}## 目标\n", "x\n".repeat(80))).unwrap();
    let mut app = snapshot::blank_app(false);
    app.open_path(&path);
    app.set_preview_mode(PreviewMode::Source);
    app.go_to(0, 0, 0);

    let finish = |app: &mut App| app.finished(BackgroundJob::SourceHeadingLocated);
    delayed(&mut app).send(Ok(Some(80))).unwrap();
    app.set_active_scroll(16.0);
    finish(&mut app);
    assert_eq!(app.editor.active().unwrap().scroll_line, 16.0);
    assert_eq!(app.editor.active().unwrap().selection.head, 0);

    app.go_to(0, 0, 0);
    delayed(&mut app).send(Ok(Some(80))).unwrap();
    app.go_to(0, 0, 0);
    finish(&mut app);
    assert_eq!(app.editor.active().unwrap().selection.head, 0);

    delayed(&mut app).send(Ok(Some(80))).unwrap();
    app.set_preview_mode(PreviewMode::Preview);
    app.set_preview_mode(PreviewMode::Source);
    finish(&mut app);
    assert_eq!(app.editor.active().unwrap().selection.head, 0);

    // 用户换窗格后，旧定位在切回之前或之后送达，都不应该挪动光标。
    let original = app.editor.panes.focused;
    delayed(&mut app).send(Ok(Some(80))).unwrap();
    app.run_action(crate::keymap::Action::SplitDown);
    let other = app.editor.panes.focused;
    assert_ne!(other, original);
    app.focus_pane(original);
    finish(&mut app);
    assert_eq!(app.editor.active().unwrap().selection.head, 0);
    for early in [false, true] {
        delayed(&mut app).send(Ok(Some(80))).unwrap();
        app.focus_pane(other);
        if early {
            finish(&mut app);
        }
        app.focus_pane(original);
        finish(&mut app);
        assert_eq!(app.editor.active().unwrap().selection.head, 0);
    }

    // 撤回后光标和内容看似没变，但原文已经经历过另一次编辑。
    delayed(&mut app).send(Ok(Some(80))).unwrap();
    app.run(plinth_editor::Command::Insert("甲".into()));
    app.run(plinth_editor::Command::Undo);
    finish(&mut app);
    assert_eq!(app.editor.active().unwrap().selection.head, 0);

    // 旧通知先到时，新请求的通道仍为空；新通知到达后只能执行最新一次。
    delayed(&mut app).send(Ok(Some(12))).unwrap();
    let latest = delayed(&mut app);
    finish(&mut app);
    assert_eq!(app.editor.active().unwrap().selection.head, 0);
    // 绘制时临时访问另一窗格，不影响当前请求。
    app.with_pane(other, |app| assert_eq!(app.editor.panes.focused, other));
    latest.send(Ok(Some(80))).unwrap();
    finish(&mut app);
    assert_eq!(app.editor.active().unwrap().selection.head, 160);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn source_heading_preserves_new_secondary_selections() {
    use crate::app::{BackgroundJob, snapshot};
    let dir = snapshot::empty_folder("source-heading-selections");
    let path = dir.join("note.md");
    std::fs::write(&path, "x\nx\n## 标题\n").unwrap();
    let mut app = snapshot::blank_app(false);
    app.open_path(&path);
    app.set_preview_mode(PreviewMode::Source);
    app.select(0, 1);
    delayed(&mut app).send(Ok(Some(2))).unwrap();
    app.select_all_occurrences();
    assert_eq!(app.editor.active().unwrap().extra_selections().len(), 1);
    app.finished(BackgroundJob::SourceHeadingLocated);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.selection.range(), 0..1);
    assert_eq!(doc.extra_selections().len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn source_heading_prefers_an_exact_anchor_to_a_normalized_match() {
    let md = markdown::parse("## ab\n\n## 目标 <a id=\"a.b\"></a>\n");
    assert_eq!(heading_line(&md, "ab"), Some(0));
    assert_eq!(heading_line(&md, "a.b"), Some(2));
    assert_eq!(heading_line(&md, "ab!"), Some(0));
    assert_eq!(heading_line(&md, "other"), None);
}
