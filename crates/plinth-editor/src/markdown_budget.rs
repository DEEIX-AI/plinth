//! 超过普通文件上限的 Markdown 在解析前先按原文估计开销。
//! 解析器会在产出首个事件前构建内部树，限制事件数无法避免这笔分配。
//! 这些上限筛选以正文为主的文档，不是进程内存的硬上限。

use crate::LARGE_FILE;

/// 允许尝试排版的 Markdown 原文上限（UTF-8 字节数）。
pub const MAX_BYTES: usize = 32 * 1024 * 1024;
/// 预检用非空行估算块数，解析后可用同一上限复核实际顶层块数。
pub const MAX_BLOCKS: usize = 80 * 1024;
/// 空行也会生成位置索引。普通段落之间允许留一行。
pub const MAX_LINES: usize = 2 * MAX_BLOCKS;

// 32 MiB 的正文混排样本约有 6.7 万非空行、约 5 万标记。额外限制局部密度，
// 避免总量合规的长文在单块内出现极深嵌套或超长的不可分割内容。
const MAX_MARKS: usize = 128 * 1024;
const MAX_LINE_BYTES: usize = 16 * 1024;
/// 连续段和单个排版块的大小上限。排版进入单个块后不能中途让出界面线程。
pub const MAX_RUN_BYTES: usize = 64 * 1024;
const MAX_RUN_MARKS: usize = 64;

/// 是否位于需要额外预检的大小区间。
pub fn is_candidate(bytes: u64) -> bool {
    bytes > LARGE_FILE && bytes <= MAX_BYTES as u64
}

/// 普通文件沿用原有行为，超出普通文件上限时只允许预算内的正文。
pub fn allows(text: &str) -> bool {
    allows_with_cancel(text, || false)
}

/// 与 [`allows`] 相同，但可在扫描期间取消。取消也返回 `false`。
pub fn allows_with_cancel(text: &str, cancelled: impl Fn() -> bool) -> bool {
    if text.len() as u64 <= LARGE_FILE {
        return !cancelled();
    }
    text.len() <= MAX_BYTES && within_budget(text, cancelled)
}

/// 仅给已经通过全文预检的长文使用。跨行粘贴和大段替换由后台重新评估，
/// 小改动只检查光标所在行，避免每次按键重新扫描正文。
pub fn allows_edit(
    rope: &ropey::Rope,
    old: std::ops::Range<usize>,
    new: std::ops::Range<usize>,
) -> bool {
    if rope.len_bytes() > MAX_BYTES
        || rope.len_lines() > MAX_LINES + 1
        || new.start > new.end
        || new.end > rope.len_bytes()
        || old.len().saturating_add(new.len()) > 1024
    {
        return false;
    }
    let line = rope.byte_to_line(new.start);
    if line != rope.byte_to_line(new.end) {
        return false;
    }
    let row = rope.line(line);
    row.len_bytes() <= MAX_LINE_BYTES + 2
        && within_budget(&std::borrow::Cow::<str>::from(row), || false)
}

fn within_budget(text: &str, cancelled: impl Fn() -> bool) -> bool {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (mut blocks, mut marks) = (0, 0);
    let (mut run_bytes, mut run_marks) = (0, 0);
    let mut fence = None;
    for (i, line) in text.lines().enumerate() {
        if i >= MAX_LINES || line.len() > MAX_LINE_BYTES || (i.is_multiple_of(64) && cancelled()) {
            return false;
        }
        let trimmed = line.trim_ascii();
        if trimmed.is_empty() && fence.is_none() {
            run_bytes = 0;
            run_marks = 0;
            continue;
        }
        // 围栏内的空行仍属于同一块，不能借空行反复重置局部预算。
        if let Some(marker) = fence {
            if trimmed == marker {
                fence = None;
            }
        } else {
            fence = ["```", "~~~"].into_iter().find(|&m| trimmed.starts_with(m));
        }
        // 目录和引用定义可将一份内容展开到许多位置，原文字节数不能衡量其开销。
        if trimmed.eq_ignore_ascii_case("[toc]")
            || trimmed.eq_ignore_ascii_case("[[toc]]")
            || line.contains("]:")
        {
            return false;
        }
        blocks += usize::from(!trimmed.is_empty());
        run_bytes += line.len() + 1;
        for (at, byte) in line.bytes().enumerate() {
            match byte {
                0 | b'\r' => return false,
                b'.' if at > 0 && line.as_bytes()[at - 1].is_ascii_digit() => {}
                b'\t' | b'#' | b'$' | b'&' | b'(' | b')' | b'*' | b'+' | b'-' | b':' | b'<'
                | b'=' | b'>' | b'[' | b'\\' | b']' | b'^' | b'_' | b'`' | b'{' | b'|' | b'}'
                | b'~' => {}
                _ => continue,
            }
            marks += 1;
            run_marks += 1;
        }
        if blocks > MAX_BLOCKS
            || marks > MAX_MARKS
            || run_bytes > MAX_RUN_BYTES
            || run_marks > MAX_RUN_MARKS
        {
            return false;
        }
    }
    fence.is_none() && !cancelled()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn only_extends_the_normal_file_limit_through_32_mib() {
        assert!(!is_candidate(LARGE_FILE));
        assert!(is_candidate(LARGE_FILE + 1));
        assert!(is_candidate(MAX_BYTES as u64));
        assert!(!is_candidate(MAX_BYTES as u64 + 1));
        assert!(allows(&"x".repeat(LARGE_FILE as usize)));
    }

    #[test]
    fn ordinary_notes_fit_at_18_mb_and_32_mib() {
        let chinese = "在长文档里记录沿途的观察结果，对照不同资料的来源。".repeat(10);
        let english = "A field note records a date, a place and an observation. ".repeat(12);
        let chapter = format!(
            "## Field notes\r\n\r\n{}{}- [补充材料](notes.md)\r\n\r\n```rust\r\ncount();\r\n```\r\n\r\n",
            format!("{chinese}\r\n\r\n").repeat(6),
            format!("{english}\n\n").repeat(6),
        );
        let mut note = String::with_capacity(MAX_BYTES + 1);
        for size in [18_000_000, MAX_BYTES] {
            while note.len() + chapter.len() <= size {
                note.push_str(&chapter);
            }
            note.push_str(&"x".repeat(size - note.len()));
            assert!(allows(&note));
        }
        note.push('x');
        assert!(!allows(&note));
    }

    #[test]
    fn rejects_dense_or_disproportionately_expensive_input_before_parsing() {
        for text in [
            "\n".repeat(MAX_LINES + 1),
            "a\nb\n\n".repeat(MAX_BLOCKS / 2 + 1),
            "**x**\n\n".repeat(MAX_MARKS / 4 + 1),
            "a".repeat(MAX_LINE_BYTES + 1),
            "body\n".repeat(MAX_RUN_BYTES / 5 + 1),
            format!("```\n{}\n```", "code\n\n".repeat(MAX_RUN_BYTES / 6 + 1)),
            "> ".repeat(128),
            "1. ".repeat(128),
            "[[ToC]]\n".to_owned(),
            "\u{feff}[toc]".to_owned(),
            "[id]: path".to_owned(),
        ] {
            assert!(!within_budget(&text, || false));
        }
    }

    #[test]
    fn local_checks_reject_stale_ranges_multiline_edits_and_new_dense_rows() {
        let rope = ropey::Rope::from_str(&format!("正文\n{}", "*".repeat(65)));
        assert!(allows_edit(&rope, 0..0, 0..3));
        assert!(!allows_edit(&rope, 0..0, 0..7));
        assert!(!allows_edit(&rope, 0..0, 7..8));
        assert!(!allows_edit(&rope, 0..0, 0..rope.len_bytes() + 1));
    }

    #[test]
    fn stops_when_cancelled_during_the_scan() {
        let polls = Cell::new(0);
        assert!(!within_budget(&"text\n\n".repeat(512), || {
            polls.set(polls.get() + 1);
            polls.get() > 1
        }));
        assert_eq!(polls.get(), 2);
    }
}
