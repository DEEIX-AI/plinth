//! 单词匹配。字面和拼音优先，英文缩写与一次编辑只用于补充结果。

use super::{MatchKind, MatchRank, Scratch};
use ib_matcher::matcher::{IbMatcher, PinyinMatchConfig};
use ib_matcher::pinyin::{PinyinData, PinyinNotation};
use nucleo_matcher::{Matcher, Utf32Str};
use std::sync::LazyLock;

const SPELLINGS: PinyinNotation = PinyinNotation::Ascii.union(PinyinNotation::AsciiFirstLetter);
pub(super) static PINYIN: LazyLock<PinyinData> = LazyLock::new(|| PinyinData::new(SPELLINGS));

pub(super) fn han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

/// 仅允许一次编辑。跳过公共前缀后直接核对剩余部分，无需构建距离矩阵。
fn one_edit<T: Eq>(a: &[T], b: &[T]) -> bool {
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let n = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[n..], &b[n..]);
    match a.len().cmp(&b.len()) {
        std::cmp::Ordering::Less => a == &b[1..],
        std::cmp::Ordering::Greater => &a[1..] == b,
        std::cmp::Ordering::Equal => {
            a.is_empty()
                || a[1..] == b[1..]
                || (a.len() >= 2 && a[0] == b[1] && a[1] == b[0] && a[2..] == b[2..])
        }
    }
}

fn same_pinyin(a: char, b: char) -> bool {
    PINYIN
        .get_pinyins_and_try_for_each(a, |x| {
            PINYIN.get_pinyins_and_try_for_each(b, |y| {
                (x.notation(PinyinNotation::Ascii) == y.notation(PinyinNotation::Ascii))
                    .then_some(())
            })
        })
        .is_some()
}

pub(super) struct Term {
    pub(super) text: String,
    chars: Vec<char>,
    pinyin: Option<IbMatcher<'static>>,
    latin: bool,
    chinese: bool,
}

impl Term {
    pub(super) fn new(text: &str) -> Self {
        let chars: Vec<_> = text.chars().collect();
        let latin = text.bytes().all(|b| b.is_ascii_alphabetic());
        let chinese = chars.iter().copied().all(han);
        let pinyin =
            (chars.len() >= 2 && text.bytes().any(|b| b.is_ascii_alphabetic())).then(|| {
                IbMatcher::builder(text)
                    .is_pattern_partial(chars.len() >= 3)
                    .pinyin(PinyinMatchConfig::builder(SPELLINGS).data(&PINYIN).build())
                    .build()
            });
        Self {
            text: text.to_owned(),
            chars,
            pinyin,
            latin,
            chinese,
        }
    }

    pub(super) fn allows_typo(&self) -> bool {
        (self.latin && self.chars.len() >= 5) || (self.chinese && self.chars.len() >= 4)
    }

    // 分词和带分隔符的查询允许每个词独立纠错，不能按单个词的必要条件裁剪。
    pub(super) fn required_letters(&self) -> &[char] {
        if self.latin || self.chinese {
            &self.chars
        } else {
            &[]
        }
    }

    fn contiguous(&self, lower: &str) -> Option<(MatchKind, std::ops::Range<usize>)> {
        let len = self.text.len();
        if lower.starts_with(&self.text) {
            let kind = if len == lower.len() {
                MatchKind::Exact
            } else {
                MatchKind::Prefix
            };
            return Some((kind, 0..len));
        }
        let mut hits = lower.match_indices(self.text.as_str());
        if let Some((first, _)) = hits.next() {
            // The winning range also drives the highlight in "Lexicon icons".
            if self.latin && len >= 3 {
                for at in std::iter::once(first).chain(hits.map(|(at, _)| at)) {
                    if super::QuickQuery::starts_latin_word(&lower[..at]) {
                        return Some((MatchKind::WordPrefix, at..at + len));
                    }
                }
            }
            return Some((MatchKind::Contains, first..first + len));
        }
        if lower.is_ascii() {
            return None;
        }
        let found = self.pinyin.as_ref()?.find(lower)?;
        Some((MatchKind::Pinyin, found.range()))
    }

    pub(super) fn score(&self, original: &str, scratch: &mut Scratch) -> Option<MatchRank> {
        let Scratch { lower, marks, .. } = scratch;
        if let Some((kind, bytes)) = self.contiguous(lower) {
            let at = lower[..bytes.start].chars().count();
            let len = lower[bytes].chars().count();
            marks.extend(at..at + len);
            return Some(MatchRank {
                kind,
                cost: (at * 4 + lower.chars().count() - len) as u32,
            });
        }

        if self.latin {
            return self
                .hyphenated(lower, marks)
                .or_else(|| self.acronym(original, scratch))
                .or_else(|| self.english_typo(scratch));
        }
        if self.allows_typo() && !scratch.lower.is_ascii() {
            return self.chinese_typo(scratch);
        }
        None
    }

    // Require two whole words around a single hyphen. Positions refer to the
    // original label, so the hyphen is skipped without building an alternate key.
    fn hyphenated(&self, lower: &str, marks: &mut Vec<usize>) -> Option<MatchRank> {
        if self.text.len() < 4 || lower.len() <= self.text.len() {
            return None;
        }
        let boundary = |c: char| !c.is_ascii_alphabetic();
        for dash in memchr::memchr_iter(b'-', lower.as_bytes()) {
            let left = lower[..dash].rsplit(boundary).next()?;
            let right = lower[dash + 1..].split(boundary).next()?;
            if !left.is_empty() && !right.is_empty() && self.text.strip_prefix(left) == Some(right)
            {
                let at = lower[..dash - left.len()].chars().count();
                let split = at + left.len();
                marks.extend(at..split);
                marks.extend(split + 1..split + 1 + right.len());
                return Some(MatchRank {
                    kind: MatchKind::Words,
                    cost: (at * 4 + lower.chars().count() - self.text.len()) as u32,
                });
            }
        }
        None
    }

    // 短缩写仅允许词首。长缩写也限制跨度，避免靠散落在整行中的字母命中。
    fn acronym(&self, original: &str, scratch: &mut Scratch) -> Option<MatchRank> {
        let n = self.chars.len();
        if n < 2 || n > original.len() || !original.is_ascii() {
            return None;
        }
        let Scratch {
            matcher,
            indices,
            marks,
            ..
        } = scratch;
        indices.clear();
        let score = matcher.get_or_insert_with(Matcher::default).fuzzy_indices(
            Utf32Str::Ascii(original.as_bytes()),
            Utf32Str::Ascii(self.text.as_bytes()),
            indices,
        )?;
        let bytes = original.as_bytes();
        let acronym = indices.iter().all(|&i| {
            let i = i as usize;
            i == 0
                || !bytes[i - 1].is_ascii_alphanumeric()
                || (bytes[i].is_ascii_uppercase() && bytes[i - 1].is_ascii_lowercase())
        });
        let gaps = (indices[n - 1] - indices[0]) as usize + 1 - n;
        if acronym || (n >= 3 && gaps <= n / 2 && n * 2 >= original.len()) {
            marks.extend(indices.iter().map(|&i| i as usize));
            return Some(MatchRank {
                kind: MatchKind::Fuzzy,
                cost: u32::from(u16::MAX - score),
            });
        }

        None
    }

    // 按完整英文词纠错，避免在不相关的长单词中凑出相似片段。
    fn english_typo(&self, scratch: &mut Scratch) -> Option<MatchRank> {
        if !self.allows_typo() {
            return None;
        }
        let Scratch { lower, marks, .. } = scratch;
        let mut start = 0;
        for word in lower.split(|c: char| !c.is_ascii_alphabetic()) {
            if one_edit(self.text.as_bytes(), word.as_bytes()) {
                let at = lower[..start].chars().count();
                marks.extend(at..at + word.len());
                return Some(MatchRank {
                    kind: MatchKind::Typo,
                    cost: (at * 4 + lower.chars().count() - word.len()) as u32,
                });
            }
            start += word.len();
            if let Some(c) = lower[start..].chars().next() {
                start += c.len_utf8();
            }
        }

        None
    }

    fn chinese_typo(&self, scratch: &mut Scratch) -> Option<MatchRank> {
        let n = self.chars.len();
        let Scratch {
            lower,
            letters,
            marks,
            ..
        } = scratch;
        letters.clear();
        letters.extend(lower.chars());
        // 允许命中带日期、项目前缀的中文标题。增删只在完整词段中放宽，
        // 否则每个包含前三字的标题都可能误中四字查询。
        let mut best = None;
        for (start, window) in letters.windows(n).enumerate() {
            if window.iter().copied().all(han) && one_edit(&self.chars, window) {
                let homophone = self
                    .chars
                    .iter()
                    .zip(window)
                    .all(|(&a, &b)| a == b || same_pinyin(a, b));
                let candidate = (!homophone, start, n);
                best = Some(best.map_or(candidate, |prev| candidate.min(prev)));
                if homophone {
                    break;
                }
            }
        }
        if best.is_none() {
            let mut start = 0;
            for run in letters.split(|&c| !han(c)) {
                if one_edit(&self.chars, run) {
                    best = Some((true, start, run.len()));
                    break;
                }
                start += run.len() + 1;
            }
        }
        if let Some((ordinary, start, len)) = best {
            marks.extend(start..start + len);
            return Some(MatchRank {
                kind: MatchKind::Typo,
                cost: (start * 4 + letters.len() - len) as u32 + if ordinary { 1024 } else { 0 },
            });
        }
        None
    }
}
