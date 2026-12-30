//! 当一整段超出命令可读的范围时，用语法树里已经存在的文字映射找到附近的原文。
//! 这里不判断链接能否跳出。编辑层会把修改映射回来，用当前原文重新确认语法。
use crate::{Inline, LeafRange, Markdown, Style};
use std::ops::Range;

/// 一个连续的行内格式片段。范围是上次解析的整篇原文字节，尚未换算成当前修订。
#[derive(Debug, PartialEq, Eq)]
pub struct InlineFragment {
    /// 两侧普通文字之间的原文，含定界符及可能相邻的格式。
    pub source: Range<usize>,
    /// 光标所在样式段在原文里的可见文字范围。
    pub text: Range<usize>,
}

impl Markdown {
    /// 从指定顶层块内的正文定位有格式的文字。仅使用解析时的映射，不依赖排版帧。
    /// 在 `limit` 字节内找不到完整片段时返回 `None`，不截断相邻样式。
    pub fn inline_fragment(
        &self,
        block: usize,
        leaf: &LeafRange,
        at: usize,
        limit: usize,
    ) -> Option<InlineFragment> {
        if !leaf.kind.is_prose() || !leaf.range.contains(&at) {
            return None;
        }
        let base = self.ranges.get(block)?.start;
        let mut found = None;
        self.blocks.get(block)?.visit_inlines(&mut |inline| {
            if found.is_none() {
                found = fragment(inline, base + inline.source, &leaf.range, at, limit);
            }
        });
        found
    }
}

fn fragment(
    inline: &Inline,
    base: usize,
    leaf: &Range<usize>,
    at: usize,
    limit: usize,
) -> Option<InlineFragment> {
    let rel = at.checked_sub(base)?;
    let map = &inline.map;
    let runs = &inline.runs;
    if base + map.source_end(inline.text.len())? <= leaf.start {
        return None;
    }
    let mut index = runs.partition_point(|run| map.source_end(run.end).is_some_and(|p| p < rel));
    // [**茶**][x] 在第二对星号与右括号之间也能离开链接。
    // 这里的原文字节没有对应字形，从紧邻的前一段找完整外层语法。
    if index > 0 && (index == runs.len() || rel < map.source(runs[index - 1].end)?) {
        index -= 1;
    }
    let run = runs.get(index)?;
    if run.style == Style::default() {
        return None;
    }
    let from = index.checked_sub(1).map_or(0, |i| runs[i].end);
    let text = base + map.source(from)?..base + map.source_end(run.end)?;
    if text.is_empty() {
        return None;
    }
    // 不在相邻样式之间切开。例：一条链接的中间一字可以同时加粗。
    let mut first = index;
    let mut last = index;
    while first > 0 && runs[first - 1].style != Style::default() {
        if last - first >= limit {
            return None;
        }
        first -= 1;
    }
    while last + 1 < runs.len() && runs[last + 1].style != Style::default() {
        if last - first >= limit {
            return None;
        }
        last += 1;
    }
    let start = if first > 0 {
        base + map.source_end(runs[first - 1].end)?
    } else {
        leaf.start
    };
    let end = if last + 1 < runs.len() {
        base + map.source(runs[last].end)?
    } else {
        leaf.end
    };
    (leaf.start <= start
        && start <= text.start
        && text.end <= end
        && end <= leaf.end
        && end - start <= limit
        && (start..end).contains(&at))
    .then_some(InlineFragment {
        source: start..end,
        text,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_formatted_fragment_includes_adjacent_marks_but_stops_at_plain_text() {
        for (prefix, text, full) in [
            ("前 ", "[**茶**][x]", "[**茶**][x]"),
            ("> - 前 ", "[茶][x]**香**", "[茶][x]**香**"),
            ("> 1. ", "**香**[茶][x]", "**香**[茶][x]"),
        ] {
            let source = format!("前言\r\n\r\n{prefix}{text} 后\r\n\r\n[x]: /tea");
            let doc = crate::parse(&source);
            let at = source.find("][").unwrap();
            let block = doc.ranges.iter().position(|r| r.contains(&at)).unwrap();
            let leaf = doc.leaves.iter().find(|l| l.range.contains(&at)).unwrap();
            assert_eq!(doc.inline_fragment(block, leaf, at, full.len() - 1), None);
            let window = doc.inline_fragment(block, leaf, at, full.len()).unwrap();
            assert_eq!(&source[window.source], full);
            assert_eq!(&source[window.text], "茶");
            assert_eq!(doc.inline_fragment(0, leaf, at, 512), None);
            assert_eq!(
                doc.inline_fragment(block, leaf, source.find('后').unwrap(), 512),
                None
            );
        }
    }
}
