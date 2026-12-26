//! 基于共同祖先的三方逐行合并。

use std::ops::Range;

use super::{LineHunk, line_hunks_from_lines, lines};

/// 三方合并结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Merge3Result {
    /// 双方改动不冲突或改动一致，已无损自动合并。
    Clean(String),
    /// 至少一处段落存在交叉冲突，保留标准三方冲突标记供用户裁决。
    Conflict {
        /// 含冲突标记的合并文本。
        merged: String,
        /// 冲突区块数量。
        conflicts: usize,
    },
}

/// 以 `base` 为共同基线合并 `ours`（当前本地文本）与 `theirs`（磁盘或远端文本）。
pub fn merge3(base: &str, ours: &str, theirs: &str) -> Merge3Result {
    if ours == theirs || base == theirs {
        return Merge3Result::Clean(ours.to_owned());
    }
    if base == ours {
        return Merge3Result::Clean(theirs.to_owned());
    }

    let base_lines = lines(base);
    let our_lines = lines(ours);
    let their_lines = lines(theirs);
    let our_hunks = line_hunks_from_lines(&base_lines, &our_lines, false);
    let their_hunks = line_hunks_from_lines(&base_lines, &their_lines, false);

    let mut out = String::with_capacity(ours.len().max(theirs.len()));
    let mut conflicts = 0usize;
    let mut base_pos = 0usize;
    let mut oi = 0usize;
    let mut ti = 0usize;

    while oi < our_hunks.len() || ti < their_hunks.len() {
        let next_start = match (our_hunks.get(oi), their_hunks.get(ti)) {
            (Some(o), Some(t)) => o.old.start.min(t.old.start),
            (Some(o), None) => o.old.start,
            (None, Some(t)) => t.old.start,
            (None, None) => break,
        };

        push_lines(&mut out, &base_lines[base_pos..next_start]);
        base_pos = next_start;

        // 确定这一段重叠集群涉及的 ours / theirs hunks 范围。
        let start_oi = oi;
        let start_ti = ti;
        let mut span = match (our_hunks.get(oi), their_hunks.get(ti)) {
            (Some(o), Some(t)) if o.old.start <= t.old.start => {
                oi += 1;
                o.old.clone()
            }
            (Some(_), Some(t)) => {
                ti += 1;
                t.old.clone()
            }
            (Some(o), None) => {
                oi += 1;
                o.old.clone()
            }
            (None, Some(t)) => {
                ti += 1;
                t.old.clone()
            }
            (None, None) => break,
        };

        loop {
            let mut grew = false;
            while let Some(o) = our_hunks.get(oi) {
                if overlaps(span.clone(), o) {
                    span.end = span.end.max(o.old.end);
                    oi += 1;
                    grew = true;
                } else {
                    break;
                }
            }
            while let Some(t) = their_hunks.get(ti) {
                if overlaps(span.clone(), t) {
                    span.end = span.end.max(t.old.end);
                    ti += 1;
                    grew = true;
                } else {
                    break;
                }
            }
            if !grew {
                break;
            }
        }

        let our_used = &our_hunks[start_oi..oi];
        let their_used = &their_hunks[start_ti..ti];

        if their_used.is_empty() {
            let chunk = reconstruct(&base_lines, &our_lines, span.clone(), our_used);
            push_text(&mut out, &chunk);
        } else if our_used.is_empty() {
            let chunk = reconstruct(&base_lines, &their_lines, span.clone(), their_used);
            push_text(&mut out, &chunk);
        } else {
            let our_chunk = reconstruct(&base_lines, &our_lines, span.clone(), our_used);
            let their_chunk = reconstruct(&base_lines, &their_lines, span.clone(), their_used);
            if our_chunk == their_chunk {
                push_text(&mut out, &our_chunk);
            } else {
                conflicts += 1;
                ensure_newline_before_marker(&mut out);
                out.push_str("<<<<<<< ours\n");
                out.push_str(&our_chunk);
                if !our_chunk.is_empty() && !our_chunk.ends_with(['\n', '\r']) {
                    out.push('\n');
                }
                out.push_str("=======\n");
                out.push_str(&their_chunk);
                if !their_chunk.is_empty() && !their_chunk.ends_with(['\n', '\r']) {
                    out.push('\n');
                }
                out.push_str(">>>>>>> theirs\n");
            }
        }
        base_pos = span.end;
    }

    push_lines(&mut out, &base_lines[base_pos..]);

    if conflicts == 0 {
        Merge3Result::Clean(out)
    } else {
        Merge3Result::Conflict {
            merged: out,
            conflicts,
        }
    }
}

fn overlaps(span: Range<usize>, hunk: &LineHunk) -> bool {
    if span.start == span.end {
        hunk.old.start == span.start
    } else if hunk.old.is_empty() {
        hunk.old.start >= span.start && hunk.old.start < span.end
    } else {
        hunk.old.start < span.end
    }
}

fn reconstruct(
    base_lines: &[&str],
    side_lines: &[&str],
    span: Range<usize>,
    hunks: &[LineHunk],
) -> String {
    let mut out = String::new();
    let mut at = span.start;
    for hunk in hunks {
        push_lines(&mut out, &base_lines[at..hunk.old.start]);
        push_lines(&mut out, &side_lines[hunk.new.clone()]);
        at = hunk.old.end;
    }
    push_lines(&mut out, &base_lines[at..span.end]);
    out
}

fn push_lines(out: &mut String, slice: &[&str]) {
    for line in slice {
        if !out.is_empty() && !out.ends_with(['\n', '\r']) {
            out.push_str(if line.ends_with("\r\n") { "\r\n" } else { "\n" });
        }
        out.push_str(line);
    }
}

fn push_text(out: &mut String, text: &str) {
    if text.is_empty() {
        return;
    }
    if !out.is_empty() && !out.ends_with(['\n', '\r']) {
        out.push_str(if text.contains("\r\n") { "\r\n" } else { "\n" });
    }
    out.push_str(text);
}

fn ensure_newline_before_marker(out: &mut String) {
    if !out.is_empty() && !out.ends_with(['\n', '\r']) {
        out.push('\n');
    }
}
