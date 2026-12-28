//! Markdown prose ranges for desktop spelling. All offsets refer to original UTF-8.
use crate::{cjk, context};
use std::ops::Range;
mod lexicon;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::{is_known_english_word, suggest_words};

const MAX_WORD_BYTES: usize = 64;

/// User and product words excluded from spelling and automatic correction.
pub fn is_whitelisted_word(word: &str, custom: &[String]) -> bool {
    custom.iter().any(|w| w.eq_ignore_ascii_case(word))
        || lexicon::BUILTIN_TECH_WORDS.contains(&word.to_ascii_lowercase().as_str())
}

/// Visit one line at a time so callers can cancel between blocks. A line with
/// no words is still reported when it is outside a protected block.
pub fn visit_prose<'a>(
    source: &'a str,
    mut cancelled: impl FnMut() -> bool,
    mut visit: impl FnMut(usize, &[(Range<usize>, &'a str)]),
) -> bool {
    let mut start = context::frontmatter_end_byte(source).unwrap_or_default();
    let mut scanner = context::BlockScanner::default();
    let mut words = Vec::new();
    let mut protected = Vec::new();
    for raw in source[start..].split_inclusive('\n') {
        if cancelled() {
            return false;
        }
        let line = raw.trim_end_matches(['\r', '\n']);
        if scanner.scan(line).is_none() && cjk::scan_reference_def(source, start, line).is_none() {
            words.clear();
            protected.clear();
            cjk::scan_inline_protected(line, 0, line.len(), &mut protected);
            // Reference identifiers in [visible][id] are not visible text.
            for (at, _) in line.match_indices("][") {
                if let Some(end) = line[at + 2..].find(']') {
                    protected.push(at + 1..at + 3 + end);
                }
            }
            if line.contains("][") {
                protected = cjk::merge_ranges(std::mem::take(&mut protected));
            }
            tokenize(line, start, &protected, &mut words);
            visit(start, &words);
        }
        start += raw.len();
    }
    true
}

/// Collect eligible English words with original UTF-8 byte ranges.
pub fn extract_prose_words(source: &str) -> Vec<(Range<usize>, &str)> {
    let mut out = Vec::new();
    visit_prose(source, || false, |_, words| out.extend_from_slice(words));
    out
}

fn attached(c: char) -> bool {
    matches!(c, '_' | '/' | '\\' | '@' | '\u{300}'..='\u{36f}')
        || c.is_alphanumeric() && !cjk::is_cjk(c)
}

fn tokenize<'a>(
    line: &'a str,
    base: usize,
    protected: &[Range<usize>],
    out: &mut Vec<(Range<usize>, &'a str)>,
) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() {
            if bytes[i].is_ascii_alphabetic() {
                i += 1;
                continue;
            }
            let quote = if bytes[i] == b'\'' {
                1
            } else if line[i..].starts_with('’') {
                3
            } else {
                break;
            };
            if !bytes.get(i + quote).is_some_and(u8::is_ascii_alphabetic) {
                break;
            }
            i += quote;
        }
        if !(2..=MAX_WORD_BYTES).contains(&(i - start))
            || cjk::in_protected_ranges(protected, start)
        {
            continue;
        }
        let before = &line[..start];
        let after = &line[i..];
        if before.ends_with(['#', '.'])
            || before.chars().next_back().is_some_and(attached)
            || after.chars().next().is_some_and(attached)
            || after
                .strip_prefix('.')
                .and_then(|s| s.chars().next())
                .is_some_and(attached)
        {
            continue;
        }
        let word = &line[start..i];
        if !is_technical_casing(word) {
            out.push((base + start..base + i, word))
        }
    }
}
fn is_technical_casing(word: &str) -> bool {
    let mut lower = false;
    for b in word.bytes() {
        if b.is_ascii_uppercase() && lower {
            return true;
        }
        lower |= b.is_ascii_lowercase();
    }
    !lower
}

#[test]
fn spelling_552_preserves_original_ranges() {
    let src = "中文🙂speling. I’m sure we won’t go. We've checked. image.png getUserName user_config.json café naïve";
    let words = extract_prose_words(src);
    for (range, word) in &words {
        assert_eq!(&src[range.clone()], *word);
    }
    assert_eq!(
        words.into_iter().map(|(_, word)| word).collect::<Vec<_>>(),
        [
            "speling", "I’m", "sure", "we", "won’t", "go", "We've", "checked"
        ]
    );
}

#[test]
fn markdown_protects_targets_but_checks_visible_text() {
    let source = "---\nkey: speling\n---\n# speling [speling](speling) [[speling]] <speling> #speling $speling$ \x60speling\x60 https://speling.com\n~~~\nspeling\n~~~\n[speling]: speling\n中文speling中文";
    let words = extract_prose_words(source);
    assert_eq!(words.len(), 3);
    for (r, w) in words {
        assert_eq!(w, "speling");
        assert_eq!(&source[r], w);
    }
    assert!(extract_prose_words(&"x".repeat(100000)).is_empty());
}
