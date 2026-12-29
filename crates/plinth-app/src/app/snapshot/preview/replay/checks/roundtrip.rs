//! 同一条错误路径可能在五种节奏下全部一致。用每一步实际看见的原文，
//! 再独立检验编辑器留下的历史。一个按键可以产生多次提交，连打也可以合并。
use super::{Drift, Kind};
use plinth_core::{History, Restored};
use ropey::Rope;
use std::collections::BTreeMap;

pub(super) struct Journal(BTreeMap<u64, Rope>);

impl Journal {
    pub(super) fn opened(initial: &Rope) -> Self {
        Self(BTreeMap::from([(0, initial.clone())]))
    }

    pub(super) fn observe(
        &mut self,
        version: u64,
        text: &Rope,
        step: Option<usize>,
        phase: &'static str,
    ) -> Result<(), Drift> {
        let Some(previous) = self.0.get(&version) else {
            self.0.insert(version, text.clone());
            return Ok(());
        };
        if previous == text {
            return Ok(());
        }
        let matching = previous
            .chars()
            .zip(text.chars())
            .take_while(|(a, b)| a == b)
            .count();
        Err(Drift {
            kind: Kind::History(phase),
            step,
            detail: format!(
                "历史位置 {version} 的原文在字符偏移 {matching} 处不一致，原有 {} 字符，实际 {} 字符",
                previous.len_chars(),
                text.len_chars()
            ),
        })
    }

    fn restored(
        &mut self,
        phase: &'static str,
        version: u64,
        text: &Rope,
        restored: Restored,
    ) -> Result<(), Drift> {
        self.observe(version, text, None, phase)?;
        // 同一份原文上可以先移动再编辑。这里只检查原始选择落在合法位置，
        // 具体的方向、落点和对象身份仍由独立验收例检查。
        for selection in std::iter::once(restored.selection).chain(restored.extra) {
            for at in [selection.anchor, selection.head] {
                if at > text.len_chars()
                    || (at > 0
                        && text.get_char(at - 1) == Some('\r')
                        && text.get_char(at) == Some('\n'))
                {
                    return Err(Drift {
                        kind: Kind::History("历史选区"),
                        step: None,
                        detail: format!(
                            "{phase}到历史位置 {version} 时，选择 {selection:?} 越界或拆开了 CRLF"
                        ),
                    });
                }
            }
        }
        Ok(())
    }

    /// 只在最后一帧和重排对照完成后调用。直接在原文副本上走完整个栈，
    /// 不给应用发送额外按键，也不改变后续动作的分组。最后还原原来的栈位置。
    pub(super) fn verify(mut self, history: &mut History, mut text: Rope) -> Result<(), Drift> {
        let current = history.version();
        self.observe(current, &text, None, "最终版本")?;
        while let Some(before) = history.undo(&mut text) {
            self.restored("撤销", history.version(), &text, before)?;
        }
        // 样例文件和回放步数均有界，不应触发 64 MiB 历史回收。
        if history.version() != 0 {
            return Err(Drift {
                kind: Kind::History("初始版本"),
                step: None,
                detail: format!("未回到初稿，最早可达历史位置为 {}", history.version()),
            });
        }
        while let Some(after) = history.redo(&mut text) {
            self.restored("重做", history.version(), &text, after)?;
        }
        // 序列可能恰好停在一次撤销上。也要验证此时栈顶尚未重做的操作。
        while history.version() != current {
            let Some(before) = history.undo(&mut text) else {
                return Err(Drift {
                    kind: Kind::History("还原版本"),
                    step: None,
                    detail: format!("重做后无法回到历史位置 {current}"),
                });
            };
            self.restored("还原", history.version(), &text, before)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_core::{Change, EditKind, Selection, Transaction};

    fn exchange(old: &str, new: &str, at: usize) -> History {
        let mut history = History::default();
        history.push(Transaction::new(
            vec![Change {
                start: 0,
                removed: old.into(),
                inserted: new.into(),
            }],
            Selection::point(at),
            Selection::point(1),
            EditKind::Other,
        ));
        history
    }

    #[test]
    fn history_audit_rejects_corrupted_bytes_in_both_directions_and_invalid_carets() {
        for (old, new, at, reason) in [
            ("错", "乙", 1, "撤销"),
            ("甲", "错", 1, "重做"),
            ("甲", "乙", 2, "历史选区"),
            ("甲", "乙", 9, "历史选区"),
        ] {
            let journal = Journal::opened(&Rope::from_str("甲\r\n文"));
            let mut history = exchange(old, new, at);
            let error = journal
                .verify(&mut history, Rope::from_str("乙\r\n文"))
                .expect_err("坏记录应在读回时失败");
            assert_eq!(error.kind, Kind::History(reason));
        }
    }

    #[test]
    fn history_audit_checks_redo_tail_and_preserves_the_stopping_point() {
        let first = Rope::from_str("甲");
        let mut history = exchange("甲", "乙", 1);
        let mut current = Rope::from_str("乙");
        let mut journal = Journal::opened(&first);
        assert!(journal.observe(1, &current, Some(1), "写入").is_ok());
        history.undo(&mut current).unwrap();
        assert!(journal.verify(&mut history, current.clone()).is_ok());
        assert_eq!(history.version(), 0);
        assert!(history.redo_origin().is_some());
        let mut wrong = Journal::opened(&first);
        assert!(
            wrong
                .observe(1, &Rope::from_str("错"), Some(1), "写入")
                .is_ok()
        );
        let drift = wrong.verify(&mut history, current).unwrap_err();
        assert_eq!(drift.kind, Kind::History("重做"));
    }
}
