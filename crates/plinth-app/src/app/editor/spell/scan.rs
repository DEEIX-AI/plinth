//! Background analysis and conservative single-line invalidation.
use super::english::Dictionary;
use super::{SourceSpellIssue as Issue, english::Cache};
use plinth_richtext::spell;
use ropey::Rope;
use std::sync::atomic::{AtomicBool, Ordering};

const LIMIT: usize = 8192;
type Change = (usize, usize, usize);

#[derive(Default)]
pub(super) struct Scan {
    pub rope: Rope,
    pub issues: Vec<Issue>,
    // Starts reported by the Markdown scanner, excluding protected blocks.
    lines: Vec<usize>,
    pub truncated: bool,
}

impl Scan {
    fn push(&mut self, start: usize, word: &str) {
        if self.issues.len() == LIMIT {
            self.truncated = true;
            return;
        }
        let end = start + word.len();
        self.issues.push(Issue {
            start_byte: start,
            end_byte: end,
            start_char: self.rope.byte_to_char(start),
            end_char: self.rope.byte_to_char(end),
            word: word.to_owned(),
        });
    }

    // Only a prose line beginning with an ordinary letter can take this path.
    // No change can reach a newline or affect block boundaries downstream.
    fn edited_line(&self, rope: &Rope, changes: &[Change]) -> Option<(usize, usize, usize)> {
        if self.truncated || self.rope.len_lines() != rope.len_lines() {
            return None;
        }
        let first = changes.first()?.0;
        let n = self.rope.try_byte_to_line(first).ok()?;
        let start = self.rope.line_to_byte(n);
        let index = self.lines.binary_search(&start).ok()?;
        let old = self.rope.line(n);
        let new = rope.line(n);
        if ![old, new].iter().all(|line| {
            line.get_char(0)
                .is_some_and(|c| c.is_ascii_alphabetic() || plinth_richtext::cjk::is_cjk(c))
        }) {
            return None;
        }
        let mut end = start + old.len_bytes();
        while end > start && matches!(self.rope.byte(end - 1), b'\n' | b'\r') {
            end -= 1;
        }
        for &(at, removed, inserted) in changes {
            if at < start || at.checked_add(removed)? > end {
                return None;
            }
            end = end.checked_sub(removed)?.checked_add(inserted)?;
        }
        if new.to_string().trim_end_matches(['\n', '\r']).len() != end - start {
            return None;
        }
        Some((n, start, index))
    }

    pub fn run(
        previous: Option<(Self, Vec<Change>)>,
        rope: Rope,
        cancel: &AtomicBool,
        cache: &mut Cache,
        d: &Dictionary,
    ) -> Option<Self> {
        let cancelled = || cancel.load(Ordering::Relaxed);
        if cancelled() {
            return None;
        }
        if let Some((mut old, steps)) = previous
            && let Some((n, start, index)) = old.edited_line(&rope, &steps)
        {
            let end = start + old.rope.line(n).len_bytes();
            let delta = rope.len_bytes() as isize - old.rope.len_bytes() as isize;
            let chars = rope.len_chars() as isize - old.rope.len_chars() as isize;
            let mut tail = old
                .issues
                .split_off(old.issues.partition_point(|i| i.start_byte < end));
            old.issues
                .truncate(old.issues.partition_point(|i| i.start_byte < start));
            let line = rope.line(n).to_string();
            old.rope = rope;
            for (range, w) in spell::extract_prose_words(&line) {
                if !cache.accepts(d, w) {
                    old.push(start + range.start, w);
                }
            }
            for i in &mut tail {
                i.start_byte = i.start_byte.saturating_add_signed(delta);
                i.end_byte = i.end_byte.saturating_add_signed(delta);
                i.start_char = i.start_char.saturating_add_signed(chars);
                i.end_char = i.end_char.saturating_add_signed(chars);
            }
            old.issues.extend(tail);
            old.truncated |= old.issues.len() > LIMIT;
            old.issues.truncate(LIMIT);
            for offset in &mut old.lines[index + 1..] {
                *offset = offset.saturating_add_signed(delta);
            }
            return (!cancelled()).then_some(old);
        }
        let text = rope.to_string();
        let mut result = Scan {
            rope,
            ..Default::default()
        };
        let complete = spell::visit_prose(&text, cancelled, |start, words| {
            result.lines.push(start);
            for (r, w) in words {
                if cancelled() || result.truncated {
                    break;
                }
                if !cache.accepts(d, w) {
                    result.push(r.start, w);
                }
            }
        });
        (complete && !cancelled()).then_some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_matches_full_scan_after_edits_and_structure_changes() {
        let mut cache = Cache::default();
        let d = cache.prepare(1, vec![]).unwrap();
        let cancel = AtomicBool::new(false);
        let mut text = "Hello speling.\r\n中文🙂 writed.\r\n".to_owned();
        let mut prior = Scan::run(None, Rope::from_str(&text), &cancel, &mut cache, d).unwrap();
        for (i, (from, to)) in [
            ("speling", "🙂 spelling"),
            ("Hello", "Hello speling"),
            ("Hello", "~~~\nHello"),
            ("~~~\n", ""),
            ("Hello", "---\nHello"),
            ("speling", "speling\n---"),
            ("---\nHello", "Hello"),
            ("Hello", "Hello\n\n> maked"),
            ("Hello\n\n> maked", "Hello"),
        ]
        .into_iter()
        .enumerate()
        {
            let start = text.find(from).unwrap();
            text.replace_range(start..start + from.len(), to);
            let steps = vec![(start, from.len(), to.len())];
            let rope = Rope::from_str(&text);
            assert_eq!(prior.edited_line(&rope, &steps).is_some(), i < 2);
            prior = Scan::run(Some((prior, steps)), rope.clone(), &cancel, &mut cache, d).unwrap();
            let full = Scan::run(None, rope, &cancel, &mut cache, d).unwrap();
            assert_eq!(prior.issues, full.issues);
            assert_eq!(prior.lines, full.lines);
        }
        let rope = Rope::from_str(&"speling.\n".repeat(LIMIT + 1));
        let many = Scan::run(None, rope.clone(), &cancel, &mut cache, d).unwrap();
        assert!(many.truncated);
        assert_eq!(many.issues.len(), LIMIT);
        cancel.store(true, Ordering::Relaxed);
        assert!(Scan::run(None, rope, &cancel, &mut cache, d).is_none());
    }

    #[test]
    #[ignore = "development timing sample, run in a fresh process"]
    fn spell_scan_timing() {
        use std::time::Instant;
        let mut cache = Cache::default();
        let cancel = AtomicBool::new(false);
        let line = "There is a chance of rain tomorrow morning. Please check.\n";
        let rope = Rope::from_str(&(line.repeat(1000) + "speling."));
        let start = Instant::now();
        let d = cache.prepare(1, vec![]).unwrap();
        let init = start.elapsed();
        let start = Instant::now();
        let first = Scan::run(None, rope.clone(), &cancel, &mut cache, d).unwrap();
        let scan = start.elapsed();
        assert_eq!(first.issues.len(), 1);
        let mut edit = rope;
        edit.insert(1, "x");
        let start = Instant::now();
        let next = Scan::run(Some((first, vec![(1, 0, 1)])), edit, &cancel, &mut cache, d).unwrap();
        let changed = start.elapsed();
        assert_eq!(next.issues.len(), 2);
        let large = Rope::from_str(&line.repeat(5 * 1024 * 1024 / line.len()));
        let start = Instant::now();
        let full = Scan::run(None, large, &cancel, &mut cache, d).unwrap();
        assert!(full.issues.is_empty());
        eprintln!(
            "spell_us,{},{},{},{}",
            init.as_micros(),
            scan.as_micros(),
            changed.as_micros(),
            start.elapsed().as_micros()
        );
    }
}
