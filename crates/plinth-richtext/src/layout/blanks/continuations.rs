//! 把会话创建的空续行交还给前面的正文。Markdown 在空行处拆块，填字后又可能合块。
//! 只读取登记过的行和相邻叶子，不改原文、解析结果或文档历史。

use std::ops::Range;

use plinth_markdown::{Block, Markdown};
use ropey::Rope;

use crate::mapping::leaf_at_or_before;

#[derive(Default, PartialEq, Eq)]
pub(in crate::layout) struct Continuations {
    pub(super) offsets: Vec<usize>,
    pub(super) runs: Vec<Run>,
}

#[derive(PartialEq, Eq)]
pub(super) struct Run {
    pub block: usize,
    pub leaf: Range<usize>,
    pub rows: Range<usize>,
    pub next_end: usize,
    pub join: bool,
    pub adjacent_block: bool,
}

impl Continuations {
    pub(in crate::layout) fn collect(md: &Markdown, rope: Option<&Rope>, starts: &[usize]) -> Self {
        let mut result = Self::default();
        let Some(rope) = rope.filter(|r| r.len_bytes() == md.len) else {
            return result;
        };
        let Some(ranges) = md.ranges.get(..md.blank_rows.before_len()) else {
            return result;
        };
        let mut marks = starts.iter().copied().peekable();
        while let Some(first) = marks.next() {
            if first == 0
                || first > md.len
                || !plinth_markdown::line_prefix::follows_hard_break(
                    rope.bytes_at(first).reversed(),
                )
            {
                continue;
            }
            let Some(leaf) = leaf_at_or_before(md, first - 1).filter(|l| l.kind.is_prose()) else {
                continue;
            };
            let Some(block) = ranges
                .partition_point(|r| r.start <= leaf.range.start)
                .checked_sub(1)
            else {
                continue;
            };
            let range = &ranges[block];
            if !range.contains(&leaf.range.start)
                || !matches!(
                    md.blocks.get(block),
                    Some(
                        Block::Paragraph(_)
                            | Block::List(..)
                            | Block::Quote(..)
                            | Block::Footnote(..)
                            | Block::Details { .. }
                    )
                )
            {
                continue;
            }
            // 只有紧贴段末、连续登记的空行属于它。普通回车留下的分隔行会终止本组。
            let mut line = rope.byte_to_line(first);
            if line == 0 || leaf.range.end <= rope.line_to_byte(line - 1) {
                continue;
            }
            let quoted = matches!(md.blocks[block], Block::Quote(..) | Block::List(..));
            let begin = result.offsets.len();
            let mut at = first;
            loop {
                let row = rope.line(line);
                if !row
                    .bytes()
                    .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n') || quoted && b == b'>')
                {
                    break;
                }
                result.offsets.push(at);
                line += 1;
                at = if line < rope.len_lines() {
                    rope.line_to_byte(line)
                } else {
                    md.len + 1
                };
                if marks.peek() != Some(&at) {
                    break;
                }
                marks.next();
            }
            if result.offsets.len() == begin {
                continue;
            }
            result.offsets.push(at);
            let next_end = rope.get_line(line).map_or(at, |next| at + next.len_bytes());
            // 已填字的会话续行自己占一行，只有原先的普通换行会按设置并回这一行。
            let join = !md.parse_options.preserve_line_breaks && starts.binary_search(&at).is_err();
            let adjacent_block = matches!(md.blocks[block], Block::Paragraph(_))
                && matches!(md.blocks.get(block + 1), Some(Block::Paragraph(_)))
                && ranges
                    .get(block + 1)
                    .is_some_and(|r| (at..next_end).contains(&r.start));
            result.runs.push(Run {
                block,
                leaf: leaf.range.start - range.start..first - range.start,
                rows: begin..result.offsets.len(),
                next_end: next_end - range.start,
                join,
                adjacent_block,
            });
        }
        result
    }

    pub(in crate::layout) fn contains(&self, at: usize) -> bool {
        let i = self
            .runs
            .partition_point(|run| self.offsets[run.rows.start] <= at);
        i > 0 && at < self.offsets[self.runs[i - 1].rows.end - 1]
    }

    /// 已由段落排版的行不再参与块间距、项间距或文末空段的测量。
    pub(in crate::layout) fn remaining(
        &self,
        offsets: &[usize],
        mut range: Range<usize>,
    ) -> Range<usize> {
        while range.len() > 1 && self.contains(offsets[range.start]) {
            range.start += 1;
        }
        range
    }

    pub(in crate::layout) fn connects(&self, block: usize) -> bool {
        let i = self.runs.partition_point(|run| run.block < block);
        i > 0 && self.runs[i - 1].block + 1 == block && self.runs[i - 1].adjacent_block
    }
}
