//! 无语法标记（纯净写作）编辑内核：在保留 Markdown 纯文本（`ropey::Rope`）为唯一数据源的前提下，
//! 将块级前缀、行内定界符、链接地址与公式源码对用户完全透明化，提供光标跨越、边界样式维持与
//! 跨边界均衡删改能力。

mod caret;
mod edit;
mod spans;
#[cfg(test)]
mod tests;

pub use caret::{PendingMarks, SeamlessState, plan_horizontal_move, plan_settle_caret};
pub use edit::{
    FormatToggleOutcome, plan_backspace, plan_delete, plan_format_toggle, plan_insert,
    plan_link_edit, plan_link_unlink, plan_math_edit,
};
pub(crate) use spans::trailing_with_reference;
pub use spans::{
    HiddenKind, HiddenSpan, LeafAnalysis, LinkSpan, MarkSpan, MathSpan, analyze_leaf,
    trailing_closing_syntax_end,
};
