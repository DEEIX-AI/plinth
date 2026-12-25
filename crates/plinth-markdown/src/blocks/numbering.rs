//! 重排或删除块后，仅重编与移动边界相交的列表。
use crate::list_numbering::{NumberingPlan, ordered_lists};

pub(super) fn renumber_ordered_lists(
    body: &mut String,
    targets: &[usize],
    mut caret: usize,
) -> usize {
    if !body.lines().any(|line| {
        line.trim_start_matches([' ', '\t'])
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_digit)
    }) {
        return caret;
    }
    let mut starts = Vec::new();
    let mut lines = Vec::new();
    let mut pos = 0;
    for line in body.split_inclusive('\n') {
        starts.push(pos);
        lines.push(line.trim_end_matches(['\r', '\n']));
        pos += line.len();
    }

    let mut plan = NumberingPlan::default();
    for list in ordered_lists(body, &starts) {
        let (Some(first), Some(last)) = (list.items.first(), list.items.last()) else {
            continue;
        };
        let from = starts[first.start].saturating_sub(2);
        let last_row = last
            .end
            .saturating_sub(1)
            .min(lines.len().saturating_sub(1));
        let to = starts[last_row] + lines[last_row].len() + 2;
        if targets.iter().any(|at| (from..=to).contains(at)) {
            for (idx, rows) in list.items.iter().enumerate() {
                plan.renumber(&lines, rows, (idx + 1) as u64);
            }
        }
    }

    for (row, span, rep) in plan.finish(&lines).into_iter().rev() {
        let start = starts[row];
        if start + span.end <= caret {
            caret = caret + rep.len() - span.len();
        }
        body.replace_range(start + span.start..start + span.end, &rep);
    }
    caret
}
