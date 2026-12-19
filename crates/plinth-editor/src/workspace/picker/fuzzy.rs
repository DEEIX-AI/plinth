//! 快速搜索共用的匹配器。先按命中类型分层，再在同一层比较位置、紧凑度。
//! 路径、标题分开匹配，不能从目录和文件名各取一个字拼成查询。

use super::*;
use ib_matcher::matcher::{IbMatcher, PinyinMatchConfig};
use ib_matcher::pinyin::{PinyinData, PinyinNotation};
use nucleo_matcher::{Matcher, Utf32Str};
use std::sync::LazyLock;

const SPELLINGS: PinyinNotation = PinyinNotation::Ascii.union(PinyinNotation::AsciiFirstLetter);
static PINYIN: LazyLock<PinyinData> = LazyLock::new(|| PinyinData::new(SPELLINGS));

/// 命中类型。越靠前越相关，不能靠短路径或访问历史跨层加分。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum MatchKind {
    /// 整个标题相同。
    Exact,
    /// 标题以查询开头。
    Prefix,
    /// 连续子串。
    Contains,
    /// 简拼、全拼或混拼。
    Pinyin,
    /// 多个词分别命中。
    Words,
    /// 单词首字母或紧凑的英文缩写。
    Fuzzy,
    /// 一次增删、替换或相邻换位。
    Typo,
    /// 仅路径或目录命中。
    Path,
    /// 不带点的扩展名只用作兜底。
    Extension,
}

/// 快速搜索的排序键，小的排在前面。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct MatchRank {
    /// 命中类型。
    pub kind: MatchKind,
    /// 同类结果的位置、长度和间隔代价。
    pub cost: u32,
}

fn fold(c: char) -> char {
    // 保持一对一，保证高亮的字符下标始终指向原文。
    if c.is_ascii() {
        c.to_ascii_lowercase()
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

fn han(c: char) -> bool {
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

struct Term {
    text: String,
    chars: Vec<char>,
    pinyin: Option<IbMatcher<'static>>,
    latin: bool,
    chinese: bool,
}

impl Term {
    fn new(text: &str) -> Self {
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

    fn score(&self, original: &str, scratch: &mut Scratch) -> Option<MatchRank> {
        use MatchKind::*;
        let Scratch {
            lower,
            matcher,
            indices,
            marks,
            letters,
        } = scratch;
        let range = if let Some(at) = lower.find(&self.text) {
            let kind = if lower == &self.text {
                Exact
            } else if at == 0 {
                Prefix
            } else {
                Contains
            };
            Some((kind, at..at + self.text.len()))
        } else if !lower.is_ascii() {
            self.pinyin
                .as_ref()
                .and_then(|p| p.find(lower.as_str()))
                .map(|m| (Pinyin, m.range()))
        } else {
            None
        };
        if let Some((kind, bytes)) = range {
            let at = lower[..bytes.start].chars().count();
            let len = lower[bytes].chars().count();
            marks.extend(at..at + len);
            return Some(MatchRank {
                kind,
                cost: (at * 4 + lower.chars().count() - len) as u32,
            });
        }
        let n = self.chars.len();
        if self.latin {
            // 短缩写仅允许词首。长缩写也限制跨度，避免靠散落在整行中的字母命中。
            if n >= 2 && n <= original.len() && original.is_ascii() {
                indices.clear();
                if let Some(score) = matcher.get_or_insert_with(Matcher::default).fuzzy_indices(
                    Utf32Str::Ascii(original.as_bytes()),
                    Utf32Str::Ascii(self.text.as_bytes()),
                    indices,
                ) {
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
                            kind: Fuzzy,
                            cost: u32::from(u16::MAX - score),
                        });
                    }
                }
            }
            // 按完整英文词纠错，避免在不相关的长单词中凑出相似片段。
            if n >= 5 {
                let mut start = 0;
                for word in lower.split(|c: char| !c.is_ascii_alphabetic()) {
                    if one_edit(self.text.as_bytes(), word.as_bytes()) {
                        let at = lower[..start].chars().count();
                        marks.extend(at..at + word.len());
                        return Some(MatchRank {
                            kind: Typo,
                            cost: (at * 4 + lower.chars().count() - word.len()) as u32,
                        });
                    }
                    start += word.len();
                    if let Some(c) = lower[start..].chars().next() {
                        start += c.len_utf8();
                    }
                }
            }
        } else if self.chinese && n >= 4 && !lower.is_ascii() {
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
                    kind: Typo,
                    cost: (start * 4 + letters.len() - len) as u32
                        + if ordinary { 1024 } else { 0 },
                });
            }
        }
        None
    }
}

/// 每个打分线程复用临时缓冲和 Nucleo 矩阵。
#[derive(Default)]
struct Scratch {
    lower: String,
    letters: Vec<char>,
    matcher: Option<Matcher>,
    indices: Vec<u32>,
    marks: Vec<usize>,
}

struct Pattern {
    phrase: Term,
    words: Vec<Term>,
}

/// 可复用的快速搜索查询。多词按空白拆分，每个词都必须命中。
pub struct QuickQuery {
    pattern: Arc<Pattern>,
    scratch: Scratch,
}

impl QuickQuery {
    /// 每次输入构建一次，文件索引、设置和命令共用同一规则。
    pub fn new(query: &str) -> Self {
        let text: String = query
            .trim()
            .chars()
            .take(MAX_QUERY_CHARS)
            .map(|c| if c == '\\' { '/' } else { fold(c) })
            .collect();
        let words = if text.contains(char::is_whitespace) {
            text.split_whitespace().map(Term::new).collect()
        } else {
            Vec::new()
        };
        Self {
            pattern: Arc::new(Pattern {
                phrase: Term::new(&text),
                words,
            }),
            scratch: Scratch::default(),
        }
    }

    /// 对不带路径的名称打分，未命中返回空。
    pub fn score(&mut self, text: &str) -> Option<MatchRank> {
        self.pattern.score(text, &mut self.scratch)
    }

    /// 用当前查询匹配文件名及路径。位置相对于整个相对路径。
    pub fn score_file(&mut self, file: IndexedFile<'_>, title_only: bool) -> Option<MatchRank> {
        self.pattern.file(file, title_only, &mut self.scratch)
    }

    /// 上次成功打分命中的原文字符位置。
    pub fn positions(&self) -> &[usize] {
        &self.scratch.marks
    }
}

impl Pattern {
    fn score(&self, text: &str, scratch: &mut Scratch) -> Option<MatchRank> {
        scratch.marks.clear();
        if self.phrase.text.is_empty() {
            return None;
        }
        scratch.lower.clear();
        scratch.lower.extend(text.chars().map(fold));
        if let Some(rank) = self.phrase.score(text, scratch) {
            return Some(rank);
        }
        if self.words.is_empty() {
            return None;
        }
        let mut rank = MatchRank {
            kind: MatchKind::Words,
            cost: 0,
        };
        for word in &self.words {
            let part = word.score(text, scratch)?;
            rank.kind = rank.kind.max(part.kind);
            rank.cost += part.cost;
        }
        scratch.marks.sort_unstable();
        scratch.marks.dedup();
        Some(rank)
    }

    fn file(
        &self,
        file: IndexedFile<'_>,
        title_only: bool,
        scratch: &mut Scratch,
    ) -> Option<MatchRank> {
        let title = file
            .name
            .rsplit_once('.')
            .filter(|(stem, _)| !stem.is_empty() && !self.phrase.text.contains('.'))
            .map_or(file.name, |(stem, _)| stem);
        if let Some(rank) = self.score(title, scratch) {
            let offset = file.path[..file.path.len() - file.name.len()]
                .chars()
                .count();
            for pos in &mut scratch.marks {
                *pos += offset;
            }
            return Some(rank);
        }
        if title_only {
            return None;
        }
        // 按完整路径、显式扩展名或多个独立词查找，绝不对整条路径做跳字匹配。
        let query = &self.phrase.text;
        if file
            .name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(query))
        {
            let end = file.path.chars().count();
            scratch.marks.clear();
            scratch.marks.extend(end - query.chars().count()..end);
            return Some(MatchRank {
                kind: MatchKind::Extension,
                cost: 0,
            });
        }
        if !file.path.contains('/') && !query.contains('.') {
            return None;
        }
        scratch.lower.clear();
        scratch.lower.extend(file.path.chars().map(fold));
        scratch.marks.clear();
        let mut cost = 0;
        for word in query.split_whitespace() {
            let (start, matched) = scratch.lower.match_indices(word).find(|(at, _)| {
                query.contains('/')
                    || query.contains('.')
                    || !self.words.is_empty()
                    || (scratch.lower[..*at].ends_with('/') || *at == 0)
                        && scratch.lower[*at + word.len()..].starts_with('/')
            })?;
            let at = scratch.lower[..start].chars().count();
            scratch.marks.extend(at..at + matched.chars().count());
            cost += at as u32;
        }
        scratch.marks.sort_unstable();
        scratch.marks.dedup();
        Some(MatchRank {
            kind: MatchKind::Path,
            cost,
        })
    }
}

pub(super) fn matched(query: &str, file: IndexedFile<'_>) -> Vec<usize> {
    let mut q = QuickQuery::new(query);
    if q.score_file(file, false).is_some() {
        q.scratch.marks
    } else {
        Vec::new()
    }
}

pub(super) fn score_all(
    files: &Arc<Files>,
    query: &QuickQuery,
    title_only: bool,
    scope: Option<&str>,
) -> Vec<(MatchRank, usize)> {
    let count = files.len();
    let threads = thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_THREADS);
    let chunk = if count < PARALLEL_MIN {
        count.max(1)
    } else {
        count.div_ceil(threads)
    };
    let files = Arc::clone(files);
    let pattern = Arc::clone(&query.pattern);
    let scope = scope.map(|s| format!("{s}/"));
    background::split(count.div_ceil(chunk), threads, move |part| {
        let mut scratch = Scratch::default();
        let from = part * chunk;
        (from..(from + chunk).min(count))
            .filter_map(|i| {
                let file = files.get(i)?;
                if scope
                    .as_ref()
                    .is_some_and(|dir| !file.path.starts_with(dir))
                {
                    return None;
                }
                Some((pattern.file(file, title_only, &mut scratch)?, i))
            })
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect()
}
