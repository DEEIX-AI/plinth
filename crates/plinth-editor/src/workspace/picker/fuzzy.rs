//! 快速搜索共用的匹配器。先按命中类型分层，再在同一层比较位置、紧凑度。
//! 路径、标题分开匹配，不能从目录和文件名各取一个字拼成查询。

mod index;
mod path;
mod term;

use super::{IndexedFile, MAX_QUERY_CHARS};
use index::LetterFilter;
pub(super) use index::{LetterIndex, score_all};
use nucleo_matcher::Matcher;
use std::sync::Arc;
use term::Term;

/// 命中类型。越靠前越相关，不能靠短路径或访问历史跨层加分。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum MatchKind {
    /// 整个标题相同。
    Exact,
    /// 标题以查询开头。
    Prefix,
    /// 独立单词的开头，优先于单词内部的子串。
    WordPrefix,
    /// 连续子串。
    Contains,
    /// 简拼、全拼或混拼。
    Pinyin,
    /// 多个词分别命中，或查询省略了词间的连接号。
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

impl MatchRank {
    /// 同一匹配级别内，候选截断和最终展示都先看访问顺序，再看名称匹配代价。
    pub fn tie_break(self, recent: usize) -> (usize, u32) {
        (recent, self.cost)
    }

    /// 多词或跨字段查询按最弱的匹配类型和累计代价比较。
    pub fn include(&mut self, part: Self) {
        self.kind = self.kind.max(part.kind);
        self.cost += part.cost;
    }
}

fn fold(c: char) -> char {
    // 保持一对一，保证高亮的字符下标始终指向原文。
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    variant(c.to_lowercase().next().unwrap_or(c))
}

fn variant(c: char) -> char {
    match c {
        'ａ'..='ｚ' => (b'a' + (c as u32 - 'ａ' as u32) as u8) as char,
        '‘' | '’' => '\'',
        _ => c,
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
            rank.include(word.score(text, scratch)?);
        }
        scratch.finish_marks();
        Some(rank)
    }
}

impl Scratch {
    fn prepare(&mut self, text: &str) {
        self.lower.clear();
        if text.is_ascii() {
            self.lower.push_str(text);
            self.lower.make_ascii_lowercase();
        } else {
            self.lower.extend(text.chars().map(fold));
        }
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

/// A compact necessary condition for matching short labels, including all
/// supported readings of a character. Collisions only add candidates.
#[derive(Clone, Copy, Default)]
pub struct QuickLetters(u64);

impl QuickLetters {
    /// Collect letters and pinyin spellings when a label changes.
    pub fn new(text: &str) -> Self {
        Self(index::letters(text, 0))
    }
}

/// 可复用的快速搜索查询。多词按空白拆分，每个词都必须命中。
pub struct QuickQuery {
    pattern: Arc<Pattern>,
    scratch: Scratch,
}

impl QuickQuery {
    /// 拉丁词首按前一字符判断，文件名、标题和正文使用相同的边界。
    pub fn starts_latin_word(before: &str) -> bool {
        !before
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphabetic)
    }

    /// 对已经转为小写的正文和查询应用与文件名相同的变体规则。字符数量不变。
    pub fn fold_variants(lower: &str) -> std::borrow::Cow<'_, str> {
        // Only the UTF-8 leads of full-width Latin letters and curly quotes.
        let first = memchr::memchr2_iter(0xef, 0xe2, lower.as_bytes()).find(|&at| {
            lower[at..]
                .chars()
                .next()
                .is_some_and(|ch| variant(ch) != ch)
        });
        let Some(at) = first else {
            return lower.into();
        };
        let mut text = String::with_capacity(lower.len());
        text.push_str(&lower[..at]);
        text.extend(lower[at..].chars().map(variant));
        text.into()
    }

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
        let filter = LetterFilter::new(whole.phrase.required_letters(), whole.phrase.allows_typo());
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

    /// Share a compiled pattern while keeping per-worker scratch and highlights private.
    pub fn fork(&self) -> Self {
        Self {
            pattern: Arc::clone(&self.pattern),
            scratch: Scratch::default(),
        }
    }

    /// False rules out a match. Always verify positives with `score()`.
    pub fn may_match(&self, letters: QuickLetters) -> bool {
        self.pattern.filter.allows(letters.0)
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

pub(super) fn matched(query: &str, file: IndexedFile<'_>) -> Vec<usize> {
    let mut q = QuickQuery::new(query);
    if q.score_file(file, false).is_some() {
        q.scratch.marks
    } else {
        Vec::new()
    }
}
