//! Markdown 实时编辑预览装饰层同步。

use super::*;

/// 搜索高亮与断链诊断使用的保留 ID 段，避免与用户批注标识冲突。
const SEARCH_DECO_BASE: u64 = 0x4000_0000_0000_0000;
const DIAG_DECO_BASE: u64 = 0x8000_0000_0000_0000;
pub(super) const SPELL_DECO_BASE: u64 = 0xD000_0000_0000_0000;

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
        {
            let has_decos = !self.preview.markdown.session.decorations.is_empty();
            let has_drawer = self
                .preview
                .markdown
                .source_drawer
                .as_ref()
                .is_some_and(|d| d.doc == doc_id);
            if has_decos || has_drawer {
                if let Some(steps) = doc.byte_changes_since(prev_rev) {
                    let mut seq = plinth_richtext::ChangeSeq::default();
                    for (start, old_len, new_len) in steps {
                        seq.push(plinth_richtext::ChangeMap::single(
                            plinth_richtext::ByteOffset(start),
                            old_len,
                            new_len,
                        ));
                    }
                    if has_decos {
                        self.preview.markdown.session.decorations.map_seq(&seq);
                    }
                    if let Some(drawer) = self
                        .preview
                        .markdown
                        .source_drawer
                        .as_mut()
                        .filter(|d| d.doc == doc_id)
                    {
                        let mapped = seq.map_block_range(plinth_richtext::ByteOffset::range(
                            drawer.range.clone(),
                        ));
                        let len = doc.text().rope().map_or(usize::MAX, ropey::Rope::len_bytes);
                        let s = mapped.start.0.min(len);
                        let e = mapped.end.0.min(len);
                        if s >= e {
                            self.preview.markdown.source_drawer = None;
                        } else {
                            drawer.range = s..e;
                        }
                    }
                } else {
                    if has_decos {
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
                    if has_drawer {
                        self.preview.markdown.source_drawer = None;
                    }
                }
            }
        }
        self.preview.markdown.decorations_revision = Some(doc_rev);

        // 1b. 当前解析结果已追上文档版本时，确保展开的顶部源码抽屉仍严格落在单个顶层块内，
        // 避免拆块/删除后进入「幽灵打开态」。
        if self.preview.markdown.checked == Some(doc_rev)
            && self
                .preview
                .markdown
                .source_drawer
                .as_ref()
                .is_some_and(|d| d.doc == doc_id)
            && let (Some(parsed), Some(rope)) = (
                self.preview.markdown.session.parsed.as_ref(),
                self.editor.active().and_then(|d| d.text().rope()),
            )
        {
            let len = rope.len_bytes();
            let mut cleared = false;
            if let Some(drawer) = self
                .preview
                .markdown
                .source_drawer
                .as_mut()
                .filter(|d| d.doc == doc_id)
            {
                let s = drawer.range.start.min(len);
                let e = drawer.range.end.min(len);
                let s_ch = rope.char_to_byte(rope.byte_to_char(s));
                let e_ch = rope.char_to_byte(rope.byte_to_char(e));
                let trimmed_e = if s_ch < e_ch {
                    let slice = rope.byte_slice(s_ch..e_ch).to_string();
                    s_ch + slice.trim_end_matches(['\r', '\n']).len()
                } else {
                    s_ch
                };
                let matched = parsed.ranges.iter().enumerate().find_map(|(i, br)| {
                    if i == 0 && parsed.properties.is_some() {
                        return None;
                    }
                    (br.start < br.end
                        && s_ch >= br.start
                        && trimmed_e > s_ch
                        && trimmed_e <= br.end)
                        .then_some(br)
                });
                if let Some(br) = matched {
                    drawer.range = s_ch..e_ch.min(br.end);
                } else {
                    cleared = true;
                }
            }
            if cleared {
                self.preview.markdown.source_drawer = None;
                self.preview.markdown.property_layout_dirty = true;
            }
        }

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

        // 4. 同步英文拼写检查波浪线层（`DecorationLayer::SpellCheck`）。
        let spell_active = self.markdown_live() && self.config.markdown_spell_check == Some(true);
        if spell_active {
            use std::collections::hash_map::DefaultHasher;
            use std::hash::{Hash, Hasher};
            let mut h = DefaultHasher::new();
            if let Some(dict) = &self.config.markdown_spell_check_dictionary {
                dict.hash(&mut h);
            }
            let spell_color = color_bits(self.palette.error);
            let spell_key = (doc_id, doc_rev, h.finish(), spell_color);
            if self.preview.markdown.spell_deco_key != Some(spell_key)
                && self.preview.markdown.spell_pending_key != Some(spell_key)
                && let Some(rope) = self.editor.active().and_then(|d| d.text().rope()).cloned()
            {
                self.schedule_spell_scan(spell_key, rope);
            }
        } else {
            self.preview.markdown.spell_pending_key = None;
            self.preview.markdown.spell_rx = None;
            if self.preview.markdown.spell_deco_key.take().is_some() {
                self.preview
                    .markdown
                    .session
                    .decorations
                    .clear_layer(plinth_richtext::DecorationLayer::SpellCheck);
            }
        }
    }
}
