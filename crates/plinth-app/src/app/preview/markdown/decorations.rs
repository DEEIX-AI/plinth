//! Markdown 实时编辑预览装饰层同步。

use super::*;

/// 搜索高亮、断链诊断与 AI 归属层使用的保留 ID 段，避免与用户批注标识冲突。
const SEARCH_DECO_BASE: u64 = 0x4000_0000_0000_0000;
const DIAG_DECO_BASE: u64 = 0x8000_0000_0000_0000;
const ATTR_DECO_BASE: u64 = 0xC000_0000_0000_0000;

impl App {
    /// 按当前活动文档的最新编辑记录同步装饰层锚点，并刷新查找高亮与断链诊断层。
    pub(crate) fn sync_markdown_decorations(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let (doc_id, doc_rev) = (doc.id, doc.revision);
        if self.preview.markdown.doc != Some(doc_id) {
            return;
        }
        // 1. 先按增量字节变更推进已有的持久装饰（批注、AI 原位预览、块级挂件等）。
        if let Some(prev_rev) = self.preview.markdown.decorations_revision
            && prev_rev != doc_rev
            && !self.preview.markdown.session.decorations.is_empty()
            && let Some((old_range, new_range)) = doc.byte_edit_since(prev_rev)
        {
            let change = plinth_richtext::ChangeMap::single(
                plinth_richtext::ByteOffset(old_range.start),
                old_range.len(),
                new_range.len(),
            );
            self.preview.markdown.session.decorations.map(&change);
        }
        self.preview.markdown.decorations_revision = Some(doc_rev);

        // 2. 同步实时编辑预览的查找匹配高亮层（`DecorationLayer::Search`）。
        let search_active = self.markdown_live()
            && self.layout.search.h > 0.0
            && self.bars.search.document() == Some(doc_id);
        if search_active {
            use std::collections::hash_map::DefaultHasher;
            use std::hash::{Hash, Hasher};
            let matches = self.bars.search.matches();
            let current = self.bars.search.current_match();
            let mut h = DefaultHasher::new();
            matches.len().hash(&mut h);
            matches.first().hash(&mut h);
            matches.last().hash(&mut h);
            current.hash(&mut h);
            self.palette.search_decoration_fingerprint().hash(&mut h);
            let key = Some((doc_id, doc_rev, h.finish()));
            if self.preview.markdown.search_deco_key != key {
                let mut built = Vec::with_capacity(matches.len());
                if let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) {
                    let len = rope.len_chars();
                    for (idx, &(a, b)) in matches.iter().enumerate() {
                        let start = rope.char_to_byte(a.min(len));
                        let end = rope.char_to_byte(b.min(len));
                        if start < end {
                            let color = self
                                .palette
                                .search_decoration_color(current == Some((a, b)));
                            built.push(plinth_richtext::Decoration::mark(
                                plinth_richtext::DecorationId(SEARCH_DECO_BASE + idx as u64),
                                plinth_richtext::DecorationLayer::Search,
                                plinth_richtext::ByteOffset::range(start..end),
                                plinth_richtext::MarkStyle::Background(color),
                            ));
                        }
                    }
                }
                self.preview
                    .markdown
                    .session
                    .decorations
                    .replace_layer(plinth_richtext::DecorationLayer::Search, built);
                self.preview.markdown.search_deco_key = key;
            }
        } else if self.preview.markdown.search_deco_key.take().is_some() {
            self.preview
                .markdown
                .session
                .decorations
                .clear_layer(plinth_richtext::DecorationLayer::Search);
        }

        // 3. 同步断链诊断层（`DecorationLayer::Diagnostic`）：仅在解析结果追上当前版本时重算，
        // 异步重解析期间保留上一步 `ChangeMap` 映射后的锚点。
        if self.preview.markdown.checked == Some(doc_rev)
            && self.preview.markdown.session.parsed.is_some()
        {
            let diag_key = Some((
                doc_id,
                self.preview.markdown.parse_serial,
                self.preview.markdown.links.generation,
                self.palette.error.r.to_bits(),
            ));
            if self.preview.markdown.diag_deco_key != diag_key
                && let Some(parsed) = self.preview.markdown.session.parsed.clone()
            {
                let color = self.palette.error.alpha(0.7);
                let mut built = Vec::new();
                for (idx, (range, url)) in parsed.links_with_ranges().into_iter().enumerate() {
                    if url.starts_with('\u{1}') || self.check_markdown_link(url).is_none() {
                        continue;
                    }
                    built.push(plinth_richtext::Decoration::mark(
                        plinth_richtext::DecorationId(DIAG_DECO_BASE + idx as u64),
                        plinth_richtext::DecorationLayer::Diagnostic,
                        plinth_richtext::ByteOffset::range(range),
                        plinth_richtext::MarkStyle::DashedUnderline(color),
                    ));
                }
                self.preview
                    .markdown
                    .session
                    .decorations
                    .replace_layer(plinth_richtext::DecorationLayer::Diagnostic, built);
                self.preview.markdown.diag_deco_key = diag_key;
            }
        }

        // 4. 同步 AI 内容归属层（`DecorationLayer::AiPreview`）。
        let attr_visible = self.attribution_highlights_visible(doc_id)
            && self
                .editor
                .active()
                .is_some_and(|d| !d.attribution.is_empty());
        if attr_visible && let Some(doc) = self.editor.active() {
            use std::collections::hash_map::DefaultHasher;
            use std::hash::{Hash, Hasher};
            let mut h = DefaultHasher::new();
            for span in doc.attribution.spans() {
                span.start.hash(&mut h);
                span.end.hash(&mut h);
                span.contributor.kind.hash(&mut h);
            }
            let attr_key = Some((doc_id, h.finish(), self.palette.accent.r.to_bits()));
            if self.preview.markdown.attribution_deco_key != attr_key {
                let mut built = Vec::with_capacity(doc.attribution.spans().len());
                if let Some(rope) = doc.text().rope() {
                    let len = rope.len_chars();
                    for (idx, span) in doc.attribution.spans().iter().enumerate() {
                        let mut start = rope.char_to_byte(span.start.min(len));
                        let mut end = rope.char_to_byte(span.end.min(len));
                        while start < end && matches!(rope.byte(start), b'\n' | b'\r') {
                            start += 1;
                        }
                        while end > start && matches!(rope.byte(end - 1), b'\n' | b'\r') {
                            end -= 1;
                        }
                        if start < end {
                            let factor = match span.contributor.kind {
                                plinth_core::attribution::ContributorKind::Quote => 0.50,
                                plinth_core::attribution::ContributorKind::Mixed => 0.55,
                                plinth_core::attribution::ContributorKind::Ai => 0.42,
                            };
                            built.push(plinth_richtext::Decoration::mark(
                                plinth_richtext::DecorationId(ATTR_DECO_BASE + idx as u64),
                                plinth_richtext::DecorationLayer::AiPreview,
                                plinth_richtext::ByteOffset::range(start..end),
                                plinth_richtext::MarkStyle::Dimmed(factor),
                            ));
                        }
                    }
                }
                self.preview
                    .markdown
                    .session
                    .decorations
                    .replace_layer(plinth_richtext::DecorationLayer::AiPreview, built);
                self.preview.markdown.attribution_deco_key = attr_key;
            }
        } else if self.preview.markdown.attribution_deco_key.take().is_some() {
            self.preview
                .markdown
                .session
                .decorations
                .clear_layer(plinth_richtext::DecorationLayer::AiPreview);
        }
    }
}
