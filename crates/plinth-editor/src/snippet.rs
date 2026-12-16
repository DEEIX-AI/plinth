//! 片段会话的编辑跟踪与撤销边界。
/// 一处按应用顺序记录的字符修改。
#[derive(Clone, Copy)]
pub struct Edit {
    /// 修改开始的位置。
    pub start: usize,
    /// 删除的字符数。
    pub removed: usize,
    /// 插入的字符数。
    pub inserted: usize,
}

impl crate::Document {
    /// 开始或结束记录片段所需的编辑，清空先前的记录。
    pub fn track_snippet_edits(&mut self, track: bool) {
        self.snippet_edits = track.then(Vec::new);
    }

    /// 取出上次读取之后按应用顺序发生的编辑。
    pub fn take_snippet_edits(&mut self) -> Vec<Edit> {
        self.snippet_edits
            .as_mut()
            .map_or_else(Vec::new, std::mem::take)
    }

    /// 插入片段，并使其成为独立的撤销单元。
    pub fn apply_snippet_insertion(&mut self, transaction: plinth_core::Transaction) {
        self.history.seal();
        self.apply(transaction);
        self.history.seal();
    }

    /// 当前文本在撤销栈中的版本。
    pub fn snippet_undo_version(&self) -> u64 {
        self.history.version()
    }
}
