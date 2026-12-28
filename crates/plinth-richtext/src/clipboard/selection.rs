//! 单次选区操作的只读语法快照。原文用全局坐标，局部解析的偏移只在这里换算。

use std::borrow::Cow;
use std::ops::Range;

use plinth_core::{Selection, Transaction};
use plinth_markdown::{self as markdown, LeafRange, Markdown, ParseOptions, clipboard, reveal};
use ropey::Rope;

use super::{CopyPayload, HTML_BUDGET, SCAN_LIMIT, plan_selection_replace};
use crate::context;
use crate::mapping::{COMMAND_PARSE_BYTES, SourceBridge, leaf_at_or_before};

enum Syntax<'a> {
    Checked(&'a Markdown),
    Local { base: usize, parsed: Box<Markdown> },
    // 无旧树的独立文本允许使用单行规则。过期长文证据不足时则只操作原始范围。
    Unparsed,
    Unconfirmed,
}

/// 一次操作共用的原文、选区和语法。不会把局部核对结果写回文档会话。
pub struct SelectionContext<'a> {
    rope: &'a Rope,
    selection: Selection,
    syntax: Syntax<'a>,
}

impl<'a> SelectionContext<'a> {
    /// 按版本借用已核对的树，或在有限范围内按当前原文重新核对。
    pub fn from_source(source: &SourceBridge<'a>, selection: Selection) -> Self {
        let rope = source.rope;
        let parsed = source.parsed;
        if source.is_fresh() || selection.is_empty() || rope.len_bytes() <= COMMAND_PARSE_BYTES {
            return Self::new(rope, selection, Some(parsed), source.is_fresh());
        }
        Self::local(
            rope,
            selection,
            parsed.parse_options,
            source.selection_window(selection),
        )
    }

    /// 尚无对应文档的解析时，只使用原文规则。
    pub fn unparsed(rope: &'a Rope, selection: Selection) -> Self {
        Self {
            rope,
            selection,
            syntax: Syntax::Unparsed,
        }
    }

    pub(super) fn new(
        rope: &'a Rope,
        selection: Selection,
        parsed: Option<&'a Markdown>,
        fresh: bool,
    ) -> Self {
        let Some(parsed) = parsed else {
            return Self::unparsed(rope, selection);
        };
        if fresh {
            return Self {
                rope,
                selection,
                syntax: Syntax::Checked(parsed),
            };
        }
        let window = (!selection.is_empty() && rope.len_bytes() <= COMMAND_PARSE_BYTES)
            .then_some(0..rope.len_bytes());
        Self::local(rope, selection, parsed.parse_options, window)
    }

    fn local(
        rope: &'a Rope,
        selection: Selection,
        options: ParseOptions,
        window: Option<Range<usize>>,
    ) -> Self {
        let syntax = match window {
            Some(range) => {
                let base = range.start;
                let text = Cow::<str>::from(rope.byte_slice(range));
                Syntax::Local {
                    base,
                    parsed: Box::new(markdown::parse_with_options(&text, options)),
                }
            }
            None => Syntax::Unconfirmed,
        };
        Self {
            rope,
            selection,
            syntax,
        }
    }

    fn syntax(&self) -> Option<(usize, &Markdown)> {
        match &self.syntax {
            Syntax::Checked(parsed) => Some((0, parsed)),
            Syntax::Local { base, parsed } => Some((*base, parsed)),
            Syntax::Unparsed | Syntax::Unconfirmed => None,
        }
    }

    fn options(&self) -> ParseOptions {
        self.syntax()
            .map(|(_, parsed)| parsed.parse_options)
            .unwrap_or_default()
    }

    fn leaf(&self, byte: usize) -> Option<LeafRange> {
        let (base, parsed) = self.syntax()?;
        let at = byte.checked_sub(base)?;
        if at > parsed.len {
            return None;
        }
        let leaf = leaf_at_or_before(parsed, at)?;
        Some(LeafRange {
            range: base + leaf.range.start..base + leaf.range.end,
            kind: leaf.kind,
        })
    }

    /// 对同一次选区操作配平两端的强调标记、重编列表编号。
    pub fn plan_replace(&self, range: Range<usize>, replace: &str) -> Option<Transaction> {
        plan_selection_replace(self.rope, self.selection, range, replace, |byte| {
            self.leaf(byte)
                .map(|leaf| leaf.kind.is_prose() && byte <= leaf.range.end)
        })
    }

    /// 仅补齐被完整选中的隐藏标记，保留已展开的标记。
    pub fn operation_range(&self, revealed_at: Option<usize>) -> Range<usize> {
        let (rope, selection) = (self.rope, self.selection);
        if selection.is_empty() || matches!(self.syntax, Syntax::Unconfirmed) {
            return selection.range();
        }
        let options = self.options();
        let chars = rope.len_chars();
        let (from, to) = (
            rope.char_to_byte(selection.from().min(chars)),
            rope.char_to_byte(selection.to().min(chars)),
        );
        let (first, last) = (rope.byte_to_line(from), rope.byte_to_line(to));
        let (mut start, mut end) = (from, to);
        let mut paragraph = None;
        for line in std::iter::once(first).chain((last != first).then_some(last)) {
            let text = rope.line(line);
            if text.len_bytes() > SCAN_LIMIT {
                continue;
            }
            let base = rope.line_to_byte(line);
            let text = text.to_string();
            let text = text.trim_end_matches(['\r', '\n']);
            let part = from.saturating_sub(base)..(to - base).min(text.len());
            if part.is_empty() {
                continue;
            }
            let range = if self.syntax().is_some() {
                let Some(leaf) = [base + part.start, base + part.end - 1]
                    .into_iter()
                    .find_map(|at| {
                        self.leaf(at)
                            .filter(|leaf| leaf.kind.is_prose() && leaf.range.contains(&at))
                    })
                else {
                    continue;
                };
                leaf.range
            } else if last == first && context::block_context(rope, line).is_none() {
                base..base + text.len()
            } else {
                continue;
            };
            let multi_line =
                rope.byte_to_line(range.start) != rope.byte_to_line(range.end.saturating_sub(1));
            let relative_caret = |base: usize, len: usize| {
                revealed_at
                    .and_then(|at| at.checked_sub(base))
                    .filter(|&at| at <= len)
            };
            let mut expanded = if multi_line && range.len() <= SCAN_LIMIT {
                if paragraph != Some(range.start) {
                    let source = Cow::<str>::from(rope.byte_slice(range.clone()));
                    let selected =
                        from.saturating_sub(range.start)..(to - range.start).min(source.len());
                    let expanded = reveal::include_hidden_paragraph_markers(
                        &source,
                        selected,
                        relative_caret(range.start, source.len()),
                        options,
                    );
                    start = start.min(range.start + expanded.start);
                    end = end.max(range.start + expanded.end);
                    paragraph = Some(range.start);
                }
                start.saturating_sub(base)..(end - base).min(text.len())
            } else {
                clipboard::include_hidden_markers(
                    text,
                    part,
                    relative_caret(base, text.len()),
                    options,
                )
            };
            // 前缀后的空格可单独选中。解析落后时也不能把纯空白选区扩到列表标记。
            if let Some(list) = markdown::list_syntax::parse_list_line(text)
                && expanded.start <= list.editing_start()
                && !list.rest.trim().is_empty()
                && expanded.end >= text.trim_end().len()
            {
                expanded.start = expanded.start.min(list.marker_start);
            }
            start = start.min(base + expanded.start);
            end = end.max(base + expanded.end);
        }
        rope.byte_to_char(start)..rope.byte_to_char(end)
    }

    /// 复制时使用同一语法判断正文与字面块。
    pub fn plan_copy(
        &self,
        operation: Option<Range<usize>>,
        markdown: bool,
        max_copy_bytes: u64,
    ) -> Option<CopyPayload> {
        let (rope, selection) = (self.rope, self.selection);
        let options = self.options();
        let expanded = operation.clone().unwrap_or_else(|| selection.range());
        let chars = rope.len_chars();
        let (mut start, mut end) = (expanded.start.min(chars), expanded.end.min(chars));
        let line = rope.char_to_line(start);
        let end_line = rope.char_to_line(end);
        let from = rope.char_to_byte(start);
        let to = rope.char_to_byte(end);
        let literal = matches!(self.syntax, Syntax::Unconfirmed)
            || self.leaf(from).is_some_and(|leaf| {
                !leaf.kind.uses_text_position() && from < leaf.range.end && to <= leaf.range.end
            });

        let mut copied_run = None;
        if !literal && end_line == line && rope.line(line).len_bytes() <= SCAN_LIMIT {
            let offset = rope.line_to_byte(line);
            let source = rope.line(line).to_string();
            let range = rope.char_to_byte(start) - offset..rope.char_to_byte(end) - offset;
            let expanded = if operation.is_some() {
                range.clone()
            } else {
                clipboard::include_hidden_markers(&source, range.clone(), None, options)
            };
            if !markdown && expanded == range && (start..end) == selection.range() {
                copied_run = clipboard::formatted_run(&source, range, options);
            }
            start = rope.byte_to_char(offset + expanded.start);
            end = rope.byte_to_char(offset + expanded.end);
        } else if !literal && !markdown && end_line != line {
            let (a, b) = (rope.char_to_byte(start), rope.char_to_byte(end));
            let leaf_at = |at| {
                let leaf = self.leaf(at)?;
                (leaf.kind.is_prose() && at <= leaf.range.end).then_some(leaf.range)
            };
            let first = leaf_at(a).map_or(line, |r| rope.byte_to_line(r.start));
            let last = leaf_at(b).map_or(end_line, |r| rope.byte_to_line(r.end));
            let from = rope.line_to_byte(first);
            let to = rope.line_to_byte((last + 1).min(rope.len_lines()));
            if to - from <= HTML_BUDGET {
                let context = Cow::<str>::from(rope.byte_slice(from..to));
                copied_run = clipboard::formatted_range(&context, a - from..b - from, options);
            }
        }

        let copy_bytes = rope
            .char_to_byte(end)
            .saturating_sub(rope.char_to_byte(start)) as u64;
        if copy_bytes > max_copy_bytes {
            return None;
        }
        let source = rope.slice(start..end).to_string();
        if markdown || literal || source.len() > HTML_BUDGET {
            return Some(CopyPayload::Plain(source));
        }
        let (plain, html) =
            copied_run.unwrap_or_else(|| clipboard::formatted_with_options(&source, options));
        if plain.is_empty() {
            Some(CopyPayload::Plain(source))
        } else {
            Some(CopyPayload::Formatted { html, plain })
        }
    }
}
