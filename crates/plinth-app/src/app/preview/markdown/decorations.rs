//! Markdown 实时编辑预览装饰层同步。

use super::*;

/// 搜索高亮、断链诊断与 AI 归属层使用的保留 ID 段，避免与用户批注标识冲突。
const SEARCH_DECO_BASE: u64 = 0x4000_0000_0000_0000;
const DIAG_DECO_BASE: u64 = 0x8000_0000_0000_0000;
const ATTR_DECO_BASE: u64 = 0xC000_0000_0000_0000;
const SPELL_DECO_BASE: u64 = 0xD000_0000_0000_0000;

fn color_bits(color: plinth_render::Color) -> [u32; 4] {
    [
        color.r.to_bits(),
        color.g.to_bits(),
        color.b.to_bits(),
        color.a.to_bits(),
    ]
}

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
        // 1. 先按精确顺序字节替换步骤推进已有的持久装饰（批注、AI 原位预览、块级挂件等）；
        // 无法追溯逐条步骤（如外部重载或超出日志上限）时清除瞬态 AI 预览并把存留装饰夹紧到合法字符边界。
        if let Some(prev_rev) = self.preview.markdown.decorations_revision
            && prev_rev != doc_rev
            && !self.preview.markdown.session.decorations.is_empty()
        {
            if let Some(steps) = doc.byte_changes_since(prev_rev) {
                let mut seq = plinth_richtext::ChangeSeq::default();
                for (start, old_len, new_len) in steps {
                    seq.push(plinth_richtext::ChangeMap::single(
                        plinth_richtext::ByteOffset(start),
                        old_len,
                        new_len,
                    ));
                }
                self.preview.markdown.session.decorations.map_seq(&seq);
            } else {
                self.preview
                    .markdown
                    .session
                    .decorations
                    .clear_layer(plinth_richtext::DecorationLayer::AiPreview);
                if let Some(rope) = doc.text().rope() {
                    let len = rope.len_bytes();
                    self.preview
                        .markdown
                        .session
                        .decorations
                        .sanitize_for_text(len, |b| {
                            rope.char_to_byte(rope.byte_to_char(b.min(len)))
                        });
                }
            }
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
            for m in matches {
                m.hash(&mut h);
            }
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
                color_bits(self.palette.error),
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

        // 4. 同步 AI 内容归属层（`DecorationLayer::Attribution`）。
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
            let attr_key = Some((doc_id, doc_rev, h.finish()));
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
                                plinth_richtext::DecorationLayer::Attribution,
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
                    .replace_layer(plinth_richtext::DecorationLayer::Attribution, built);
                self.preview.markdown.attribution_deco_key = attr_key;
            }
        } else if self.preview.markdown.attribution_deco_key.take().is_some() {
            self.preview
                .markdown
                .session
                .decorations
                .clear_layer(plinth_richtext::DecorationLayer::Attribution);
        }

        // 5. 同步英文拼写检查波浪线层（`DecorationLayer::SpellCheck`）。
        let spell_active = self.markdown_live() && self.config.markdown_spell_check == Some(true);
        if spell_active {
            use std::collections::hash_map::DefaultHasher;
            use std::hash::{Hash, Hasher};
            let mut h = DefaultHasher::new();
            if let Some(dict) = &self.config.markdown_spell_check_dictionary {
                dict.hash(&mut h);
            }
            let spell_color = color_bits(self.palette.error);
            let spell_key = Some((doc_id, doc_rev, h.finish(), spell_color));
            if self.preview.markdown.spell_deco_key != spell_key
                && let Some(source) = self
                    .editor
                    .active()
                    .and_then(|d| d.text().rope())
                    .map(|r| r.to_string())
            {
                let color = self.palette.error.alpha(0.85);
                let ranges = self.misspelled_ranges_in_source(&source);
                let built: Vec<_> = ranges
                    .into_iter()
                    .enumerate()
                    .map(|(idx, range)| {
                        plinth_richtext::Decoration::mark(
                            plinth_richtext::DecorationId(SPELL_DECO_BASE + idx as u64),
                            plinth_richtext::DecorationLayer::SpellCheck,
                            plinth_richtext::ByteOffset::range(range),
                            plinth_richtext::MarkStyle::WavyUnderline(color),
                        )
                    })
                    .collect();
                self.preview
                    .markdown
                    .session
                    .decorations
                    .replace_layer(plinth_richtext::DecorationLayer::SpellCheck, built);
                self.preview.markdown.spell_deco_key = spell_key;
            }
        } else if self.preview.markdown.spell_deco_key.take().is_some() {
            self.preview
                .markdown
                .session
                .decorations
                .clear_layer(plinth_richtext::DecorationLayer::SpellCheck);
        }
    }
}
