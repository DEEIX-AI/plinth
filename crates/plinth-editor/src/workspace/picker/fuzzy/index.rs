//! 文件索引的字符预筛选和并行打分。预筛选允许多选，不能漏掉完整匹配器接受的文件。

use super::super::{FILES_PER_WORKER, Files, MAX_THREADS};
use super::{
    MatchRank, QuickQuery, Scratch, fold,
    term::{PINYIN, han},
};
use crate::background;
use ib_matcher::pinyin::PinyinNotation;
use std::{sync::Arc, thread};

const BLOCK_SIZE: usize = u64::BITS as usize;

#[derive(Debug, Default)]
pub(in crate::workspace::picker) struct LetterIndex(Vec<LetterBlock>);

impl LetterIndex {
    pub(in crate::workspace::picker) fn with_capacity(files: usize) -> Self {
        Self(Vec::with_capacity(files.div_ceil(BLOCK_SIZE)))
    }

    pub(in crate::workspace::picker) fn push(&mut self, i: usize, path: &str, name_at: usize) {
        let slot = i % BLOCK_SIZE;
        if slot == 0 {
            self.0.push(LetterBlock::default());
        }
        self.0[i / BLOCK_SIZE].insert(slot, path, name_at);
    }

    pub(in crate::workspace::picker) fn shrink_to_fit(&mut self) {
        self.0.shrink_to_fit();
    }
}

// 每组 64 个文件按字符建倒排位图。英文有独立列，汉字共用剩余列。
// 共享列只会多选候选，最终命中仍由完整匹配器决定。
#[derive(Debug)]
struct LetterBlock([u64; 64]);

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

pub(super) fn letters(path: &str, name_at: usize) -> u64 {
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
    mask
}

impl LetterBlock {
    fn insert(&mut self, slot: usize, path: &str, name_at: usize) {
        let mut mask = letters(path, name_at);
        while mask != 0 {
            self.0[mask.trailing_zeros() as usize] |= 1 << slot;
            mask &= mask - 1;
        }
    }
}

pub(super) struct LetterFilter {
    required: u64,
    typo: bool,
}

impl LetterFilter {
    pub(super) fn new(letters: &[char], typo: bool) -> Self {
        let required = letters.iter().fold(0, |mask, &c| mask | column(c));
        Self { required, typo }
    }

    pub(super) fn allows(&self, letters: u64) -> bool {
        let missing = self.required & !letters;
        missing == 0 || (self.typo && missing.is_power_of_two())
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

pub(in crate::workspace::picker) fn score_all(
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
    let blocks = files.letters.0.len();
    let chunk = blocks.div_ceil(threads);
    let files = Arc::clone(files);
    let pattern = Arc::clone(&query.pattern);
    let scope = scope.map(|s| format!("{s}/"));
    background::split(blocks.div_ceil(chunk), threads, move |part| {
        let mut scratch = Scratch::default();
        let mut hits = Vec::new();
        let from = part * chunk;
        for block in from..(from + chunk).min(blocks) {
            let mut candidates = pattern.filter.candidates(&files.letters.0[block]);
            while candidates != 0 {
                let i = block * BLOCK_SIZE + candidates.trailing_zeros() as usize;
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
