//! 无窗口的 Markdown 可折叠标题状态机。

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use plinth_core::Selection;
use plinth_markdown::{Block, Markdown, blocks};
use ropey::Rope;

use crate::{ByteOffset, ByteRange, CharOffset};

/// 与宿主编辑器命令解耦的标题折叠操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadingFoldCommand {
    /// 折叠所有带正文的标题。
    FoldAll,
    /// 展开所有标题。
    UnfoldAll,
    /// 折叠所有级别不低于指定层级的标题。
    FoldLevel(usize),
    /// 折叠包含当前光标的标题。
    Fold,
    /// 展开包含当前光标的标题。
    Unfold,
    /// 切换包含当前光标的标题折叠状态。
    Toggle,
    /// 递归折叠包含当前光标的整节及子标题。
    FoldRecursively,
    /// 递归展开包含当前光标的整节及子标题。
    UnfoldRecursively,
}

/// 按宿主文档标识记录的折叠标题键集合与递增版本号。
pub struct HeadingFolds<D> {
    docs: HashMap<D, HashSet<String>>,
    rev: u64,
}

impl<D> Default for HeadingFolds<D> {
    fn default() -> Self {
        Self {
            docs: HashMap::new(),
            rev: 0,
        }
    }
}

impl<D: Copy + Eq + Hash> HeadingFolds<D> {
    /// 当前折叠状态版本号（用于使排版与滚动快照缓存失效）。
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// 显式推进折叠版本号（例如切换全局「可折叠标题」设置时）。
    pub fn bump_rev(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// 是否已为文档 `doc` 载入或产生折叠记录。
    pub fn contains_doc(&self, doc: D) -> bool {
        self.docs.contains_key(&doc)
    }

    /// 返回文档 `doc` 当前折叠的标题键集合。
    pub fn keys_for(&self, doc: D) -> Option<&HashSet<String>> {
        self.docs.get(&doc)
    }

    /// 返回文档 `doc` 已排序的折叠标题键列表（便于持久化）。
    pub fn sorted_keys(&self, doc: D) -> Vec<String> {
        let mut keys: Vec<String> = self
            .docs
            .get(&doc)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        keys.sort();
        keys
    }

    /// 若文档 `doc` 尚未载入记录，则从持久化键列表恢复；实际恢复时返回 `true`。
    pub fn restore(&mut self, doc: D, keys: impl IntoIterator<Item = String>) -> bool {
        if self.docs.contains_key(&doc) {
            return false;
        }
        let set: HashSet<String> = keys.into_iter().collect();
        if set.is_empty() {
            return false;
        }
        self.docs.insert(doc, set);
        self.bump_rev();
        true
    }

    /// 移除文档 `doc` 的全部折叠记录；确有移除时推进版本号并返回 `true`。
    pub fn remove_doc(&mut self, doc: D) -> bool {
        if self.docs.remove(&doc).is_some() {
            self.bump_rev();
            true
        } else {
            false
        }
    }

    /// 计算文档 `doc` 在给定解析结果下的逐块隐藏掩码。
    pub fn hidden_blocks(&self, doc: D, parsed: &Markdown) -> Vec<bool> {
        let Some(folded) = self.docs.get(&doc) else {
            return Vec::new();
        };
        blocks::hidden_blocks_for_folds(parsed, folded)
    }

    /// 判断 `block_index` 是否为当前处于折叠态且至少含有一个子块的标题。
    pub fn is_folded(&self, doc: D, parsed: &Markdown, block_index: usize) -> bool {
        let Some(folded) = self.docs.get(&doc) else {
            return false;
        };
        if folded.is_empty() || !heading_has_body(parsed, block_index) {
            return false;
        }
        blocks::heading_fold_key(parsed, block_index).is_some_and(|k| folded.contains(&k))
    }

    /// 切换指定标题块的折叠状态。返回 `Some(collapsed_now)` 或 `None`（目标不是可折叠标题）。
    pub fn toggle_block(&mut self, doc: D, parsed: &Markdown, block_index: usize) -> Option<bool> {
        if !heading_has_body(parsed, block_index) {
            return None;
        }
        let key = blocks::heading_fold_key(parsed, block_index)?;
        let entry = self.docs.entry(doc).or_default();
        let collapsed_now = if entry.remove(&key) {
            false
        } else {
            entry.insert(key);
            true
        };
        if entry.is_empty() {
            self.docs.remove(&doc);
        }
        self.bump_rev();
        Some(collapsed_now)
    }

    /// 展开所有隐藏了 `byte` 的祖先折叠标题；实际发生变动时返回 `true`。
    pub fn unfold_containing_byte(&mut self, doc: D, parsed: &Markdown, byte: ByteOffset) -> bool {
        let Some(folded) = self.docs.get(&doc) else {
            return false;
        };
        if folded.is_empty() {
            return false;
        }
        let Some(target_block) = caret_block(parsed, byte) else {
            return false;
        };
        let hidden = blocks::hidden_blocks_for_folds(parsed, folded);
        if !hidden.get(target_block).copied().unwrap_or(false) {
            return false;
        }
        let keys: HashMap<usize, (u8, String)> = blocks::heading_fold_keys(parsed)
            .into_iter()
            .map(|(idx, lvl, key)| (idx, (lvl, key)))
            .collect();
        let mut to_remove = Vec::new();
        let mut min_level = match parsed.blocks.get(target_block) {
            Some(Block::Heading(lvl, _)) => *lvl,
            _ => 7,
        };
        for i in (0..target_block).rev() {
            if let Some((lvl, key)) = keys.get(&i)
                && *lvl < min_level
            {
                min_level = *lvl;
                if folded.contains(key) {
                    to_remove.push(key.clone());
                }
            }
        }
        if to_remove.is_empty() {
            return false;
        }
        if let Some(set) = self.docs.get_mut(&doc) {
            for key in to_remove {
                set.remove(&key);
            }
            if set.is_empty() {
                self.docs.remove(&doc);
            }
        }
        self.bump_rev();
        true
    }

    /// 对文档 `doc` 执行一条标题折叠命令；若状态发生变化则返回 `Some(collapsed_any)`。
    pub fn apply_command(
        &mut self,
        doc: D,
        parsed: &Markdown,
        caret_byte: ByteOffset,
        command: HeadingFoldCommand,
    ) -> Option<bool> {
        let main_len = blocks::main_body_block_count(parsed);
        let keys = blocks::heading_fold_keys(parsed);
        if keys.is_empty() {
            return None;
        }
        let enclosing = || -> Option<(usize, u8, String)> {
            let current_block =
                caret_block(parsed, caret_byte).or_else(|| main_len.checked_sub(1))?;
            keys.iter()
                .rev()
                .find(|(idx, level, _)| {
                    *idx <= current_block
                        && current_block < section_end(parsed, main_len, *idx, *level)
                })
                .cloned()
        };

        let mut next = self.docs.get(&doc).cloned().unwrap_or_default();
        let before = next.clone();
        let mut collapsed_any = false;

        match command {
            HeadingFoldCommand::FoldAll => {
                for (idx, _, key) in &keys {
                    if heading_has_body(parsed, *idx) {
                        next.insert(key.clone());
                    }
                }
                collapsed_any = true;
            }
            HeadingFoldCommand::UnfoldAll => {
                next.clear();
            }
            HeadingFoldCommand::FoldLevel(target_level) => {
                next.clear();
                for (idx, level, key) in &keys {
                    if usize::from(*level) >= target_level && heading_has_body(parsed, *idx) {
                        next.insert(key.clone());
                        collapsed_any = true;
                    }
                }
            }
            HeadingFoldCommand::Fold => {
                if let Some((idx, _, key)) = enclosing()
                    && heading_has_body(parsed, idx)
                {
                    next.insert(key);
                    collapsed_any = true;
                }
            }
            HeadingFoldCommand::Unfold => {
                if let Some((_, _, key)) = enclosing() {
                    next.remove(&key);
                }
            }
            HeadingFoldCommand::Toggle => {
                if let Some((idx, _, key)) = enclosing()
                    && !next.remove(&key)
                    && heading_has_body(parsed, idx)
                {
                    next.insert(key);
                    collapsed_any = true;
                }
            }
            HeadingFoldCommand::FoldRecursively => {
                if let Some((start_idx, start_level, _)) = enclosing() {
                    let end_idx = section_end(parsed, main_len, start_idx, start_level);
                    for (idx, _, key) in &keys {
                        if *idx >= start_idx && *idx < end_idx && heading_has_body(parsed, *idx) {
                            next.insert(key.clone());
                            collapsed_any = true;
                        }
                    }
                }
            }
            HeadingFoldCommand::UnfoldRecursively => {
                if let Some((start_idx, start_level, _)) = enclosing() {
                    let end_idx = section_end(parsed, main_len, start_idx, start_level);
                    for (idx, _, key) in &keys {
                        if *idx >= start_idx && *idx < end_idx {
                            next.remove(key);
                        }
                    }
                }
            }
        }

        if next == before {
            return None;
        }
        if next.is_empty() {
            self.docs.remove(&doc);
        } else {
            self.docs.insert(doc, next);
        }
        self.bump_rev();
        Some(collapsed_any)
    }

    /// 在块/章节重排前按源码范围快照各标题折叠状态。
    pub fn capture_order(&self, doc: D, parsed: &Markdown) -> Vec<(ByteRange, bool)> {
        let Some(folded) = self.docs.get(&doc) else {
            return Vec::new();
        };
        if folded.is_empty() {
            return Vec::new();
        }
        blocks::heading_fold_keys(parsed)
            .into_iter()
            .filter_map(|(idx, _, key)| {
                let r = parsed.ranges.get(idx)?.clone();
                Some((ByteOffset::range(r), folded.contains(&key)))
            })
            .collect()
    }

    /// 在单段连续搬移完成后，按映射后的字节起点恢复各标题折叠状态。
    pub fn restore_order_after_move(
        &mut self,
        doc: D,
        parsed: &Markdown,
        before: &[(ByteRange, bool)],
        moved_src: ByteRange,
        moved_dst_start: ByteOffset,
    ) {
        if before.is_empty() {
            return;
        }
        let keys = blocks::heading_fold_keys(parsed);
        let moved_len = moved_src.end.0.saturating_sub(moved_src.start.0);
        let dst = moved_dst_start.0;
        let src_start = moved_src.start.0;
        let src_end = moved_src.end.0;
        let map_heading_start = |old_start: usize| -> usize {
            if old_start >= src_start && old_start < src_end {
                dst + (old_start - src_start)
            } else if old_start < src_start && old_start >= dst {
                old_start + moved_len
            } else if old_start >= src_end && old_start < dst + moved_len {
                old_start.saturating_sub(moved_len)
            } else {
                old_start
            }
        };

        let mut expected: Vec<(usize, bool)> = before
            .iter()
            .map(|(r, is_folded)| (map_heading_start(r.start.0), *is_folded))
            .collect();
        expected.sort_by_key(|(pos, _)| *pos);

        let mut next = HashSet::new();
        if expected.len() == keys.len() {
            for ((_, _, key), (_, is_folded)) in keys.iter().zip(expected.iter()) {
                if *is_folded {
                    next.insert(key.clone());
                }
            }
        } else {
            for (idx, _, key) in &keys {
                let Some(nr) = parsed.ranges.get(*idx) else {
                    continue;
                };
                if let Some((_, is_folded)) = expected
                    .iter()
                    .min_by_key(|(pos, _)| pos.abs_diff(nr.start))
                    && *is_folded
                {
                    next.insert(key.clone());
                }
            }
        }

        if next.is_empty() {
            self.docs.remove(&doc);
        } else {
            self.docs.insert(doc, next);
        }
        self.bump_rev();
    }
}

// 相邻块共用的边界归后一个块。文末插入点仍归最后一个正文块。
fn caret_block(parsed: &Markdown, at: ByteOffset) -> Option<usize> {
    let body = &parsed.ranges[..blocks::main_body_block_count(parsed)];
    let i = body.partition_point(|r| r.end < at.0);
    let range = body.get(i)?;
    if range.end == at.0 && body.get(i + 1).is_some_and(|next| next.start == at.0) {
        Some(i + 1)
    } else {
        Some(i)
    }
}

/// 折叠后，选区任一端或内部触及隐藏正文时，把选区收拢到可见标题文字的末尾。
/// 返回原文字符坐标，不修改文档。
pub fn folded_selection_target(
    parsed: &Markdown,
    hidden: &[bool],
    rope: &Rope,
    selection: Selection,
) -> Option<CharOffset> {
    let bytes = |at: usize| ByteOffset(rope.char_to_byte(at.min(rope.len_chars())));
    let first = caret_block(parsed, bytes(selection.from()))?;
    let last = caret_block(parsed, bytes(selection.to())).unwrap_or(hidden.len().saturating_sub(1));
    let body = (first..=last).find(|&i| hidden.get(i) == Some(&true))?;
    let owner = (0..body).rev().find(|&i| {
        hidden.get(i) == Some(&false) && matches!(parsed.blocks[i], Block::Heading(..))
    })?;
    let range = &parsed.ranges[owner];
    let mut end = range.end.min(rope.len_bytes());
    while end > range.start && matches!(rope.byte(end - 1), b'\r' | b'\n') {
        end -= 1;
    }
    // Setext 标题的末行是下划线，输入应落在它上方的最后一行文字中。
    let last_line = rope.line_to_byte(rope.byte_to_line(end));
    if last_line > range.start {
        end = last_line;
        while end > range.start && matches!(rope.byte(end - 1), b'\r' | b'\n') {
            end -= 1;
        }
    }
    Some(CharOffset(rope.byte_to_char(end)))
}

fn heading_has_body(parsed: &Markdown, block_index: usize) -> bool {
    let main_len = blocks::main_body_block_count(parsed);
    let Some(Block::Heading(level, _)) = parsed.blocks.get(block_index) else {
        return false;
    };
    (block_index + 1..main_len).next().is_some_and(|next| {
        !matches!(parsed.blocks[next], Block::Heading(next_level, _) if next_level <= *level)
    })
}

fn section_end(parsed: &Markdown, main_len: usize, idx: usize, level: u8) -> usize {
    let mut end = idx + 1;
    while end < main_len {
        if let Block::Heading(next_level, _) = parsed.blocks[end]
            && next_level <= level
        {
            break;
        }
        end += 1;
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folded_selection_uses_visible_heading_text_and_checks_both_directions() {
        for source in [
            "# 中\r\nbody",
            "# 中\nbody",
            "# 中\n\nbody",
            "标题\n---\nbody",
        ] {
            let parsed = plinth_markdown::parse(source);
            let rope = Rope::from_str(source);
            let mut folds = HeadingFolds::<u32>::default();
            assert_eq!(folds.toggle_block(1, &parsed, 0), Some(true));
            let hidden = folds.hidden_blocks(1, &parsed);
            let expected = source.lines().next().unwrap().chars().count();
            let eof = rope.len_chars();
            for selection in [
                Selection::point(eof),
                Selection::new(eof, 0),
                Selection::new(0, eof),
            ] {
                assert_eq!(
                    folded_selection_target(&parsed, &hidden, &rope, selection),
                    Some(CharOffset(expected)),
                    "{source:?}"
                );
            }
            assert_eq!(
                folded_selection_target(&parsed, &hidden, &rope, Selection::point(expected)),
                None
            );
        }
    }

    #[test]
    fn toggle_unfold_and_commands_manage_fold_state() {
        let doc = "# One\n\npara 1\n\n## Child\n\npara 2\n\n# Two\n\npara 3\n";
        let parsed = plinth_markdown::parse(doc);
        let mut folds: HeadingFolds<u32> = HeadingFolds::default();
        assert_eq!(folds.rev(), 0);

        assert_eq!(folds.toggle_block(1, &parsed, 0), Some(true));
        assert!(folds.is_folded(1, &parsed, 0));
        assert_eq!(folds.rev(), 1);
        let hidden = folds.hidden_blocks(1, &parsed);
        assert!(hidden[1] && hidden[2] && hidden[3] && !hidden[4]);

        let para2_at = doc.find("para 2").unwrap();
        assert!(folds.unfold_containing_byte(1, &parsed, ByteOffset(para2_at)));
        assert!(!folds.is_folded(1, &parsed, 0));

        assert_eq!(
            folds.apply_command(1, &parsed, ByteOffset(0), HeadingFoldCommand::FoldLevel(2)),
            Some(true)
        );
        assert!(!folds.is_folded(1, &parsed, 0));
        assert!(folds.is_folded(1, &parsed, 2));

        assert_eq!(
            folds.apply_command(1, &parsed, ByteOffset(0), HeadingFoldCommand::UnfoldAll),
            Some(false)
        );
        assert!(folds.keys_for(1).is_none());
    }

    #[test]
    fn restore_and_order_migration_preserve_duplicate_heading_folds() {
        let doc = "# Item\n\na\n\n# Item\n\nb\n";
        let parsed = plinth_markdown::parse(doc);
        let mut folds: HeadingFolds<u32> = HeadingFolds::default();
        assert_eq!(folds.toggle_block(1, &parsed, 2), Some(true));
        let saved = folds.sorted_keys(1);
        assert!(folds.remove_doc(1));
        assert!(folds.restore(2, saved));
        assert!(folds.is_folded(2, &parsed, 2));

        let before = folds.capture_order(2, &parsed);
        let first_end = doc.find("# Item\n\nb").unwrap();
        let moved = "# Item\n\nb\n\n# Item\n\na\n";
        let moved_parsed = plinth_markdown::parse(moved);
        folds.restore_order_after_move(
            2,
            &moved_parsed,
            &before,
            ByteOffset::range(first_end..doc.len()),
            ByteOffset(0),
        );
        assert!(folds.is_folded(2, &moved_parsed, 0));
        assert!(!folds.is_folded(2, &moved_parsed, 2));
    }
}
