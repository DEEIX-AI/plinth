//! 可编辑的预览中正文（段落、标题）的回车：另起一段，列表新增一项，引用中另起一段；
//! 在空的列表项、空的引用段落上按回车时退出一层。⇧ 回车在段内换行，继续同一项或同一段引用。
//!
//! `backspace` 在光标紧跟列表记号、引用的 `>` 或标题的 `#` 时移除该标记；`shift` 处理 Tab、
//! ⇧Tab 的列表缩进与退出；`fence` 在围栏行末尾补全闭围栏。只读光标所在行及其上方若干行，
//! 不依赖解析结果，因此输入快于后台解析时结果仍正确。

/// 往上找上一层列表项时最多读取的行数（行，经验值）。
///
/// 列表项之间隔着很多空行时不再向上找，避免每次回车都扫描到文档开头。
pub const LOOKBACK: usize = 200;

/// 按回车要做的修改：把光标之前 `before` 个字节到光标之后 `after` 个字节替换成 `text`，光标
/// 放在 `text` 之后。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// 换掉的字节数（光标之前）。
    pub before: usize,
    /// 换掉的字节数（光标之后）。
    pub after: usize,
    /// 换成的文字（换行是 `\n`，插入时按文档的行尾风格转换）。
    pub text: String,
}

impl Edit {
    fn insert(text: String) -> Self {
        Self {
            before: 0,
            after: 0,
            text,
        }
    }
}

/// 一行开头的块标记（引用、缩进、列表记号、标记之后的内容）。
#[derive(Debug, Default)]
pub struct Prefix<'a> {
    /// 引用的 `>`（连同前后的空格），可以有几层。
    pub quote: &'a str,
    /// 列表项的缩进（引用之后）。
    pub indent: &'a str,
    /// 列表项的记号。
    pub marker: Option<Marker<'a>>,
    /// 标记之后的内容。
    pub rest: &'a str,
}

/// 列表项的记号：`-`、`*`、`+`，或者 `1.`、`1)`；后面的空格；是否为任务列表。
#[derive(Debug)]
pub struct Marker<'a> {
    /// 列表符号或序号记号（如 `-`、`*`、`1.`）。
    pub bullet: &'a str,
    /// 列表符号后的空白间隔。
    pub gap: &'a str,
    /// 是否为任务列表项。
    pub task: bool,
    /// 任务框是否勾上了。
    pub checked: bool,
}

impl Marker<'_> {
    /// 返回下一项的记号：符号不变，序号加一，任务框为未勾选状态。
    fn next(&self) -> String {
        let bullet = match self.bullet.split_at(self.bullet.len() - 1) {
            (digits, delim) if !digits.is_empty() => match digits.parse::<u64>() {
                Ok(n) => format!("{}{delim}", n + 1),
                Err(_) => self.bullet.to_owned(),
            },
            _ => self.bullet.to_owned(),
        };
        let task = if self.task { "[ ] " } else { "" };
        format!("{bullet}{}{task}", self.gap)
    }

    /// 是否为有序列表项。
    pub fn ordered(&self) -> bool {
        self.bullet.len() > 1
    }

    /// 返回同一层的记号（序号不变，任务框为未勾选状态）。
    fn same(&self) -> String {
        let task = if self.task { "[ ] " } else { "" };
        format!("{}{}{task}", self.bullet, self.gap)
    }

    /// 有序列表项的序号；无序列表项为 `None`。
    fn number(&self) -> Option<u64> {
        self.bullet[..self.bullet.len() - 1].parse().ok()
    }

    /// 任务框属于项内正文，计入它会把空行后的续文多缩进四格，变成代码块。
    fn width_from(&self, quote_cols: usize, indent_cols: usize, rest_is_empty: bool) -> usize {
        let start_col = quote_cols + indent_cols;
        crate::list_syntax::content_column(
            start_col,
            self.bullet.len(),
            self.gap,
            !self.task && rest_is_empty,
        ) - start_col
    }
}

pub use crate::list_syntax::{advance_column, indent_columns};

/// 解析一行开头的块标记；不是列表项时 `marker` 为 `None`，`rest` 是第一个非缩进字符之后的
/// 全部内容。
pub fn parse(line: &str) -> Prefix<'_> {
    if let Some(parsed) = crate::list_syntax::parse_list_line(line) {
        return Prefix {
            quote: parsed.quote,
            indent: parsed.indent,
            marker: Some(Marker {
                bullet: parsed.bullet,
                gap: parsed.gap,
                task: parsed.task.is_some(),
                checked: parsed.task.is_some_and(|t| t.checked),
            }),
            rest: parsed.rest,
        };
    }
    let (quote, _) = crate::list_syntax::parse_quote_prefix(line);
    Prefix {
        quote,
        rest: &line[quote.len()..],
        ..Default::default()
    }
}

/// 返回引用的层数。
fn depth(quote: &str) -> usize {
    quote.bytes().filter(|&b| b == b'>').count()
}

/// 返回去掉最内层之后的引用标记。
fn outer(quote: &str) -> &str {
    quote
        .rfind('>')
        .map_or("", |i| &quote[..i])
        .trim_end_matches(' ')
        .trim_end_matches('\t')
}

/// 光标所在行之后的 Markdown 结构。
#[derive(Clone, Copy)]
pub enum NextLine {
    /// 接下来是空行或文档结束。
    BlankOrEnd,
    /// 下一行延续当前段落。
    Continuation,
    /// 下一行已经开始了另一个块。
    Block,
}

fn parse_fence_line(line: &str) -> Option<(char, usize, bool)> {
    let body = line.trim_start_matches([' ', '\t']).trim_end();
    let ch = body.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = body.bytes().take_while(|&b| b == ch as u8).count();
    if len < 3 {
        return None;
    }
    let rest = &body[len..];
    if ch == '`' && rest.contains('`') {
        return None;
    }
    Some((ch, len, !rest.trim().is_empty()))
}

enum AboveLine<'a> {
    Normal(&'a str),
    Fence {
        quote_depth: usize,
        indent_cols: usize,
        raw_line: &'a str,
    },
}

/// 收集上方至多 `LOOKBACK` 行中位于当前列表结构边界内、围栏代码块之外且引用层数匹配的
/// 列表前缀（按从近到远排列）。遇到段落、标题、分隔线、同级围栏等块边界时会停止收集。
fn active_above_items<'a>(
    above: impl Iterator<Item = &'a str>,
    target_quote_depth: usize,
) -> Vec<(Prefix<'a>, usize)> {
    let raw: Vec<&str> = above.take(LOOKBACK).collect();
    let mut fence: Option<(char, usize, usize, usize, usize)> = None;
    let mut container_stack: Vec<(usize, usize)> = Vec::new();
    let mut tagged = Vec::with_capacity(raw.len());
    for &line in raw.iter().rev() {
        let (q_str, q_depth) = crate::list_syntax::parse_quote_prefix(line);
        let q_cols = indent_columns(q_str);
        let after_q = &line[q_str.len()..];
        let trimmed = after_q.trim_start_matches([' ', '\t']);
        let f_indent =
            crate::list_syntax::advance_columns(q_cols, &after_q[..after_q.len() - trimmed.len()])
                .saturating_sub(q_cols);
        if let Some((open_ch, open_len, open_q, open_owner_col, open_indent_cols)) = fence {
            if let Some(after_oq) = crate::list_syntax::strip_n_quotes(line, open_q) {
                let oq_head = &line[..line.len() - after_oq.len()];
                let oq_cols = indent_columns(oq_head);
                let oq_trimmed = after_oq.trim_start_matches([' ', '\t']);
                let oq_indent = crate::list_syntax::advance_columns(
                    oq_cols,
                    &after_oq[..after_oq.len() - oq_trimmed.len()],
                )
                .saturating_sub(oq_cols);
                if oq_trimmed.is_empty() || oq_indent >= open_owner_col {
                    tagged.push(AboveLine::Fence {
                        quote_depth: open_q,
                        indent_cols: open_indent_cols,
                        raw_line: line,
                    });
                    if q_depth == open_q
                        && oq_indent.saturating_sub(open_owner_col) <= 3
                        && let Some((c, len, has_info)) = parse_fence_line(oq_trimmed)
                        && c == open_ch
                        && len >= open_len
                        && !has_info
                    {
                        fence = None;
                    }
                    continue;
                }
            }
            fence = None;
        }
        if !trimmed.is_empty() {
            while let Some(&(top_q, top_col)) = container_stack.last() {
                let Some(after_top) = crate::list_syntax::strip_n_quotes(line, top_q) else {
                    container_stack.pop();
                    continue;
                };
                let tq_head = &line[..line.len() - after_top.len()];
                let tq_cols = indent_columns(tq_head);
                let top_trimmed = after_top.trim_start_matches([' ', '\t']);
                let top_indent = crate::list_syntax::advance_columns(
                    tq_cols,
                    &after_top[..after_top.len() - top_trimmed.len()],
                )
                .saturating_sub(tq_cols);
                if top_indent < top_col {
                    container_stack.pop();
                } else {
                    break;
                }
            }
        }
        let active_owner_col = container_stack
            .last()
            .filter(|&&(cq, _)| cq == q_depth)
            .map_or(0, |&(_, cc)| cc);
        if f_indent.saturating_sub(active_owner_col) <= 3
            && let Some((c, len, _)) = parse_fence_line(after_q)
        {
            fence = Some((c, len, q_depth, active_owner_col, f_indent));
            tagged.push(AboveLine::Fence {
                quote_depth: q_depth,
                indent_cols: f_indent,
                raw_line: line,
            });
            continue;
        }
        if let Some(pl) = crate::list_syntax::parse_list_line(line) {
            let c_col = pl.content_col();
            container_stack.push((pl.quote_depth, c_col));
            if pl.task.is_none() {
                let rest_trimmed = pl.rest.trim_start_matches([' ', '\t']);
                let rest_cols = indent_columns(&pl.rest[..pl.rest.len() - rest_trimmed.len()]);
                if rest_cols <= 3
                    && let Some((c, len, _)) = parse_fence_line(rest_trimmed)
                {
                    fence = Some((c, len, pl.quote_depth, c_col, c_col));
                }
            }
        }
        tagged.push(AboveLine::Normal(line));
    }

    let mut out = Vec::new();
    let mut max_allowed_content_col = usize::MAX;
    for entry in tagged.into_iter().rev() {
        match entry {
            AboveLine::Fence {
                quote_depth,
                indent_cols,
                raw_line,
            } => {
                if quote_depth < target_quote_depth {
                    break;
                }
                if quote_depth == target_quote_depth {
                    max_allowed_content_col = max_allowed_content_col.min(indent_cols);
                    if max_allowed_content_col < 2 {
                        break;
                    }
                } else {
                    let Some(after_target) =
                        crate::list_syntax::strip_n_quotes(raw_line, target_quote_depth)
                    else {
                        break;
                    };
                    let tq_cols = indent_columns(&raw_line[..raw_line.len() - after_target.len()]);
                    let trimmed = after_target.trim_start_matches([' ', '\t']);
                    let cols = crate::list_syntax::advance_columns(
                        tq_cols,
                        &after_target[..after_target.len() - trimmed.len()],
                    )
                    .saturating_sub(tq_cols);
                    max_allowed_content_col = max_allowed_content_col.min(cols);
                    if max_allowed_content_col < 2 {
                        break;
                    }
                }
            }
            AboveLine::Normal(line) => {
                let Some(after_target) =
                    crate::list_syntax::strip_n_quotes(line, target_quote_depth)
                else {
                    break;
                };
                if after_target.trim().is_empty() {
                    continue;
                }
                let tq_cols = indent_columns(&line[..line.len() - after_target.len()]);
                let trimmed = after_target.trim_start_matches([' ', '\t']);
                let line_cols = crate::list_syntax::advance_columns(
                    tq_cols,
                    &after_target[..after_target.len() - trimmed.len()],
                )
                .saturating_sub(tq_cols);
                if trimmed.starts_with('>') {
                    max_allowed_content_col = max_allowed_content_col.min(line_cols);
                    if max_allowed_content_col < 2 {
                        break;
                    }
                    continue;
                }
                let q = parse(line);
                if let Some(m) = &q.marker
                    && depth(q.quote) == target_quote_depth
                {
                    let q_quote_cols = indent_columns(q.quote);
                    let q_cols = crate::list_syntax::advance_columns(q_quote_cols, q.indent)
                        .saturating_sub(q_quote_cols);
                    let q_content_col =
                        q_cols + m.width_from(q_quote_cols, q_cols, q.rest.trim().is_empty());
                    if q_content_col <= max_allowed_content_col {
                        out.push((q, q_cols));
                    }
                } else {
                    max_allowed_content_col = max_allowed_content_col.min(line_cols);
                    if max_allowed_content_col < 2 {
                        break;
                    }
                }
            }
        }
    }
    out
}

/// 回车后所在的结构。退出到正文和继续输入可以产生相同的换行文本。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// 新增同级列表项。
    ListItem,
    /// 空列表项退回父级。
    Outdent,
    /// 仍在引用或缩进容器内。
    ContinueBlock,
    /// 退出最外层列表或引用，光标所在行成为正文。
    ExitBlock,
    /// 在光标处另起一个空段。
    NewParagraph,
    /// 行首回车，空段留在插入点左侧。
    ParagraphBefore,
    /// 光标落在分拆后的已有正文上。
    SplitParagraph,
    /// 段内换行或列表内部的空行。
    LineBreak,
}

/// 主编辑决定光标位置；右侧的分隔符只用于保持下一个块的边界。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// 光标两侧的主编辑。
    pub edit: Edit,
    /// 插入在光标右侧的分隔符。
    pub trailing: std::borrow::Cow<'static, str>,
    /// 主编辑完成后的结构变化。
    pub action: Action,
}

impl Plan {
    /// 构造无尾随分隔符的回车操作。
    pub fn new(edit: Edit, action: Action) -> Self {
        Self {
            edit,
            trailing: std::borrow::Cow::Borrowed(""),
            action,
        }
    }

    /// 为正文新段生成完整的 Markdown 分隔符。
    pub fn paragraph() -> Self {
        Self::new(Edit::insert("\n\n".into()), Action::NewParagraph)
    }
}

/// 只需要文本替换的调用方仍可单独取得编辑和尾随分隔符。
pub fn enter<'a>(
    before: &str,
    after: &str,
    next: NextLine,
    above: impl Iterator<Item = &'a str>,
) -> (Edit, std::borrow::Cow<'static, str>) {
    let plan = plan(before, after, next, above);
    (plan.edit, plan.trailing)
}

/// 返回在正文里按回车要做的修改，以及要追加在新光标后的换行符。
///
/// `before` 是光标所在的行从行首到光标的文字，`after` 是光标到行尾（不含换行符）的文字，
/// `next` 由语法结构决定，`above` 从上一行起往上的各行。
pub fn plan<'a>(
    before: &str,
    after: &str,
    next: NextLine,
    mut above: impl Iterator<Item = &'a str>,
) -> Plan {
    let p = parse(before);
    let empty = p.rest.trim().is_empty() && after.trim().is_empty();
    // 缩进正文和空项共享容器判断。普通正文、非空列表项无需解析上下文。
    let mut above = above.by_ref().peekable();
    let after_blank = p.marker.is_none()
        && before.trim().is_empty()
        && above.peek().is_some_and(|line| line.trim().is_empty());
    if p.marker.is_none()
        && p.rest.starts_with([' ', '\t'])
        && (!p.rest.trim().is_empty() || empty)
        && let Some(plan) = continuation::enter(before, after, above.by_ref())
    {
        return plan;
    }
    let replace_line = |text| Edit {
        before: before.len(),
        after: after.len(),
        text,
    };
    let (edit, action) = match &p.marker {
        // 已写过子项时，先回到父项正文。刚 Tab 出来的首个空项仍可直接退层。
        Some(m) if empty && !p.indent.is_empty() => {
            let p_cols = indent_columns(p.indent);
            let adjacent = above
                .peek()
                .is_some_and(|line| !parse(line).rest.trim().is_empty());
            let items = active_above_items(above, depth(p.quote));
            let has_sibling = adjacent
                && items
                    .iter()
                    .take_while(|(_, cols)| *cols >= p_cols)
                    .any(|(_, cols)| *cols == p_cols);
            let parent = items
                .into_iter()
                .find(|(_, cols)| *cols < p_cols)
                .map(|(q, _)| q);
            let text = match parent {
                Some(q) if has_sibling => {
                    let body = list_continuation(&q);
                    return Plan::new(
                        replace_line(format!("{}\n{}{body}", p.quote.trim_end(), p.quote)),
                        Action::NewParagraph,
                    );
                }
                Some(q) => format!(
                    "{}{}{}",
                    p.quote,
                    q.indent,
                    q.marker.as_ref().map_or_else(|| m.same(), Marker::next)
                ),
                None => format!("{}{}", p.quote, m.same()),
            };
            (replace_line(text), Action::Outdent)
        }
        // 空的顶层项且位于列表中间（下方紧跟另一个块/列表项）：上下各留 1 个分隔空行，
        // 光标落在中间独立空段上，直接打字即可干净拆开两段列表；
        // 若位于文首或引用首行（上方无非空内容），不额外插入无意义的首空行。
        Some(_) if empty && matches!(next, NextLine::Block) => {
            if p.quote.is_empty() {
                let lead = if above.next().is_some_and(|l| !l.trim().is_empty()) {
                    "\n"
                } else {
                    ""
                };
                return Plan {
                    edit: replace_line(lead.to_owned()),
                    trailing: std::borrow::Cow::Borrowed("\n"),
                    action: Action::ExitBlock,
                };
            }
            let q_blank = p.quote.trim_end();
            let q_depth = depth(p.quote);
            let above_has_content = above.next().is_some_and(|l| {
                crate::list_syntax::strip_n_quotes(l, q_depth)
                    .is_some_and(|rest| !rest.trim().is_empty())
            });
            let lead = if above_has_content {
                format!("{q_blank}\n{}", p.quote)
            } else {
                p.quote.to_owned()
            };
            return Plan {
                edit: replace_line(lead),
                trailing: std::borrow::Cow::Owned(format!("\n{q_blank}")),
                action: Action::ContinueBlock,
            };
        }
        // 空的项：结束列表，另起一段。
        Some(_) if empty => (
            replace_line(format!("{}\n{}", p.quote.trim_end(), p.quote)),
            if p.quote.is_empty() {
                Action::ExitBlock
            } else {
                Action::ContinueBlock
            },
        ),
        Some(m) => (
            Edit::insert(format!("\n{}{}{}", p.quote, p.indent, m.next())),
            Action::ListItem,
        ),
        // 空的引用段落：退出一层引用；若外层仍有列表缩进（`\t` 或 >= 4 列），保留该缩进继续同一列表项。
        None if !p.quote.is_empty() && empty => {
            let outer = outer(p.quote);
            let (text, action) = if outer.is_empty() {
                let lead = p.quote.find('>').map_or("", |i| &p.quote[..i]);
                if indent_columns(lead) >= 4 {
                    (format!("{lead}\n{lead}"), Action::ContinueBlock)
                } else {
                    ("\n".to_owned(), Action::ExitBlock)
                }
            } else {
                (format!("{outer}\n{outer} "), Action::ContinueBlock)
            };
            (replace_line(text), action)
        }
        None if !p.quote.is_empty() => (
            Edit::insert(format!("\n{}\n{}", p.quote.trim_end(), p.quote)),
            Action::ContinueBlock,
        ),
        // 空行上：只多一行。
        None if empty => (Edit::insert("\n".to_owned()), Action::LineBreak),
        // 非空行行首且上方已有空行：只多一个换行（M-1.11）。
        None if after_blank => {
            let action = if before.is_empty() {
                Action::ParagraphBefore
            } else {
                Action::SplitParagraph
            };
            (Edit::insert("\n".to_owned()), action)
        }
        // 段落、标题：另起一段。光标在行尾、下一行仍属于同一段时，把这一行和下一行之间的换行
        // 也替换掉，下一行成为新的一段，光标落在它的开头。
        None => {
            let (joined, trailing) = match (after.is_empty(), next) {
                (true, NextLine::Continuation) => (true, ""),
                (true, NextLine::Block) => (false, "\n"),
                _ => (false, ""),
            };
            let edit = Edit {
                before: 0,
                after: usize::from(joined),
                text: "\n\n".to_owned(),
            };
            let action = if joined || !after.is_empty() {
                Action::SplitParagraph
            } else {
                Action::NewParagraph
            };
            return Plan {
                edit,
                trailing: std::borrow::Cow::Borrowed(trailing),
                action,
            };
        }
    };
    Plan::new(edit, action)
}

mod continuation;
pub use continuation::{empty_item_paragraph, item_paragraph};
mod numbering;
pub use numbering::{NumberingEdit, renumber, renumber_after_removal, renumber_after_split};

/// 返回 `line` 开头的引用标记（`>`）和缩进的长度（字节）。
///
/// 段落的续行中这一部分不显示；可编辑的预览移动光标时跳过。
pub fn indent(line: &str) -> usize {
    let (quote, indent) = margins(line);
    quote + indent
}

/// Range of a list marker and its following spacing on the source line.
pub fn list_prefix(line: &str) -> Option<std::ops::Range<usize>> {
    let prefix = parse(line);
    prefix.marker?;
    Some(prefix.quote.len() + prefix.indent.len()..line.len() - prefix.rest.len())
}

/// 列表项的引用深度、缩进列数及标记末字符（有序列表忽略序号）。
pub fn list_level(line: &str) -> Option<(usize, usize, u8)> {
    let prefix = parse(line);
    let marker = prefix.marker?;
    Some((
        depth(prefix.quote),
        indent_columns(prefix.indent),
        *marker.bullet.as_bytes().last()?,
    ))
}

/// Byte offset after the list marker and checkbox of a task line.
pub fn task_body_start(line: &str) -> Option<usize> {
    let prefix = parse(line);
    prefix.marker.filter(|marker| marker.task)?;
    Some(line.len() - prefix.rest.len())
}

/// Byte offset where the prose content begins after blockquote, indentation, and list markers.
pub fn body_start(line: &str) -> usize {
    line.len() - parse(line).rest.len()
}

/// 子项至少要缩进到父项的列表标记之后，任务框不计入标记宽度。
pub fn is_child_item(parent: &str, child: &str) -> bool {
    let prefix = parse(parent);
    let Some(marker) = &prefix.marker else {
        return false;
    };
    let next = parse(child);
    next.marker.is_some()
        && depth(next.quote) == depth(prefix.quote)
        && continuation_lines(
            &prefix,
            marker,
            prefix.rest.trim().is_empty(),
            std::iter::once(child),
        ) == 1
}

/// Count the remaining lines of the parent before moving an empty item to its level.
pub fn outdent_continuation_lines<S: AsRef<str>>(
    line: &str,
    replacement: &str,
    after: &str,
    below: impl Iterator<Item = S>,
) -> usize {
    let current = parse(line);
    let target = parse(replacement);
    let Some(marker) = target.marker.as_ref() else {
        return 0;
    };
    if current.marker.is_none()
        || !current.rest.trim().is_empty()
        || !after.trim().is_empty()
        || indent_columns(current.indent) <= indent_columns(target.indent)
    {
        return 0;
    }
    continuation_lines(&target, marker, false, below)
}

fn continuation_lines<S: AsRef<str>>(
    parent: &Prefix<'_>,
    marker: &Marker<'_>,
    empty_after_gap: bool,
    below: impl Iterator<Item = S>,
) -> usize {
    let quote_cols = indent_columns(parent.quote);
    let p_cols =
        crate::list_syntax::advance_columns(quote_cols, parent.indent).saturating_sub(quote_cols);
    let required = p_cols + marker.width_from(quote_cols, p_cols, empty_after_gap);
    lines_in_body(depth(parent.quote), required, below)
}

/// Keep the remaining subtree before the new paragraph. An empty marker
/// between two non-empty rows is only an insertion point.
pub fn remaining_item_lines<S: AsRef<str>>(
    line: &str,
    parent_body: bool,
    below: impl Iterator<Item = S>,
) -> usize {
    let p = parse(line);
    if !p.rest.trim().is_empty() {
        return 0;
    }
    if parent_body {
        let required = margin_columns(line).1;
        return if required == 0 {
            0
        } else {
            lines_in_body(depth(p.quote), required, below)
        };
    }
    let Some(marker) = &p.marker else { return 0 };
    continuation_lines(&p, marker, false, below)
}

fn lines_in_body<S: AsRef<str>>(
    quote_depth: usize,
    required: usize,
    below: impl Iterator<Item = S>,
) -> usize {
    let mut last = 0;
    for (index, line) in below.enumerate() {
        let line = line.as_ref();
        let body = if quote_depth == 0 {
            line
        } else {
            let Some(body) = crate::list_syntax::strip_n_quotes(line, quote_depth) else {
                break;
            };
            body
        };
        if body.trim().is_empty() {
            continue;
        }
        let bq_cols = indent_columns(&line[..line.len() - body.len()]);
        let indent = body.len() - body.trim_start_matches([' ', '\t']).len();
        let body_cols =
            crate::list_syntax::advance_columns(bq_cols, &body[..indent]).saturating_sub(bq_cols);
        if body_cols < required {
            break;
        }
        last = index + 1;
    }
    last
}

/// 围栏正文行中属于外层引用的前缀字节数。最多移除 `depth` 层，保留代码本身的 `>`。
pub fn quote_prefix_bytes(line: &str, depth: usize) -> usize {
    let bytes = line.as_bytes();
    let mut at = 0usize;
    for _ in 0..depth {
        let spaces = bytes[at..].iter().take_while(|&&b| b == b' ').count();
        if spaces > 3 || bytes.get(at + spaces) != Some(&b'>') {
            break;
        }
        at += spaces + 1;
        if matches!(bytes.get(at), Some(b' ' | b'\t')) {
            at += 1;
        }
    }
    at
}

/// 返回 `line` 开头引用标记（`>`）的长度和其后缩进的长度（字节）。
pub fn margins(line: &str) -> (usize, usize) {
    let p = parse(line);
    let indent = match p.marker {
        Some(_) => p.indent.len(),
        None => p.rest.len() - p.rest.trim_start_matches([' ', '\t']).len(),
    };
    (p.quote.len(), indent)
}

/// 返回 `line` 开头引用标记长度（字节）及其后缩进的列宽（按 4 格 Tab Stop 换算）。
pub fn margin_columns(line: &str) -> (usize, usize) {
    let p = parse(line);
    let indent = match p.marker {
        Some(_) => p.indent,
        None => &p.rest[..p.rest.len() - p.rest.trim_start_matches([' ', '\t']).len()],
    };
    (p.quote.len(), indent_columns(indent))
}

/// 返回在行首的任务框简写之后输入空格时要做的修改；不是简写时返回 `None`，按普通输入处理。
///
/// `before`、`after` 是光标所在行在光标前后的文字。简写是行首（引用标记、缩进、列表记号
/// 之后）的 `[]`、`[ ]`、`[x]`，方括号可以是全角的 `【】`，也可以紧跟在 `-`、`*`、`+` 之后
/// （`-[]`）；只输入了左括号、右括号由括号配对补在光标之后时同样有效。修改后该行成为任务项
/// `- [ ] `，已有列表记号时沿用该记号。
pub fn task(before: &str, after: &str) -> Option<Edit> {
    let p = parse(before);
    let (bullet, body) = match &p.marker {
        Some(m) if m.task => return None,
        Some(_) => (None, p.rest),
        None => {
            let body = p.rest.trim_start_matches([' ', '\t']);
            match body.chars().next() {
                Some(c @ ('-' | '*' | '+')) if body.len() > 1 => (Some((c, 1)), &body[1..]),
                _ => (Some(('-', 0)), body),
            }
        }
    };
    let closer = after.chars().next().filter(|c| matches!(c, ']' | '】'));
    let (checked, close) = match (body, closer) {
        ("[]" | "[ ]" | "【】" | "【 】", _) => (false, 0),
        ("[x]" | "[X]", _) => (true, 0),
        ("[", Some(']')) => (false, 1),
        ("【", Some('】')) => (false, '】'.len_utf8()),
        ("[x" | "[X", Some(']')) => (true, 1),
        _ => return None,
    };
    // 其后紧跟 `(`、`[`、`:` 时是链接或链接定义，不是任务框。
    if after[close..].starts_with(['(', '[', ':']) {
        return None;
    }
    let mark = if checked { "[x] " } else { "[ ] " };
    Some(Edit {
        before: body.len() + bullet.map_or(0, |(_, glued)| glued),
        after: close,
        text: match bullet {
            Some((c, _)) => format!("{c} {mark}"),
            None => mark.to_owned(),
        },
    })
}

/// Remove the whole marker of an empty task, retaining its quote prefix and indentation.
pub fn backspace_empty_task(before: &str, after: &str) -> Option<Edit> {
    let p = parse(before);
    if !p.marker.is_some_and(|m| m.task) || !p.rest.trim().is_empty() || !after.trim().is_empty() {
        return None;
    }
    Some(Edit {
        before: before.len() - p.quote.len() - p.indent.len(),
        after: after.len(),
        text: String::new(),
    })
}

/// 若行首为有效的 ATX 标题前缀（最多 3 个前导空格 + 1–6 个 `#` + 至少 1 个空格或制表符），
/// 返回该前缀的字节长度；裸 `#` / `##`（尚未输入空格）返回 `None`。
pub fn atx_heading_prefix_len(line: &str) -> Option<usize> {
    let indent = line.bytes().take_while(|&b| b == b' ').count();
    if indent > 3 {
        return None;
    }
    let after_indent = &line[indent..];
    let hashes = after_indent.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &after_indent[hashes..];
    let ws = rest
        .bytes()
        .take_while(|&b| matches!(b, b' ' | b'\t'))
        .count();
    (ws >= 1).then_some(indent + hashes + ws)
}

/// 返回在光标紧跟块标记（光标前只有标记）时按删除键要做的修改；否则返回 `None`，按普通删除
/// 处理。
///
/// `before` 是光标所在行从行首到光标的文字。任务框移除 `[ ]`；列表记号替换为等宽的空格，该项
/// 成为上一项中的另一段（第一项则成为段落）；引用移除最内层的 `>`；标题的 `#` 全部移除。预览中
/// 不显示标记原文，按普通删除会删掉记号后的空格，使 `- 甲` 变为 `-甲`，列表变成段落。
pub fn backspace(before: &str) -> Option<Edit> {
    let p = parse(before);
    let replace = |len: usize, text: String| Edit {
        before: len,
        after: 0,
        text,
    };
    // 标题：行首最多 3 个空格，1 到 6 个 `#`，再是空格。
    let body = p.rest.trim_start_matches(' ');
    let level = body.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&level)
        && p.rest.len() - body.len() <= 3
        && body[level..].starts_with([' ', '\t'])
        && body[level..].trim().is_empty()
    {
        return Some(replace(p.rest.len(), String::new()));
    }
    if !p.rest.is_empty() {
        return None;
    }
    match &p.marker {
        Some(m) if m.task => {
            let bullet = p.quote.len() + p.indent.len() + m.bullet.len() + m.gap.len();
            Some(replace(before.len() - bullet, String::new()))
        }
        Some(m) => {
            let width = m.bullet.len() + m.gap.len();
            Some(replace(width, " ".repeat(width)))
        }
        None if !p.quote.is_empty() => {
            let outer = outer(p.quote);
            let text = if outer.is_empty() {
                let lead = p.quote.find('>').map_or("", |i| &p.quote[..i]);
                if indent_columns(lead) >= 4 {
                    lead.to_owned()
                } else {
                    String::new()
                }
            } else {
                format!("{outer} ")
            };
            Some(replace(p.quote.len(), text))
        }
        None => None,
    }
}

/// 返回列表项 `line`（不含换行符）上按 Tab（`outdent` 为假）或 ⇧Tab 时要替换的范围和文字，
/// 用于将该项缩进为上一项的子项或退出一层。
///
/// `above` 是从上一行起向上的各行。返回的范围是缩进（字节偏移），替换文字是新的缩进；不是
/// 列表项时返回 `None`，按普通缩进处理。无法调整（第一项没有上一项、已在最外层）时替换为原文。
/// 只移动该行，子项和续行不随之移动。
///
/// 有序列表项的范围另含序号，序号按移动后所在的一层重新编排：成为子项时接在同一层的上一项
/// 之后，没有上一项时从 1 开始；退出一层时接在上一层的那一项之后。
pub fn shift<'a>(
    line: &str,
    above: impl Iterator<Item = &'a str>,
    outdent: bool,
) -> Option<(std::ops::Range<usize>, String)> {
    let p = parse(line);
    let marker = p.marker.as_ref()?;
    let quote_cols = indent_columns(p.quote);
    let p_cols =
        crate::list_syntax::advance_columns(quote_cols, p.indent).saturating_sub(quote_cols);
    let items = active_above_items(above, depth(p.quote));
    let (indent, number) = if outdent {
        // 上一层：向上找到的第一个缩进更少的项，移动后接在它之后。
        match items.iter().find(|(_, cols)| *cols < p_cols) {
            // An empty insertion point takes the parent's marker and numbering.
            // Moving a real item preserves its own marker and task state.
            Some((q, _)) if p.rest.trim().is_empty() && !marker.checked => {
                return Some((
                    p.quote.len()..line.len(),
                    format!("{}{}", q.indent, q.marker.as_ref()?.next()),
                ));
            }
            Some((q, _)) => (
                q.indent.to_owned(),
                q.marker.as_ref().and_then(Marker::number).map(|n| n + 1),
            ),
            None => (String::new(), None),
        }
    } else {
        // 子项的缩进与上一项的内容对齐：`1. ` 之下缩进 3 个空格，`- ` 之下缩进 2 个空格。
        match items.iter().find(|(_, cols)| *cols <= p_cols) {
            Some((q, q_cols)) if *q_cols == p_cols => {
                let m = q.marker.as_ref()?;
                let m_width =
                    m.width_from(indent_columns(q.quote), *q_cols, q.rest.trim().is_empty());
                let indent = format!("{}{}", q.indent, " ".repeat(m_width));
                let target_cols = q_cols + m_width;
                // 新的一层里已有的上一项：在上一层的那一项之下、缩进列宽相同的项。
                let sibling = items
                    .iter()
                    .take_while(|(_, cols)| *cols >= target_cols)
                    .find(|(_, cols)| *cols == target_cols);
                let number = sibling
                    .and_then(|(r, _)| r.marker.as_ref())
                    .and_then(Marker::number)
                    .map_or(1, |n| n + 1);
                (indent, Some(number))
            }
            _ => (p.indent.to_owned(), None),
        }
    };
    let start = p.quote.len();
    let end = start + p.indent.len();
    match (marker.number(), number) {
        (Some(_), Some(n)) => {
            let digits = marker.bullet.len() - 1;
            Some((start..end + digits, format!("{indent}{n}")))
        }
        _ => Some((start..end, indent)),
    }
}

/// 判断紧挨可写行的上一个行尾。调用方从行首倒序读取，避免复制长行。
pub fn follows_hard_break(mut before: impl Iterator<Item = u8>) -> bool {
    if before.next() != Some(b'\n') {
        return false;
    }
    let mut bytes = before.peekable();
    bytes.next_if_eq(&b'\r');
    match bytes.next() {
        Some(b' ') => bytes.next() == Some(b' '),
        Some(b'\\') => bytes.take_while(|&b| b == b'\\').count().is_multiple_of(2),
        _ => false,
    }
}

/// 返回 ⇧ 回车的硬换行。普通换行在 `CommonMark` 中会并回当前段落；行尾两个空格保留可见换行。
/// 空行不加空格，列表与引用继续使用原来的续行前缀。
pub fn hard_break(before: &str) -> Edit {
    let p = parse(before);
    let spaces = if p.rest.trim().is_empty() {
        0
    } else {
        2_usize.saturating_sub(before.bytes().rev().take_while(|&b| b == b' ').count())
    };
    let mut text = " ".repeat(spaces);
    text.push('\n');
    text.push_str(p.quote);
    let indent = if p.marker.is_none() {
        p.rest.len() - p.rest.trim_start_matches([' ', '\t']).len()
    } else {
        0
    };
    text.push_str(&p.rest[..indent]);
    text.push_str(&list_continuation(&p));
    Edit::insert(text)
}

/// 缩进到列表项内容的起点；用于正文续行和围栏闭合。
pub fn list_continuation(p: &Prefix<'_>) -> String {
    p.marker.as_ref().map_or_else(String::new, |m| {
        let quote_cols = indent_columns(p.quote);
        let p_cols =
            crate::list_syntax::advance_columns(quote_cols, p.indent).saturating_sub(quote_cols);
        let m_width = m.width_from(quote_cols, p_cols, p.rest.trim().is_empty());
        format!("{}{}", p.indent, " ".repeat(m_width))
    })
}

/// 开围栏后是否已有闭围栏，以及需要补全时应插入的内容。
#[derive(Debug, PartialEq, Eq)]
pub enum Fence {
    /// 后面已有闭围栏，回车按代码或公式内容里的普通换行处理。
    Closed,
    /// 插入开围栏之后的换行及闭围栏，光标留在两段之间。
    Open {
        /// 光标之前的换行与续行前缀。
        head: String,
        /// 光标之后的换行与闭围栏。
        tail: String,
    },
}

/// 识别光标是否位于开围栏（```` ```rust ````、`~~~`、`$$`）末尾，并检查是否已闭合。
///
/// 非围栏或光标后还有文字时返回 `None`。
/// `below` 是下方的各行：代码块下方第一个围栏行只含反引号或波浪号时为闭围栏，带语言标识时是
/// 下一个代码块的开头，当前代码块未闭合。公式在下一个空行之前出现 `$$` 即为已闭合。
pub fn fence<'a>(before: &str, after: &str, below: impl Iterator<Item = &'a str>) -> Option<Fence> {
    fence_lazy(before, after, below)
}

/// 同 [`fence`]，接受惰性生成的 `AsRef<str>` 行迭代器，避免非围栏行提前收集文档剩余内容。
pub fn fence_lazy<S: AsRef<str>>(
    before: &str,
    after: &str,
    mut below: impl Iterator<Item = S>,
) -> Option<Fence> {
    if !after.trim().is_empty() {
        return None;
    }
    let p = parse(before);
    let body = p.rest.trim_start_matches(' ');
    if p.rest.len() - body.len() > 3 {
        return None;
    }
    let body = body.trim_end();
    let fence = if body == "$$" {
        let closed = below
            .take_while(|l| !l.as_ref().trim().is_empty())
            .any(|l| l.as_ref().trim_end().ends_with("$$"));
        if closed {
            return Some(Fence::Closed);
        }
        "$$".to_owned()
    } else {
        let c = body.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let n = body.chars().take_while(|&x| x == c).count();
        if n < 3 || (c == '`' && body[n..].contains('`')) {
            return None;
        }
        let marker = c.to_string().repeat(3);
        let closed = below
            .find_map(|l| {
                let trimmed = l.as_ref().trim_start_matches([' ', '\t', '>']);
                trimmed.starts_with(&marker).then(|| {
                    let t = trimmed.trim_end();
                    t.chars().all(|x| x == c) && t.len() >= n
                })
            })
            .unwrap_or(false);
        if closed {
            return Some(Fence::Closed);
        }
        c.to_string().repeat(n)
    };
    let prefix = format!("{}{}", p.quote, list_continuation(&p));
    Some(Fence::Open {
        head: format!("\n{prefix}"),
        tail: format!("\n{prefix}{fence}"),
    })
}

/// If `line` begins with an opening backtick fence (`>= 3` backticks), return
/// `(open_end_byte, expected_closing_fence_line)`.
pub fn opening_backtick_fence_close(line: &str) -> Option<(usize, String)> {
    let p = parse(line);
    let body = p.rest.trim_start_matches(' ');
    if p.rest.len() - body.len() > 3 {
        return None;
    }
    let n = body.bytes().take_while(|&b| b == b'`').count();
    if n < 3 {
        return None;
    }
    let open_end = line.len() - body.len() + n;
    let prefix = format!("{}{}", p.quote, list_continuation(&p));
    Some((open_end, format!("{prefix}{}", "`".repeat(n))))
}

/// Returns the byte offset (relative to `block`) for an anchor paragraph inside an empty
/// blockquote or an explicit empty quoted body line of a callout (e.g. `> [!NOTE]\n> `).
pub(crate) fn empty_quote_anchor(block: &str, callout: bool) -> Option<usize> {
    if !callout {
        return Some(block.lines().next().unwrap_or_default().len());
    }
    let nl = block.find('\n')?;
    let line2 = block[nl + 1..]
        .split('\n')
        .next()
        .unwrap_or_default()
        .trim_end_matches('\r');
    let (quote, _) = margins(line2);
    (quote > 0 && line2[quote..].trim().is_empty()).then_some(nl + 1 + line2.len())
}

#[cfg(test)]
mod tests;
