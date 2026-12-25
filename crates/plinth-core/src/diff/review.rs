//! Keep the edits made after loading the disk version, without accepting earlier edits.

use super::{Merge3Result, hunks, lines, merge3};

/// Project edits from disk → saved onto the last accepted text. Disjoint changes compose
/// directly. On a shared line, project only ranges whose original characters are still
/// unambiguous. Overlapping edits remain pending, never materialize conflict markers.
pub fn advance_review(accepted: &str, disk: &str, saved: &str) -> String {
    project_edits(accepted, disk, saved, true).unwrap_or_else(|| accepted.to_owned())
}

/// Return no projection when even one edit overlaps an external range.
/// Callers offering a destructive restore must protect the entire document then.
pub fn try_advance_review(accepted: &str, disk: &str, saved: &str) -> Option<String> {
    project_edits(accepted, disk, saved, false)
}

fn project_edits(accepted: &str, disk: &str, saved: &str, skip_overlaps: bool) -> Option<String> {
    if accepted == disk || accepted == saved {
        return Some(saved.to_owned());
    }
    if disk == saved {
        return Some(accepted.to_owned());
    }
    if let Merge3Result::Clean(text) = merge3(disk, accepted, saved) {
        return Some(text);
    }
    // Resolve adjacent line boundaries before a character diff can align the
    // prefix of an inserted paragraph with the first word of the external one.
    if let Some(projected) = project(&lines(accepted), &lines(disk), &lines(saved), false) {
        return Some(projected.concat());
    }
    let disk: Vec<_> = disk.chars().collect();
    let saved: Vec<_> = saved.chars().collect();
    let accepted: Vec<_> = accepted.chars().collect();
    project(&accepted, &disk, &saved, skip_overlaps).map(|v| v.into_iter().collect())
}

fn project<T: Copy + Eq + std::hash::Hash>(
    accepted: &[T],
    disk: &[T],
    saved: &[T],
    skip_overlaps: bool,
) -> Option<Vec<T>> {
    let external = hunks(disk, accepted);
    let mut undo = external.iter().peekable();
    let mut offset = 0isize;
    let mut out = Vec::new();
    let mut cursor = 0;
    for (old, new) in hunks(disk, saved) {
        // Half-open ranges: an insertion at either edge is separate. Restore
        // external deletions before mapping the start of the surviving text.
        while let Some((from, to)) = undo.peek()
            && from.end <= old.start
        {
            offset += to.len() as isize - from.len() as isize;
            undo.next();
        }
        if undo.peek().is_some_and(|(from, _)| from.start < old.end) {
            if !skip_overlaps {
                return None;
            }
            continue;
        }
        let start = old.start.saturating_add_signed(offset);
        let end = start + old.len();
        out.extend_from_slice(&accepted[cursor..start]);
        out.extend_from_slice(&saved[new]);
        cursor = end;
    }
    out.extend_from_slice(&accepted[cursor..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_insertions_at_either_edge_survive_and_compose() {
        for line in ["human", "AI notes", "人工"] {
            let saved = format!("{line}\nAI\nbody\n");
            let next = advance_review("old\nbody\n", "AI\nbody\n", &saved);
            assert_eq!(next, format!("{line}\nold\nbody\n"));
            assert_eq!(
                advance_review(&next, &saved, &saved.replace("body", "next")),
                format!("{line}\nold\nnext\n")
            );
        }
        assert_eq!(
            advance_review("old\nbody\n", "AI\nbody\n", "AI\nhuman\nbody\n"),
            "old\nhuman\nbody\n"
        );
        assert_eq!(
            advance_review("old\nbody\n", "body\n", "new body\n"),
            "old\nnew body\n"
        );
        assert_eq!(advance_review("x y", "AI y", "my AI y"), "my x y");
        assert_eq!(advance_review("x y", "AI y", "AXI y"), "x y");
        assert_eq!(try_advance_review("x y", "AI y", "AXI z"), None);
    }

    #[test]
    fn same_line_and_adjacent_lines_keep_external_text_pending() {
        assert_eq!(advance_review("红 花", "蓝 花", "蓝 树"), "红 树");
        assert_eq!(advance_review("a\nb\n", "AI\nb\n", "AI\nme\n"), "a\nme\n");
        assert_eq!(
            advance_review("a\nb\n", "a\nAI\nb\n", "A\nAI\nb\n"),
            "A\nb\n"
        );
        assert_eq!(
            advance_review("old\nb\n", "AI\nb\n", "X\nnew\n"),
            "old\nnew\n"
        );
    }
}
