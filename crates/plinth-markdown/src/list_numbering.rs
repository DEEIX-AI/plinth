//! 编号与子树共用同一份原文坐标。编辑命令决定从几开始编，解析器决定哪些行属于哪一项。

use crate::enter::{advance_column, indent_columns};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::{collections::BTreeMap, ops::Range};

/// 编号编辑。依次是行索引、行内字节范围、替换文本。
pub type NumberingEdit = (usize, Range<usize>, String);

#[derive(Default)]
pub(crate) struct OrderedList {
    /// 每个直接子项的完整行范围，包含续行、嵌套列表和代码块。
    pub items: Vec<Range<usize>>,
}

/// 列表标点、懒续行及围栏边界由 Markdown 解析器统一判定。
pub(crate) fn ordered_lists(source: &str, starts: &[usize]) -> Vec<OrderedList> {
    let mut lists = Vec::new();
    let mut parents = Vec::new();
    let row = |at| starts.partition_point(|&offset| offset <= at) - 1;
    for (event, range) in Parser::new_ext(source, crate::options()).into_offset_iter() {
        match event {
            Event::Start(Tag::List(number)) => {
                // 同行也能嵌套列表（8. 1. 内容）。这里只改行首序号，内层不能重写外层标记。
                let prefix = &source[starts[row(range.start)]..range.start];
                let editable = number.is_some() && prefix.trim().is_empty();
                parents.push(editable.then(|| {
                    lists.push(OrderedList::default());
                    lists.len() - 1
                }));
            }
            Event::End(TagEnd::List(_)) => {
                parents.pop();
            }
            Event::Start(Tag::Item) => {
                if let Some(&Some(index)) = parents.last() {
                    let end = starts.partition_point(|&offset| offset < range.end);
                    lists[index].items.push(row(range.start)..end);
                }
            }
            _ => {}
        }
    }
    lists
}

fn whitespace(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// 任务框属于正文。标点后超过四列的空白属于缩进代码，只有一列算入列表前缀。
fn content_column(indent: usize, digits: usize, gap: &str) -> usize {
    let marker = indent + digits + 1;
    let end = gap.bytes().fold(marker, advance_column);
    if (1..=4).contains(&(end - marker)) {
        end
    } else {
        marker + 1
    }
}

#[derive(Default)]
pub(crate) struct NumberingPlan {
    edits: Vec<NumberingEdit>,
    shifts: BTreeMap<usize, isize>,
}

impl NumberingPlan {
    /// 返回是否需要继续重编同层后继项。引用容器前缀由调用方处理。
    pub fn renumber(&mut self, lines: &[&str], rows: &Range<usize>, number: u64) -> bool {
        let first = lines[rows.start];
        let indent = whitespace(first);
        let body = &first[indent.len()..];
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0
            || !matches!(body.as_bytes().get(digits), Some(b'.' | b')'))
            || body[..digits].parse::<u64>() == Ok(number)
            || number > 999_999_999
        {
            return false;
        }
        let value = number.to_string();
        let new_len = value.len();
        self.edits
            .push((rows.start, indent.len()..indent.len() + digits, value));
        if new_len != digits {
            let gap = whitespace(&body[digits + 1..]);
            let column = |n| content_column(indent_columns(indent), n, gap);
            let old = column(digits);
            let delta = column(new_len) as isize - old as isize;
            if delta != 0 {
                for (row, line) in lines.iter().enumerate().take(rows.end).skip(rows.start + 1) {
                    // 顶格续行留在原处。围栏内只含空格的行也可能有字面内容。
                    if indent_columns(whitespace(line)) >= old {
                        *self.shifts.entry(row).or_default() += delta;
                    }
                }
            }
        }
        true
    }

    pub fn finish(mut self, lines: &[&str]) -> Vec<NumberingEdit> {
        for (row, delta) in self.shifts {
            if delta == 0 {
                continue;
            }
            let indent = whitespace(lines[row]);
            let target = indent_columns(indent).saturating_add_signed(delta);
            let mut col = 0;
            let mut keep = 0;
            for b in indent.bytes() {
                let next = advance_column(col, b);
                if next > target {
                    break;
                }
                col = next;
                keep += 1;
            }
            self.edits
                .push((row, keep..indent.len(), " ".repeat(target - col)));
        }
        // 同一行的父级缩进和自身序号均基于编辑前的偏移。
        self.edits
            .sort_unstable_by_key(|(row, span, _)| (*row, span.start, span.end));
        self.edits
    }
}
