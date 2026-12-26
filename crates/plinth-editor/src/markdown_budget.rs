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

/// 自动识别的 BOM 不在 Rope 里，但磁盘文件上限包括它。
pub fn disk_bytes(bytes: usize, encoding: crate::Encoding) -> usize {
    bytes.saturating_add(if encoding == crate::Encoding::Utf8Bom {
        '\u{feff}'.len_utf8()
    } else {
        0
    })
}

/// 初读时原文含可能存在的 BOM。普通文件沿用原有行为。
pub fn allows(text: &str) -> bool {
    text.len() as u64 <= LARGE_FILE || Budget::scan(text, crate::Encoding::Utf8, || false).is_some()
}

/// 行号和连续段编号只在行数、空行分隔和围栏不变时复用。
/// 行字节数和标记数在写入前分别受 `MAX_LINE_BYTES` 和 `MAX_RUN_MARKS` 限制。
#[derive(Clone, Copy, Default)]
struct Row {
    run: u32,
    bytes: u16,
    marks: u8,
    editable: bool,
}

#[derive(Clone, Copy, Default)]
struct Run {
    bytes: usize,
    marks: usize,
}

/// 与已提交的解析快照一起更新。只记录计数，不再保留另一份原文。
#[derive(Default)]
pub struct Budget {
    rows: Vec<Row>,
    runs: Vec<Run>,
    marks: usize,
    bom: bool,
}

/// 先检查，等同一编辑的增量解析成功后再提交。
pub struct Edit {
    index: usize,
    row: Row,
    run: Run,
    marks: usize,
}

fn fence_marker(trimmed: &str) -> Option<&'static str> {
    ["```", "~~~"].into_iter().find(|&m| trimmed.starts_with(m))
}

fn count_marks(line: &str) -> Option<usize> {
    // 目录和引用定义可将一份内容展开到许多位置，原文字节数不能衡量其开销。
    let trimmed = line.trim_ascii();
    if line.len() > MAX_LINE_BYTES
        || trimmed.eq_ignore_ascii_case("[toc]")
        || trimmed.eq_ignore_ascii_case("[[toc]]")
        || line.contains("]:")
    {
        return None;
    }
    let mut marks = 0;
    for (at, byte) in line.bytes().enumerate() {
        match byte {
            0 | b'\r' => return None,
            b'.' if at > 0 && line.as_bytes()[at - 1].is_ascii_digit() => {}
            b'\t' | b'#' | b'$' | b'&' | b'(' | b')' | b'*' | b'+' | b'-' | b':' | b'<' | b'='
            | b'>' | b'[' | b'\\' | b']' | b'^' | b'_' | b'`' | b'{' | b'|' | b'}' | b'~' => {}
            _ => continue,
        }
        marks += 1;
    }
    Some(marks)
}

impl Budget {
    /// 后台全文预检。在读入、初排和无法局部验证时使用相同规则。
    pub fn scan(
        text: &str,
        encoding: crate::Encoding,
        cancelled: impl Fn() -> bool,
    ) -> Option<Self> {
        if disk_bytes(text.len(), encoding) > MAX_BYTES {
            return None;
        }
        let mut budget = Self {
            bom: encoding == crate::Encoding::Utf8Bom,
            ..Self::default()
        };
        let text = budget.body(text);
        let mut blocks = 0;
        let mut fence = None;
        let mut new_run = true;
        for (i, line) in text.lines().enumerate() {
            if i >= MAX_LINES || (i.is_multiple_of(64) && cancelled()) {
                return None;
            }
            let marks = count_marks(line)?;
            let trimmed = line.trim_ascii();
            if trimmed.is_empty() && fence.is_none() {
                budget.rows.push(Row::default());
                new_run = true;
                continue;
            }
            if new_run {
                budget.runs.push(Run::default());
                new_run = false;
            }
            // 围栏内的空行仍属于同一块，不能借空行反复重置局部预算。
            let marker = fence_marker(trimmed);
            if let Some(open) = fence {
                if trimmed == open {
                    fence = None;
                }
            } else {
                fence = marker;
            }
            blocks += usize::from(!trimmed.is_empty());
            budget.marks += marks;
            let run = budget.runs.last_mut()?;
            run.bytes += line.len() + 1;
            run.marks += marks;
            if blocks > MAX_BLOCKS
                || budget.marks > MAX_MARKS
                || run.bytes > MAX_RUN_BYTES
                || run.marks > MAX_RUN_MARKS
            {
                return None;
            }
            budget.rows.push(Row {
                run: (budget.runs.len() - 1) as u32,
                bytes: line.len() as u16,
                marks: marks as u8,
                editable: !trimmed.is_empty() && marker.is_none(),
            });
        }
        // Rope 的行数包含尾换行之后的空行。
        if text.is_empty() || text.ends_with('\n') {
            budget.rows.push(Row::default());
        }
        (fence.is_none() && !cancelled()).then_some(budget)
    }

    fn body<'a>(&self, text: &'a str) -> &'a str {
        if self.bom {
            text
        } else {
            text.strip_prefix('\u{feff}').unwrap_or(text)
        }
    }

    /// 重新统计当前行，并用差量复核连续段和全文上限。改变行结构时交还后台。
    pub fn check_edit(
        &self,
        rope: &ropey::Rope,
        encoding: crate::Encoding,
        old: std::ops::Range<usize>,
        new: std::ops::Range<usize>,
    ) -> Option<Edit> {
        if disk_bytes(rope.len_bytes(), encoding) > MAX_BYTES
            || self.bom != (encoding == crate::Encoding::Utf8Bom)
            || rope.len_lines() != self.rows.len()
            || old.start != new.start
            || old.start > old.end
            || new.start > new.end
            || new.end > rope.len_bytes()
            || old.len().saturating_add(new.len()) > 1024
        {
            return None;
        }
        let index = rope.byte_to_line(new.start);
        let prev = *self.rows.get(index)?;
        if !prev.editable || index != rope.byte_to_line(new.end) {
            return None;
        }
        let row = rope.line(index);
        if row.len_bytes() > MAX_LINE_BYTES + "\u{feff}\r\n".len() {
            return None;
        }
        let raw = std::borrow::Cow::<str>::from(row);
        let line = if index == 0 { self.body(&raw) } else { &raw };
        let line = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'))
            .unwrap_or(line);
        let trimmed = line.trim_ascii();
        if trimmed.is_empty()
            || fence_marker(trimmed).is_some()
            || line.len() + old.len() != usize::from(prev.bytes) + new.len()
        {
            return None;
        }
        let marks = count_marks(line)?;
        let mut run = self.runs[prev.run as usize];
        run.bytes = run.bytes - usize::from(prev.bytes) + line.len();
        run.marks = run.marks - usize::from(prev.marks) + marks;
        let total = self.marks - usize::from(prev.marks) + marks;
        if run.bytes > MAX_RUN_BYTES || run.marks > MAX_RUN_MARKS || total > MAX_MARKS {
            return None;
        }
        Some(Edit {
            index,
            row: Row {
                bytes: line.len() as u16,
                marks: marks as u8,
                ..prev
            },
            run,
            marks: total,
        })
    }

    /// 仅在原快照的局部解析成功后提交这次行计数变化。
    pub fn commit(&mut self, edit: Edit) {
        self.rows[edit.index] = edit.row;
        self.runs[edit.row.run as usize] = edit.run;
        self.marks = edit.marks;
    }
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
            assert!(Budget::scan(&text, crate::Encoding::Utf8, || false).is_none());
        }
    }

    fn check(text: &str, at: usize, inserted: &str) -> bool {
        let budget = Budget::scan(text, crate::Encoding::Utf8, || false).unwrap();
        let mut rope = ropey::Rope::from_str(text);
        rope.insert(rope.byte_to_char(at), inserted);
        budget
            .check_edit(
                &rope,
                crate::Encoding::Utf8,
                at..at,
                at..at + inserted.len(),
            )
            .is_some()
    }

    #[test]
    fn local_checks_preserve_run_and_line_boundaries() {
        assert!(check("正文\r\n下一行", 3, "字"));
        assert!(!check("正文\n\n下一行", 7, "字"));
        assert!(!check("正文", 3, "\r\n"));
        assert!(!check("正文", 0, "```"));
        assert!(!check("```\n正文\n```", 0, "x"));
        assert!(!check(&format!("正文\n{}", "*".repeat(64)), 3, ":"));
        let run = format!("{}\n", "a".repeat(MAX_LINE_BYTES - 1)).repeat(4);
        assert!(!check(&run, 0, "a"));
        assert!(check(&format!("{run}\n另起一段"), run.len() + 1, "字"));
        let budget = Budget::scan("1234", crate::Encoding::Utf8, || false).unwrap();
        let rope = ropey::Rope::from_str("1234");
        assert!(
            budget
                .check_edit(&rope, crate::Encoding::Utf8, 0..0, 0..5)
                .is_none()
        );
    }

    #[test]
    fn bom_counts_toward_the_same_limit_as_the_file_on_disk() {
        let mut text = format!("{}\n\n", "a".repeat(1022)).repeat(MAX_BYTES / 1024 - 1);
        text.push_str(&"x".repeat(MAX_BYTES - text.len() - 3));
        let encoding = crate::Encoding::Utf8Bom;
        let budget = Budget::scan(&text, encoding, || false).unwrap();
        let mut rope = ropey::Rope::from_str(&text);
        rope.insert(0, "a");
        assert!(budget.check_edit(&rope, encoding, 0..0, 0..1).is_none());
        text.push('a');
        assert!(Budget::scan(&text, encoding, || false).is_none());
        assert!(!allows(&format!("\u{feff}{text}")));
    }

    #[test]
    fn stops_when_cancelled_during_the_scan() {
        let polls = Cell::new(0);
        assert!(
            Budget::scan(&"text\n\n".repeat(512), crate::Encoding::Utf8, || {
                polls.set(polls.get() + 1);
                polls.get() > 1
            })
            .is_none()
        );
        assert_eq!(polls.get(), 2);
    }
}
