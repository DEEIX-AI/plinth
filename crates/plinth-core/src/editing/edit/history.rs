//! 编辑器核心 · 撤销与重做：记录事务、合并连续键入，并保留操作前后的选区。
//! 这里决定一次撤销撤掉哪些原文修改，不记录光标移动触发的 Markdown 标记显隐。

use super::*;

/// 撤销与重做栈。
///
/// 每个事务有唯一的版本号，用来判断当前内容是否已保存。撤销栈占用的内存上限为 64 MB
/// （`MAX_UNDO_BYTES`），超过时丢弃最早的事务；最近一次事务总会保留。
#[derive(Debug, Default)]
pub struct History {
    /// 撤销栈，栈顶是最近一次事务。
    pub(super) undo: Vec<Transaction>,
    /// 重做栈，栈顶是最近一次被撤销的事务。
    redo: Vec<Transaction>,
    /// 撤销栈中各事务占用内存之和（字节），即各事务 `bytes` 之和。
    pub(super) undo_bytes: usize,
    /// 撤销栈撤到底时的版本号：打开时的原始内容为 0；丢弃过最早的事务后，是被丢弃的最后一个事务
    /// 的版本号，撤到底时的内容正是应用该事务之后的内容。
    base_version: u64,
    /// 已分配的最大版本号；下一个事务取该值加 1。
    next_version: u64,
    /// 最近一次保存（或重新加载）时的版本号；与 [`History::version`] 相等表示内容未修改。
    ///
    /// 保存时的内容已无法撤回到时为 `u64::MAX`，不会与任何版本号相等。
    saved_version: u64,
    /// 封口标记：为真时，下一次键入不与栈顶事务合并。
    ///
    /// 保存、撤销、重做和清空之后置为真。
    sealed: bool,
    /// 尚未结束的分组的嵌套层数；大于 0 时处于分组期间（见 [`History::begin_group`]）。
    groups: u32,
    /// 分组期间栈顶事务是否属于当前分组；为真且未封口时，下一个事务并入栈顶事务。
    ///
    /// 最外层分组开始时为假，分组内的第一个事务另起一个撤销单元。
    grouped: bool,
    /// 每份回放单独提供用户的输入时间，排版与断言耗时不计入键入间隔。
    #[cfg(feature = "test-support")]
    replay_time: Option<Instant>,
}

/// 连续键入合并为一个撤销单元的最长间隔（毫秒）。
///
/// 两次键入的间隔不超过 1000 ms 时合并；间隔超过该时长后，下一次键入另起一个撤销单元。
/// 1000 ms 为经验值：它长于连续输入单个词或短句的停顿，短于阅读、思考后的停顿。
pub(super) const MERGE_WINDOW: Duration = Duration::from_millis(1000);

/// 撤销栈占用内存的上限（字节，估算方法见 [`changes_size`]）。
///
/// 整份文件的操作（格式化、全部替换、排序、转换换行符）把全文记进撤销栈，大文件上做几次就是
/// 几百 MB，且要到关闭标签页才释放。超过上限时从最早的事务开始丢弃，最近一次事务总会保留。
/// 该值为经验值：64 MB 足以撤回普通文件上很长一段时间的编辑。
const MAX_UNDO_BYTES: usize = 64 << 20;

// A later change wholly inside the earlier replacement can be composed without
// needing the rest of the source or changing coordinates of other edits.
fn append_group_change(changes: &mut Vec<Change>, next: Change) {
    let Some(prev) = changes.last_mut() else {
        changes.push(next);
        return;
    };
    let inside = next.start.checked_sub(prev.start).and_then(|start| {
        if next.removed.is_empty()
            && (!prev.removed.is_empty() || start != prev.inserted.chars().count())
        {
            return None;
        }
        let byte_start = if start == 0 {
            0
        } else {
            prev.inserted
                .char_indices()
                .map(|(at, _)| at)
                .chain(std::iter::once(prev.inserted.len()))
                .nth(start)?
        };
        let byte_end = byte_start.checked_add(next.removed.len())?;
        (prev.inserted.get(byte_start..byte_end)? == next.removed).then_some(byte_start..byte_end)
    });
    if let Some(range) = inside {
        prev.inserted.replace_range(range, &next.inserted);
        if prev.removed == prev.inserted {
            changes.pop();
        }
    } else {
        changes.push(next);
    }
}

impl History {
    /// 返回当前内容对应的版本号；撤到底时为 `base_version`（打开时的原始内容为 0）。
    pub fn version(&self) -> u64 {
        self.undo.last().map_or(self.base_version, |t| t.version)
    }

    /// 只在撤销一次恰好能回到 `previous` 时，返回当前撤销单元。
    /// 版本号允许跳跃，不能用版本号相减判断相邻。分组可能包含多处改动。
    pub fn direct_transaction_from(&self, previous: u64) -> Option<&Transaction> {
        let (tx, earlier) = self.undo.split_last()?;
        let from = earlier.last().map_or(self.base_version, |t| t.version);
        (from == previous).then_some(tx)
    }

    /// 只查询当前撤销分支里仍然生效的单元。已撤销、被合并、已淘汰或
    /// 另开分支前的版本没有独立的原始事务，不能再据此恢复临时操作。
    pub fn applied_transaction(&self, version: u64) -> Option<&Transaction> {
        let (current, earlier) = self.undo.split_last()?;
        if current.version == version {
            return Some(current);
        }
        let index = earlier
            .binary_search_by_key(&version, |tx| tx.version)
            .ok()?;
        earlier.get(index)
    }

    /// 撤销能到达的最早版本。文档可据此丢弃已不可恢复的临时位置。
    pub fn base_version(&self) -> u64 {
        self.base_version
    }

    /// 是否有过修改：存在可撤销或可重做的事务。撤销至原始内容后仍为真，清空（[`History::clear`]）
    /// 后为假。
    pub fn has_changes(&self) -> bool {
        !self.undo.is_empty() || !self.redo.is_empty()
    }

    /// 是否有未保存的修改，即当前版本号与保存时的版本号不一致。
    pub fn is_dirty(&self) -> bool {
        self.version() != self.saved_version
    }

    /// 把当前版本记为已保存，并封口，使下一次键入另起一个撤销单元。
    pub fn mark_saved(&mut self) {
        self.saved_version = self.version();
        self.sealed = true;
    }

    /// 已保存的内容被外部版本替代，当前撤销栈中没有对应的保存位置。
    /// 保留所有事务，直到下一次保存前，回到旧位置也算未保存。
    pub fn invalidate_saved(&mut self) {
        self.saved_version = u64::MAX;
        self.sealed = true;
    }

    /// 封口并返回当前版本号，使下一次键入另起一个撤销单元。
    ///
    /// 后台保存发起时调用；写完时把这个版本记为已保存
    /// （[`History::mark_saved_version`]），撤销能正好回到写出的那一刻。
    pub fn seal(&mut self) -> u64 {
        self.sealed = true;
        self.version()
    }

    /// 把之前某一刻 [`History::seal`] 返回的版本 `version` 记为已保存。
    ///
    /// 后台保存写出的是发起保存那一刻的内容，写完时内容可能已经又改过了。
    pub fn mark_saved_version(&mut self, version: u64) {
        self.saved_version = version;
    }

    /// 开始一个分组：到对应的 [`History::end_group`] 为止，入栈的事务合并成一个撤销单元。
    ///
    /// 合并不受 [`EditKind`] 与键入间隔的限制，分组内的第一个事务不并入分组之前的事务。
    /// 分组期间封口（[`History::seal`]、保存、撤销、重做）之后入栈的事务另起一个撤销单元。
    /// 分组可以嵌套，最外层的分组结束时整组结束。
    pub fn begin_group(&mut self) {
        if self.groups == 0 {
            self.grouped = false;
        }
        self.groups = self.groups.saturating_add(1);
    }

    /// 结束最近一次 [`History::begin_group`] 开始的分组；没有未结束的分组时不做任何事。
    ///
    /// 最外层的分组结束时封口，之后的键入不并入该分组的撤销单元。
    pub fn end_group(&mut self) {
        if self.groups == 0 {
            return;
        }
        self.groups -= 1;
        if self.groups == 0 && self.grouped {
            self.grouped = false;
            self.sealed = true;
        }
    }

    /// 丢弃全部撤销和重做记录，并把当前内容视为已保存；重新加载文件时调用。
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.undo_bytes = 0;
        self.base_version = 0;
        self.saved_version = 0;
        self.sealed = true;
    }

    /// 仅在测试中使用。第一次调用指定本篇文档的回放起点。
    /// 不改变撤销合并规则，不等待墙钟，也不影响其它文档。
    #[cfg(feature = "test-support")]
    pub fn advance_replay_time(&mut self, millis: u32) {
        let at = self.replay_time.get_or_insert_with(Instant::now);
        *at += Duration::from_millis(u64::from(millis));
    }

    /// 记录一个已经应用到文本上的事务。
    ///
    /// 同时清空重做栈并分配新的版本号；符合合并条件的键入并入栈顶事务，分组期间的事务并入
    /// 该分组的撤销单元（[`History::begin_group`]），撤销栈超过上限时丢弃最早的事务。
    pub fn push(&mut self, mut transaction: Transaction) {
        transaction
            .changes
            .retain(|change| change.removed != change.inserted);
        if transaction.changes.is_empty() {
            return;
        }
        self.redo.clear();
        self.next_version += 1;
        transaction.version = self.next_version;
        #[cfg(feature = "test-support")]
        if let Some(at) = self.replay_time {
            transaction.time = at;
        }

        let grouping = self.groups > 0;
        if !self.sealed
            && let Some(last) = self.undo.last_mut()
            && (if grouping {
                self.grouped
            } else {
                can_merge(last, &transaction)
            })
        {
            if grouping {
                // 分组一旦包含普通编辑，就必须按整个撤销单元恢复选区。
                if last.kind != transaction.kind {
                    last.kind = EditKind::Other;
                }
                self.undo_bytes -= last.bytes;
                for change in transaction.changes {
                    append_group_change(&mut last.changes, change);
                }
                last.bytes = changes_size(&last.changes);
                self.undo_bytes += last.bytes;
            } else if transaction.extra_after.is_empty()
                && let (Some(prev), [next]) =
                    (last.changes.last_mut(), transaction.changes.as_slice())
            {
                // 相邻键入共享字符串，避免每个字符增加一条撤销记录。
                let before = heap(&prev.inserted);
                prev.inserted.push_str(&next.inserted);
                let added = heap(&prev.inserted) - before;
                last.bytes += added;
                self.undo_bytes += added;
            } else {
                let added = changes_size(&transaction.changes);
                last.changes.extend(transaction.changes);
                last.bytes += added;
                self.undo_bytes += added;
            }
            last.after = transaction.after;
            last.extra_after = transaction.extra_after;
            last.time = transaction.time;
            last.version = transaction.version;
            if last.changes.is_empty() {
                self.undo.pop();
                self.grouped = false;
                self.sealed = true;
            }
        } else {
            transaction.bytes = changes_size(&transaction.changes);
            self.undo_bytes += transaction.bytes;
            self.sealed = false;
            self.grouped = grouping;
            self.undo.push(transaction);
        }
        self.trim(MAX_UNDO_BYTES);
    }

    /// 撤销栈超过 `limit` 字节时，从最早的事务开始丢弃，直到不超过 `limit`；最近一次事务总会保留。
    pub(super) fn trim(&mut self, limit: usize) {
        let mut dropped = 0;
        while self.undo_bytes > limit && dropped + 1 < self.undo.len() {
            self.undo_bytes -= self.undo[dropped].bytes;
            dropped += 1;
        }
        if dropped == 0 {
            return;
        }

        self.base_version = self.undo[dropped - 1].version;
        self.undo.drain(..dropped);
        // 撤销栈中的版本号自底向上递增：保存时的版本比撤到底时的还早，说明那时的内容已撤回不到。
        if self.saved_version < self.base_version {
            self.saved_version = u64::MAX;
        }
    }

    /// 下一次撤销或重做是否只涉及不改变字符位置的原位操作。
    pub fn keeps_selection(&self, redo: bool) -> bool {
        let stack = if redo { &self.redo } else { &self.undo };
        stack.last().is_some_and(|t| t.kind == EditKind::InPlace)
    }

    /// 只有明确声明为前缀修改的独立事务才会平移正文锚点。
    /// 普通编辑即使碰巧只动了文首也不能取得这一语义。
    pub fn prefix_change(&self, redo: bool) -> Option<&Change> {
        let tx = if redo {
            self.redo.last()?
        } else {
            self.undo.last()?
        };
        let [change] = tx.changes.as_slice() else {
            return None;
        };
        (tx.kind == EditKind::Prefix).then_some(change)
    }

    /// 撤销栈顶的事务，返回撤销后的选区和修改涉及的最小位置；撤销栈为空时返回 `None`。
    pub fn undo(&mut self, text: &mut impl EditBuffer) -> Option<Restored> {
        let transaction = self.undo.pop()?;
        if let [change] = &transaction.changes[..] {
            change.revert(text);
        } else {
            let changes: Vec<_> = (transaction.changes.iter().rev())
                .map(|c| (c.start, c.inserted.chars().count(), c.removed.as_str()))
                .collect();
            text.replace_each(&changes);
        }
        let result = Restored {
            first: transaction.first_offset(),
            selection: transaction.before,
            extra: transaction.extra_before.clone(),
        };
        self.undo_bytes -= transaction.bytes;
        self.redo.push(transaction);
        self.sealed = true;
        Some(result)
    }

    /// 返回下一次重做的撤销单元执行之前的主选区；重做栈为空时返回 `None`。
    pub fn redo_origin(&self) -> Option<Selection> {
        self.redo.last().map(|transaction| transaction.before)
    }

    /// 重做最近撤销的事务；返回值含义同 [`Self::undo`]，重做栈为空时返回 `None`。
    pub fn redo(&mut self, text: &mut impl EditBuffer) -> Option<Restored> {
        let transaction = self.redo.pop()?;
        transaction.apply(text);
        let result = Restored {
            selection: transaction.after,
            extra: transaction.extra_after.clone(),
            first: transaction.first_offset(),
        };
        self.undo_bytes += transaction.bytes;
        self.undo.push(transaction);
        self.sealed = true;
        Some(result)
    }

    /// Fold non-overlapping post-edit `replacements` (sorted in descending `start`
    /// char offset) directly into the retained `origin_version` transaction so
    /// undo/redo never restores a removed temporary local link.
    ///
    /// Returns `false` without mutating history when `origin_version` is missing
    /// or any intervening change overlaps a replacement range.
    pub fn amend_inserted(&mut self, origin_version: u64, replacements: &[Change]) -> bool {
        if replacements.is_empty() {
            return false;
        }
        let Ok(origin_idx) = self
            .undo
            .binary_search_by_key(&origin_version, |tx| tx.version)
        else {
            return false;
        };
        // Enforce descending, non-overlapping order before shifting earlier transactions.
        for pair in replacements.windows(2) {
            let right = &pair[0];
            let left = &pair[1];
            if left.start.saturating_add(left.removed.chars().count()) > right.start {
                return false;
            }
        }
        let mut slice = self.undo[origin_idx..].to_vec();
        for rep in replacements {
            let mut at = rep.start;
            let old_len = rep.removed.chars().count();
            let new_len = rep.inserted.chars().count();
            let delta = new_len as isize - old_len as isize;
            for rel_idx in (0..slice.len()).rev() {
                let tx = &mut slice[rel_idx];
                if !shift_selection_checked(&mut tx.after, at, old_len, delta)
                    || !shift_selections_checked(&mut tx.extra_after, at, old_len, delta)
                {
                    return false;
                }
                if rel_idx > 0 {
                    for c in tx.changes.iter_mut().rev() {
                        let ins_len = c.inserted.chars().count();
                        let rem_len = c.removed.chars().count();
                        if c.start >= at + old_len {
                            let Some(shifted) = shift_pos_checked(c.start, at, old_len, delta)
                            else {
                                return false;
                            };
                            c.start = shifted;
                        } else if c.start + ins_len <= at {
                            at = at - ins_len + rem_len;
                        } else {
                            return false;
                        }
                    }
                    if !shift_selection_checked(&mut tx.before, at, old_len, delta)
                        || !shift_selections_checked(&mut tx.extra_before, at, old_len, delta)
                    {
                        return false;
                    }
                } else {
                    let mut amended = false;
                    for c in tx.changes.iter_mut().rev() {
                        let ins_len = c.inserted.chars().count();
                        let rem_len = c.removed.chars().count();
                        if c.start >= at + old_len {
                            let Some(shifted) = shift_pos_checked(c.start, at, old_len, delta)
                            else {
                                return false;
                            };
                            c.start = shifted;
                        } else if c.start + ins_len <= at {
                            at = at - ins_len + rem_len;
                        } else if at >= c.start && at + old_len <= c.start + ins_len {
                            let byte_range =
                                char_range_to_bytes(&c.inserted, at - c.start, old_len);
                            let Some(range) = byte_range else {
                                return false;
                            };
                            if c.inserted.get(range.clone()) != Some(rep.removed.as_str()) {
                                return false;
                            }
                            c.inserted.replace_range(range, &rep.inserted);
                            amended = true;
                            break;
                        } else {
                            return false;
                        }
                    }
                    if !amended {
                        return false;
                    }
                    tx.bytes = changes_size(&tx.changes);
                }
            }
        }
        let old_bytes: usize = self.undo[origin_idx..].iter().map(|tx| tx.bytes).sum();
        let new_bytes: usize = slice.iter().map(|tx| tx.bytes).sum();
        self.undo_bytes = self.undo_bytes.saturating_sub(old_bytes) + new_bytes;
        self.undo.splice(origin_idx.., slice);
        if self.saved_version >= origin_version && self.saved_version != u64::MAX {
            self.saved_version = u64::MAX;
        }
        for tx in &mut self.undo[origin_idx..] {
            self.next_version += 1;
            tx.version = self.next_version;
        }
        self.redo.clear();
        self.sealed = true;
        self.trim(MAX_UNDO_BYTES);
        true
    }
}

fn char_range_to_bytes(
    text: &str,
    start_char: usize,
    len_chars: usize,
) -> Option<std::ops::Range<usize>> {
    let mut indices = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain(std::iter::once(text.len()));
    let start = indices.nth(start_char)?;
    let end = if len_chars == 0 {
        start
    } else {
        indices.nth(len_chars - 1)?
    };
    Some(start..end)
}

fn shift_pos_checked(pos: usize, at: usize, old_len: usize, delta: isize) -> Option<usize> {
    if pos < at {
        Some(pos)
    } else if pos >= at + old_len {
        usize::try_from(pos as isize + delta).ok()
    } else {
        usize::try_from((at + old_len) as isize + delta).ok()
    }
}

fn shift_selection_checked(sel: &mut Selection, at: usize, old_len: usize, delta: isize) -> bool {
    let (Some(anchor), Some(head)) = (
        shift_pos_checked(sel.anchor, at, old_len, delta),
        shift_pos_checked(sel.head, at, old_len, delta),
    ) else {
        return false;
    };
    sel.anchor = anchor;
    sel.head = head;
    true
}

fn shift_selections_checked(
    sels: &mut [Selection],
    at: usize,
    old_len: usize,
    delta: isize,
) -> bool {
    sels.iter_mut()
        .all(|sel| shift_selection_checked(sel, at, old_len, delta))
}

/// 估算一组修改在撤销栈中占用的内存（字节）：每处修改本身的大小，加上删除和插入的文本占用的
/// 堆内存（见 [`heap`]）。
pub(super) fn changes_size(changes: &[Change]) -> usize {
    changes
        .iter()
        .map(|c| size_of::<Change>() + heap(&c.removed) + heap(&c.inserted))
        .sum()
}

/// 估算 `text` 占用的堆内存（字节）：按容量计，并向上取整到 16 字节。
///
/// macOS 的分配器以 16 字节为单位分配小块内存。整个文件转换行尾这类操作每行记一处修改，每处只有
/// 一两个字符，只按文本长度计算时会把撤销栈的占用低估一半以上，[`MAX_UNDO_BYTES`] 不起作用。
fn heap(text: &String) -> usize {
    text.capacity().next_multiple_of(16)
}

/// 撤销或重做之后的状态：选区和修改涉及的最小位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    /// 主选区。
    pub selection: Selection,
    /// 主选区以外的其余选区（多光标），按位置排序；单光标时为空。
    pub extra: Vec<Selection>,
    /// 修改涉及的最小位置（`char` 偏移），从这一行起重新高亮。
    pub first: usize,
}

/// 相邻键入满足时间与选区约束时共享一个撤销单元。
fn can_merge(last: &Transaction, next: &Transaction) -> bool {
    if last.kind != EditKind::Typing || next.kind != EditKind::Typing {
        return false;
    }

    if next.time.duration_since(last.time) > MERGE_WINDOW {
        return false;
    }

    // 多光标键入：各光标都只插入了不含空白的文字，且选区接在上一次键入之后继续输入。
    // 修改按顺序应用，直接接在上一次的修改之后即可，不必逐处检查是否相邻。
    if !last.extra_after.is_empty() || !next.extra_before.is_empty() {
        return last.after == next.before
            && last.extra_after == next.extra_before
            && next
                .changes
                .iter()
                .all(|c| c.removed.is_empty() && !c.inserted.contains(char::is_whitespace));
    }

    let (Some(prev), Some(change)) = (last.changes.last(), next.changes.first()) else {
        return false;
    };

    // 只合并紧邻的纯插入；插入内容含空白时不合并，使撤销以词为单位。
    change.removed.is_empty()
        && prev.removed.is_empty()
        && change.start == prev.start + prev.inserted.chars().count()
        && !change.inserted.contains(char::is_whitespace)
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    #[test]
    fn navigation_seal_separates_even_simultaneous_typing_without_marking_it_saved() {
        for (millis, ordinary_steps) in [(0, 1), (999, 1), (1000, 1), (1001, 2)] {
            for seal in [false, true] {
                let mut history = History::default();
                let mut second = Transaction::new(
                    vec![Change {
                        start: 3,
                        removed: String::new(),
                        inserted: "7".into(),
                    }],
                    Selection::point(3),
                    Selection::point(4),
                    EditKind::Typing,
                );
                let first = Transaction::new(
                    vec![Change {
                        start: 0,
                        removed: String::new(),
                        inserted: "abc".into(),
                    }],
                    Selection::point(0),
                    Selection::point(3),
                    EditKind::Typing,
                );
                second.time = first.time + Duration::from_millis(millis);
                history.push(first);
                let version = history.version();
                if seal {
                    assert_eq!(history.seal(), version);
                    assert!(history.is_dirty());
                    assert_eq!(history.undo.len(), 1);
                }
                history.push(second);
                let grouped = !seal && ordinary_steps == 1;
                assert_eq!(history.applied_transaction(version).is_none(), grouped);
                assert_eq!(
                    history.undo.len(),
                    if seal { 2 } else { ordinary_steps },
                    "seal={seal}, {millis}ms"
                );
                let mut text = ropey::Rope::from_str("abc7");
                history.undo(&mut text).unwrap();
                assert_eq!(
                    text,
                    if grouped { "" } else { "abc" },
                    "seal={seal}, {millis}ms"
                );
                history.redo(&mut text).unwrap();
                assert_eq!(text, "abc7");
            }
        }
    }

    #[test]
    fn applied_transaction_only_resolves_a_retained_version_on_the_current_branch() {
        let mut history = History::default();
        let mut text = ropey::Rope::new();
        let append = |history: &mut History, text: &mut ropey::Rope, value: &str| {
            let at = text.len_chars();
            let tx = Transaction::new(
                vec![Change {
                    start: at,
                    removed: String::new(),
                    inserted: value.into(),
                }],
                Selection::point(at),
                Selection::point(at + value.chars().count()),
                EditKind::Other,
            );
            tx.apply(text);
            history.push(tx);
            history.version()
        };
        let first = append(&mut history, &mut text, "甲");
        assert_eq!(history.direct_transaction_from(0).unwrap().version, first);
        let old = append(&mut history, &mut text, "乙");
        assert!(history.direct_transaction_from(0).is_none());
        assert_eq!(
            history.applied_transaction(first).unwrap().changes[0].inserted,
            "甲"
        );
        history.undo(&mut text).unwrap();
        assert!(history.applied_transaction(old).is_none());
        history.redo(&mut text).unwrap();
        assert_eq!(
            history.applied_transaction(old).unwrap().changes[0].inserted,
            "乙"
        );
        history.undo(&mut text).unwrap();
        let fork = append(&mut history, &mut text, "丙");
        assert!(history.direct_transaction_from(old).is_none());
        assert_eq!(
            history.direct_transaction_from(first).unwrap().version,
            fork
        );
        assert!(history.applied_transaction(old).is_none());
        assert_eq!(
            history.applied_transaction(fork).unwrap().changes[0].inserted,
            "丙"
        );
        history.trim(0);
        assert_eq!(first, history.base_version());
        assert_eq!(
            history.direct_transaction_from(first).unwrap().version,
            fork
        );
        assert!(history.applied_transaction(first).is_none());
        assert!(history.applied_transaction(fork).is_some());
        history.clear();
        assert!(history.applied_transaction(fork).is_none());
    }

    #[test]
    fn a_prefix_is_identified_only_by_its_immediate_history_step() {
        let mut text = ropey::Rope::from_str("甲");
        let mut history = History::default();
        let prefix = Transaction::new(
            vec![Change {
                start: 0,
                removed: String::new(),
                inserted: "文首\n".into(),
            }],
            Selection::point(1),
            Selection::point(4),
            EditKind::Prefix,
        );
        prefix.apply(&mut text);
        history.push(prefix.clone());
        assert_eq!(history.prefix_change(false).unwrap().inserted, "文首\n");
        assert!(!history.keeps_selection(false));
        assert!(history.prefix_change(true).is_none());
        history.undo(&mut text).unwrap();
        assert!(history.prefix_change(false).is_none());
        assert_eq!(history.prefix_change(true).unwrap().inserted, "文首\n");
        // 分叉后将相同内容当成普通输入，不能继承另一条历史的属性身份。
        let mut manual = prefix;
        manual.kind = EditKind::Other;
        manual.apply(&mut text);
        history.push(manual);
        assert!(history.prefix_change(false).is_none());
        assert!(history.prefix_change(true).is_none());
    }

    #[test]
    fn a_group_with_typing_is_not_an_in_place_toggle() {
        let mut history = History::default();
        history.begin_group();
        history.push(Transaction::new(
            vec![Change {
                start: 3,
                removed: " ".into(),
                inserted: "x".into(),
            }],
            Selection::point(6),
            Selection::point(6),
            EditKind::InPlace,
        ));
        assert!(history.keeps_selection(false));
        history.push(Transaction::new(
            vec![Change {
                start: 6,
                removed: String::new(),
                inserted: "字".into(),
            }],
            Selection::point(6),
            Selection::point(7),
            EditKind::Typing,
        ));
        history.end_group();
        assert!(!history.keeps_selection(false));
    }

    #[test]
    fn grouped_insert_then_delete_leaves_no_undo_or_dirty_version() {
        let mut history = History::default();
        let change = |removed: &str, inserted: &str| {
            Transaction::new(
                vec![Change {
                    start: 1,
                    removed: removed.into(),
                    inserted: inserted.into(),
                }],
                Selection::point(1),
                Selection::point(1),
                EditKind::Other,
            )
        };
        history.begin_group();
        history.push(change("", "中🦀"));
        history.push(change("中🦀", ""));
        history.end_group();
        assert!(!history.has_changes());
        assert!(!history.is_dirty());
    }

    #[test]
    fn cancelling_group_still_seals_preceding_typing_transaction() {
        let mut history = History::default();
        let now = std::time::Instant::now();
        history.push(Transaction {
            changes: vec![Change {
                start: 0,
                removed: String::new(),
                inserted: "a".into(),
            }],
            before: Selection::point(0),
            after: Selection::point(1),
            extra_before: Vec::new(),
            extra_after: Vec::new(),
            kind: EditKind::Typing,
            time: now,
            version: 0,
            bytes: 0,
        });
        let cancel = |removed: &str, inserted: &str| {
            Transaction::new(
                vec![Change {
                    start: 1,
                    removed: removed.into(),
                    inserted: inserted.into(),
                }],
                Selection::point(1),
                Selection::point(1),
                EditKind::Other,
            )
        };
        history.begin_group();
        history.push(cancel("", "tmp"));
        history.push(cancel("tmp", ""));
        history.end_group();
        history.push(Transaction {
            changes: vec![Change {
                start: 1,
                removed: String::new(),
                inserted: "b".into(),
            }],
            before: Selection::point(1),
            after: Selection::point(2),
            extra_before: Vec::new(),
            extra_after: Vec::new(),
            kind: EditKind::Typing,
            time: now,
            version: 0,
            bytes: 0,
        });
        assert_eq!(history.undo.len(), 2);
        assert_eq!(history.undo[0].changes[0].inserted, "a");
        assert_eq!(history.undo[1].changes[0].inserted, "b");
    }

    #[test]
    fn amend_inserted_folds_url_into_origin_across_intervening_edits() {
        use ropey::Rope;

        let mut buf = Rope::from_str("");
        let mut history = History::default();
        // 1. Paste: "![alt](assets/img.png)" (chars 0..22; URL is 7..21)
        let paste_text = "![alt](assets/img.png)";
        let tx_paste = Transaction::new(
            vec![Change {
                start: 0,
                removed: String::new(),
                inserted: paste_text.into(),
            }],
            Selection::point(0),
            Selection::point(paste_text.chars().count()),
            EditKind::Other,
        );
        tx_paste.apply(&mut buf);
        history.push(tx_paste);
        let origin = history.version();

        // 2. Intervening edit LEFT of URL: "alt" -> "pic1" (grows by +1)
        let tx_left = Transaction::new(
            vec![Change {
                start: 2,
                removed: "alt".into(),
                inserted: "pic1".into(),
            }],
            Selection::new(2, 5),
            Selection::point(6),
            EditKind::Other,
        );
        tx_left.apply(&mut buf);
        history.push(tx_left);

        // 3. Intervening edit RIGHT of URL: append " note"
        let end = buf.len_chars();
        let tx_right = Transaction::new(
            vec![Change {
                start: end,
                removed: String::new(),
                inserted: " note".into(),
            }],
            Selection::point(end),
            Selection::point(end + 5),
            EditKind::Other,
        );
        tx_right.apply(&mut buf);
        history.push(tx_right);

        // Mark saved AFTER paste so amend invalidates saved_version.
        history.mark_saved();

        // URL now sits at char 8..22 ("assets/img.png"). Replace with longer HTTPS URL.
        let url_start = buf.to_string().find("assets/img.png").unwrap();
        let new_url = "https://cdn.example.org/pic1.png";
        let rep = Change {
            start: url_start,
            removed: "assets/img.png".into(),
            inserted: new_url.into(),
        };
        assert!(history.amend_inserted(origin, std::slice::from_ref(&rep)));
        rep.apply(&mut buf);
        assert_eq!(buf.to_string(), format!("![pic1]({new_url}) note"));
        assert!(history.is_dirty());

        // Versions stay strictly increasing for applied_transaction binary search.
        let versions: Vec<u64> = history.undo.iter().map(|t| t.version).collect();
        assert!(versions.windows(2).all(|w| w[0] < w[1]), "{versions:?}");
        for v in versions {
            assert!(history.applied_transaction(v).is_some());
        }

        // Undo step 1: removes " note"
        history.undo(&mut buf);
        assert_eq!(buf.to_string(), format!("![pic1]({new_url})"));
        // Undo step 2: reverts "pic1" -> "alt", keeping remote URL!
        history.undo(&mut buf);
        assert_eq!(buf.to_string(), format!("![alt]({new_url})"));
        // Undo step 3: removes entire paste cleanly (NO broken local link!)
        history.undo(&mut buf);
        assert_eq!(buf.to_string(), "");

        // Redo all steps cleanly.
        history.redo(&mut buf);
        assert_eq!(buf.to_string(), format!("![alt]({new_url})"));
        history.redo(&mut buf);
        assert_eq!(buf.to_string(), format!("![pic1]({new_url})"));
        history.redo(&mut buf);
        assert_eq!(buf.to_string(), format!("![pic1]({new_url}) note"));
    }

    #[test]
    fn amend_inserted_rejects_overlapping_intervening_edit_without_mutating() {
        let mut history = History::default();
        history.push(Transaction::new(
            vec![Change {
                start: 0,
                removed: String::new(),
                inserted: "![a](assets/x.png)".into(),
            }],
            Selection::point(0),
            Selection::point(18),
            EditKind::Other,
        ));
        let origin = history.version();
        history.push(Transaction::new(
            vec![Change {
                start: 12,
                removed: "x".into(),
                inserted: "y".into(),
            }],
            Selection::new(12, 13),
            Selection::point(13),
            EditKind::Other,
        ));
        let before_ver = history.version();
        let rep = Change {
            start: 5,
            removed: "assets/y.png".into(),
            inserted: "https://cdn.example.org/y.png".into(),
        };
        assert!(!history.amend_inserted(origin, &[rep]));
        assert_eq!(history.version(), before_ver);
        assert_eq!(history.undo[0].changes[0].inserted, "![a](assets/x.png)");
    }
}
