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

    fn allows_typo(&self) -> bool {
        (self.latin && self.chars.len() >= 5) || (self.chinese && self.chars.len() >= 4)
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
            if self.allows_typo() {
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
        } else if self.allows_typo() && !lower.is_ascii() {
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

struct Terms {
    phrase: Term,
    words: Vec<Term>,
}

impl Terms {
    fn new(text: &str) -> Self {
        let words = if text.contains(char::is_whitespace) {
            text.split_whitespace().map(Term::new).collect()
        } else {
            Vec::new()
        };
        Self {
            phrase: Term::new(text),
            words,
        }
    }

    fn score(&self, text: &str, scratch: &mut Scratch) -> Option<MatchRank> {
        scratch.marks.clear();
        if self.phrase.text.is_empty() {
            return None;
        }
        scratch.prepare(text);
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
        scratch.finish_marks();
        Some(rank)
    }
}

impl Scratch {
    fn prepare(&mut self, text: &str) {
        self.lower.clear();
        self.lower.extend(text.chars().map(fold));
    }

    fn finish_marks(&mut self) {
        self.marks.sort_unstable();
        self.marks.dedup();
    }

    // 一个词必须完整落在某一段中。只在成功时将段内高亮平移到原路径。
    fn segment(&mut self, term: &Term, part: &str, before: &str) -> Option<MatchRank> {
        self.prepare(part);
        let from = self.marks.len();
        let rank = term.score(part, self)?;
        let offset = before.chars().count();
        for pos in &mut self.marks[from..] {
            *pos += offset;
        }
        Some(rank)
    }
}

struct Pattern {
    whole: Terms,
    // 路径分隔符和扩展名不参与文件主名的拼音、缩写和编辑距离计算。
    directories: Vec<Term>,
    basename: Option<Terms>,
    extension: Option<String>,
    filter: LetterFilter,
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
        let (dir, name) = text.rsplit_once('/').unwrap_or(("", &text));
        let directories = dir
            .split('/')
            .filter(|s| !s.is_empty())
            .map(Term::new)
            .collect();
        let (stem, extension) = match name.rsplit_once('.') {
            Some((stem, ext))
                if !stem.is_empty()
                    && !ext.is_empty()
                    && ext.chars().all(char::is_alphanumeric) =>
            {
                (stem, Some(ext.to_owned()))
            }
            _ => (name, None),
        };
        let basename = (stem != text).then(|| Terms::new(stem));
        let whole = Terms::new(&text);
        let filter = LetterFilter::new(&whole.phrase);
        Self {
            pattern: Arc::new(Pattern {
                whole,
                directories,
                basename,
                extension,
                filter,
            }),
            scratch: Scratch::default(),
        }
    }

    /// 对不带路径的名称打分，未命中返回空。
    pub fn score(&mut self, text: &str) -> Option<MatchRank> {
        self.pattern.whole.score(text, &mut self.scratch)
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
    fn file(
        &self,
        file: IndexedFile<'_>,
        title_only: bool,
        scratch: &mut Scratch,
    ) -> Option<MatchRank> {
        let query = &self.whole.phrase.text;
        if query.is_empty() || (title_only && query.contains('/')) {
            return None;
        }
        let prefix = file.path.strip_suffix(file.name)?;
        let parts = file
            .name
            .rsplit_once('.')
            .filter(|(stem, _)| !stem.is_empty());
        let name = self.basename.as_ref().unwrap_or(&self.whole);
        let mut title = parts.map_or(file.name, |(stem, _)| stem);
        let mut suffix = 0;
        if let Some(ext) = &self.extension {
            // 保留版本号和多重后缀的字面查询，如 foo.tar 命中 foo.tar.gz。
            if let Some((_, actual)) = parts
                && actual.chars().map(fold).eq(ext.chars())
            {
                suffix = ext.chars().count() + 1;
            } else if self.directories.is_empty() {
                return self.literal_name(file, prefix, scratch);
            } else {
                return None;
            }
        } else if name.phrase.text.contains('.') {
            title = file.name;
        }
        if !self.directories.is_empty() {
            return self.explicit_path(prefix, title, name, suffix, scratch);
        }
        if let Some(rank) = name.score(title, scratch) {
            mark_title(scratch, prefix, title, suffix);
            return Some(rank);
        }
        if title_only {
            return None;
        }
        scratch.marks.clear();
        if !name.words.is_empty() {
            // 空格分开的词不限定先后，可以分别落在目录与文件名上。
            let mut rank = MatchRank {
                kind: MatchKind::Words,
                cost: 0,
            };
            let mut in_name = false;
            for word in &name.words {
                let part = if let Some(r) = scratch.segment(word, title, prefix) {
                    in_name = true;
                    r
                } else {
                    let mut dir = prefix.trim_end_matches('/');
                    loop {
                        if dir.is_empty() {
                            return None;
                        }
                        let (parent, last) = dir.rsplit_once('/').unwrap_or(("", dir));
                        if let Some(r) = scratch.segment(word, last, &dir[..dir.len() - last.len()])
                        {
                            break r;
                        }
                        dir = parent;
                    }
                };
                rank.kind = rank.kind.max(part.kind);
                rank.cost += part.cost;
            }
            if !in_name {
                rank.kind = MatchKind::Path;
            }
            mark_suffix(scratch, prefix, title, suffix);
            scratch.finish_marks();
            return Some(rank);
        }
        if parts.is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(query)) {
            let end = file.path.chars().count();
            scratch.marks.extend(end - query.chars().count()..end);
            return Some(MatchRank {
                kind: MatchKind::Extension,
                cost: 0,
            });
        }
        // 单个词只有完整命中目录名才列出其下的文件，避免短拼音命中整棵目录。
        let mut offset = 0;
        for dir in prefix.split_terminator('/') {
            if dir.chars().map(fold).eq(query.chars()) {
                let at = prefix[..offset].chars().count();
                scratch.marks.extend(at..at + dir.chars().count());
                return Some(MatchRank {
                    kind: MatchKind::Path,
                    cost: at as u32,
                });
            }
            offset += dir.len() + 1;
        }
        None
    }

    fn literal_name(
        &self,
        file: IndexedFile<'_>,
        prefix: &str,
        scratch: &mut Scratch,
    ) -> Option<MatchRank> {
        scratch.prepare(file.name);
        let query = &self.whole.phrase.text;
        let at = scratch.lower.find(query)?;
        let start = prefix.chars().count() + scratch.lower[..at].chars().count();
        scratch.marks.clear();
        scratch.marks.extend(start..start + query.chars().count());
        Some(MatchRank {
            kind: MatchKind::Contains,
            cost: at as u32,
        })
    }

    fn explicit_path(
        &self,
        prefix: &str,
        title: &str,
        name: &Terms,
        suffix: usize,
        scratch: &mut Scratch,
    ) -> Option<MatchRank> {
        let mut rank = if name.phrase.text.is_empty() {
            scratch.marks.clear();
            MatchRank {
                kind: MatchKind::Path,
                cost: 0,
            }
        } else {
            let result = name.score(title, scratch)?;
            mark_title(scratch, prefix, title, suffix);
            result
        };
        // 用斜杠时目录必须相邻、顺序一致，并且紧贴文件名。
        let mut dir = prefix.trim_end_matches('/');
        for term in self.directories.iter().rev() {
            let (parent, last) = dir.rsplit_once('/').unwrap_or(("", dir));
            let part = scratch.segment(term, last, &dir[..dir.len() - last.len()])?;
            rank.kind = rank.kind.max(part.kind);
            rank.cost += part.cost;
            dir = parent;
        }
        scratch.finish_marks();
        Some(rank)
    }
}

fn mark_title(scratch: &mut Scratch, prefix: &str, title: &str, suffix: usize) {
    let offset = prefix.chars().count();
    for pos in &mut scratch.marks {
        *pos += offset;
    }
    mark_suffix(scratch, prefix, title, suffix);
}

fn mark_suffix(scratch: &mut Scratch, prefix: &str, title: &str, suffix: usize) {
    if suffix > 0 {
        let at = prefix.chars().count() + title.chars().count();
        scratch.marks.extend(at..at + suffix);
    }
}

// 每组 64 个文件按字符建倒排位图。英文有独立列，汉字共用剩余列。
// 共享列只会多选候选，最终命中仍由完整匹配器决定。
#[derive(Debug)]
pub(super) struct LetterBlock([u64; 64]);

impl Default for LetterBlock {
    fn default() -> Self {
        Self([0; 64])
    }
}

fn column(c: char) -> u64 {
    if c.is_ascii_lowercase() {
        1 << (c as u8 - b'a')
    } else if han(c) {
        1 << (26 + (c as u32 % 38))
    } else {
        0
    }
}

impl LetterBlock {
    pub(super) fn insert(&mut self, slot: usize, path: &str, name_at: usize) {
        let mut mask = 0;
        for (i, c) in path.char_indices() {
            let c = fold(c);
            mask |= column(c);
            // 普通单词不会以目录的拼音命中整个文件夹，只有文件名需要索引读音。
            if i >= name_at && !c.is_ascii() {
                PINYIN.get_pinyins_and_try_for_each(c, |p| {
                    if let Some(s) = p.notation(PinyinNotation::Ascii) {
                        for letter in s.chars() {
                            mask |= column(letter);
                        }
                    }
                    None::<()>
                });
            }
        }
        while mask != 0 {
            self.0[mask.trailing_zeros() as usize] |= 1 << slot;
            mask &= mask - 1;
        }
    }
}

struct LetterFilter {
    required: u64,
    typo: bool,
}

impl LetterFilter {
    fn new(term: &Term) -> Self {
        // 带分隔符的查询会对多个词独立纠错，不用单词的必要条件裁剪。
        let required = if term.latin || term.chinese {
            term.chars.iter().fold(0, |mask, &c| mask | column(c))
        } else {
            0
        };
        Self {
            required,
            typo: term.allows_typo(),
        }
    }

    fn candidates(&self, block: &LetterBlock) -> u64 {
        let mut all = u64::MAX;
        let mut one_missing = 0;
        let mut mask = self.required;
        while mask != 0 {
            let found = block.0[mask.trailing_zeros() as usize];
            if self.typo {
                // 一次编辑至多缺一列。不能拿上一次查询的命中集直接缩小范围。
                one_missing = (one_missing & found) | all;
            }
            all &= found;
            mask &= mask - 1;
        }
        all | one_missing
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
    if count == 0 {
        return Vec::new();
    }
    let threads = thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_THREADS)
        .min(count.div_ceil(FILES_PER_WORKER));
    let blocks = files.letters.len();
    let chunk = blocks.div_ceil(threads);
    let files = Arc::clone(files);
    let pattern = Arc::clone(&query.pattern);
    let scope = scope.map(|s| format!("{s}/"));
    background::split(blocks.div_ceil(chunk), threads, move |part| {
        let mut scratch = Scratch::default();
        let mut hits = Vec::new();
        let from = part * chunk;
        for block in from..(from + chunk).min(blocks) {
            let mut candidates = pattern.filter.candidates(&files.letters[block]);
            while candidates != 0 {
                let i = block * 64 + candidates.trailing_zeros() as usize;
                candidates &= candidates - 1;
                let Some(file) = files.get(i) else {
                    break;
                };
                if scope
                    .as_ref()
                    .is_some_and(|dir| !file.path.starts_with(dir))
                {
                    continue;
                }
                if let Some(rank) = pattern.file(file, title_only, &mut scratch) {
                    hits.push((rank, i));
                }
            }
        }
        hits
    })
    .into_iter()
    .flatten()
    .collect()
}
