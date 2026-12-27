//! A pointer acts on the frame the writer saw. A new parse, a navigation
//! measurement and a paint can each be at different source revisions.
use super::{App, MarkdownPreview, MarkdownVersion, laid::Laid, markdown};
use plinth_core::Selection;
use plinth_richtext::{ByteOffset, ChangeSeq};

pub(super) struct FrameSource {
    version: MarkdownVersion,
    revision: u64,
    options: markdown::ParseOptions,
    bottom: f32,
    pub(super) saved: Option<Box<plinth_richtext::layout::VisibleHits>>,
}

impl MarkdownPreview {
    /// Multiple key events before a paint must retain the original viewport.
    pub(crate) fn preserve_source_frame(&mut self) {
        if let Some(frame) = &mut self.presented
            && frame.saved.is_none()
            && let Some(laid) = &self.session.layout
        {
            frame.saved = Some(Box::new(
                laid.visible_hits(self.drawn.clip(), self.drawn.visual_offset()),
            ));
        }
    }
}

impl App {
    /// Widgets continue to require the exact parsed version. Text can move
    /// with a tracked, disjoint change. Its live layout already shifted all
    /// subsequent block ranges, so never apply that edit a second time.
    pub(crate) fn publish_source_frame(&mut self, laid: &Laid, reveal: Option<usize>) {
        // 导航测量可能比屏幕早好几个按键。组字时为了放候选框临时展开
        // 的标记也不能改变上屏时真正替换的范围。
        let composing = !self.preedit_at(crate::app::Focus::Editor).is_empty();
        let md = &mut self.preview.markdown;
        if !composing {
            if let (Some(doc), Some(rev), Some(at)) =
                (md.session.doc_id, laid.live_revision(), reveal)
            {
                md.session.live.set_layout_caret(doc, rev, at);
            } else {
                md.session.live.clear_layout_caret();
            }
        }
        md.presented = md.parsed_version().map(|version| FrameSource {
            version,
            revision: laid.live_revision().unwrap_or(version.revision),
            options: md.session.parse_options(),
            bottom: md.drawn.screen_y(laid.body_bottom()),
            saved: None,
        });
    }
}

/// A missing source can be a genuine click in the margin or below the body.
/// An unprovable target rejects the entire gesture before changing the session.
pub(super) struct FrameHit {
    pub source: Option<usize>,
    pub below_body: bool,
    changes: ChangeSeq,
}

impl FrameHit {
    pub fn shifted(&self) -> bool {
        !self.changes.is_empty()
    }

    pub fn accepts(&self, app: &App, selection: Selection) -> bool {
        if !self.shifted() {
            return true;
        }
        let Some(text) = app.editor.active().and_then(|doc| doc.text().rope()) else {
            return false;
        };
        selection.to() <= text.len_chars()
            && self.changes.was_untouched(
                ByteOffset(text.char_to_byte(selection.from()))
                    ..ByteOffset(text.char_to_byte(selection.to())),
            )
    }
}

impl App {
    pub(super) fn frame_hit(&self, x: f32, y: f32) -> Option<FrameHit> {
        let md = &self.preview.markdown;
        let frame = md.presented.as_ref()?;
        let doc = self.editor.active()?;
        if Some(frame.version) != self.hits.markdown_version
            || frame.version.doc != doc.id
            || md.session.doc_id != Some(doc.id)
            || frame.options != self.markdown_parse_options()
        {
            return None;
        }
        // A stale table cell or image cannot fall through to the nearest text.
        if !self.markdown_hits_current()
            && (self
                .hits
                .markdown_tables
                .iter()
                .any(|t| t.visible.contains(x, y))
                || self.hits.markdown_source_targets.iter().any(|t| {
                    t.rect.contains(x, y) || t.preview_rect.is_some_and(|r| r.contains(x, y))
                }))
        {
            return None;
        }

        let source = md.source_at(x, y);
        let below_body = y >= frame.bottom;
        if frame.revision == doc.revision {
            return Some(FrameHit {
                source,
                below_body,
                changes: ChangeSeq::default(),
            });
        }
        let changes = ChangeSeq::from_byte_changes(doc.byte_changes_since(frame.revision)?);
        let rope = doc.text().rope()?;
        let old = ByteOffset(source?);
        let at = changes.map_untouched(old..old)?.start.0;
        if rope.char_to_byte(rope.try_byte_to_char(at).ok()?) != at
            || (below_body && at != rope.len_bytes())
        {
            return None;
        }
        Some(FrameHit {
            source: Some(at),
            below_body,
            changes,
        })
    }
}
