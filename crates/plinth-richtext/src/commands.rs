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

use crate::mapping::LiveLeaf;

mod fenced;
mod stage3;
mod table_navigation;
mod trigger;
mod writing;
use crate::mapping::{Fenced, SourceBridge, fenced_lines, leaf_at_or_before, line_end, line_text};
pub use fenced::*;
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

/// 内核对实时编辑按键的语义路由结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveKeyAction {
    /// 移到当前显示行的开头或末尾。
    LineEdge {
        /// 为真时移到行尾，为假时移到行首。
        end: bool,
    },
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
            LiveKey::ArrowLeft => return Some(LiveKeyAction::LineEdge { end: false }),
            LiveKey::ArrowRight => return Some(LiveKeyAction::LineEdge { end: true }),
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
        LiveKey::Home => Some(LiveKeyAction::LineEdge { end: false }),
        LiveKey::End => Some(LiveKeyAction::LineEdge { end: true }),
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

/// 正文回车的编辑规划结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnterPlan {
    /// 需要替换的文档字符范围。
    pub replace: Range<usize>,
    /// 空列表项退层并移动到父列表末尾时，原空项及换行的范围。
    pub remove_before: Option<Range<usize>>,
    /// 替换文本：前 `generated_len` 字节为新生成的文本（需按文档行尾风格转换 `\n`），
    /// 之后的部分为后续列表重编号期间复制的原文（保持原有换行）。
    pub text: String,
    /// `text` 中需要转换换行符的前缀字节长度。
    pub generated_len: usize,
    /// `text` 中实际主编辑部分的字节长度（不含额外尾随内容与重编号复制段）。
    pub primary_len: usize,
    /// 完成后光标所在的文档字符偏移（已按 `line_ending` 计算）。
    pub caret: usize,
    /// 本次回车创建的可编辑段首（新文档字符偏移），包括首次写入的文末虚拟段。
    pub paragraph_starts: Vec<usize>,
    /// 本次回车是否打开了一个可按退格整段收回的空段。
    pub opens_empty_paragraph: bool,
    /// 尾随保留的换行符个数（用于记录空段收回范围）。
    pub trailing_len: usize,
    /// 是否需要直接构造显式 [`Transaction`]（当光标落在插入文本中间或操作范围扩选了隐藏标记时）。
    pub explicit_transaction: bool,
}

impl EnterPlan {
    /// 退出表格、围栏或从文末非正文块下移时使用同一种段落事务。
    fn after_block(end: usize, crlf: bool) -> Self {
        Self::insert_paragraph(end, enter::Plan::paragraph().edit.text, crlf)
    }

    fn insert_paragraph(end: usize, text: String, crlf: bool) -> Self {
        let caret = end + writing::chars_in(&text, text.len(), crlf);
        Self {
            replace: end..end,
            remove_before: None,
            generated_len: text.len(),
            primary_len: text.len(),
            text,
            caret,
            paragraph_starts: vec![caret],
            opens_empty_paragraph: true,
            trailing_len: 0,
            explicit_transaction: true,
        }
    }

    /// 按给定文档行尾风格将规划结果物化为单个原子 [`Transaction`]。
    pub fn into_transaction(
        self,
        rope: &Rope,
        before: Selection,
        line_ending: LineEnding,
    ) -> Transaction {
        let ending = line_ending.as_str();
        let mut inserted = self.text[..self.generated_len].replace('\n', ending);
        inserted.push_str(&self.text[self.generated_len..]);
        let mut changes = vec![Change {
            start: self.replace.start,
            removed: rope.slice(self.replace.clone()).to_string(),
            inserted,
        }];
        if let Some(range) = self.remove_before {
            changes.push(Change {
                start: range.start,
                removed: rope.slice(range).to_string(),
                inserted: String::new(),
            });
        }
        Transaction::new(
            changes,
            before,
            Selection::point(self.caret),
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
    Some(EnterPlan::after_block(end, crlf))
}

/// 规划在表格之后另起一段（⌘⇧↩ 退出表格）。
pub fn plan_leave_table(rope: &Rope, leaf: &LiveLeaf, crlf: bool) -> Option<EnterPlan> {
    if !leaf.table {
        return None;
    }
    let end_byte = leaf.leaf.end.min(rope.len_bytes());
    let start_byte = leaf.leaf.start.min(end_byte);
    let slice = rope.byte_slice(start_byte..end_byte).to_string();
    let trimmed_end = start_byte + slice.trim_end_matches(['\r', '\n']).len();
    let last_line = rope.byte_to_line(trimmed_end);
    let end = line_end(rope, last_line);
    Some(EnterPlan::after_block(end, crlf))
}

/// 规划在文档末尾非正文块（代码块、表格、分隔线等）之后按 ↓ 时另起一段。
///
/// 文档为空或已以换行符结束时返回 `None`（光标可直接移到末尾空行）。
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
    Some(EnterPlan::after_block(chars, crlf))
}

/// 在文末虚拟行上按回车。原有的虚拟段和新行一次写入、一起撤销。
pub fn plan_virtual_tail_enter(rope: &Rope, selection: Selection, crlf: bool) -> Option<EnterPlan> {
    let (end, mut prefix) = plan_open_paragraph_below_body(rope, selection)?;
    let first = end + writing::chars_in(&prefix, prefix.len(), crlf);
    prefix.push('\n');
    let mut plan = EnterPlan::insert_paragraph(end, prefix, crlf);
    plan.paragraph_starts.insert(0, first);
    plan.opens_empty_paragraph = false;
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
    if !leaf.table {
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
    let (line, from, to) = table_edit_context(rope, leaf, selection)?;
    let escaped = line[..from]
        .bytes()
        .rev()
        .take_while(|&b| b == b'\\')
        .count()
        % 2
        != 0;
    let (mut encoded, trailing_escape) = encode_table_text(content, escaped);
    if trailing_escape && line[to..].starts_with('|') {
        // Keep an unescaped trailing backslash from escaping the existing cell separator.
        encoded.push(' ');
    }
    Some(encoded)
}

fn encode_table_text(content: &str, mut escaped: bool) -> (String, bool) {
    let content = content.replace("\r\n", "\n").replace('\r', "\n");
    let mut encoded = String::with_capacity(content.len());
    for ch in content.chars() {
        match ch {
            '\n' => encoded.push_str("<br>"),
            '|' if !escaped => encoded.push_str("\\|"),
            _ => encoded.push(ch),
        }
        escaped = ch == '\\' && !escaped;
    }
    (encoded, escaped)
}

fn table_edit_context(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
) -> Option<(String, usize, usize)> {
    let leaf = leaf.filter(|l| l.table)?;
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
    if cells::is_delimiter(&text) {
        return None;
    }
    let a = (rope.char_to_byte(from) - start).min(text.len());
    let b = (rope.char_to_byte(to) - start).min(text.len());
    cells::cells(leaf.parse_options, &text)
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
    if leaf.is_some_and(|l| !l.prose) {
        return None;
    }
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

    let enter::Plan {
        edit,
        trailing,
        action,
    } = if shift {
        enter::Plan::new(enter::hard_break(&before), Action::LineBreak)
    } else if before.is_empty() && after.is_empty() && !is_list_blank_fallback(rope, from_line) {
        enter::Plan::paragraph()
    } else {
        let next_line = to_line + 1;
        let next = if next_line >= rope.len_lines()
            || rope.line(next_line).chars().all(char::is_whitespace)
        {
            NextLine::BlankOrEnd
        } else if enter::list_prefix(&line_text(rope, next_line)).is_some() {
            NextLine::Block
        } else if leaf.is_some_and(|leaf| {
            leaf.leaf.contains(&to) && rope.line_to_byte(next_line) < leaf.leaf.end
        }) {
            NextLine::Continuation
        } else {
            NextLine::Block
        };
        let above: Vec<String> = (from_line.saturating_sub(200)..from_line)
            .rev()
            .map(|l| line_text(rope, l))
            .collect();
        enter::plan(&before, &after, next, above.iter().map(String::as_str))
    };

    // A promoted empty item belongs after its parent's remaining children.
    let following = || (to_line + 1..rope.len_lines()).map(|line| line_text(rope, line));
    let outdent = if action == Action::Outdent && selection.is_empty() && from == to {
        enter::outdent_continuation_lines(&before, &edit.text, &after, following())
    } else {
        0
    };
    let insert_line = to_line + outdent;
    let remove_before =
        (outdent > 0).then(|| rope.byte_to_char(start)..rope.line_to_char(to_line + 1));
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
    let changes = if action != Action::ListItem && outdent == 0 {
        Vec::new()
    } else if insert_line == from_line && edit.before == 0 {
        enter::renumber_after_split(&before, item, below)
    } else {
        enter::renumber(item, below)
    };
    let mut text = String::new();
    if remove_before.is_some() {
        text.push('\n');
    }
    text.push_str(&edit.text);
    let primary_len = text.len();
    let caret_len = writing::chars_in(&text, primary_len, line_ending == LineEnding::CrLf);
    text.push_str(trailing);
    let generated_len = text.len();
    let mut end_byte = b_byte;
    for (i, range, replacement) in changes {
        let line_start = rope.line_to_byte(insert_line + 1 + i);
        text.push_str(
            &rope
                .byte_slice(end_byte..line_start + range.start)
                .to_string(),
        );
        text.push_str(&replacement);
        end_byte = line_start + range.end;
    }
    let (a, b) = (rope.byte_to_char(a_byte), rope.byte_to_char(end_byte));
    let caret = a + caret_len - remove_before.as_ref().map_or(0, Range::len);
    // 创建可见的空段和按一次退格撤回纯插入是两个不同的决定。
    let paragraph_start = match action {
        Action::NewParagraph | Action::ExitBlock => Some(caret),
        Action::ParagraphBefore => Some(a),
        Action::ContinueBlock
        | Action::ListItem
        | Action::Outdent
        | Action::LineBreak
        | Action::SplitParagraph => None,
    };
    let opens_empty_paragraph = action == Action::NewParagraph && a == b && selection.is_empty();
    let explicit_transaction = action == Action::ExitBlock
        || reuse_gap
        || insert_line > to_line
        || text.len() > primary_len
        || op_range != selection.range();
    Some(EnterPlan {
        replace: a..b,
        remove_before,
        text,
        generated_len,
        primary_len,
        caret,
        paragraph_starts: paragraph_start.into_iter().collect(),
        opens_empty_paragraph,
        trailing_len: trailing.len(),
        explicit_transaction,
    })
}

/// 规划 Tab / ⇧Tab 调整列表项缩进（连同子项与续行一起缩进）。
///
/// - `None`：当前行不是列表项或跨行选区，交由普通缩进处理；
/// - `Some(None)`：已经是目标缩进，消费按键即可；
/// - `Some(Some(plan))`：应用替换方案。
pub fn plan_list_shift(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    outdent: bool,
) -> Option<Option<EditPlan>> {
    if leaf.is_some_and(|l| !l.prose) {
        return None;
    }
    let chars = rope.len_chars();
    let line = rope.char_to_line(selection.head.min(chars));
    if rope.char_to_line(selection.anchor.min(chars)) != line {
        return None;
    }
    let above: Vec<String> = (line.saturating_sub(200)..line)
        .rev()
        .map(|l| line_text(rope, l))
        .collect();
    let text = line_text(rope, line);
    let (range, indent) = enter::shift(&text, above.iter().map(String::as_str), outdent)?;
    if text[range.clone()] == indent {
        return Some(None);
    }
    let start = rope.line_to_char(line);
    let range_start_chars = text[..range.start].chars().count();
    let range_end_chars = text[..range.end].chars().count();
    let range_len_chars = range_end_chars - range_start_chars;
    let indent_chars = indent.chars().count();
    let (a, b) = (start + range_start_chars, start + range_end_chars);
    let moved = |c: usize| {
        if c >= b {
            (c + indent_chars).saturating_sub(range_len_chars)
        } else {
            c.min(a + indent_chars)
        }
    };
    let after = Selection::new(moved(selection.anchor), moved(selection.head));
    let (quote, old_cols) = enter::margin_columns(&text);
    let (_, indent_cols_only) = enter::margin_columns(&indent);
    let new_cols = indent_cols_only;
    let mut lines = vec![format!(
        "{}{indent}{}",
        &text[..range.start],
        &text[range.end..]
    )];
    let (mut last, mut blanks) = (line, 0);
    for l in line + 1..rope.len_lines() {
        let child = line_text(rope, l);
        if child.trim().is_empty() {
            blanks += 1;
            continue;
        }
        let (q, child_cols) = enter::margin_columns(&child);
        if q != quote || child_cols <= old_cols {
            break;
        }
        lines.extend(std::iter::repeat_n(String::new(), blanks));
        blanks = 0;
        let (head, tail) = child.split_at(q);
        lines.push(if new_cols >= old_cols {
            format!("{head}{}{tail}", " ".repeat(new_cols - old_cols))
        } else {
            format!("{head}{}", trim_leading_columns(tail, old_cols - new_cols))
        });
        last = l;
    }
    let (mut replace, mut insert) = if last == line {
        (a..b, indent)
    } else {
        (start..line_end(rope, last), lines.join("\n"))
    };
    let below: Vec<String> = (last + 1..rope.len_lines())
        .map(|l| line_text(rope, l))
        .collect();
    let mut changes = if new_cols != old_cols {
        enter::renumber_after_removal(&text, below.iter().map(String::as_str))
    } else {
        Vec::new()
    };
    changes.extend(enter::renumber(&lines[0], below.iter().map(String::as_str)));
    changes.sort_by_key(|(i, range, _)| (*i, range.start));
    if !changes.is_empty() {
        let mut end_byte = rope.char_to_byte(replace.end);
        for (i, range, replacement) in changes {
            let line_start = rope.line_to_byte(last + 1 + i);
            let from = line_start + range.start;
            let to = line_start + range.end;
            if from < end_byte {
                continue;
            }
            insert.push_str(&rope.byte_slice(end_byte..from).to_string());
            insert.push_str(&replacement);
            end_byte = to;
        }
        replace.end = rope.byte_to_char(end_byte);
    }
    Some(Some(EditPlan {
        replace,
        insert,
        selection: after,
        paste: false,
        slide: false,
    }))
}

fn trim_leading_columns(s: &str, drop_cols: usize) -> String {
    let mut dropped = 0;
    for (idx, ch) in s.char_indices() {
        if dropped >= drop_cols {
            return s[idx..].to_owned();
        }
        match ch {
            ' ' => dropped += 1,
            '\t' => {
                let next = dropped + (4 - (dropped % 4));
                if next > drop_cols {
                    return format!("{}{}", " ".repeat(next - drop_cols), &s[idx + 1..]);
                }
                dropped = next;
            }
            _ => return s[idx..].to_owned(),
        }
    }
    String::new()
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
    opts: plinth_markdown::ParseOptions,
    rope: &Rope,
    caret_char: usize,
) -> Option<BackspaceAction> {
    let caret = rope.char_to_byte(caret_char.min(rope.len_chars()));
    let line = rope.byte_to_line(caret);
    let start = rope.line_to_byte(line);
    let text = line_text(rope, line);
    let at = (caret - start).min(text.len());
    if cells::is_delimiter(&text) || at == 0 {
        return Some(BackspaceAction::Consume);
    }
    let row = cells::cells(opts, &text);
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
fn plan_table_delete(
    opts: plinth_markdown::ParseOptions,
    rope: &Rope,
    caret_char: usize,
) -> Option<DeleteAction> {
    let caret = rope.char_to_byte(caret_char.min(rope.len_chars()));
    let line = rope.byte_to_line(caret);
    let start = rope.line_to_byte(line);
    let text = line_text(rope, line);
    let at = (caret - start).min(text.len());
    if cells::is_delimiter(&text) || at >= text.len() {
        return Some(DeleteAction::Consume);
    }
    let row = cells::cells(opts, &text);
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

/// 规划正文中的退格键（移除块标记、跨空行合并上一段、遇代码块/表格时仅移光标）。
pub fn plan_backspace(
    rope: &Rope,
    parsed: Option<&Markdown>,
    leaf: Option<&LiveLeaf>,
    caret_char: usize,
    revision: u64,
    checked: Option<u64>,
) -> Option<BackspaceAction> {
    if let Some(leaf) = leaf.filter(|l| l.table) {
        return plan_table_backspace(leaf.parse_options, rope, caret_char);
    }
    if leaf.is_some_and(|l| !l.prose) {
        return None;
    }
    if let Some(action) = stage3::plan_callout_backspace(rope, caret_char) {
        return Some(action);
    }
    let caret = rope.char_to_byte(caret_char.min(rope.len_chars()));
    let line = rope.byte_to_line(caret);
    let start = rope.line_to_byte(line);
    let text = line_text(rope, line);
    let at = (caret - start).min(text.len());
    let (before, after) = text.split_at(at);
    let task = enter::backspace_empty_task(before, after);
    let keeps_indent = task.is_some();
    if let Some(edit) = task.or_else(|| enter::backspace(before)) {
        let a_byte = caret - edit.before;
        let b_byte = caret + edit.after;
        let a = rope.byte_to_char(a_byte);
        let b = rope.byte_to_char(b_byte);
        let mut stripped = before[..before.len() - edit.before].to_owned();
        stripped.push_str(&edit.text);
        if enter::list_prefix(before).is_some() && enter::list_prefix(&stripped).is_none() {
            let (quote_len, _) = enter::margins(before);
            let delete_start = if after.trim().is_empty() {
                if keeps_indent {
                    a
                } else {
                    rope.byte_to_char(start + quote_len)
                }
            } else if prev_line_in_same_list(rope, parsed, revision, checked, line, before) {
                line_end(rope, line - 1)
            } else if keeps_indent {
                a
            } else {
                rope.byte_to_char(start + quote_len)
            };
            let below = (line + 1..rope.len_lines()).map(|l| line_text(rope, l));
            let changes = enter::renumber_after_removal(before, below);
            if !changes.is_empty() {
                let mut combined = String::new();
                let mut end_byte = b_byte;
                for (i, range, replacement) in changes {
                    let line_start = rope.line_to_byte(line + 1 + i);
                    combined.push_str(
                        &rope
                            .byte_slice(end_byte..line_start + range.start)
                            .to_string(),
                    );
                    combined.push_str(&replacement);
                    end_byte = line_start + range.end;
                }
                let end = rope.byte_to_char(end_byte);
                return Some(BackspaceAction::Replace {
                    range: delete_start..end,
                    insert: combined,
                    caret: Some(delete_start),
                });
            }
            return Some(BackspaceAction::Replace {
                range: delete_start..b,
                insert: String::new(),
                caret: Some(delete_start),
            });
        }
        if after.trim().is_empty() && enter::list_prefix(&stripped).is_none() {
            let below = (line + 1..rope.len_lines()).map(|l| line_text(rope, l));
            let changes = enter::renumber_after_removal(before, below);
            if !changes.is_empty() {
                let mut combined = edit.text.clone();
                let mut end_byte = b_byte;
                for (i, range, replacement) in changes {
                    let line_start = rope.line_to_byte(line + 1 + i);
                    combined.push_str(
                        &rope
                            .byte_slice(end_byte..line_start + range.start)
                            .to_string(),
                    );
                    combined.push_str(&replacement);
                    end_byte = line_start + range.end;
                }
                let end = rope.byte_to_char(end_byte);
                let new_caret = a + edit.text.chars().count();
                return Some(BackspaceAction::Replace {
                    range: a..end,
                    insert: combined,
                    caret: Some(new_caret),
                });
            }
        }
        return Some(BackspaceAction::Replace {
            range: a..b,
            insert: edit.text,
            caret: None,
        });
    }
    if line == 0 || !before.trim().is_empty() {
        return None;
    }
    let blank = |l: usize| rope.line(l).chars().all(char::is_whitespace);
    if before.is_empty() && blank(line) {
        if is_intra_list_blank(
            rope,
            parsed.filter(|_| checked == Some(revision)),
            caret,
            line,
        ) {
            // 情况 1：列表中间退出形成的独立空段（前一项 / 空 / 光标空 / 空 / 后一项），
            // 一次退格收回全部 3 个拆列表空行，光标一步回到前一项行尾（对标 Typora）。
            if line >= 2
                && !blank(line - 2)
                && blank(line - 1)
                && line + 2 < rope.len_lines()
                && blank(line + 1)
                && !blank(line + 2)
            {
                let delete_from = line_end(rope, line - 2);
                let delete_to = line_end(rope, line + 1);
                return (delete_from < delete_to).then_some(BackspaceAction::Replace {
                    range: delete_from..delete_to,
                    insert: String::new(),
                    caret: Some(delete_from),
                });
            }
            // 情况 2：恰好 2 个连续列表空行且光标在第 2 个空行，一次收回回到前一项行尾。
            if line >= 2
                && !blank(line - 2)
                && blank(line - 1)
                && (line + 1 == rope.len_lines() || !blank(line + 1))
            {
                let delete_from = line_end(rope, line - 2);
                let delete_to = line_end(rope, line);
                return (delete_from < delete_to).then_some(BackspaceAction::Replace {
                    range: delete_from..delete_to,
                    insert: String::new(),
                    caret: Some(delete_from),
                });
            }
            // 情况 3（单空行）与情况 4（更多空行）：删除紧邻上方的一个换行。
            let delete_from = line_end(rope, line - 1);
            let delete_to = line_end(rope, line);
            return (delete_from < delete_to).then_some(BackspaceAction::Replace {
                range: delete_from..delete_to,
                insert: String::new(),
                caret: Some(delete_from),
            });
        }
        if blank(line - 1) {
            let prev_is_content = line >= 2 && !blank(line - 2);
            // Only the empty paragraph separator remains (followed by blank lines or EOF):
            // remove the full empty paragraph (2 line endings) and return to end of previous block,
            // even if text was typed and deleted back to empty before pressing Backspace.
            let has_blank_or_eof_after = line + 1 == rope.len_lines() || blank(line + 1);
            if prev_is_content && has_blank_or_eof_after {
                let delete_from = line_end(rope, line - 2);
                let delete_to = line_end(rope, line);
                if delete_from < delete_to {
                    return Some(BackspaceAction::Replace {
                        range: delete_from..delete_to,
                        insert: String::new(),
                        caret: Some(delete_from),
                    });
                }
            }
            // 连续空行恰好剩 2 个（即 1 个额外空行 + 1 个常规段落分隔空行）且前后均有块时：
            // 删除这个额外空行并直接把光标退回上一段末尾，避免光标悬停在折叠分隔行上、
            // 再次退格时把两段误粘成同一行。
            let next_is_content = line + 1 < rope.len_lines() && !blank(line + 1);
            if prev_is_content && next_is_content {
                let delete_from = line_end(rope, line - 1);
                let delete_to = rope.line_to_char(line);
                if delete_from < delete_to {
                    return Some(BackspaceAction::Replace {
                        range: delete_from..delete_to,
                        insert: String::new(),
                        caret: Some(line_end(rope, line - 2)),
                    });
                }
            }
            // 多余空行仍有更多时，普通退格逐行删除。
            return None;
        }
        // 光标落在两段之间唯一的分隔空行上时，退格只将光标移回上一段末尾，不把两段强行合并为一行。
        if line + 1 < rope.len_lines() && !blank(line + 1) {
            return Some(BackspaceAction::MoveCaret(line_end(rope, line - 1)));
        }
        return None;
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
    let mut first = line.saturating_sub(200);
    if let Some(md) = parsed.filter(|_| checked == Some(revision)) {
        let bridge = SourceBridge::new(rope, md, revision, checked);
        let Some(above) = bridge.leaf_at(rope.char_to_byte(line_end(rope, prev))) else {
            return false;
        };
        let at = rope.line_to_byte(line) + before.len();
        if !above.prose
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

/// 收回一个已登记的空段。列表内部的间隔由列表的拆分和合并命令处理。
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
    if end == 0
        || !marked(end)
        || is_intra_list_blank(
            rope,
            bridge.is_fresh().then_some(bridge.parsed),
            rope.line_to_byte(end),
            end,
        )
    {
        return None;
    }
    let previous = if marked(end - 1) {
        end - 1
    } else if end >= 2 && rope.line_to_char(end - 1) == line_end(rope, end - 1) {
        end - 2
    } else {
        return None;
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
    if let Some(leaf) = leaf.filter(|l| l.table) {
        return plan_table_delete(leaf.parse_options, rope, caret_char);
    }
    if leaf.is_none_or(|l| !l.prose) {
        return None;
    }
    let head = caret_char.min(rope.len_chars());
    let line = rope.char_to_line(head);
    let blank = |l: usize| rope.line(l).chars().all(char::is_whitespace);
    if head != line_end(rope, line) || line + 1 >= rope.len_lines() || !blank(line + 1) {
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
        if leaf.table {
            let row = if above && cells::is_delimiter(&line_text(rope, line)) {
                line.saturating_sub(1)
            } else {
                line
            };
            let cells = cells::cells(parsed.parse_options, &line_text(rope, row));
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
    let doc_start = if body_start_char < doc_end {
        body_start_char
    } else {
        0
    };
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
    if leaf.table {
        let caret_byte = rope.char_to_byte(selection.head.min(doc_end));
        let line = rope.byte_to_line(caret_byte);
        let line_start = rope.line_to_byte(line);
        let row = std::borrow::Cow::<str>::from(rope.line(line));
        let row_text = row.trim_end_matches(['\r', '\n']);
        let rel = caret_byte.saturating_sub(line_start).min(row_text.len());
        let cells = plinth_markdown::cells::cells(leaf.parse_options, row_text);
        let cell = cells
            .iter()
            .find(|cell| cell.segment.start <= rel && rel <= cell.segment.end)?;
        if cell.content.is_empty() {
            return None;
        }
        let s = rope.byte_to_char(line_start + cell.content.start);
        let e = rope.byte_to_char(line_start + cell.content.end);
        (s < e && s >= doc_start).then_some(s..e)
    } else if !leaf.prose {
        let fenced = fenced_lines(rope, leaf.leaf.clone())?;
        if fenced.content.is_empty() {
            return None;
        }
        let s = rope.line_to_char(fenced.content.start);
        let e = line_end(rope, fenced.content.end - 1);
        (s < e && s >= doc_start).then_some(s..e)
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
