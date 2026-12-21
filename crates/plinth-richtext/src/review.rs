//! Read-only presentation of a line hunk. No preview bytes enter the editing
//! buffer. Offsets for the new side are document bytes, old ones are local.
use crate::{ByteOffset, Decoration, DecorationId, DecorationLayer, MarkStyle};
use plinth_core::diff::{LineHunk, inline_changes, lines};
use std::ops::Range;

/// An inline review item bound to an immutable pair of texts.
#[derive(Debug, Clone)]
pub struct ReviewHunk {
    /// Ranges in the original pair, used to validate a decision.
    pub lines: LineHunk,
    /// New lines, in UTF-8 document bytes, excluding the editor's invisible BOM.
    pub source: Range<usize>,
    /// Text drawn in the read-only widget.
    pub removed: String,
    /// Parsed on the diff worker, reused when the article width or theme changes.
    pub removed_body: Option<std::sync::Arc<plinth_markdown::Markdown>>,
    /// Changed byte spans relative to the old widget.
    pub red: Vec<Range<usize>>,
    /// Changed byte spans in the editable document.
    pub green: Vec<Range<usize>>,
    /// Changed destinations hidden behind formatted links and images.
    /// Ranges use the same old-local / new-document offsets as word marks.
    pub old_targets: Vec<Range<usize>>,
    /// Current destinations to expose beside their previous values.
    pub new_targets: Vec<Range<usize>>,
    /// Byte lengths of the leading YAML slices within this hunk. The rest
    /// is ordinary Markdown even when an entire article was added at once.
    pub old_yaml: usize,
    /// Length of the YAML prefix on the current side.
    pub new_yaml: usize,
}

fn starts(text: &str) -> Vec<usize> {
    let mut index = vec![0];
    for line in lines(text) {
        index.push(index.last().copied().unwrap_or_default() + line.len());
    }
    index
}

fn front_end(text: &str) -> usize {
    let mut iter = lines(text).into_iter();
    if iter.next().is_some_and(|s| s.trim_end() == "---") {
        for (i, line) in iter.enumerate() {
            if matches!(line.trim_end(), "---" | "...") {
                return i + 2;
            }
        }
    }
    0
}

fn bytes(text: &str, offset: usize, spans: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let mut chars = text
        .char_indices()
        .map(|p| p.0)
        .chain([text.len()])
        .enumerate()
        .peekable();
    let mut at = |index: usize| {
        while chars.peek().is_some_and(|&(pos, _)| pos < index) {
            chars.next();
        }
        offset + chars.peek().map_or(text.len(), |p| p.1)
    };
    spans.into_iter().map(|s| at(s.start)..at(s.end)).collect()
}

fn trim_cjk(old: &str, new: &str, r: &mut Range<usize>, g: &mut Range<usize>) {
    let a = &old[r.clone()];
    let b = &new[g.clone()];
    if !a.chars().any(crate::is_cjk) && !b.chars().any(crate::is_cjk) {
        return;
    }
    let common = |(x, y): &(char, char)| x == y;
    let head: usize = a
        .chars()
        .zip(b.chars())
        .take_while(common)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let tail: usize = a[head..]
        .chars()
        .rev()
        .zip(b[head..].chars().rev())
        .take_while(common)
        .map(|(c, _)| c.len_utf8())
        .sum();
    for span in [r, g] {
        span.start += head;
        span.end -= tail;
    }
}

// Parse destinations once on the diff worker. Comparing whole addresses
// also catches a pure insertion or deletion inside an otherwise identical URL.
fn changed_targets(old: &str, new: &str, offset: usize) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    use plinth_markdown::note_links::{RewriteScope, rewrite_targets};
    if old.is_empty() || new.is_empty() || !(old.contains(['[', '<']) || new.contains(['[', '<'])) {
        return Default::default();
    }
    let left = rewrite_targets(old, RewriteScope::Fragment);
    let right = rewrite_targets(new, RewriteScope::Fragment);
    let mut removed = Vec::new();
    let mut added = Vec::new();
    for i in 0..left.len().max(right.len()) {
        let a = left.get(i).map(|d| d.source.clone());
        let b = right.get(i).map(|d| d.source.clone());
        if a.clone().map(|r| &old[r]) == b.clone().map(|r| &new[r]) {
            continue;
        }
        removed.extend(a);
        added.extend(b.map(|r| r.start + offset..r.end + offset));
    }
    (removed, added)
}

impl ReviewHunk {
    /// Whether either side touches YAML.
    pub fn has_yaml(&self) -> bool {
        self.old_yaml != 0 || self.new_yaml != 0
    }

    /// Project the line hunks, using word diff for replacements only.
    pub fn project(old: &str, new: &str, hunks: &[LineHunk]) -> Vec<Self> {
        let old = old.strip_prefix('\u{feff}').unwrap_or(old);
        let new = new.strip_prefix('\u{feff}').unwrap_or(new);
        let (a, b) = (starts(old), starts(new));
        let (old_end, new_end) = (front_end(old), front_end(new));
        hunks
            .iter()
            .filter_map(|h| {
                let removed = old.get(*a.get(h.old.start)?..*a.get(h.old.end)?)?;
                let source = *b.get(h.new.start)?..*b.get(h.new.end)?;
                let added = new.get(source.clone())?;
                let (red, green) = if removed.is_empty() {
                    (vec![], std::iter::once(source.clone()).collect())
                } else if added.is_empty() {
                    (std::iter::once(0..removed.len()).collect(), vec![])
                } else {
                    let (red, green) = inline_changes(removed, added);
                    let mut red = bytes(removed, 0, red);
                    let mut green = bytes(added, source.start, green);
                    // Word diff can treat a whole Chinese sentence as one word.
                    if red.len() == green.len() {
                        for (r, g) in red.iter_mut().zip(&mut green) {
                            trim_cjk(removed, new, r, g);
                        }
                    }
                    red.retain(|r| !r.is_empty());
                    green.retain(|r| !r.is_empty());
                    (red, green)
                };
                let old_yaml = a[old_end].saturating_sub(a[h.old.start]).min(removed.len());
                let body = &removed[old_yaml..];
                let removed_body =
                    (!body.is_empty()).then(|| std::sync::Arc::new(plinth_markdown::parse(body)));
                let (old_targets, new_targets) = changed_targets(removed, added, source.start);
                Some(Self {
                    lines: h.clone(),
                    old_targets,
                    new_targets,
                    old_yaml,
                    removed_body,
                    new_yaml: b[new_end].saturating_sub(source.start).min(added.len()),
                    source,
                    removed: removed.to_owned(),
                    red,
                    green,
                })
            })
            .collect()
    }

    /// Stable slot id within one review generation, distinct from mark ids.
    pub fn slot(index: usize) -> DecorationId {
        DecorationId(0xB000_0000_0000_0000 + index as u64)
    }

    /// Add the non-editable slot and the word marks on the editable side.
    pub fn decorate(
        &self,
        index: usize,
        anchor: usize,
        after: bool,
        height: f32,
        green: plinth_render::Color,
        out: &mut Vec<Decoration>,
    ) {
        if height > 0.0 {
            out.push(Decoration::block_widget(
                Self::slot(index),
                DecorationLayer::Review,
                ByteOffset(anchor),
                "review",
                height,
                after,
            ));
        }
        for span in &self.green {
            // The YAML preview paints its own marks, including in property mode.
            let start = span.start.max(self.source.start + self.new_yaml);
            if start >= span.end {
                continue;
            }
            out.push(Decoration::mark(
                DecorationId(0xB100_0000_0000_0000 + out.len() as u64),
                DecorationLayer::Review,
                ByteOffset::range(start..span.end),
                MarkStyle::Background(green),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_core::diff::line_hunks;

    #[test]
    fn narrows_unsegmented_chinese_without_splitting_utf8() {
        let a = "午后去图书馆。";
        let b = "午后去美术馆。";
        let h = &ReviewHunk::project(a, b, &line_hunks(a, b))[0];
        assert_eq!(&a[h.red[0].clone()], "图书");
        assert_eq!(&b[h.green[0].clone()], "美术");
    }

    #[test]
    fn projects_bom_unicode_yaml_and_eof_deletion_in_bytes() {
        let a = "\u{feff}---\r\n日期: 2026-12-17\r\n---\r\n\r\n**旧** 🍏\r\n\r\n尾段\r\n";
        let b = "\u{feff}---\r\n日期: 2026-12-18\r\n---\r\n\r\n**新** 🍏\r\n\r\n";
        let hunks = ReviewHunk::project(a, b, &line_hunks(a, b));
        let text = &b[3..];
        assert_eq!(hunks.len(), 3);
        assert!(hunks[0].has_yaml());
        assert_eq!(&text[hunks[0].green[0].clone()], "18");
        assert_eq!(&hunks[0].removed[hunks[0].red[0].clone()], "17");
        assert!(!hunks[1].has_yaml());
        assert_eq!(&text[hunks[1].green[0].clone()], "新");
        assert_eq!(hunks[2].source, text.len()..text.len());
    }
}
