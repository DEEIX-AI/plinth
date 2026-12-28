//! Original compact dictionary for browser builds only.
use super::{is_whitelisted_word, lexicon::BUILTIN_WORDS};
use std::{collections::HashSet, sync::OnceLock};
static BUILTIN_LEXICON: OnceLock<HashSet<&'static str>> = OnceLock::new();
fn builtin_lexicon() -> &'static HashSet<&'static str> {
    BUILTIN_LEXICON.get_or_init(|| BUILTIN_WORDS.iter().copied().collect())
}

fn lexicon_contains(lower: &str) -> bool {
    builtin_lexicon().contains(lower)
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
