//! 编写资源扩展清单时使用的结构说明与诊断。

use std::ops::Range;

use super::issue::Step;

mod check;
pub(crate) mod tree;

pub use check::{analyze, analyze_with_files, check, missing_files};

/// 扩展清单的结构说明（JSON Schema 2020-12）。
pub const SCHEMA: &str = include_str!("../../../../docs/schemas/plugin.schema.json");

/// 本地结构说明的标识，与其中的 `$id` 相同，供清单的 `$schema` 引用。
pub const SCHEMA_URL: &str = "urn:plinth:plugin.schema.json";

/// 结构说明的文件名。
pub const SCHEMA_FILE: &str = "plugin.schema.json";

/// 扩展清单的文件名。
pub const MANIFEST_FILE: &str = "plugin.json";

/// 文本中的位置，行与列都从 0 开始，列按 Unicode 标量计。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    /// 行号。
    pub line: usize,
    /// 列号。
    pub column: usize,
}

/// 清单中的一个问题。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// 起始位置。
    pub start: Position,
    /// 结束位置，不含。
    pub end: Position,
    /// 是否为错误：条目或清单因此无效。否则是被忽略的内容。
    pub error: bool,
    /// 问题说明。
    pub message: String,
}

/// 返回清单中被后面同名键覆盖的键：路径从清单顶层起，另附键在文字中的字节位置。
pub(crate) fn duplicate_keys(tree: Option<&tree::Node>) -> Vec<(Vec<Step>, usize)> {
    let mut out = Vec::new();
    if let Some(root) = tree {
        collect_duplicates(root, &mut Vec::new(), &mut out);
    }
    out
}

fn collect_duplicates(node: &tree::Node, path: &mut Vec<Step>, out: &mut Vec<(Vec<Step>, usize)>) {
    if let Some(members) = node.members() {
        for (index, member) in members.iter().enumerate() {
            path.push(Step::Key(member.key.clone()));
            if members[index + 1..]
                .iter()
                .any(|later| later.key == member.key)
            {
                out.push((path.clone(), member.key_start));
            } else if let Some(value) = &member.value {
                collect_duplicates(value, path, out);
            }
            path.pop();
        }
    } else if let Some(items) = node.items() {
        for (index, item) in items.iter().enumerate() {
            path.push(Step::Index(index));
            collect_duplicates(item, path, out);
            path.pop();
        }
    }
}

/// 字节位置与行列的换算。
pub(crate) struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    /// 记录每行起点，连续的回车和换行只计一次。
    pub(crate) fn new(text: &'a str) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices(['\n', '\r']).filter_map(|(at, ch)| {
                (ch == "\n" || text.as_bytes().get(at + 1) != Some(&b'\n')).then_some(at + 1)
            }))
            .collect();
        Self { text, starts }
    }

    fn line_of(&self, offset: usize) -> usize {
        self.starts.partition_point(|&start| start <= offset) - 1
    }

    fn position(&self, offset: usize) -> Position {
        let offset = offset.min(self.text.len());
        let line = self.line_of(offset);
        let start = self.starts[line];
        let column = self
            .text
            .get(start..offset)
            .map_or(0, |part| part.chars().count());
        Position { line, column }
    }

    fn line(&self, line: usize) -> Range<usize> {
        let line = line.min(self.starts.len() - 1);
        let start = self.starts[line];
        let end = self.text[start..]
            .find(['\r', '\n'])
            .map_or(self.text.len(), |at| start + at);
        start..end
    }

    /// 把范围截到起始行之内，没有内容时延伸到行尾。
    pub(crate) fn problem(&self, span: Range<usize>, error: bool, message: String) -> Problem {
        let line = self.line(self.line_of(span.start.min(self.text.len())));
        let start = span.start.clamp(line.start, line.end);
        let mut end = span.end.min(line.end);
        if end <= start {
            end = line.end;
        }
        Problem {
            start: self.position(start),
            end: self.position(end),
            error,
            message,
        }
    }
}
