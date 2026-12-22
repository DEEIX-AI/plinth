//! 编辑时创建的段首附着在前一个换行符上。内容填入后仍保留位置，删空时复用。
//! 只有被替换掉的段首需要随事务恢复，普通键入不存整份位置表。

use std::collections::BTreeMap;

use super::{Document, History};

#[derive(Default)]
pub(super) struct Paragraphs {
    starts: Vec<usize>,
    changes: BTreeMap<u64, ParagraphChange>,
    version: u64,
    latest: u64,
}

#[derive(Default)]
struct ParagraphChange {
    // 行首回车创建的空段位于插入点左侧，撤销时未被原文替换自动移除。
    left: Option<usize>,
    removed: Vec<usize>,
}

impl Paragraphs {
    pub(super) fn map(&mut self, history: &History, steps: &[(usize, usize, usize)]) {
        let version = history.version();
        let previous = std::mem::replace(&mut self.version, version);
        if version > self.latest {
            if previous < self.latest {
                self.changes.split_off(&(previous + 1));
            }
            self.latest = version;
        }
        while self
            .changes
            .first_key_value()
            .is_some_and(|(&v, _)| v <= history.base_version())
        {
            self.changes.pop_first();
        }
        if self.starts.is_empty() && self.changes.is_empty() {
            return;
        }

        // 同一事务的正向和反向都以较新版本为键，交换被移除和应恢复的段首。
        let key = previous.max(version);
        let mut change = self.changes.remove(&key).unwrap_or_default();
        if previous > version
            && let Some(left) = change.left
            && let Ok(i) = self.starts.binary_search(&left)
        {
            self.starts.remove(i);
        }
        let mut lost = Vec::new();
        let first = steps.iter().map(|s| s.0).min().unwrap_or(usize::MAX);
        if self.starts.last().is_some_and(|&p| p > first) {
            self.starts.retain_mut(|at| {
                let original = *at;
                for &(start, old, new) in steps {
                    if *at <= start {
                        continue;
                    }
                    if *at <= start + old {
                        lost.push(original);
                        return false;
                    }
                    *at = *at - old + new;
                }
                true
            });
        }
        if !change.removed.is_empty() {
            self.starts.append(&mut change.removed);
            self.starts.sort_unstable();
            self.starts.dedup();
        }
        if version > previous
            && let Some(left) = change.left
            && let Err(i) = self.starts.binary_search(&left)
        {
            self.starts.insert(i, left);
        }
        if change.left.is_some() || !lost.is_empty() {
            change.removed = lost;
            self.changes.insert(key, change);
        }
    }
}

impl Document {
    /// 当前会话显式创建的段首（按 UTF-8 字节位置升序）。
    pub fn paragraph_starts(&self) -> &[usize] {
        &self.paragraphs.starts
    }

    /// 在成功的正文回车事务之后登记落点。只在空行上排出额外行。
    pub(super) fn remember_paragraph_start(&mut self, pos: usize) {
        let Some(rope) = self.text().rope() else {
            return;
        };
        let at = rope.char_to_byte(pos);
        if at > 0
            && rope.byte(at - 1) == b'\n'
            && let Err(i) = self.paragraphs.starts.binary_search(&at)
        {
            self.paragraphs.starts.insert(i, at);
            if pos < self.selection.head {
                self.paragraphs
                    .changes
                    .entry(self.history.version())
                    .or_default()
                    .left = Some(at);
            }
        }
    }
}
