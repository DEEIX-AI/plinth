//! 重排或删除块后，仅重编与移动边界相交的列表。
use super::{ListMarker, indent_cols, parse_list_marker_line};
use crate::enter::numbering::{content_shift, shift_indent};
use std::{collections::BTreeMap, ops::Range};

pub(super) fn renumber_ordered_lists(
    body: &mut String,
    targets: &[usize],
    mut caret: usize,
) -> usize {
    let line_ranges: Vec<(Range<usize>, &str)> = {
        let mut pos = 0usize;
        body.split_inclusive('\n')
            .map(|l| {
                let s = pos;
                pos += l.len();
                let txt = l.trim_end_matches(['\n', '\r']);
                (s..s + txt.len(), txt)
            })
            .collect()
    };

    #[derive(Clone)]
    struct OrdRun {
        indent: usize,
        delim: char,
        lines: Vec<(usize, Range<usize>)>, // 行号、该行内序号的字节范围
    }

    let mut runs: Vec<OrdRun> = Vec::new();
    let mut active: Vec<OrdRun> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let mut saw_blank = false;

    let flush_all = |active: &mut Vec<OrdRun>, runs: &mut Vec<OrdRun>| {
        runs.append(active);
    };

    for (row, (_, txt)) in line_ranges.iter().enumerate() {
        if let Some((fch, flen)) = fence {
            let trimmed = txt.trim();
            if trimmed.starts_with(fch)
                && trimmed.bytes().take_while(|&b| b == fch as u8).count() >= flen
                && trimmed.trim_start_matches(fch).trim().is_empty()
            {
                fence = None;
            }
            continue;
        }
        let body_trim = txt.trim_start_matches([' ', '\t']);
        if let Some(fch) = body_trim.chars().next().filter(|&c| c == '`' || c == '~') {
            let flen = body_trim.bytes().take_while(|&b| b == fch as u8).count();
            if flen >= 3 && (fch != '`' || !body_trim[flen..].contains('`')) {
                fence = Some((fch, flen));
                continue;
            }
        }
        if txt.trim().is_empty() {
            saw_blank = true;
            continue;
        }
        if let Some((indent, marker, _)) = parse_list_marker_line(txt) {
            saw_blank = false;
            while active.last().is_some_and(|r| r.indent > indent) {
                if let Some(done) = active.pop() {
                    runs.push(done);
                }
            }
            match marker {
                ListMarker::Ordered(delim) => {
                    let ws = txt.len() - txt.trim_start_matches([' ', '\t']).len();
                    let digits = txt[ws..].bytes().take_while(|b| b.is_ascii_digit()).count();
                    if let Some(top) = active
                        .last_mut()
                        .filter(|r| r.indent == indent && r.delim == delim)
                    {
                        top.lines.push((row, ws..ws + digits));
                    } else {
                        if active.last().is_some_and(|r| r.indent == indent)
                            && let Some(done) = active.pop()
                        {
                            runs.push(done);
                        }
                        active.push(OrdRun {
                            indent,
                            delim,
                            lines: vec![(row, ws..ws + digits)],
                        });
                    }
                }
                _ => {
                    if active.last().is_some_and(|r| r.indent == indent)
                        && let Some(done) = active.pop()
                    {
                        runs.push(done);
                    }
                }
            }
        } else {
            let indent = indent_cols(&txt[..txt.len() - body_trim.len()]);
            while active
                .last()
                .is_some_and(|r| r.indent >= indent || saw_blank && indent == 0)
            {
                if let Some(done) = active.pop() {
                    runs.push(done);
                }
            }
            if active.is_empty() || (saw_blank && indent == 0) {
                flush_all(&mut active, &mut runs);
            }
            saw_blank = false;
        }
    }
    flush_all(&mut active, &mut runs);

    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut shifts = BTreeMap::<usize, isize>::new();
    for run in runs {
        let min_s = run.lines.first().map_or(0, |l| line_ranges[l.0].0.start);
        let max_e = run.lines.last().map_or(0, |l| line_ranges[l.0].0.end);
        let touches = targets
            .iter()
            .any(|&t| t >= min_s.saturating_sub(2) && t <= max_e + 2);
        if !touches {
            continue;
        }
        for (idx, (row, digits)) in run.lines.into_iter().enumerate() {
            let (lr, line) = &line_ranges[row];
            let expected = (idx + 1).to_string();
            if line[digits.clone()] == expected {
                continue;
            }
            let (column, delta) = content_shift(line, digits.clone(), expected.len());
            edits.push((lr.start + digits.start..lr.start + digits.end, expected));
            if delta == 0 {
                continue;
            }
            for (child, (_, text)) in line_ranges.iter().enumerate().skip(row + 1) {
                if text.trim().is_empty() {
                    continue;
                }
                if indent_cols(whitespace(text)) < column {
                    break;
                }
                *shifts.entry(child).or_default() += delta;
            }
        }
    }
    // 嵌套列表也可能进位。每行只改一次缩进，先应用同一位置的序号替换，再插入空白。
    for (row, delta) in shifts {
        let (lr, line) = &line_ranges[row];
        let (r, value) = shift_indent(whitespace(line), delta);
        edits.push((lr.start + r.start..lr.start + r.end, value));
    }
    edits.sort_unstable_by_key(|(span, _)| (span.start, span.end));
    for (span, rep) in edits.into_iter().rev() {
        if span.end <= caret {
            caret = caret + rep.len() - span.len();
        }
        body.replace_range(span, &rep);
    }
    caret
}

fn whitespace(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}
