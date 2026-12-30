//! 长段落的局部格式核验。只取需要确认这一对边界的原文，不能把同一段落的
//! 其他文字也算进行内格式。没有可用映射时保留逐字移动。
use super::{
    Assoc, ByteOffset, COMMAND_PARSE_BYTES, CONTEXT_BYTES, ChangeSeq, SourceBridge, SourcePosition,
    leaf_at_or_before, source_block_at,
};
use plinth_markdown::LeafRange;
use std::ops::Range;

pub(super) struct InlineScope<'a> {
    pub leaf: &'a LeafRange,
    pub original: Range<usize>,
    pub current: Range<usize>,
}

impl SourceBridge<'_> {
    pub(crate) fn inline_range(&self, at: usize) -> Option<Range<usize>> {
        if let Some(range) = self
            .prose_range(at)
            .filter(|r| r.len() <= COMMAND_PARSE_BYTES)
        {
            return Some(range);
        }
        let scope = self.mapped_fragment(at)?;
        let mut range = scope.current;
        // 星号能否闭合还取决于相邻字符。例如「**a,**x」和「**a,** x」。
        // 保留两侧各一个原文字符，避免把截断处当成段首或段尾。
        if scope.original.start > scope.leaf.range.start {
            let pos = self.rope.try_byte_to_char(range.start).ok()?;
            range.start = self.rope.char_to_byte(pos.checked_sub(1)?);
        }
        if scope.original.end < scope.leaf.range.end {
            let pos = self.rope.try_byte_to_char(range.end).ok()?;
            range.end = self.rope.try_char_to_byte(pos + 1).ok()?;
        }
        (range.len() <= COMMAND_PARSE_BYTES).then_some(range)
    }

    pub(super) fn reference_scope(&self, at: usize) -> Option<InlineScope<'_>> {
        let Some(range) = self
            .prose_range(at)
            .filter(|r| r.len() <= COMMAND_PARSE_BYTES)
        else {
            return self.mapped_fragment(at);
        };
        let start = range.start;
        let original = leaf_at_or_before(self.parsed, start)?;
        if original.range.start != start || original.range.len() > COMMAND_PARSE_BYTES {
            return None;
        }
        // 光标前刚补上的可能是整个左括号和文字。以重新确认的正文段为
        // 界，逐步核对所有变更。新链接的开头在旧原文中可能还不存在。
        // 增删定义、跨段粘贴、合段或改动其他段落均不能借用旧定义表。
        if !self.is_fresh()
            && (self.checked.is_none()
                || self.parsed.has_transient_blocks
                || !self
                    .changes
                    .as_ref()?
                    .confined_to(original.range.clone(), range.end))
        {
            return None;
        }
        Some(InlineScope {
            leaf: original,
            original: original.range.clone(),
            current: range,
        })
    }

    fn mapped_fragment(&self, at: usize) -> Option<InlineScope<'_>> {
        let edits = if self.is_fresh() {
            None
        } else {
            self.checked?;
            if self.parsed.has_transient_blocks {
                return None;
            }
            Some(self.changes.as_ref()?)
        };
        let old = edits.map_or(at, |c| c.parsed_caret(at));
        let parsed = self.parsed;
        let leaf = leaf_at_or_before(parsed, old)?;
        let block = source_block_at(
            &parsed.ranges,
            parsed.blank_rows.before_len(),
            old,
            SourcePosition::Byte,
        )?;
        let Some(part) = parsed.inline_fragment(block, leaf, old, COMMAND_PARSE_BYTES) else {
            return self.edited_line(leaf, edits?, at);
        };
        let original = part.source;
        let mut current = original.clone();
        if let Some(edits) = edits {
            // 只借同一段显示文字两边的位置。改过引用定义或跨行时等待
            // 完整解析。片段内的嵌套、转义和闭合全部用当前原文复核。
            // [**茶**│][x] 的插入点在粗体之后，旧映射里没有字形。
            // 只接受从这个空隙本身开始的连续输入，不扩大可修改范围。
            let text = if part.text.end < old && self.rope.get_byte(at) == Some(b']') {
                old..old
            } else {
                part.text
            };
            let end = edits.map_pos(ByteOffset(text.end), Assoc::After).0;
            if !edits.confined_to(text.clone(), end) {
                return self.edited_line(leaf, edits, at);
            }
            if !edits.confined_to(0..parsed.len, self.rope.len_bytes())
                || end <= text.start
                || end - text.start > COMMAND_PARSE_BYTES
                || !self.isolated_text(leaf, text.start..end, edits)?
            {
                return None;
            }
            current.end = edits.map_pos(ByteOffset(original.end), Assoc::After).0;
        }
        (current.len() <= COMMAND_PARSE_BYTES && current.contains(&at)).then_some(InlineScope {
            leaf,
            original,
            current,
        })
    }

    // 改动在格式的另一侧，或整个链接刚贴进来。旧样式已经不能定位全部改动。
    // 只借用同一行正文的两端，下一步仍然用当前原文识别标记和引用。
    fn edited_line<'p>(
        &self,
        leaf: &'p LeafRange,
        edits: &ChangeSeq,
        at: usize,
    ) -> Option<InlineScope<'p>> {
        let rope = self.rope;
        let start = leaf.range.start;
        let end = edits.map_pos(ByteOffset(leaf.range.end), Assoc::After).0;
        let bytes = end.checked_sub(start)?;
        if !leaf.kind.is_prose()
            || bytes > CONTEXT_BYTES
            || bytes.max(leaf.range.len()) <= COMMAND_PARSE_BYTES
            || !edits.confined_to(0..self.parsed.len, rope.len_bytes())
        {
            return None;
        }
        // 留住原来的正文开头，不能把改成代码、引用或定义的新块当普通段落。
        let first = rope.get_byte_slice(start..end)?.chars().next()?;
        if !first.is_alphabetic()
            || !edits.confined_to(start + first.len_utf8()..leaf.range.end, end)
        {
            return None;
        }
        let mut last = end;
        for byte in *b"\n\r" {
            if rope.get_byte(last.checked_sub(1)?) == Some(byte) {
                last -= 1;
            }
        }
        if !(start..last).contains(&at) || !self.isolated_text(leaf, start..last, edits)? {
            return None;
        }

        // 每次替换的坐标都相对上一步。把修改过的范围和光标放在同一个窗口。
        let mut left = at;
        let mut right = 0;
        for step in edits.steps() {
            left = left.min(step.start.0);
            right = step
                .map_pos(ByteOffset(right), Assoc::After)
                .0
                .max(step.start.0.checked_add(step.new_len)?);
        }
        let before = rope.get_byte_slice(start..left)?;
        let after = rope.get_byte_slice(right.max(at)..last)?;
        let from = start + skippable(before.chars());
        let to = last - skippable(after.chars_at(after.len_chars()).reversed());
        let current = from..to;
        let original = from..leaf.range.end.checked_sub(end - to)?;
        (current.len() <= COMMAND_PARSE_BYTES
            && current.contains(&at)
            && edits.confined_to(original.clone(), to))
        .then_some(InlineScope {
            leaf,
            original,
            current,
        })
    }

    // 局部输入可能和片段外的反引号、公式或下一行配对。只在有这些
    // 符号时查询上下文，不把超长段落复制成字符串或交给解析器。
    fn isolated_text(
        &self,
        leaf: &LeafRange,
        text: Range<usize>,
        edits: &ChangeSeq,
    ) -> Option<bool> {
        let rope = self.rope;
        let slice = rope.get_byte_slice(text.clone())?;
        let has = |c: u8| slice.chunks().any(|chunk| chunk.as_bytes().contains(&c));
        if has(b'\n') || has(b'\r') {
            return Some(false);
        }
        if has(b'|') {
            let line = rope.try_byte_to_line(text.end).ok()?;
            if let Some(next) = rope.get_line(line + 1) {
                if next.len_bytes() > COMMAND_PARSE_BYTES {
                    return Some(false);
                }
                let next = std::borrow::Cow::<str>::from(next);
                let prefix = plinth_markdown::enter::quote_prefix_bytes(&next, usize::MAX);
                if plinth_markdown::cells::is_delimiter(&next[prefix..]) {
                    return Some(false);
                }
            }
        }
        for symbol in *b"`$" {
            if !has(symbol) {
                continue;
            }
            let end = edits.map_pos(ByteOffset(leaf.range.end), Assoc::After).0;
            if end.checked_sub(leaf.range.start)? > CONTEXT_BYTES {
                return Some(false);
            }
            for part in [leaf.range.start..text.start, text.end..end] {
                if rope
                    .get_byte_slice(part)?
                    .chunks()
                    .any(|chunk| chunk.as_bytes().contains(&symbol))
                {
                    return Some(false);
                }
            }
        }
        Some(true)
    }
}

// 仅剪掉两端的普通文字。保留所有 ASCII 标点、控制字符，以及紧靠标记的
// 留白和邻字。这样既不会从反引号内部截断，也不会改变星号两侧的开闭条件。
fn skippable(chars: impl Iterator<Item = char>) -> usize {
    let mut bytes = 0;
    let mut skip = 0;
    for ch in chars {
        if ch.is_ascii_punctuation() || ch.is_control() {
            break;
        }
        if ch.is_alphabetic() {
            skip = bytes;
        }
        bytes += ch.len_utf8();
    }
    skip
}
