//! Markdown 英文拼写检查词提取、跨平台离线词典校验与编辑距离纠错建议。
//!
//! 严格跳过中日韩文字、代码块、行内代码、URL/Wiki 链接、LaTeX 公式、HTML 标签、
//! `#标签`、文件名/路径与驼峰/全大写技术标识符。

use std::collections::HashSet;
use std::ops::Range;
use std::sync::OnceLock;

mod lexicon;

use lexicon::{BUILTIN_TECH_WORDS, BUILTIN_WORDS};

use crate::cjk::{in_protected_ranges, protected_ranges};

/// 从 Markdown 源码中提取需要参与英文拼写检查的正文单词 `(字节范围, 原词切片)`。
pub fn extract_prose_words(source: &str) -> Vec<(Range<usize>, &str)> {
    let protected = protected_ranges(source);
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < len {
        if bytes[i].is_ascii_alphabetic() {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'\'') {
                i += 1;
            }
            let mut w_start = start;
            let mut w_end = i;
            while w_start < w_end && bytes[w_start] == b'\'' {
                w_start += 1;
            }
            while w_end > w_start && bytes[w_end - 1] == b'\'' {
                w_end -= 1;
            }

            if w_end - w_start >= 2 && !in_protected_ranges(&protected, w_start) {
                let prev = w_start
                    .checked_sub(1)
                    .and_then(|idx| bytes.get(idx))
                    .copied();
                let next = bytes.get(w_end).copied();
                let tech_attached = prev
                    .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'_' | b'/' | b'.' | b'#'))
                    || next.is_some_and(|b| b.is_ascii_digit() || matches!(b, b'_' | b'/' | b'.'));
                if !tech_attached {
                    let word = &source[w_start..w_end];
                    if !is_technical_casing(word) {
                        out.push((w_start..w_end, word));
                    }
                }
            }
        } else {
            i += 1;
        }
    }

    out
}

fn is_technical_casing(word: &str) -> bool {
    let letters: Vec<u8> = word.bytes().filter(u8::is_ascii_alphabetic).collect();
    if letters.len() >= 2 && letters.iter().all(|b| b.is_ascii_uppercase()) {
        return true;
    }
    // 跳过 camelCase / PascalCase 标识符（在首个小写字母之后又出现大写字母）。
    let mut saw_lower = false;
    for b in letters {
        if b.is_ascii_lowercase() {
            saw_lower = true;
        } else if saw_lower && b.is_ascii_uppercase() {
            return true;
        }
    }
    false
}

static BUILTIN_LEXICON: OnceLock<HashSet<&'static str>> = OnceLock::new();
static SYSTEM_LEXICON: OnceLock<HashSet<String>> = OnceLock::new();

fn builtin_lexicon() -> &'static HashSet<&'static str> {
    BUILTIN_LEXICON.get_or_init(|| BUILTIN_WORDS.iter().copied().collect())
}

fn system_lexicon() -> &'static HashSet<String> {
    SYSTEM_LEXICON.get_or_init(|| {
        #[cfg(all(unix, not(target_arch = "wasm32")))]
        {
            for path in ["/usr/share/dict/words", "/usr/share/dict/american-english"] {
                if let Ok(content) = std::fs::read_to_string(path) {
                    let mut set = HashSet::with_capacity(65_536);
                    for line in content.lines() {
                        let w = line.trim();
                        if w.len() >= 2 && w.bytes().all(|b| b.is_ascii_alphabetic()) {
                            set.insert(w.to_ascii_lowercase());
                        }
                    }
                    if !set.is_empty() {
                        return set;
                    }
                }
            }
        }
        HashSet::new()
    })
}

/// 判断是否命中内置技术/常见词表或用户自定义词典（用于系统检查器前置白名单与跨平台回退）。
pub fn is_whitelisted_word(word: &str, custom_dict: &[String]) -> bool {
    if custom_dict.iter().any(|w| w.eq_ignore_ascii_case(word)) {
        return true;
    }
    let lower = word.to_ascii_lowercase();
    BUILTIN_TECH_WORDS.contains(&lower.as_str())
}

fn lexicon_contains(lower: &str) -> bool {
    builtin_lexicon().contains(lower) || system_lexicon().contains(lower)
}

/// 跨平台离线英语词典校验（含常见缩写与词形变化还原）。
pub fn is_known_english_word(word: &str, custom_dict: &[String]) -> bool {
    if is_whitelisted_word(word, custom_dict) {
        return true;
    }
    let lower = word.to_ascii_lowercase();
    if lexicon_contains(&lower) {
        return true;
    }
    for suffix in [
        "'s", "’s", "n't", "n’t", "'t", "’t", "'re", "’re", "'ve", "’ve", "'ll", "’ll", "'d", "’d",
        "'m", "’m",
    ] {
        if let Some(stem) = lower.strip_suffix(suffix)
            && lexicon_contains(stem)
        {
            return true;
        }
    }
    if lower.contains('\'') {
        return false;
    }
    if let Some(stem) = lower.strip_suffix("ies")
        && stem.len() >= 2
        && lexicon_contains(&format!("{stem}y"))
    {
        return true;
    }
    if let Some(stem) = lower.strip_suffix("ied")
        && stem.len() >= 2
        && lexicon_contains(&format!("{stem}y"))
    {
        return true;
    }
    for suffix in ["es", "s", "ed", "d", "er", "est", "ly", "ness", "ment"] {
        if let Some(stem) = lower.strip_suffix(suffix)
            && stem.len() >= 2
            && (lexicon_contains(stem) || lexicon_contains(&format!("{stem}e")))
        {
            return true;
        }
    }
    if let Some(stem) = lower.strip_suffix("ing")
        && stem.len() >= 2
    {
        if lexicon_contains(stem) || lexicon_contains(&format!("{stem}e")) {
            return true;
        }
        let b = stem.as_bytes();
        if b.len() >= 3
            && b[b.len() - 1] == b[b.len() - 2]
            && let Some(single) = stem.get(..b.len() - 1)
            && lexicon_contains(single)
        {
            return true;
        }
    }
    false
}

/// 为疑似拼写错误的单词生成至多 `limit` 条纠错建议（编辑距离 <= 2）。
pub fn suggest_words(word: &str, custom_dict: &[String], limit: usize) -> Vec<String> {
    suggest_from_sources(word, custom_dict, true, limit)
}

/// 仅在指定的自定义词表 `list` 中查找至多 `limit` 条相近拼写建议（不扫描系统词典）。
pub fn suggest_from_list(word: &str, list: &[String], limit: usize) -> Vec<String> {
    suggest_from_sources(word, list, false, limit)
}

fn suggest_from_sources(
    word: &str,
    custom_dict: &[String],
    include_system: bool,
    limit: usize,
) -> Vec<String> {
    if limit == 0 || word.len() < 2 {
        return Vec::new();
    }
    let query = word.to_ascii_lowercase();
    let q_bytes = query.as_bytes();
    let max_dist = if q_bytes.len() <= 4 { 1 } else { 2 };

    let custom_lower: Vec<String> = custom_dict.iter().map(|w| w.to_ascii_lowercase()).collect();
    let mut ranked: Vec<(usize, u8, usize, &str)> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut scratch: Vec<usize> = Vec::new();

    for w in &custom_lower {
        consider_candidate(
            w.as_str(),
            0,
            q_bytes,
            max_dist,
            &mut scratch,
            &mut seen,
            &mut ranked,
        );
    }
    if include_system {
        for &w in BUILTIN_WORDS {
            consider_candidate(
                w,
                0,
                q_bytes,
                max_dist,
                &mut scratch,
                &mut seen,
                &mut ranked,
            );
        }
        if ranked.len() < limit {
            for w in system_lexicon() {
                consider_candidate(
                    w.as_str(),
                    1,
                    q_bytes,
                    max_dist,
                    &mut scratch,
                    &mut seen,
                    &mut ranked,
                );
            }
        }
    }

    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(b.3))
    });
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, _, _, cand)| match_casing(word, cand))
        .collect()
}

fn consider_candidate<'a>(
    cand: &'a str,
    tier: u8,
    q_bytes: &[u8],
    max_dist: usize,
    scratch: &mut Vec<usize>,
    seen: &mut HashSet<&'a str>,
    ranked: &mut Vec<(usize, u8, usize, &'a str)>,
) {
    let diff = cand.len().abs_diff(q_bytes.len());
    if diff > max_dist {
        return;
    }
    let d = damerau_levenshtein(q_bytes, cand.as_bytes(), max_dist, scratch);
    if d > 0 && d <= max_dist && seen.insert(cand) {
        ranked.push((d, tier, diff, cand));
    }
}

fn match_casing(template: &str, word: &str) -> String {
    if template.bytes().all(|b| !b.is_ascii_lowercase()) {
        word.to_ascii_uppercase()
    } else if template
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_uppercase())
    {
        let mut out = String::with_capacity(word.len());
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
        out
    } else {
        word.to_owned()
    }
}

fn damerau_levenshtein(a: &[u8], b: &[u8], limit: usize, scratch: &mut Vec<usize>) -> usize {
    let m = a.len();
    let n = b.len();
    if m.abs_diff(n) > limit {
        return limit + 1;
    }
    let stride = n + 1;
    scratch.resize(stride * 3, 0);
    let (mut prev2, rest) = scratch.split_at_mut(stride);
    let (mut prev1, mut cur) = rest.split_at_mut(stride);
    for (j, cell) in prev1.iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=m {
        cur[0] = i;
        let mut row_min = limit + 1;
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut val = (prev1[j] + 1).min(cur[j - 1] + 1).min(prev1[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                val = val.min(prev2[j - 2] + 1);
            }
            cur[j] = val;
            row_min = row_min.min(val);
        }
        if row_min > limit {
            return limit + 1;
        }
        let old_prev2 = prev2;
        prev2 = prev1;
        prev1 = cur;
        cur = old_prev2;
    }
    prev1[n]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_prose_words_skips_code_links_math_tags_and_camelcase() {
        let src = "Hello world 使用 Plinth，`my_var`、`foo.rs`、#tagName、$alpha+beta$、[链接](https://example.com/teh) 以及 camelCase。";
        let words: Vec<&str> = extract_prose_words(src)
            .into_iter()
            .map(|(_, w)| w)
            .collect();
        assert_eq!(words, vec!["Hello", "world", "Plinth"]);
    }

    #[test]
    fn known_english_word_and_suggestions_handle_inflections_and_typos() {
        assert!(is_known_english_word("running", &[]));
        assert!(is_known_english_word("studies", &[]));
        assert!(is_known_english_word("don't", &[]));
        assert!(!is_known_english_word("teh", &[]));
        assert!(!is_known_english_word("recieve", &[]));
        assert!(is_known_english_word("fooqux", &["FooQux".to_owned()]));

        assert_eq!(
            suggest_words("teh", &[], 5).first().map(String::as_str),
            Some("the")
        );
        assert_eq!(
            suggest_words("Recieve", &[], 5).first().map(String::as_str),
            Some("Receive")
        );
    }
}

#[test]
fn common_words_do_not_depend_on_unix_system_dictionary() {
    for word in ["of", "chance", "the", "or", "by", "if", "to", "be", "in"] {
        assert!(builtin_lexicon().contains(word), "{word}");
    }
}
