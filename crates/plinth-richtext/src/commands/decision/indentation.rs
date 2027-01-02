use super::*;
use plinth_markdown::list_syntax::{parse_list_line, parse_quote_prefix};

// 全角空格有一个汉字的宽度，在 CommonMark 中属于正文。普通空格或制表符
// 会改变后续行所需的列表缩进列，或把独立段落解析为缩进代码。
pub(super) const PROSE_INDENT: char = '\u{3000}';
const PROSE_TAB: &str = "\u{3000}\u{3000}";
const ASCII_TAB: &str = "  ";

impl KeyContext<'_> {
    // 跨行选区按原文起点判断归属，保留真实选区方向。只有整个选区都在同一个
    // 非正文块里，才交给表格步进、围栏缩进等块内命令。
    pub(super) fn multiline_indent(
        &self,
        reverse: bool,
        indent: &str,
        tab_width: usize,
    ) -> Option<KeyPlan> {
        let sel = self.selection;
        if sel.is_empty() || self.rope.char_to_line(sel.from()) == self.rope.char_to_line(sel.to())
        {
            return None;
        }
        let from = self.rope.char_to_byte(sel.from());
        let to = self.rope.char_to_byte(sel.to());
        let block = self
            .leaf
            .as_ref()
            .filter(|l| !l.kind.is_prose() && l.leaf.start <= from && to <= l.leaf.end);
        let current = self.source.as_ref().filter(|s| s.is_fresh());
        if block.is_some() && current.is_some() {
            return None;
        }
        let window = if current.is_none() {
            let (a, b, _) = writing::selected_lines(self.rope, sel);
            let Some(window) = self.indent_window(a, b) else {
                // 长围栏仍可从原文核对开栏。其余选区缺少依据时不改原文。
                if block.and_then(|l| l.fenced(self.rope)).is_some() {
                    return None;
                }
                return Some(KeyPlan::Consume);
            };
            Some(window)
        } else {
            None
        };
        // 局部坐标只回答归属，事务始终使用整篇原文的坐标。
        let local = window
            .as_ref()
            .map(|(_, rope, parsed)| SourceBridge::current(rope, parsed));
        let source = local.as_ref().or(current);
        let base = window.as_ref().map_or(0, |(start, _, _)| *start);
        // 截断的表格没有表头，看起来像正文。旧范围只能提示缺少上文，
        // 不能用它直接执行单元格步进。
        if base > 0
            && self
                .source
                .as_ref()
                .and_then(|s| s.leaf_at(from))
                .is_some_and(|l| !l.kind.is_prose() && l.leaf.start < base)
        {
            return Some(KeyPlan::Consume);
        }
        let first = source.and_then(|s| s.leaf_at(from - base));
        // 旧表格范围可能把刚在上方输入的正文也圈进来。用当前原文验证
        // 块的起点和整个选区，不能仅凭光标这一端交给块内命令。
        if let (Some(old), Some(now)) = (block, &first)
            && old.kind == now.kind
            && old.leaf.start == base + now.leaf.start
            && to <= base + now.leaf.end
        {
            return None;
        }
        let min_indent = if indent == "\t" {
            tab_width
        } else {
            indent.chars().count().max(2)
        };
        if let Some(list) = list_shift(
            self.rope,
            sel,
            first.as_ref(),
            reverse,
            self.ending,
            min_indent,
        ) {
            return Some(list.map_or(KeyPlan::Consume, |shift| KeyPlan::Edit(shift.plan)));
        }
        Some(
            self.indent_rows(reverse, indent, tab_width, source, base)
                .unwrap_or(KeyPlan::Consume),
        )
    }

    // 只对选区及完整的上文做一次局部解析。仅在末行可能是表头时多看一行。
    fn indent_window(&self, first: usize, last: usize) -> Option<(usize, Rope, Markdown)> {
        let mut end = self.rope.line_to_byte(last + 1);
        let start = context_start_line(self.rope, first, end);
        if start > first {
            return None;
        }
        // 如果窗口从围栏中间开始，局部解析会把闭栏错当成开栏。
        if start > 0 && crate::context::block_context(self.rope, start - 1).is_some() {
            return None;
        }
        let start = self.rope.line_to_byte(start);
        if last + 1 < self.rope.len_lines() && self.rope.line(last).chars().any(|c| c == '|') {
            end = self.rope.line_to_byte(last + 2);
            if end - start > CONTEXT_BYTES {
                return None;
            }
        }
        let slice = self.rope.byte_slice(start..end);
        let options = self
            .source
            .as_ref()
            .map(|s| s.parsed.parse_options)
            .unwrap_or_default();
        let parsed = plinth_markdown::parse_with_options(&Cow::<str>::from(slice), options);
        Some((start, Rope::from(slice), parsed))
    }

    pub(super) fn prose_indent(
        &self,
        reverse: bool,
        indent: &str,
        tab_width: usize,
    ) -> Option<KeyPlan> {
        let line = self.rope.char_to_line(self.selection.from());
        if self.leaf.as_ref().is_some_and(|l| !l.kind.is_prose())
            || crate::context::block_at(self.rope, line, self.leaf.as_ref()).is_some()
        {
            return None;
        }
        let current = self.source.as_ref().filter(|s| s.is_fresh());
        self.indent_rows(reverse, indent, tab_width, current, 0)
    }

    fn indent_rows(
        &self,
        reverse: bool,
        indent: &str,
        tab_width: usize,
        source: Option<&SourceBridge<'_>>,
        base: usize,
    ) -> Option<KeyPlan> {
        let (first, last, caret) = writing::selected_lines(self.rope, self.selection);
        let mut changes = Vec::new();
        let mut prose_tab = None;
        let mut delta = 0isize;
        let width = if indent == "\t" {
            tab_width
        } else {
            indent.len()
        }
        .max(1);
        for line in first..=last {
            let text = line_text(self.rope, line);
            let quote = parse_quote_prefix(&text).0.len();
            if caret.is_none() && text[quote..].trim().is_empty() {
                continue;
            }
            let row = self.rope.line_to_byte(line) - base;
            if first != last
                && source
                    .and_then(|s| s.leaf_at(row + text.len()))
                    .is_some_and(|leaf| !leaf.kind.is_prose())
            {
                continue;
            }
            let list = parse_list_line(&text);
            if caret.is_some() && list.is_some_and(|l| l.rest.trim().is_empty()) {
                return None;
            }
            // 列表续段的结构缩进需要随原文保留，整行选区也从正文起点增减。
            let marker = if let Some(list) = list {
                list.editing_start()
            } else if text[quote..].starts_with([' ', '\t']) {
                let (bytes, truncated) = match source {
                    Some(src) => (src.list_continuation_bytes(row, &text), base > 0),
                    // 单行 Tab 可以复用回车的局部查询，不能把旧树当作当前父项。
                    None => {
                        let end = enter::indent(&text);
                        match item_path_in_line(self.rope, line, &text[..end]) {
                            Ok(path) if path.part == enter::ItemPart::IndentedCode => return None,
                            Ok(path) => (path.prose_margin(), false),
                            Err(enter::ItemBoundary::Outside) => (None, false),
                            Err(enter::ItemBoundary::Unknown | enter::ItemBoundary::Protected) => {
                                (None, true)
                            }
                        }
                    }
                };
                // 父项可能在窗口之外，不能把结构空格猜成可增删的正文。
                if truncated && bytes.is_none() {
                    return Some(KeyPlan::Consume);
                }
                bytes.unwrap_or(quote)
            } else {
                quote
            };
            let heading = enter::atx_heading_prefix_len(&text[marker..]);
            let start = marker + heading.unwrap_or(0);
            let body = &text[start..];
            let leading = body.len() - body.trim_start_matches([' ', '\t', PROSE_INDENT]).len();
            let end = start + leading;
            let at = caret.unwrap_or(start).min(text.len());
            if at < start {
                return None;
            }
            // 已有缩进代码和混合选区中的非正文块不可当作可编辑的段首。
            let ascii = body.len() - body.trim_start_matches([' ', '\t']).len();
            if list.is_none()
                && heading.is_none()
                && plinth_markdown::list_syntax::indent_columns(&body[..ascii]) >= 4
            {
                continue;
            }
            // 列表首项和续段仍用原来的单格正文缩进，保留结构前缀。
            let prose = list.is_none() && marker == quote && heading.is_none();
            let (pos, removed, inserted) = if reverse {
                let width = if prose && self.ascii_prose_tab {
                    ASCII_TAB.len()
                } else {
                    width
                };
                let Some(range) = outdent_range(&text, start..end, at, width, prose) else {
                    // 续段已经退到内容列，不能交还普通编辑器继续删列表前缀。
                    if caret.is_some() && list.is_none() && marker > quote {
                        return Some(KeyPlan::Consume);
                    }
                    continue;
                };
                (range.start, text[range].to_owned(), String::new())
            } else {
                if at > end && list.is_none() {
                    return None;
                }
                let unit = if heading.is_some() || at > end {
                    indent.to_owned()
                } else if prose {
                    // 不能把段首已有的空格补成缩进代码，也不能回落到源码 Tab。
                    if self.ascii_prose_tab && at <= start + ascii && ascii + ASCII_TAB.len() >= 4 {
                        if caret.is_some() {
                            return Some(KeyPlan::Consume);
                        }
                        continue;
                    }
                    let spaces = if self.ascii_prose_tab {
                        ASCII_TAB
                    } else {
                        PROSE_TAB
                    };
                    if caret.is_some() {
                        let from = self.selection.head;
                        prose_tab = Some(CharOffset::range(from..from + spaces.chars().count()));
                    }
                    spaces.to_owned()
                } else {
                    PROSE_INDENT.to_string()
                };
                (at, String::new(), unit)
            };
            let start = (self.rope.line_to_char(line) + text[..pos].chars().count())
                .checked_add_signed(delta)?;
            delta += inserted.chars().count() as isize - removed.chars().count() as isize;
            changes.push(Change {
                start,
                removed,
                inserted,
            });
        }
        if changes.is_empty() {
            return (!self.selection.is_empty()).then_some(KeyPlan::Consume);
        }
        let after = plinth_core::edit::shift_selection(self.selection, &changes);
        Some(KeyPlan::Indent {
            tx: Transaction::new(changes, self.selection, after, EditKind::Other),
            prose_tab,
        })
    }
}

// 段首选区从空白右侧回退。光标紧跟空白时则从光标回退，不能越过结构前缀。
fn outdent_range(
    text: &str,
    leading: Range<usize>,
    at: usize,
    width: usize,
    prose: bool,
) -> Option<Range<usize>> {
    let right = if at > leading.start && text[..at].ends_with([' ', '\t', PROSE_INDENT]) {
        at
    } else {
        leading.end
    };
    let before = &text[leading.start..right];
    let bytes = match before.chars().next_back()? {
        PROSE_INDENT if prose && before.ends_with(PROSE_TAB) => PROSE_TAB.len(),
        PROSE_INDENT => PROSE_INDENT.len_utf8(),
        '\t' => 1,
        ' ' => before
            .bytes()
            .rev()
            .take(width)
            .take_while(|&b| b == b' ')
            .count(),
        _ => return None,
    };
    Some(right - bytes..right)
}
