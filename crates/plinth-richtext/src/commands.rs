//! 结构化编辑命令与按键意图路由。
//!
//! 本模块中的所有命令均基于只读原文（[`Rope`]）、解析结构（[`Markdown`]）与当前选区计算，
//! 输出纯数据编辑方案（[`EditPlan`]、[`EnterPlan`]、[`BackspaceAction`] 等），不直接依赖宿主应用或
//! 编辑器状态，从而可在无界面环境中独立运行与验证。

use std::{borrow::Cow, ops::Range};

use plinth_core::{Change, EditKind, LineEnding, Selection, Transaction};
use plinth_markdown::{
    Align, Markdown,
    cells::{self, Change as TableChange},
    enter::{self, Action, NextLine},
};
use ropey::Rope;

use crate::{ByteOffset, ByteRange, CharOffset, CharRange, mapping::LiveLeaf};

mod decision;
mod definitions;
mod fenced;
mod footnotes;
mod list_shift;
use list_shift::{ListShift, list_shift};
pub use list_shift::{plan_list_shift, plan_list_shift_in};
mod structure;
use crate::mapping::CONTEXT_BYTES;
pub(crate) use structure::lines_above;
use structure::{context_start_line, item_path_in_line, outer_level_known};
pub use structure::{
    has_rule_marker, heading_input_start, heading_input_start_with_leaf, item_path_at,
    rule_input_candidate,
};
mod list_boundary;
pub(crate) use list_boundary::list_paragraph_gap;
mod stage3;
mod table_navigation;
mod trigger;
mod writing;
use crate::mapping::{Fenced, SourceBridge, fenced_lines, leaf_at_or_before, line_end, line_text};
pub use decision::{DeleteDecision, DeleteOptions, KeyContext, KeyPlan};
pub use fenced::*;
pub use footnotes::{plan_insert_footnote, plan_live_footnote};
pub use stage3::*;
pub use table_navigation::*;
pub use trigger::*;
pub use writing::*;

/// 实时编辑预览中可由内核识别的平台无关按键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveKey {
    /// 左方向键。
    ArrowLeft,
    /// 右方向键。
    ArrowRight,
    /// 上方向键。
    ArrowUp,
    /// 下方向键。
    ArrowDown,
    /// 向上翻页。
    PageUp,
    /// 向下翻页。
    PageDown,
    /// 行首键。
    Home,
    /// 行尾键。
    End,
    /// 回车键。
    Enter,
    /// 退格键。
    Backspace,
    /// 向前删除键。
    Delete,
    /// Tab 键。
    Tab,
    /// 取消当前操作。
    Escape,
    /// 空格键。
    Space,
    /// 普通字符键。
    Char(char),
}

/// 实时编辑按键的修饰键与平台上下文。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LiveKeyModifiers {
    /// 主命令键（macOS 为 ⌘，其他平台为 Ctrl）。
    pub cmd: bool,
    /// Shift 键。
    pub shift: bool,
    /// Alt / Option 键。
    pub alt: bool,
    /// 当前是否运行在 macOS 平台（决定 ⌘← / ⌘→ 是否映射为显示行首尾）。
    pub macos: bool,
}

/// 当前显示行中的目的地，与折行处光标属于上一行还是下一行无关。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEdge {
    /// 行首。
    Start,
    /// 行尾。
    End,
}

/// 内核对实时编辑按键的语义路由结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveKeyAction {
    /// 移到当前显示行的开头或末尾。
    LineEdge(LineEdge),
    /// 在已闭合的围栏代码块或公式块之后另起一段。
    LeaveFenced,
    /// 在表格之后另起一段（⌘⇧↩ 退出表格）。
    LeaveTable,
    /// 执行表格结构工具命令（如 `"row"`、`"delete-row"`）。
    TableTool(&'static str),
    /// 切换表格单元格，若不在表格中则回退到列表项缩进调整。
    TabOrListShift {
        /// 是否反向（⇧Tab）。
        reverse: bool,
    },
    /// 正文、表格或围栏中的回车键（不带 Shift 时先尝试表格下行）。
    Enter {
        /// 是否按住 Shift（段内硬换行）。
        shift: bool,
    },
    /// 退格键。
    Backspace,
    /// 向前删除键。
    Delete,
    /// 水平方向移动（跳过隐藏块标记与折叠分隔行）。
    Horizontal {
        /// 为真时向右，为假时向左。
        right: bool,
    },
    /// 空格触发的输入规则。
    SpaceRule,
    /// 反引号或波浪号触发的围栏自动闭合规则。
    FenceChar(char),
    /// 行内成对定界符（`*` / `_` / `$`）触发的自动配对或跳过规则。
    InlinePair(char),
    /// 竖直方向按显示行或翻页移动。
    Vertical {
        /// 为真时向下，为假时向上。
        down: bool,
        /// 为真时翻页，为假时逐行移动。
        page: bool,
    },
}

/// 根据按键、修饰键与光标是否位于表格中，路由到统一的实时编辑语义动作。
pub fn route_live_key(
    key: LiveKey,
    mods: LiveKeyModifiers,
    in_table: bool,
) -> Option<LiveKeyAction> {
    if mods.macos && mods.cmd && !mods.alt {
        match key {
            LiveKey::ArrowLeft => return Some(LiveKeyAction::LineEdge(LineEdge::Start)),
            LiveKey::ArrowRight => return Some(LiveKeyAction::LineEdge(LineEdge::End)),
            _ => {}
        }
    }
    if mods.cmd && !mods.alt {
        if key == LiveKey::Enter {
            if in_table && mods.shift {
                return Some(LiveKeyAction::LeaveTable);
            }
            if !mods.shift {
                return Some(if in_table {
                    LiveKeyAction::TableTool("row")
                } else {
                    LiveKeyAction::LeaveFenced
                });
            }
        }
        if in_table && mods.shift && key == LiveKey::Backspace {
            return Some(LiveKeyAction::TableTool("delete-row"));
        }
        return None;
    }
    if mods.alt {
        return None;
    }
    match key {
        LiveKey::Tab => Some(LiveKeyAction::TabOrListShift {
            reverse: mods.shift,
        }),
        LiveKey::Enter => Some(LiveKeyAction::Enter { shift: mods.shift }),
        LiveKey::Backspace => Some(LiveKeyAction::Backspace),
        LiveKey::Delete => Some(LiveKeyAction::Delete),
        LiveKey::Home => Some(LiveKeyAction::LineEdge(LineEdge::Start)),
        LiveKey::End => Some(LiveKeyAction::LineEdge(LineEdge::End)),
        LiveKey::ArrowLeft => Some(LiveKeyAction::Horizontal { right: false }),
        LiveKey::ArrowRight => Some(LiveKeyAction::Horizontal { right: true }),
        LiveKey::Space | LiveKey::Char(' ') if !mods.shift => Some(LiveKeyAction::SpaceRule),
        LiveKey::Char(ch @ ('`' | '~')) => Some(LiveKeyAction::FenceChar(ch)),
        LiveKey::Char(ch @ ('*' | '_' | '$')) => Some(LiveKeyAction::InlinePair(ch)),
        LiveKey::ArrowUp => Some(LiveKeyAction::Vertical {
            down: false,
            page: false,
        }),
        LiveKey::ArrowDown => Some(LiveKeyAction::Vertical {
            down: true,
            page: false,
        }),
        LiveKey::PageUp => Some(LiveKeyAction::Vertical {
            down: false,
            page: true,
        }),
        LiveKey::PageDown => Some(LiveKeyAction::Vertical {
            down: true,
            page: true,
        }),
        LiveKey::Escape | LiveKey::Space | LiveKey::Char(_) => None,
    }
}

/// 一次富文本编辑命令产出的原子文本替换方案。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditPlan {
    /// 需要替换的文档字符范围。
    pub replace: Range<usize>,
    /// 插入的新文本（统一以 `\n` 表示换行，由宿主按文档行尾风格写入）。
    pub insert: String,
    /// 替换完成后的目标选区（字符偏移）。
    pub selection: Selection,
    /// 是否按整段粘贴方式写入（避免触发单字符括号/引号自动配对）。
    pub paste: bool,
    /// 是否在重排时触发块滑动过渡动画。
    pub slide: bool,
}

/// 纯插入的逆操作。结构末尾和用户按回车的位置可能分处两行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParagraphRetraction {
    /// 只撤回实际插入的文本。
    pub inserted: CharRange,
    /// 还原插入前的选区，和历史撤销的落点一致。
    pub restore: Selection,
}

impl ParagraphRetraction {
    /// 只认同一插入点刚写出的「换行、可选引用前缀、换行、内容列」。
    /// 末尾另补了换行、曾替换原文或光标另有落点时，沿用普通空行的规则。
    fn item_gap(&self, rope: &Rope, selection: Selection, line: usize) -> Option<Range<usize>> {
        let range = CharOffset::raw_range(&self.inserted);
        if selection != Selection::point(range.end)
            || self.restore != Selection::point(range.start)
            || range.end != line_end(rope, line)
            || range.start >= range.end
            || rope.char_to_line(range.start) + 2 != line
            || !rope
                .slice(range.clone())
                .chars()
                .all(|c| matches!(c, '\r' | '\n' | ' ' | '\t' | '>'))
        {
            return None;
        }
        Some(range)
    }
}

/// 正文回车的编辑规划结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnterPlan {
    /// 以下两个范围均相对于编辑前的原文。
    pub replace: CharRange,
    /// 空列表项退层时，先前位置上需要移除的空项及换行。
    pub remove_before: Option<CharRange>,
    /// 直接写入原文的完整文本，只有新生成的部分使用文档行尾风格。
    pub text: String,
    /// 编辑后的光标位置。
    pub caret: CharOffset,
    /// 编辑后需要保留的可写行首。布局根据前一行区分段首与显式续行。
    pub paragraph_starts: Vec<CharOffset>,
    /// 紧接着按退格可整段收回的范围，相对于编辑后的原文。
    pub retract: Option<CharRange>,
}

/// 在拼接原文和计算落点前一次性确定新文本的行尾。
fn generated_text(text: String, crlf: bool) -> String {
    if crlf {
        text.replace('\n', "\r\n")
    } else {
        text
    }
}

impl EnterPlan {
    /// 在块的原文末尾新建独立段落。同步记录可写行首和可收回的换行，
    /// 供退出表格、围栏、选中的分隔线或文末非正文块时复用。
    pub fn after_block(end: CharOffset, crlf: bool) -> Self {
        Self::insert_paragraph(end.0, enter::Plan::paragraph().edit.text, crlf)
    }

    fn after_container(end: usize, margin: &str, crlf: bool) -> Self {
        if margin.is_empty() {
            return Self::after_block(CharOffset(end), crlf);
        }
        let text = format!("\n{}\n{margin}", margin.trim_end());
        let mut plan = Self::insert_paragraph(end, text, crlf);
        plan.paragraph_starts[0] = CharOffset(plan.caret.0 - margin.chars().count());
        plan
    }

    fn insert_paragraph(end: usize, text: String, crlf: bool) -> Self {
        let text = generated_text(text, crlf);
        let caret = CharOffset(end + text.chars().count());
        Self {
            replace: CharOffset::range(end..end),
            remove_before: None,
            text,
            caret,
            paragraph_starts: vec![caret],
            retract: Some(CharOffset(end)..caret),
        }
    }

    /// 将规划好的文本与落点一起写入单个原子 [`Transaction`]。
    pub fn into_transaction(self, rope: &Rope, before: Selection) -> Transaction {
        let mut changes = vec![Change {
            start: self.replace.start.0,
            removed: rope.slice(CharOffset::raw_range(&self.replace)).to_string(),
            inserted: self.text,
        }];
        if let Some(range) = self.remove_before {
            changes.push(Change {
                start: range.start.0,
                removed: rope.slice(CharOffset::raw_range(&range)).to_string(),
                inserted: String::new(),
            });
        }
        Transaction::new(
            changes,
            before,
            Selection::point(self.caret.0),
            EditKind::Other,
        )
    }
}

/// 退格键在可编辑 Markdown 中的决策结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackspaceAction {
    /// 消费按键但不修改文本（例如光标已在属性区后正文起点或空块边界）。
    Consume,
    /// 仅移动光标（例如前一块是代码块或表格时，移到其内容末尾而不合并）。
    MoveCaret(usize),
    /// 用指定文本替换给定字符范围，并将光标落于替换后末尾（若 `caret` 指定则落于指定位置）。
    Replace {
        /// 要替换的文档字符范围。
        range: Range<usize>,
        /// 替换文本。
        insert: String,
        /// 替换后显式指定的光标字符位置；为 `None` 时留在插入文本末尾。
        caret: Option<usize>,
    },
}

/// 向前删除键（Delete）在可编辑 Markdown 中的决策结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteAction {
    /// 消费按键但不修改文本（例如围栏边界保护）。
    Consume,
    /// 仅移动光标到下一非正文块起点。
    MoveCaret(usize),
    /// 删除给定字符范围以合并下一正文块。
    Delete(Range<usize>),
}

/// 规划围栏代码块或公式块之后另起一段（⌘↩ 退出围栏）。
pub fn plan_leave_fenced(rope: &Rope, fenced: &Fenced, crlf: bool) -> Option<EnterPlan> {
    if !fenced.closed {
        return None;
    }
    let end = line_end(rope, fenced.last);
    let margin = fenced::fence_margin(rope, fenced);
    // Explicit exit leaves a standalone quote. Preserve list continuation
    // indentation, including the quote enclosing a list.
    if enter::margins(&margin).0 == margin.len() {
        return Some(EnterPlan::after_block(CharOffset(end), crlf));
    }
    Some(EnterPlan::after_container(end, &margin, crlf))
}

/// 规划在表格之后另起一段（⌘⇧↩ 退出表格）。
pub fn plan_leave_table(rope: &Rope, leaf: &LiveLeaf, crlf: bool) -> Option<EnterPlan> {
    if !leaf.kind.is_table() {
        return None;
    }
    let end_byte = leaf.leaf.end.min(rope.len_bytes());
    let start_byte = leaf.leaf.start.min(end_byte);
    let slice = rope.byte_slice(start_byte..end_byte).to_string();
    let trimmed_end = start_byte + slice.trim_end_matches(['\r', '\n']).len();
    let last_line = rope.byte_to_line(trimmed_end);
    let end = line_end(rope, last_line);
    let layout = cells::TableLayout::new(leaf.parse_options, slice.lines().nth(1)?);
    Some(EnterPlan::after_container(end, layout.margin(), crlf))
}

/// 规划在文档末尾非正文块（代码块、表格、分隔线等）之后按 ↓ 时另起一段。
///
/// 文档为空或已以换行符结束时返回 `None`（光标可直接移到末尾空行）。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn plan_append_paragraph(
    rope: &Rope,
    end_prose: Option<bool>,
    open_fence: bool,
    crlf: bool,
) -> Option<EnterPlan> {
    let chars = rope.len_chars();
    if chars == 0 || rope.char(chars - 1) == '\n' || end_prose != Some(false) || open_fence {
        return None;
    }
    Some(EnterPlan::after_block(CharOffset(chars), crlf))
}

/// 在文末虚拟行上按回车。原有的虚拟段和新行一次写入、一起撤销。
pub fn plan_virtual_tail_enter(rope: &Rope, selection: Selection, crlf: bool) -> Option<EnterPlan> {
    let (end, mut prefix) = plan_open_paragraph_below_body(rope, selection)?;
    let first = end + writing::chars_in(&prefix, prefix.len(), crlf);
    prefix.push('\n');
    let mut plan = EnterPlan::insert_paragraph(end, prefix, crlf);
    plan.paragraph_starts.insert(0, CharOffset(first));
    plan.retract = None;
    Some(plan)
}

/// 规划单击正文下方空白时在文末打开一个可编辑空段；无需插入时返回 `None`。
///
/// 返回 `(插入起点字符偏移, 要插入的换行文本)`。
pub fn plan_open_paragraph_below_body(
    rope: &Rope,
    selection: Selection,
) -> Option<(usize, String)> {
    let chars = rope.len_chars();
    if selection != Selection::point(chars) {
        return None;
    }
    if crate::mapping::in_fence(rope.lines())
        && let Some(ending) =
            plinth_markdown::blocks::close_fence_before_paragraph(&rope.to_string(), "\n")
    {
        return Some((chars, ending));
    }
    let last = rope.len_lines().checked_sub(1)?;
    let blank = |line| rope.line(line).chars().all(char::is_whitespace);
    let ending = if blank(last) {
        if last == 0 || blank(last - 1) {
            return None;
        }
        "\n"
    } else {
        "\n\n"
    };
    Some((chars, ending.to_owned()))
}

/// 将 `old` 替换为 `new` 时，只切出首尾不同的最小变更段，生成对应的 [`EditPlan`]。
pub fn diff_replace_plan(
    rope: &Rope,
    start_byte: usize,
    old: &str,
    new: &str,
    caret_byte: usize,
    slide: bool,
) -> EditPlan {
    let prefix = old
        .char_indices()
        .zip(new.chars())
        .find(|((_, a), b)| a != b)
        .map_or(old.len().min(new.len()), |((i, _), _)| i);
    let suffix = old[prefix..]
        .chars()
        .rev()
        .zip(new[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();
    let a = rope.byte_to_char(start_byte + prefix);
    let b = rope.byte_to_char(start_byte + old.len() - suffix);
    let insert = new[prefix..new.len() - suffix].to_owned();
    let caret_char =
        rope.byte_to_char(start_byte) + new[..caret_byte.min(new.len())].chars().count();
    EditPlan {
        replace: a..b,
        insert,
        selection: Selection::point(caret_char),
        paste: false,
        slide,
    }
}

fn parse_table_change(op: &str) -> Option<TableChange> {
    if let Some(at) = op.strip_prefix("insert-row:") {
        return at.parse::<usize>().ok().map(TableChange::InsertRowAt);
    }
    if let Some(at) = op.strip_prefix("insert-col:") {
        return at.parse::<usize>().ok().map(TableChange::InsertColumnAt);
    }
    if let Some(at) = op.strip_prefix("move-row-to:") {
        return at.parse::<usize>().ok().map(TableChange::MoveRowTo);
    }
    if let Some(at) = op.strip_prefix("move-col-to:") {
        return at.parse::<usize>().ok().map(TableChange::MoveColumnTo);
    }
    Some(match op {
        "row-above" => TableChange::RowAbove,
        "row" => TableChange::RowBelow,
        "column-left" => TableChange::ColumnLeft,
        "column" => TableChange::ColumnRight,
        "delete-row" => TableChange::DeleteRow,
        "delete-column" => TableChange::DeleteColumn,
        "move-row-up" => TableChange::MoveRowUp,
        "move-row-down" => TableChange::MoveRowDown,
        "move-col-left" => TableChange::MoveColumnLeft,
        "move-col-right" => TableChange::MoveColumnRight,
        "sort-asc" => TableChange::SortColumn { ascending: true },
        "sort-desc" => TableChange::SortColumn { ascending: false },
        "left" => TableChange::Align(Align::Left),
        "center" => TableChange::Align(Align::Center),
        "right" => TableChange::Align(Align::Right),
        "none" => TableChange::Align(Align::None),
        _ => return None,
    })
}

/// 规划表格工具栏操作（增删行列、移动、排序、对齐、删除整表）。
pub fn plan_table_tool(
    rope: &Rope,
    leaf: &LiveLeaf,
    caret_byte: usize,
    op: &str,
) -> Option<EditPlan> {
    if !leaf.kind.is_table() {
        return None;
    }
    let range = leaf.leaf.start..leaf.leaf.end.min(rope.len_bytes());
    let text = rope.byte_slice(range.clone()).to_string();
    if op == "delete" {
        let end = text.trim_end().len();
        let new = text[end..].trim_start_matches('\n').to_owned();
        return Some(diff_replace_plan(rope, range.start, &text, &new, 0, true));
    }
    let change = parse_table_change(op)?;
    let (new, at) = cells::change(
        leaf.parse_options,
        &text,
        caret_byte.saturating_sub(range.start),
        change,
    )?;
    Some(diff_replace_plan(rope, range.start, &text, &new, at, true))
}

/// 按视觉行列坐标 `(row, col)` 规划表格修改（用于悬停手柄与行列菜单操作）。
pub fn plan_table_op(
    opts: plinth_markdown::ParseOptions,
    rope: &Rope,
    table_range: Range<usize>,
    row: usize,
    col: usize,
    op: &str,
) -> Option<EditPlan> {
    let range = table_range.start..table_range.end.min(rope.len_bytes());
    if range.start >= range.end {
        return None;
    }
    let text = rope.byte_slice(range.clone()).to_string();
    if op == "delete" {
        let end = text.trim_end().len();
        let new = text[end..].trim_start_matches('\n').to_owned();
        return Some(diff_replace_plan(rope, range.start, &text, &new, 0, true));
    }
    let change = parse_table_change(op)?;
    let (new, at) = cells::change_at(opts, &text, row, col, change)?;
    Some(diff_replace_plan(rope, range.start, &text, &new, at, true))
}

/// 清空表格矩形选区 `rows × cols` 内的单元格内容并保留表格边框结构。
pub fn plan_clear_cells(
    opts: plinth_markdown::ParseOptions,
    rope: &Rope,
    table_range: Range<usize>,
    rows: std::ops::RangeInclusive<usize>,
    cols: std::ops::RangeInclusive<usize>,
) -> Option<EditPlan> {
    let range = table_range.start..table_range.end.min(rope.len_bytes());
    if range.start >= range.end {
        return None;
    }
    let text = rope.byte_slice(range.clone()).to_string();
    let (new, at) = cells::clear_cells(opts, &text, rows, cols)?;
    Some(diff_replace_plan(rope, range.start, &text, &new, at, true))
}

/// 规划表格单元格内 ⇧↩ 插入 `<br>` 软换行（仅限单个非分隔单元格内部）。
pub fn plan_table_line_break(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
) -> Option<EditPlan> {
    table_edit_context(rope, leaf, selection)?;
    let from = selection.from();
    Some(EditPlan {
        replace: selection.range(),
        insert: "<br>".to_owned(),
        selection: Selection::point(from + 4),
        paste: false,
        slide: false,
    })
}

/// Encode ordinary text pasted into a single table cell without changing its row or columns.
pub fn plan_table_paste(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    content: &str,
) -> Option<String> {
    plan_table_paste_at(rope, leaf, selection, content, content.len()).map(|(text, _)| text)
}

/// 光标跟随原始 UTF-8 边界。转义竖线、把换行写成 <br> 后仍停在同一个字旁边。
pub fn plan_table_paste_at(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    content: &str,
    cursor_byte: usize,
) -> Option<(String, usize)> {
    content.get(..cursor_byte)?;
    let (line, from, to) = table_edit_context(rope, leaf, selection)?;
    let escaped = line[..from]
        .bytes()
        .rev()
        .take_while(|&b| b == b'\\')
        .count()
        % 2
        != 0;
    let (mut encoded, trailing_escape, at) = encode_table_text_at(content, escaped, cursor_byte);
    if trailing_escape && line[to..].starts_with('|') {
        // Keep an unescaped trailing backslash from escaping the existing cell separator.
        encoded.push(' ');
    }
    // 末尾的保护空格不属于用户的文字。
    Some((encoded, at))
}

fn encode_table_text(content: &str, escaped: bool) -> (String, bool) {
    let (text, trailing, _) = encode_table_text_at(content, escaped, content.len());
    (text, trailing)
}

fn encode_table_text_at(
    content: &str,
    mut escaped: bool,
    cursor_byte: usize,
) -> (String, bool, usize) {
    let mut encoded = String::with_capacity(content.len());
    let mut cursor = 0;
    let mut chars = content.char_indices().peekable();
    while let Some((offset, ch)) = chars.next() {
        match ch {
            '\r' => {
                chars.next_if(|&(_, next)| next == '\n');
                encoded.push_str("<br>");
            }
            '\n' => encoded.push_str("<br>"),
            '|' if !escaped => encoded.push_str("\\|"),
            _ => encoded.push(ch),
        }
        escaped = ch == '\\' && !escaped;
        if offset < cursor_byte {
            cursor = encoded.len();
        }
    }
    (encoded, escaped, cursor)
}

/// 单元格内的选区可原位替换。跨列、跨行及分隔行都不属于单个可编辑区域。
pub fn selection_in_table_cell(rope: &Rope, leaf: &LiveLeaf, selection: Selection) -> bool {
    table_edit_context(rope, Some(leaf), selection).is_some()
}

fn table_edit_context(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
) -> Option<(String, usize, usize)> {
    let leaf = leaf.filter(|l| l.kind.is_table())?;
    let (from, to) = (selection.from(), selection.to());
    if to > rope.len_chars() {
        return None;
    }
    let line = rope.char_to_line(from);
    if rope.char_to_line(to) != line {
        return None;
    }
    let start = rope.line_to_byte(line);
    let end_byte = rope.char_to_byte(line_end(rope, line));
    if end_byte < leaf.leaf.start || start > leaf.leaf.end {
        return None;
    }
    let text = line_text(rope, line);
    let a = (rope.char_to_byte(from) - start).min(text.len());
    let b = (rope.char_to_byte(to) - start).min(text.len());
    table_row_cells(rope, &leaf.leaf, leaf.parse_options, line, &text)
        .into_iter()
        .find(|c| c.segment.start <= a && b <= c.segment.end)?;
    Some((text, a, b))
}

/// 规划正文中的回车（另起一段、列表续项、空项退层、⇧↩ 硬换行、有序列表顺延重编号）。
pub fn plan_enter(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    operation_range: Option<Range<usize>>,
    shift: bool,
    line_ending: LineEnding,
) -> Option<EnterPlan> {
    plan_enter_after(
        EnterContext {
            rope,
            leaf,
            source: None,
        },
        selection,
        operation_range,
        shift,
        line_ending,
        None,
    )
}

struct EnterContext<'a> {
    rope: &'a Rope,
    leaf: Option<&'a LiveLeaf>,
    source: Option<&'a crate::mapping::SourceBridge<'a>>,
}

impl EnterContext<'_> {
    /// 反选时光标端未必包含选区末尾。是否需要额外空行取决于被替换
    /// 区间右侧的原文。同段续行已带换行，不能按另一个块重复补间距。
    fn continues(&self, end: usize, next: usize, replacing_end: bool) -> bool {
        let next_byte = self.rope.line_to_byte(next);
        if replacing_end && let Some(source) = self.source {
            return source.prose_range(end).is_some_and(|r| next_byte < r.end);
        }
        self.leaf
            .is_some_and(|leaf| leaf.leaf.contains(&end) && next_byte < leaf.leaf.end)
    }
}

fn plan_enter_after(
    context: EnterContext<'_>,
    selection: Selection,
    operation_range: Option<Range<usize>>,
    shift: bool,
    line_ending: LineEnding,
    previous: Option<&ParagraphRetraction>,
) -> Option<EnterPlan> {
    let (rope, leaf) = (context.rope, context.leaf);
    let chars = rope.len_chars();
    let op_range = operation_range.unwrap_or_else(|| selection.range());
    let (from, to) = (op_range.start.min(chars), op_range.end.min(chars));
    let (from, to) = (rope.char_to_byte(from), rope.char_to_byte(to));
    let from_line = rope.byte_to_line(from);
    let to_line = rope.byte_to_line(to);
    let start = rope.line_to_byte(from_line);
    let before = rope.byte_slice(start..from).to_string();
    let rest = line_text(rope, to_line);
    let after = rest[(to - rope.line_to_byte(to_line)).min(rest.len())..].to_owned();
    // 首行有四格额外缩进时，旧快照可能仍指向代码，或尚未包含这一行。
    // 在独立行末依据当前原文返回父项；不改写已有代码，也不拆开多行代码。
    const MIN_ITEM_CODE_INDENT: usize = 2 + 4; // 最短列表前缀加代码缩进
    if !shift
        && from == to
        && selection.is_empty()
        && after.is_empty()
        && from == rope.char_to_byte(selection.head.min(chars))
        && enter::margin_columns(&before).1 >= MIN_ITEM_CODE_INDENT
        && let Some(margin) = enter::indented_item_margin(
            &before,
            lines_above(rope, from_line).iter().map(String::as_str),
        )
        && (to_line + 1 >= rope.len_lines()
            || enter::margin_columns(&line_text(rope, to_line + 1)).1
                < enter::margin_columns(&margin).1 + 4)
    {
        return Some(EnterPlan::after_container(
            rope.byte_to_char(from),
            &margin,
            line_ending == LineEnding::CrLf,
        ));
    }
    if leaf.is_some_and(|l| !l.kind.is_prose()) {
        return None;
    }
    if from_line == to_line {
        if let Some((ctx, still_open)) = crate::context::block_at(rope, from_line, leaf) {
            let closing_fence_end = ctx != crate::context::CursorContext::Frontmatter
                && !still_open
                && !shift
                && from == to
                && after.is_empty();
            if !closing_fence_end {
                return None;
            }
        }
    } else if leaf.is_none_or(|l| !l.fresh || !l.leaf.contains(&from)) {
        let body_start = match crate::context::frontmatter_end_line(rope) {
            Some(end) if from_line <= end => return None,
            Some(end) => end + 1,
            None => 0,
        };
        let mut scanner = crate::context::BlockScanner::default();
        for row_idx in body_start..=to_line.min(rope.len_lines().saturating_sub(1)) {
            let text = line_text(rope, row_idx);
            if scanner.scan(&text).is_some() && row_idx >= from_line {
                return None;
            }
        }
    }

    let enter::Plan {
        edit,
        trailing,
        action,
    } = if shift {
        enter::Plan::new(enter::hard_break(&before), Action::LineBreak)
    } else if before.is_empty() && after.is_empty() {
        enter::Plan::paragraph()
    } else if from_line == 0
        && from == to
        && after.is_empty()
        && enter::quote_prefix_bytes(&before, usize::MAX) == before.len()
        && let Some(exit) = enter::backspace(&before)
    {
        // 文首空引用没有上段需要隔开，保留外层并在原位继续写。
        let action = if exit.text.is_empty() {
            Action::ExitBlock
        } else {
            Action::ContinueBlock
        };
        enter::Plan::new(exit, action)
    } else {
        let next_line = to_line + 1;
        let next = if next_line >= rope.len_lines()
            || rope.line(next_line).chars().all(char::is_whitespace)
        {
            NextLine::BlankOrEnd
        } else if enter::list_prefix(&line_text(rope, next_line)).is_some() {
            NextLine::Block
        } else if context.continues(to, next_line, from != to && after.is_empty()) {
            NextLine::Continuation
        } else {
            NextLine::Block
        };
        let above = lines_above(rope, from_line);
        let rows = || above.iter().map(String::as_str);
        let plan = enter::plan(&before, &after, next, rows());
        if plan.action == Action::Outdent
            && enter::parse(&plan.edit.text).indent.is_empty()
            && let Some(item) = plinth_markdown::list_syntax::parse_list_line(&before)
            && !outer_level_known(from_line, item.quote_depth, rows())
        {
            // 允许正常换行并保留当前容器的原始空白，不能猜出一个顶层项。
            enter::Plan::new(
                enter::Edit {
                    before: 0,
                    after: 0,
                    text: format!("\n{}{}", item.quote, item.indent),
                },
                Action::LineBreak,
            )
        } else {
            plan
        }
    };

    // Only an empty insertion point can move. Keep all following children
    // before a paragraph that leaves their container.
    let following = || (to_line + 1..rope.len_lines()).map(|line| line_text(rope, line));
    let outdent =
        if selection.is_empty() && from == to && after.trim().is_empty() && edit.before > 0 {
            match action {
                Action::Outdent => {
                    enter::outdent_continuation_lines(&before, &edit.text, &after, following())
                }
                Action::ExitBlock | Action::ContinueBlock => {
                    enter::remaining_item_lines(&before, false, following())
                }
                Action::ListItem | Action::NewParagraph => {
                    enter::remaining_item_lines(&before, true, following())
                }
                _ => 0,
            }
        } else {
            0
        };
    let insert_line = to_line + outdent;
    let remove_before = (outdent > 0).then(|| {
        // 在「甲│¶¶  乙」连按两次回车。第二次把新项移到乙后，收回第一次
        // 插入的整个分隔。只删当前行会把甲和乙之间原有的两个换行变成三个。
        if action == Action::ListItem
            && let Some(previous) = previous
            && let Some(range) = previous.item_gap(rope, selection, to_line)
        {
            return range;
        }
        rope.byte_to_char(start)..rope.line_to_char(to_line + 1)
    });
    let (from, to) = if insert_line > to_line {
        let end = rope.char_to_byte(line_end(rope, insert_line));
        (end, end)
    } else {
        (from, to)
    };
    // 父项与子列表间已有空行时用它续项。空项之后再留空行会把子列表解析成顶层列表。
    let reuse_gap = action == Action::ListItem
        && selection.is_empty()
        && from_line == to_line
        && after.is_empty()
        && gap_before_children(rope, to_line + 1);
    let (a_byte, b_byte) = if remove_before.is_some() {
        (from, to)
    } else {
        let b = if reuse_gap {
            rope.char_to_byte(line_end(rope, to_line + 1))
        } else if edit.after > after.len() && to_line + 1 < rope.len_lines() {
            rope.line_to_byte(to_line + 1)
        } else {
            (to + edit.after).min(rope.len_bytes())
        };
        (from - edit.before, b)
    };
    let item = edit.text.rsplit('\n').next().unwrap_or_default();
    let below = (insert_line + 1..rope.len_lines()).map(|l| line_text(rope, l));
    let changes = if !matches!(action, Action::ListItem | Action::Outdent) {
        Vec::new()
    } else if insert_line == from_line && edit.before == 0 {
        enter::renumber_after_split(&before, item, below)
    } else {
        enter::renumber(item, below)
    };
    let prefix_len = item.chars().count();
    let mut text = edit.text;
    if remove_before.is_some() {
        text.insert(0, '\n');
    }
    let crlf = line_ending == LineEnding::CrLf;
    let caret_len = writing::chars_in(&text, text.len(), crlf);
    text.push_str(&trailing);
    let mut text = generated_text(text, crlf);
    let end_byte = append_numbering(rope, insert_line, b_byte, &mut text, changes);
    let (a, b) = (rope.byte_to_char(a_byte), rope.byte_to_char(end_byte));
    let caret = CharOffset(a + caret_len - remove_before.as_ref().map_or(0, Range::len));
    // 创建可见的空段和按一次退格撤回纯插入是两个不同的决定。
    let paragraph_start = match action {
        Action::NewParagraph => Some(CharOffset(caret.0 - prefix_len)),
        Action::ExitBlock => Some(caret),
        Action::ParagraphBefore => Some(CharOffset(a)),
        // 硬换行末尾还没有正文时，解析器不会产生下一行。登记实际行首，复用撤销和重做。
        Action::LineBreak if shift && after.trim().is_empty() => {
            // 引用前缀、列表缩进都属于容器，在源码行首登记同一个可写位置。
            text.rsplit_once('\n')
                .map(|(_, prefix)| CharOffset(caret.0 - prefix.chars().count()))
        }
        Action::ContinueBlock
        | Action::ListItem
        | Action::Outdent
        | Action::LineBreak
        | Action::SplitParagraph => None,
    };
    let retract = (action == Action::NewParagraph && a == b && selection.is_empty())
        .then(|| CharOffset(a)..CharOffset(a + text.chars().count()));
    Some(EnterPlan {
        replace: CharOffset::range(a..b),
        remove_before: remove_before.map(CharOffset::range),
        text,
        caret,
        paragraph_starts: paragraph_start.into_iter().collect(),
        retract,
    })
}

/// 规划围栏代码块或公式块中的退格键保护与拆块逻辑。
pub fn plan_fenced_backspace(
    rope: &Rope,
    fenced: &Fenced,
    caret_char: usize,
) -> Option<BackspaceAction> {
    let head = caret_char.min(rope.len_chars());
    let line = rope.char_to_line(head);
    let col = head - rope.line_to_char(line);
    let on_close = fenced.closed && line == fenced.last;
    let on_open = line == fenced.first && fenced.bare && col > 0;
    let at_start = line == fenced.first + 1 && col == 0;
    if !on_close && !on_open && !at_start {
        return None;
    }
    if fenced.empty {
        let range = rope.line_to_char(fenced.first)..line_end(rope, fenced.last);
        Some(BackspaceAction::Replace {
            range: range.clone(),
            insert: String::new(),
            caret: Some(range.start),
        })
    } else if on_close {
        Some(BackspaceAction::MoveCaret(line_end(rope, fenced.last - 1)))
    } else if on_open {
        let lines: Vec<String> = fenced.content.clone().map(|l| line_text(rope, l)).collect();
        let range = rope.line_to_char(fenced.first)..line_end(rope, fenced.last);
        Some(BackspaceAction::Replace {
            range: range.clone(),
            insert: lines.join("\n"),
            caret: Some(range.start),
        })
    } else {
        Some(BackspaceAction::Consume)
    }
}

/// 判断围栏代码块或公式块中的向前删除键（Delete）是否应被阻止以保护围栏结构。
pub fn fenced_delete_blocked(rope: &Rope, fenced: &Fenced, caret_char: usize) -> bool {
    let head = caret_char.min(rope.len_chars());
    let line = rope.char_to_line(head);
    let before_close = fenced.closed && line + 1 == fenced.last;
    head == line_end(rope, line) && (line == fenced.first || before_close)
}

/// 规划表格内的退格边界保护：禁止删穿 `|` 或分隔行，在左边界处回退至上一格末尾。
fn plan_table_backspace(
    leaf: &LiveLeaf,
    rope: &Rope,
    caret_char: usize,
) -> Option<BackspaceAction> {
    let caret = rope.char_to_byte(caret_char.min(rope.len_chars()));
    let line = rope.byte_to_line(caret);
    let start = rope.line_to_byte(line);
    let text = line_text(rope, line);
    let at = (caret - start).min(text.len());
    if at == 0 {
        return Some(BackspaceAction::Consume);
    }
    let row = table_row_cells(rope, &leaf.leaf, leaf.parse_options, line, &text);
    let Some(last) = row.last() else {
        return Some(BackspaceAction::Consume);
    };
    if at > last.segment.end {
        let target = rope.byte_to_char(start + last.content.end);
        return Some(BackspaceAction::MoveCaret(target));
    }
    let Some(col) = row.iter().position(|c| at <= c.segment.end) else {
        return Some(BackspaceAction::Consume);
    };
    let cell = &row[col];
    let left_guard = at <= cell.segment.start
        || (at == cell.segment.start + 1
            && text.as_bytes().get(cell.segment.start) == Some(&b' ')
            && (cell.content.is_empty() || cell.content.start == at));
    if !left_guard {
        return None;
    }
    if col > 0 {
        let prev = rope.byte_to_char(start + row[col - 1].content.end);
        Some(BackspaceAction::MoveCaret(prev))
    } else {
        Some(BackspaceAction::Consume)
    }
}

/// 规划表格内的向前删除边界保护：禁止删穿 `|` 或分隔行，在右边界处跳至下一格开头。
fn plan_table_delete(leaf: &LiveLeaf, rope: &Rope, caret_char: usize) -> Option<DeleteAction> {
    let caret = rope.char_to_byte(caret_char.min(rope.len_chars()));
    let line = rope.byte_to_line(caret);
    let start = rope.line_to_byte(line);
    let text = line_text(rope, line);
    let at = (caret - start).min(text.len());
    if at >= text.len() {
        return Some(DeleteAction::Consume);
    }
    let row = table_row_cells(rope, &leaf.leaf, leaf.parse_options, line, &text);
    let Some(first) = row.first() else {
        return Some(DeleteAction::Consume);
    };
    if at < first.segment.start {
        let target = rope.byte_to_char(start + first.content.start);
        return Some(DeleteAction::MoveCaret(target));
    }
    let Some(col) = row.iter().position(|c| at <= c.segment.end) else {
        return Some(DeleteAction::Consume);
    };
    let cell = &row[col];
    let right_guard = at >= cell.segment.end
        || (at + 1 == cell.segment.end
            && text.as_bytes().get(at) == Some(&b' ')
            && (cell.content.is_empty() || cell.content.end == at));
    if !right_guard {
        return None;
    }
    if col + 1 < row.len() {
        let next = rope.byte_to_char(start + row[col + 1].content.start);
        Some(DeleteAction::MoveCaret(next))
    } else {
        Some(DeleteAction::Consume)
    }
}

/// 续项和删项共享同一种替换。未改动的行尾与缩进直接从原文复制。
fn append_numbering(
    rope: &Rope,
    line: usize,
    mut end: usize,
    text: &mut String,
    changes: Vec<enter::NumberingEdit>,
) -> usize {
    for (i, range, replacement) in changes {
        let start = rope.line_to_byte(line + 1 + i);
        for chunk in rope.byte_slice(end..start + range.start).chunks() {
            text.push_str(chunk);
        }
        text.push_str(&replacement);
        end = start + range.end;
    }
    end
}

/// 规划正文中的退格键（移除块标记、跨空行合并上一段、遇代码块/表格时仅移光标）。
pub fn plan_backspace(
    rope: &Rope,
    parsed: Option<&Markdown>,
    leaf: Option<&LiveLeaf>,
    caret_char: usize,
    revision: u64,
    checked: Option<u64>,
) -> Option<BackspaceAction> {
    if let Some(leaf) = leaf.filter(|l| l.kind.is_table()) {
        return plan_table_backspace(leaf, rope, caret_char);
    }
    if leaf.is_some_and(|l| !l.kind.is_prose()) {
        return None;
    }
    if let Some(action) = stage3::plan_callout_backspace(rope, caret_char) {
        return Some(action);
    }
    let caret = rope.char_to_byte(caret_char.min(rope.len_chars()));
    let line = rope.byte_to_line(caret);
    if crate::context::block_at(rope, line, leaf).is_some() {
        return None;
    }
    let start = rope.line_to_byte(line);
    let text = line_text(rope, line);
    let at = (caret - start).min(text.len());
    let (before, after) = text.split_at(at);
    if after.is_empty()
        && line >= 2
        && before.ends_with([' ', '\t'])
        && enter::parse(before).rest.trim().is_empty()
        && enter::list_prefix(before).is_none()
        && enter::empty_item_paragraph(before, lines_above(rope, line).iter().map(String::as_str))
    {
        let prev = line_end(rope, line - 2);
        return Some(BackspaceAction::Replace {
            range: prev..caret_char,
            insert: String::new(),
            caret: Some(prev),
        });
    }
    // 只有分隔符左边是结构记号。逐个退掉多输入的空格后，才执行空项退格。
    if before.ends_with([' ', '\t'])
        && let Some(list) = plinth_markdown::list_syntax::parse_list_line(&text)
        && at > list.editing_start()
        && text[list.editing_start()..at]
            .bytes()
            .all(|b| matches!(b, b' ' | b'\t'))
    {
        return None;
    }
    let task = enter::backspace_empty_task(before, after);
    let keeps_indent = task.is_some();
    if let Some(edit) = task.or_else(|| enter::backspace(before)) {
        let a_byte = caret - edit.before;
        let b_byte = caret + edit.after;
        let a = rope.byte_to_char(a_byte);
        let mut stripped = before[..before.len() - edit.before].to_owned();
        stripped.push_str(&edit.text);
        if enter::list_prefix(before).is_some() && enter::list_prefix(&stripped).is_none() {
            let above = lines_above(rope, line);
            let rows = || above.iter().map(String::as_str);
            let paragraph = if after.is_empty() {
                enter::item_paragraph(before, rows())
            } else {
                None
            };
            if paragraph.is_none()
                && let Some(item) = plinth_markdown::list_syntax::parse_list_line(before)
                && item.indent_cols > 0
                && !outer_level_known(line, item.quote_depth, rows())
            {
                // 无法确认宿主时退一个字符，不整段剥除缩进。
                return None;
            }
            let delete_start = if paragraph.is_some() {
                rope.line_to_char(line)
            } else if !after.trim().is_empty()
                && prev_line_in_same_list(rope, parsed, revision, checked, line, before)
            {
                line_end(rope, line - 1)
            } else if keeps_indent {
                a
            } else {
                rope.byte_to_char(start + enter::margins(before).0)
            };
            let below = (line + 1..rope.len_lines()).map(|l| line_text(rope, l));
            let mut insert = paragraph.map_or_else(String::new, |s| {
                generated_text(s, LineEnding::detect(rope) == LineEnding::CrLf)
            });
            let destination = delete_start + insert.chars().count();
            let end = append_numbering(
                rope,
                line,
                b_byte,
                &mut insert,
                enter::renumber_after_removal(before, below),
            );
            return Some(BackspaceAction::Replace {
                range: delete_start..rope.byte_to_char(end),
                insert,
                caret: Some(destination),
            });
        }
        return Some(BackspaceAction::Replace {
            range: a..rope.byte_to_char(b_byte),
            insert: edit.text,
            caret: None,
        });
    }
    // 正文开头的空格逐字退格。不能交给源码编辑器按缩进列删除，
    // 也不能让全角空格等正文字符触发跨段合并。
    if !before.is_empty()
        && before.bytes().all(|b| b == b' ')
        && !after.trim().is_empty()
        && leaf.is_none_or(|l| l.leaf.start <= start)
    {
        return Some(BackspaceAction::Replace {
            range: caret_char - 1..caret_char,
            insert: String::new(),
            caret: None,
        });
    }
    if line == 0 || !before.trim_matches([' ', '\t']).is_empty() {
        return None;
    }
    let blank = |l: usize| rope.line(l).chars().all(char::is_whitespace);
    if before.is_empty() && blank(line) {
        let in_list = is_intra_list_blank(
            rope,
            parsed.filter(|_| checked == Some(revision)),
            caret,
            line,
        );
        let prev_blank = blank(line - 1);
        let one_above = prev_blank && line >= 2 && !blank(line - 2);
        let next = (line + 1 < rope.len_lines()).then(|| blank(line + 1));
        let prev = line_end(rope, line - 1);
        let (range, target) = if in_list {
            // 退出列表时，上下的分隔行随空段一起收回。更长的连续空白只删一个换行。
            let split =
                one_above && next == Some(true) && line + 2 < rope.len_lines() && !blank(line + 2);
            let from = if one_above && (split || next != Some(true)) {
                line_end(rope, line - 2)
            } else {
                prev
            };
            (from..line_end(rope, line + usize::from(split)), from)
        } else if one_above {
            let target = line_end(rope, line - 2);
            // 下一行有正文时保留原来的段落分隔。
            let range = if next == Some(false) {
                prev..rope.line_to_char(line)
            } else {
                target..line_end(rope, line)
            };
            (range, target)
        } else if !prev_blank && next == Some(false) {
            return Some(BackspaceAction::MoveCaret(prev));
        } else {
            return None;
        };
        return (!range.is_empty()).then_some(BackspaceAction::Replace {
            range,
            insert: String::new(),
            caret: Some(target),
        });
    }
    let to = rope.byte_to_char(caret);
    let from = if !blank(line - 1) {
        if before.is_empty() {
            return None;
        }
        line_end(rope, line - 1)
    } else {
        let above = (0..line).rev().find(|&l| !blank(l))?;
        // 非空行行首且上方存在超过 1 个空行（多余空行）时，退格只收回紧邻上方的一个空行（M-1.11）。
        if before.is_empty() && line - above > 2 {
            let delete_from = rope.line_to_char(line - 1);
            if delete_from < to {
                return Some(BackspaceAction::Replace {
                    range: delete_from..to,
                    insert: String::new(),
                    caret: Some(delete_from),
                });
            }
        }
        let from = line_end(rope, above);
        let edge = gap_edge(rope, parsed?, leaf, checked == Some(revision), above, true)?;
        if !edge.prose && !blank(line) {
            return Some(BackspaceAction::MoveCaret(edge.pos));
        }
        from
    };
    Some(BackspaceAction::Replace {
        range: from..to,
        insert: String::new(),
        caret: None,
    })
}

fn prev_line_in_same_list(
    rope: &Rope,
    parsed: Option<&Markdown>,
    revision: u64,
    checked: Option<u64>,
    line: usize,
    before: &str,
) -> bool {
    let Some(level) = enter::list_level(before) else {
        return false;
    };
    let Some(prev) = line.checked_sub(1) else {
        return false;
    };
    let mut first = line.saturating_sub(enter::LOOKBACK);
    if let Some(md) = parsed.filter(|_| checked == Some(revision)) {
        let bridge = SourceBridge::new(rope, md, revision, checked);
        let Some(above) = bridge.leaf_at(rope.char_to_byte(line_end(rope, prev))) else {
            return false;
        };
        let at = rope.line_to_byte(line) + before.len();
        if !above.kind.is_prose()
            || bridge
                .leaf_at(at)
                .is_none_or(|current| current.block != above.block)
        {
            return false;
        }
        // 仅沿上一段的续行回溯，不跨越分隔线、代码块或另一段正文。
        first = first.max(rope.byte_to_line(above.leaf.start));
    }
    for cur in (first..line).rev() {
        let text = line_text(rope, cur);
        if let Some(previous) = enter::list_level(&text) {
            return previous == level;
        }
        let (quote, indent) = enter::margin_columns(&text);
        let body = text[quote..].trim();
        if text[..quote].bytes().filter(|&ch| ch == b'>').count() != level.0
            || indent <= level.1
            || body.is_empty()
            || enter::atx_heading_prefix_len(body).is_some()
            || body.starts_with("```")
            || body.starts_with("~~~")
            || body.starts_with('|')
        {
            return false;
        }
    }
    false
}

/// 父项和第一个子项之间的空行可能被排版折叠，没有可见的行槽。
fn gap_before_children(rope: &Rope, line: usize) -> bool {
    if line == 0
        || line + 1 >= rope.len_lines()
        || !rope.line(line).chars().all(char::is_whitespace)
    {
        return false;
    }
    enter::is_child_item(&line_text(rope, line - 1), &line_text(rope, line + 1))
}

/// 收回一个已登记的空段。退出列表后最后一个段首仍交给结构合并命令。
pub fn plan_delete_paragraph_break(
    bridge: &SourceBridge<'_>,
    at: usize,
    forward: bool,
) -> Option<BackspaceAction> {
    let rope = bridge.rope;
    let line = rope.char_to_line(at);
    let marked = |row| {
        row < rope.len_lines()
            && bridge
                .paragraph_starts
                .binary_search(&rope.line_to_byte(row))
                .is_ok()
    };
    // 相邻的可编辑段之间只有一个换行时，不越过前一个段首。
    let end = if !forward {
        line
    } else if marked(line + 1) {
        line + 1
    } else {
        line + 2
    };
    if end == 0 || !marked(end) {
        return None;
    }
    // 只跨过没有段首的空白分隔行。清空结构前缀时，前面可能只剩一个换行。
    let previous =
        if end >= 2 && !marked(end - 1) && rope.line_to_char(end - 1) == line_end(rope, end - 1) {
            if !marked(end - 2)
                && is_intra_list_blank(
                    rope,
                    bridge.is_fresh().then_some(bridge.parsed),
                    rope.line_to_byte(end),
                    end,
                )
            {
                return None;
            }
            end - 2
        } else {
            end - 1
        };
    let a = line_end(rope, previous);
    let b = rope.line_to_char(end);
    if b != line_end(rope, end) || at != (if forward { a } else { b }) {
        return None;
    }
    Some(BackspaceAction::Replace {
        range: a..b,
        insert: String::new(),
        caret: Some(a),
    })
}

fn is_intra_list_blank(
    rope: &Rope,
    current: Option<&Markdown>,
    caret_byte: usize,
    line: usize,
) -> bool {
    if let Some(md) = current {
        return md.blank_rows.contains_in_block(caret_byte) || gap_before_children(rope, line);
    }
    is_list_blank_fallback(rope, line)
}

fn is_list_blank_fallback(rope: &Rope, line: usize) -> bool {
    if line == 0 || line + 1 >= rope.len_lines() {
        return false;
    }
    let Some(next_line) =
        (line + 1..rope.len_lines()).find(|&l| !rope.line(l).chars().all(char::is_whitespace))
    else {
        return false;
    };
    let next_text = line_text(rope, next_line);
    if enter::list_prefix(&next_text).is_none() {
        return false;
    }
    let (next_quote, _) = enter::margins(&next_text);
    for l in (line.saturating_sub(64)..line).rev() {
        let text = line_text(rope, l);
        if text.trim().is_empty() {
            continue;
        }
        let (quote, indent) = enter::margins(&text);
        if quote != next_quote {
            return false;
        }
        if enter::list_prefix(&text).is_some() {
            return true;
        }
        if indent == 0 {
            return false;
        }
    }
    false
}

/// 规划正文末尾的向前删除键（Delete）：跨空行合并下一正文块，或移到下一非正文块开头。
pub fn plan_delete(
    rope: &Rope,
    parsed: Option<&Markdown>,
    leaf: Option<&LiveLeaf>,
    caret_char: usize,
    revision: u64,
    checked: Option<u64>,
) -> Option<DeleteAction> {
    if let Some(leaf) = leaf.filter(|l| l.kind.is_table()) {
        return plan_table_delete(leaf, rope, caret_char);
    }
    if leaf.is_none_or(|l| !l.kind.is_prose()) {
        return None;
    }
    let head = caret_char.min(rope.len_chars());
    let line = rope.char_to_line(head);
    let blank = |l: usize| rope.line(l).chars().all(char::is_whitespace);
    if head != line_end(rope, line) || line + 1 >= rope.len_lines() || !blank(line + 1) {
        return None;
    }
    if crate::context::block_at(rope, line, leaf).is_some() {
        return None;
    }
    let next_byte = rope.line_to_byte(line + 1);
    if is_intra_list_blank(
        rope,
        parsed.filter(|_| checked == Some(revision)),
        next_byte,
        line + 1,
    ) {
        let delete_to = line_end(rope, line + 1);
        return (head < delete_to).then_some(DeleteAction::Delete(head..delete_to));
    }
    let below = (line + 1..rope.len_lines()).find(|&l| !blank(l))?;
    let edge = gap_edge(rope, parsed?, leaf, checked == Some(revision), below, false)?;
    if !edge.prose {
        return Some(DeleteAction::MoveCaret(edge.pos));
    }
    Some(DeleteAction::Delete(head..edge.pos))
}

/// 跨空行编辑时正文可以合并，表格、代码等结构只允许移入光标。
struct GapEdge {
    prose: bool,
    pos: usize,
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
fn gap_edge(
    rope: &Rope,
    parsed: &Markdown,
    leaf: Option<&LiveLeaf>,
    fresh: bool,
    line: usize,
    above: bool,
) -> Option<GapEdge> {
    let window;
    let (rope, parsed, line, base) = if fresh {
        (rope, parsed, line, 0)
    } else {
        window = SourceBridge::new(rope, parsed, 0, None).navigation_window(leaf?)?;
        let (start, local, md) = &window;
        let offset = rope.line_to_byte(line).checked_sub(*start)?;
        if offset >= local.len_bytes() {
            return None;
        }
        (
            local,
            md,
            local.byte_to_line(offset),
            rope.byte_to_char(*start),
        )
    };
    let bridge = SourceBridge::current(rope, parsed);
    let mut pos = if above {
        line_end(rope, line)
    } else {
        rope.line_to_char(line) + bridge.hidden_prefix_chars(line)
    };
    let byte = rope.char_to_byte(pos);
    let prose = bridge.prose_at(byte)?;
    if !prose && let Some(leaf) = leaf_at_or_before(parsed, byte) {
        if leaf.kind.is_table() {
            let row = if above && line == rope.byte_to_line(leaf.range.start) + 1 {
                line.saturating_sub(1)
            } else {
                line
            };
            let cells = table_row_cells(
                rope,
                &leaf.range,
                parsed.parse_options,
                row,
                &line_text(rope, row),
            );
            let target = if above {
                cells.last().map(|cell| cell.content.end)
            } else {
                cells.first().map(|cell| cell.content.start)
            };
            if let Some(at) = target {
                pos = rope.byte_to_char(rope.line_to_byte(row) + at);
            }
        } else if above
            && let Some(fence) = fenced_lines(rope, leaf.range.clone())
            && fence.closed
            && fence.last == line
        {
            pos = line_end(rope, fence.last - 1);
        }
    }
    Some(GapEdge {
        prose,
        pos: pos + base,
    })
}

/// 规划实时 Markdown 模式下的两段式全选：首次全选当前所在块（段落、表格单元格内容或
/// 围栏代码/公式正文），再次触发或无局部选区时扩展为整篇正文（跳过隐藏的 YAML 属性头）。
pub fn plan_select_all(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    body_start_char: usize,
) -> Selection {
    let doc_end = rope.len_chars();
    // 属性头可能占满整篇。此时全选正文只把光标放到末尾。
    let doc_start = body_start_char.min(doc_end);
    let doc_range = doc_start..doc_end;
    let sel_range = selection.range();
    let local = select_all_local(rope, leaf, selection, doc_start, doc_end);
    if let Some(local) = local
        && sel_range != local
        && sel_range != doc_range
        && local.start <= sel_range.start
        && sel_range.end <= local.end
    {
        Selection::new(local.start, local.end)
    } else {
        Selection::new(doc_range.start, doc_range.end)
    }
}

fn select_all_local(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    doc_start: usize,
    doc_end: usize,
) -> Option<std::ops::Range<usize>> {
    let leaf = leaf?;
    if leaf.kind.is_table() {
        let caret_byte = rope.char_to_byte(selection.head.min(doc_end));
        let line = rope.byte_to_line(caret_byte);
        let line_start = rope.line_to_byte(line);
        let row = std::borrow::Cow::<str>::from(rope.line(line));
        let row_text = row.trim_end_matches(['\r', '\n']);
        let rel = caret_byte.saturating_sub(line_start).min(row_text.len());
        let cells = table_row_cells(rope, &leaf.leaf, leaf.parse_options, line, row_text);
        let cell = cells
            .iter()
            .find(|cell| cell.segment.start <= rel && rel <= cell.segment.end)?;
        if cell.content.is_empty() {
            return None;
        }
        let s = rope.byte_to_char(line_start + cell.content.start);
        let e = rope.byte_to_char(line_start + cell.content.end);
        (s < e && s >= doc_start).then_some(s..e)
    } else if !leaf.kind.is_prose() {
        let fenced = fenced_lines(rope, leaf.leaf.clone())?;
        fenced
            .body_chars(rope)
            .filter(|body| body.start >= doc_start)
    } else {
        let len = rope.len_bytes();
        let mut start = leaf.leaf.start.min(len);
        let mut end = leaf.leaf.end.min(len).max(start);
        while end > start && matches!(rope.get_byte(end - 1), Some(b'\r' | b'\n')) {
            end -= 1;
        }
        let slice = rope.byte_slice(start..end);
        let first_line = Cow::<str>::from(slice.line(0));
        let first_line = first_line.trim_end_matches(['\r', '\n']);
        if let Some(atx) = enter::atx_heading_prefix_len(first_line) {
            start = (start + atx).min(end);
        }
        let s = rope.byte_to_char(start);
        let e = rope.byte_to_char(end);
        (s < e && s >= doc_start).then_some(s..e)
    }
}

#[cfg(test)]
mod tests;
