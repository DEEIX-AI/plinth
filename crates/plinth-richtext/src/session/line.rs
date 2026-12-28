//! 从当前显示行回到原文。键盘、点击和拖选共用同一份行尾判断。
use super::row_affinity;
use crate::{Laid, LineEdge, SourceBridge};
use plinth_markdown::{LeafKind, line_prefix};
use std::ops::Range;

impl SourceBridge<'_> {
    /// 返回当前显示行的首尾字符位置和折行归属。按行尾键时直接到
    /// 闭合符号外侧，表格只到当前格，软折行不能跳到下一个显示行。
    pub fn line_edge_target(
        &self,
        laid: &Laid,
        area_w: f32,
        source: usize,
        upstream: bool,
        edge: LineEdge,
    ) -> Option<(usize, bool)> {
        let end = edge == LineEdge::End;
        let rope = self.rope;
        let kind = self.leaf_at(source)?.kind;
        if !kind.uses_text_position() && (end || kind != LeafKind::Code) {
            return None;
        }
        // 中点已经是布局内的纵坐标，无需先减滚动量再加回来。
        let (_, y, h) = laid.caret_point_with_affinity(source, upstream)?;
        let mid = y + h / 2.0;
        let cell = laid.cell_line_range(source, mid);
        let mut found = if let Some(range) = &cell {
            if end { range.end } else { range.start }
        } else {
            let (col_left, col_right) = laid.column_bounds();
            let x = if end {
                col_right + area_w
            } else {
                col_left - area_w
            };
            laid.source_at(0.0, 0.0, x, mid)?
        };
        let wrapped = end && row_affinity(laid, found, mid);
        if !end
            && cell.is_none()
            && let Some(head) = self.code_home(source)
        {
            // 折行后仍沿用命中的显示行。首行前的引用和缩进没有字形，
            // 不能把它们当作代码内容，也不能退到上一行。
            let on_later_row = found > head
                && rope.try_byte_to_line(found).ok()? == rope.byte_to_line(head)
                && laid.caret_point(head).is_some_and(|(_, y, h)| y + h <= mid);
            if !on_later_row {
                found = head;
            }
        } else if !kind.uses_text_position() {
            return None;
        } else if !wrapped && cell.is_none() {
            let outside = match edge {
                LineEdge::Start => self.leading_target(laid, found, mid),
                LineEdge::End => self.trailing_target(found, |_| false),
            };
            found = outside.unwrap_or(found);
        }
        let pos = plinth_core::movement::snap_rope_to_grapheme(
            rope,
            rope.byte_to_char(found.min(rope.len_bytes())),
        );
        Some((pos, wrapped))
    }

    /// 在容器内的代码行跳到首个非空白字符。只数开栏或首行之前的引用，
    /// 后续行起始的 `>` 可能正是用户写的代码。顶层代码沿用普通文本命令。
    fn code_home(&self, source: usize) -> Option<usize> {
        let rope = self.rope;
        let row = rope.try_byte_to_line(source).ok()?;
        let start = rope.line_to_byte(row);
        if !matches!(
            rope.get_byte(start)?,
            b'>' | b' ' | b'\t' | b'-' | b'+' | b'*' | b'0'..=b'9'
        ) {
            return None;
        }
        let last = crate::mapping::line_end(rope, row).checked_sub(1)?;
        let at = rope.char_to_byte(last);
        if at < start {
            return None;
        }
        let code = self.nested_code_range(at)?;
        let first = rope.byte_to_line(code.start);
        let line = crate::line_text(rope, row);
        let body = if row == first {
            line.get(code.start - start..)?
                .trim_start_matches([' ', '\t'])
        } else {
            let prefix = rope.byte_slice(rope.line_to_byte(first)..code.start);
            let depth = prefix.bytes().filter(|&b| b == b'>').count();
            plinth_markdown::list_syntax::after_quotes(&line, depth)?.1
        };
        Some(start + line.len() - body.len())
    }

    /// 点击或竖直移动只补上画面没有展开的语法和空格，返回原文字节位置。
    pub fn snap_folded_trailing_syntax(&self, laid: &Laid, source: usize) -> usize {
        let source = source.min(self.rope.len_bytes());
        self.trailing_target(source, |at| laid.shows_source(at))
            .unwrap_or(source)
    }

    /// 拖动距离只覆盖不可见的闭合标记时，不产生看不见的选区。
    pub fn is_folded_trailing_syntax_range(
        &self,
        laid: &Laid,
        from_byte: usize,
        to_byte: usize,
    ) -> bool {
        from_byte < to_byte
            && to_byte <= self.rope.len_bytes()
            && self.snap_folded_trailing_syntax(laid, from_byte) == to_byte
    }

    /// 行首可以跨过格式和链接的起始标记。不能越过列表符号、引用前缀、
    /// 标题前缀，也不能回到上一显示行。
    fn leading_target(&self, laid: &Laid, source: usize, mid: f32) -> Option<usize> {
        let rope = self.rope;
        let row = rope.try_byte_to_line(source).ok()?;
        let start = rope.line_to_byte(row);
        if source == start {
            // 第一次 Home 可能展开本行的引用、标题等前缀。再按一次仍在
            // 正文开头；需要编辑前缀时可以逐字左移或点选。
            if !matches!(
                rope.get_byte(start)?,
                b'>' | b'#' | b' ' | b'\t' | b'-' | b'+' | b'*' | b'0'..=b'9'
            ) {
                return None;
            }
            let at = rope.line_to_char(row) + self.hidden_prefix_chars(row);
            let target = rope.try_char_to_byte(at).ok()?;
            let (_, top, height) = laid.caret_point_with_affinity(target, false)?;
            return (target > start && top <= mid && mid < top + height).then_some(target);
        }
        if !matches!(
            rope.get_byte(source - 1)?,
            b'*' | b'_' | b'`' | b'~' | b'=' | b'[' | b'<' | b'^'
        ) {
            return None;
        }
        let line = crate::line_text(rope, row);
        let prose = self.line_prose(&line, start, source)?;
        let first = prose.start;
        let target = self.inline_boundary(&line, start, source, prose, LineEdge::Start)?;
        if let Some((_, top, height)) = laid.caret_point_with_affinity(target, false)
            && top <= mid
            && mid < top + height
        {
            return Some(target);
        }
        // 折叠的开符号没有字形。按最近可见字回查可能得到同一块里的
        // 上一行末尾。只允许回到已确认的本行隐藏开头，不跨自动折行。
        (target == first && !laid.shows_source(target)).then_some(target)
    }

    /// 只在已确认的正文内解释标记。项内续行的四格缩进在单独解析时
    /// 会被误判为代码，项内标题还要越过井号及一个分隔符。
    fn line_prose(&self, line: &str, start: usize, source: usize) -> Option<Range<usize>> {
        let prose = self.prose_range(source)?;
        let offset = if prose.start < start {
            line_prefix::indent(line)
        } else {
            let at = prose.start - start;
            at + line_prefix::atx_heading_prefix_len(line.get(at..)?).unwrap_or(0)
        };
        Some(start + offset..prose.end.min(start + line.len()))
    }

    fn inline_boundary(
        &self,
        line: &str,
        start: usize,
        source: usize,
        prose: Range<usize>,
        edge: LineEdge,
    ) -> Option<usize> {
        let base = prose.start;
        let content = line.get(base - start..)?;
        let rel = crate::seamless::inline_boundary(
            content,
            source.checked_sub(base)?,
            self.parsed.parse_options,
            edge,
            |rel| self.reference_edge(base + rel, edge)?.checked_sub(base),
        )?;
        (base + rel <= prose.end).then_some(base + rel)
    }

    /// 闭合标记和折叠的空格必须一直延伸到当前物理行末。
    fn trailing_target(&self, source: usize, visible: impl Fn(usize) -> bool) -> Option<usize> {
        let rope = self.rope;
        let row = rope.try_byte_to_line(source).ok()?;
        let start = rope.line_to_byte(row);
        let line = crate::line_text(rope, row);
        let at = source - start;
        if at >= line.len() || visible(source) {
            return None;
        }
        let body = line.trim_end_matches([' ', '\t']);
        if body.is_empty() {
            return None;
        }
        if at < body.len() {
            self.inline_boundary(
                body,
                start,
                source,
                self.line_prose(body, start, source)?,
                LineEdge::End,
            )?;
            if body.len() < line.len() && visible(start + body.len()) {
                return Some(start + body.len());
            }
        }
        Some(start + line.len())
    }
}

#[cfg(test)]
mod tests {
    use super::SourceBridge;
    use plinth_markdown::parse;
    use ropey::Rope;

    #[test]
    fn code_home_checks_ownership_again_when_the_parse_lags() {
        for ending in ["\n", "\r\n"] {
            for (old, new, guarded) in [
                ("> 段首", "> ```", true),
                ("> ```", "> 段首", false),
                ("- 父\n\n", "引言\n\n", false),
                ("引言\n\n", "- 父\n\n", true),
            ] {
                let old = old.replace('\n', ending);
                let new = new.replace('\n', ending);
                let rest = if old.starts_with('>') {
                    "\n>   > 代码\n> ```\n"
                } else {
                    "      > 代码\n"
                }
                .replace('\n', ending);
                let parsed = parse(&format!("{old}{rest}"));
                let text = format!("{new}{rest}");
                let start = text.find("> 代码").unwrap();
                let rope = Rope::from_str(&text);
                let delayed = SourceBridge::new(&rope, &parsed, 2, Some(1))
                    .with_byte_changes(vec![(0, old.len(), new.len())]);
                let now = parse(&text);
                for bridge in [delayed, SourceBridge::current(&rope, &now)] {
                    let want = guarded.then_some(start);
                    assert_eq!(bridge.code_home(start + "> 代码".len()), want, "{text:?}");
                }
            }
        }
    }

    #[test]
    fn code_home_leaves_plain_quotes_and_top_level_code_to_their_own_commands() {
        for text in [
            "> 普通段落",
            "    缩进代码",
            "```text\n> 字面引用\n```",
            "  ~~~\n    不是列表\n  ~~~",
            "- 甲\n\n  延续说明",
            "- 父\n  - 子\n\n    **正文**",
        ] {
            let rope = Rope::from_str(text);
            let md = parse(text);
            let src = SourceBridge::current(&rope, &md);
            for row in 0..rope.len_lines() {
                assert_eq!(src.code_home(rope.line_to_byte(row)), None, "{text}");
            }
        }
    }
}
