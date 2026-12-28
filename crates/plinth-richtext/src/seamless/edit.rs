//! 纯净写作模式下的输入包裹、智能退格/前删、跨边界选区配平、格式快捷键跳出及链接/公式局部替换。

use std::ops::Range;

use plinth_core::Selection;
use plinth_markdown::{Markdown, ParseOptions};
use ropey::Rope;

use crate::commands::EditPlan;
use crate::mapping::LiveLeaf;

use super::caret::{SeamlessState, next_grapheme_byte, prev_grapheme_byte, snap_in_leaf};
use super::spans::{LeafAnalysis, LinkSpan, MarkSpan, analyze_leaf};

/// 在纯净模式下执行行内格式切换的决策结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatToggleOutcome {
    /// 非空选区走原有的标准行内包裹/取消包裹逻辑。
    UseStandardFormat,
    /// 空选区且光标恰好位于同类格式闭合标记前：仅把光标跳出闭合标记外，不改动原文。
    MoveCaret(usize),
    /// 空选区未落在闭合标记边界：已更新待输入格式状态，未改动原文。
    UpdatedPending,
}

/// 纯净模式下拦截文本输入（含普通字符、中文以及带 pending marks 的插入或跨边界替换）。
///
/// 返回 `Some(EditPlan)` 时由调用方按单步编辑提交；返回 `None` 则按常规原文插入。
pub fn plan_insert(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    text: &str,
    pending_marks: &[&'static str],
    opts: ParseOptions,
) -> Option<EditPlan> {
    if text.is_empty() {
        return None;
    }
    let chars = rope.len_chars();
    let sel = Selection::new(selection.anchor.min(chars), selection.head.min(chars));

    if sel.is_empty() {
        if pending_marks.is_empty() {
            return None;
        }
        // 在隐藏语法模式下，先按下 ⌘B / ⌘I 等未改写原文；一旦键入可见文字，
        // 立刻用配对定界符包裹，并把光标留在闭合标记内侧以延续同一格式。
        let mut open = String::new();
        let mut close = String::new();
        for &mark in pending_marks {
            open.push_str(mark);
        }
        for &mark in pending_marks.iter().rev() {
            close.push_str(mark);
        }
        let open_chars = open.chars().count();
        let text_chars = text.chars().count();
        let insert = format!("{open}{text}{close}");
        let caret = sel.head + open_chars + text_chars;
        return Some(EditPlan {
            replace: sel.head..sel.head,
            insert,
            selection: Selection::point(caret),
            paste: false,
            slide: false,
        });
    }

    let leaf = leaf.filter(|l| l.kind.is_prose())?;
    let (leaf_start, leaf_end, leaf_text) = slice_leaf(rope, leaf)?;
    let from_byte = rope.char_to_byte(sel.from());
    let to_byte = rope.char_to_byte(sel.to());
    if from_byte < leaf_start || to_byte > leaf_end {
        return None;
    }
    let rel_from = from_byte - leaf_start;
    let rel_to = to_byte - leaf_start;
    let analysis = analyze_leaf(&leaf_text, opts);
    plan_balanced_replace(
        rope,
        leaf_start,
        &leaf_text,
        &analysis,
        rel_from..rel_to,
        text,
        true,
    )
}

/// 纯净模式下的退格规划：行首块前缀降级、跨过隐藏右定界符删最后一字、删空自动清除孤立 `****`、
/// 整体删除行内公式/单字链接，以及跨边界选区配平删除。
pub fn plan_backspace(
    rope: &Rope,
    _parsed: Option<&Markdown>,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    body_start: usize,
    opts: ParseOptions,
) -> Option<EditPlan> {
    let chars = rope.len_chars();
    let sel = Selection::new(selection.anchor.min(chars), selection.head.min(chars));
    let leaf = leaf.filter(|l| l.kind.is_prose())?;
    let (leaf_start, leaf_end, leaf_text) = slice_leaf(rope, leaf)?;
    let from_byte = rope.char_to_byte(sel.from());
    let to_byte = rope.char_to_byte(sel.to());
    if from_byte < leaf_start || to_byte > leaf_end {
        return None;
    }

    if !sel.is_empty() {
        let analysis = analyze_leaf(&leaf_text, opts);
        return plan_balanced_replace(
            rope,
            leaf_start,
            &leaf_text,
            &analysis,
            (from_byte - leaf_start)..(to_byte - leaf_start),
            "",
            false,
        );
    }

    if sel.head <= body_start {
        return None;
    }
    let analysis = analyze_leaf(&leaf_text, opts);
    let raw_rel = from_byte - leaf_start;
    let rel = analysis.snap_visible_byte(&leaf_text, raw_rel, false);

    // 1. 光标位于块级前缀之后（如 `## |标题`、`> |引用`）：删去块级前缀降为普通正文。
    //    列表前缀与引用统一交由 `commands::plan_backspace` 逐层处理；
    //    仅当光标实际位于前缀末尾（raw_rel == rel）时委派，避免误删跨行边界。
    if let Some(prefix) = analysis.block_prefix_ending_at(rel) {
        let line_start = leaf_text[..prefix.start].rfind('\n').map_or(0, |n| n + 1);
        let before_caret = &leaf_text[line_start..prefix.end];
        if raw_rel == rel {
            if plinth_markdown::enter::list_prefix(before_caret).is_some() {
                return None;
            }
            let (q_len, _) = plinth_markdown::enter::margins(before_caret);
            let q_depth = before_caret[..q_len].bytes().filter(|&b| b == b'>').count();
            if q_depth >= 1 {
                return None;
            }
        }
        let abs_start = leaf_start + prefix.start;
        let abs_end = leaf_start + prefix.end;
        let char_start = rope.byte_to_char(abs_start);
        let char_end = rope.byte_to_char(abs_end);
        return Some(EditPlan {
            replace: char_start..char_end,
            insert: String::new(),
            selection: Selection::point(char_start),
            paste: false,
            slide: false,
        });
    }

    // 2. 光标恰好在数学公式/图片右侧：一步整体删掉该原子对象。
    if let Some(atomic) = analysis.adjacent_atomic(rel, false) {
        let abs_start = leaf_start + atomic.range.start;
        let abs_end = leaf_start + atomic.range.end;
        let char_start = rope.byte_to_char(abs_start);
        let char_end = rope.byte_to_char(abs_end);
        return Some(EditPlan {
            replace: char_start..char_end,
            insert: String::new(),
            selection: Selection::point(char_start),
            paste: false,
            slide: false,
        });
    }

    // 3. 光标处于行内隐藏标记边界右侧（如 `**word**|`、`[a](url)|`）或处于格式尾部（`**a|**`）：
    // 先穿过尾部隐藏定界符再删除最后一个可见字符，并清理被删空的空包裹。
    let vis_end = analysis.skip_adjacent_hidden(rel, false);
    if vis_end == 0 {
        return None;
    }
    if let Some(atomic) = analysis.adjacent_atomic(vis_end, false) {
        let abs_start = leaf_start + atomic.range.start;
        let abs_end = leaf_start + rel;
        let char_start = rope.byte_to_char(abs_start);
        let char_end = rope.byte_to_char(abs_end);
        return Some(EditPlan {
            replace: char_start..char_end,
            insert: String::new(),
            selection: Selection::point(char_start),
            paste: false,
            slide: false,
        });
    }

    // 若删的是不可编辑链接（如 `<https://...>` / `[[wiki]]` / `[text][ref]`）尾字符，先按整块链接删除。
    if let Some(link) = analysis.links.iter().find(|l| {
        !l.editable && (l.full.end == vis_end || (!l.text.is_empty() && l.text.end == vis_end))
    }) {
        let char_start = rope.byte_to_char(leaf_start + link.full.start);
        let char_end = rope.byte_to_char(leaf_start + link.full.end);
        return Some(EditPlan {
            replace: char_start..char_end,
            insert: String::new(),
            selection: Selection::point(char_start),
            paste: false,
            slide: false,
        });
    }

    let line_start = leaf_text[..vis_end].rfind('\n').map_or(0, |n| n + 1);
    if vis_end <= line_start {
        // 已到达换行符边界：交由常规/块间退格处理。
        return None;
    }
    if analysis.block_prefix_ending_at(vis_end).is_some() {
        return None;
    }

    let vis_prev = prev_grapheme_byte(&leaf_text, vis_end);
    // 确保我们即将删去的字节跨过了隐藏标记或者会使格式/链接变空，才接管退格。
    let expanded = expand_empty_wrappers(&analysis, vis_prev..vis_end, vis_end != rel);
    expanded.map(|(del_start, del_end, final_rel)| {
        let char_start = rope.byte_to_char(leaf_start + del_start);
        let char_end = rope.byte_to_char(leaf_start + del_end);
        let caret = rope.byte_to_char(leaf_start + final_rel);
        EditPlan {
            replace: char_start..char_end,
            insert: String::new(),
            selection: Selection::point(caret),
            paste: false,
            slide: false,
        }
    })
}

/// 纯净模式下的向前删除（Delete）规划：跳过前置隐藏定界符删去首字、清理空包裹及跨边界删除配平。
pub fn plan_delete(
    rope: &Rope,
    _parsed: Option<&Markdown>,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    opts: ParseOptions,
) -> Option<EditPlan> {
    let chars = rope.len_chars();
    let sel = Selection::new(selection.anchor.min(chars), selection.head.min(chars));
    let leaf = leaf.filter(|l| l.kind.is_prose())?;
    let (leaf_start, leaf_end, leaf_text) = slice_leaf(rope, leaf)?;
    let from_byte = rope.char_to_byte(sel.from());
    let to_byte = rope.char_to_byte(sel.to());
    if from_byte < leaf_start || to_byte > leaf_end {
        return None;
    }

    if !sel.is_empty() {
        let analysis = analyze_leaf(&leaf_text, opts);
        return plan_balanced_replace(
            rope,
            leaf_start,
            &leaf_text,
            &analysis,
            (from_byte - leaf_start)..(to_byte - leaf_start),
            "",
            false,
        );
    }

    let analysis = analyze_leaf(&leaf_text, opts);
    let raw_rel = from_byte - leaf_start;
    let rel = analysis.snap_visible_byte(&leaf_text, raw_rel, true);
    let content_end = leaf_text.trim_end_matches(['\r', '\n']).len();
    if rel >= content_end {
        return None;
    }

    let vis_start = analysis.skip_adjacent_hidden(rel, true).min(content_end);
    if vis_start >= content_end {
        return None;
    }
    if let Some(atomic) = analysis.adjacent_atomic(vis_start, true) {
        let char_start = rope.byte_to_char(leaf_start + atomic.range.start);
        let char_end = rope.byte_to_char(leaf_start + atomic.range.end);
        return Some(EditPlan {
            replace: char_start..char_end,
            insert: String::new(),
            selection: Selection::point(char_start),
            paste: false,
            slide: false,
        });
    }

    if let Some(link) = analysis.links.iter().find(|l| {
        !l.editable
            && (l.full.start == vis_start || (!l.text.is_empty() && l.text.start == vis_start))
    }) {
        let char_start = rope.byte_to_char(leaf_start + link.full.start);
        let char_end = rope.byte_to_char(leaf_start + link.full.end);
        return Some(EditPlan {
            replace: char_start..char_end,
            insert: String::new(),
            selection: Selection::point(char_start),
            paste: false,
            slide: false,
        });
    }

    let vis_next = next_grapheme_byte(&leaf_text, vis_start).min(content_end);
    if vis_next <= vis_start || leaf_text[vis_start..vis_next].contains('\n') {
        return None;
    }

    let expanded = expand_empty_wrappers(&analysis, vis_start..vis_next, vis_start != rel);
    expanded.map(|(del_start, del_end, final_rel)| {
        let char_start = rope.byte_to_char(leaf_start + del_start);
        let char_end = rope.byte_to_char(leaf_start + del_end);
        let caret = rope.byte_to_char(leaf_start + final_rel);
        EditPlan {
            replace: char_start..char_end,
            insert: String::new(),
            selection: Selection::point(caret),
            paste: false,
            slide: false,
        }
    })
}

/// 纯净模式下按 `⌘B` / `⌘I` / `⌘K` 等格式键的意图路由：
/// - 有选区时复用标准包裹/取消逻辑；
/// - 无选区且光标恰好位于闭合定界符前（如 `**word|**`）时跳出闭合定界符；
/// - 否则在 `SeamlessState` 中记录/切换待输入格式（不向原文插入空 `****`）。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
pub fn plan_format_toggle<D: Copy + Eq>(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    mark: &'static str,
    state: &mut SeamlessState<D>,
    document: D,
    revision: u64,
    opts: ParseOptions,
) -> FormatToggleOutcome {
    if !selection.is_empty() {
        return FormatToggleOutcome::UseStandardFormat;
    }
    let chars = rope.len_chars();
    let head_char = selection.head.min(chars);
    if let Some(leaf) = leaf.filter(|l| l.kind.is_prose())
        && let Some((leaf_start, leaf_end, leaf_text)) = slice_leaf(rope, leaf)
    {
        let byte = rope.char_to_byte(head_char);
        if byte >= leaf_start && byte <= leaf_end {
            let analysis = analyze_leaf(&leaf_text, opts);
            let rel = analysis.snap_visible_byte(&leaf_text, byte - leaf_start, false);
            if let Some(span) = analysis.closing_mark_at(rel, mark) {
                state.clear();
                let target_char = snap_in_leaf(
                    rope,
                    leaf.leaf.clone(),
                    rope.byte_to_char(leaf_start + span.close.end),
                    true,
                    opts,
                );
                return FormatToggleOutcome::MoveCaret(target_char);
            }
        }
    }
    state.toggle_pending(document, revision, head_char, mark);
    FormatToggleOutcome::UpdatedPending
}

/// 生成更新行内链接文字与目标 URL 的单步编辑方案；若新文字为空则移除链接，若新 URL 为空则仅保留纯文字。
pub fn plan_link_edit(
    rope: &Rope,
    span_bytes: Range<usize>,
    new_label: &str,
    new_url: &str,
) -> EditPlan {
    let end = span_bytes.end.min(rope.len_bytes());
    let start = span_bytes.start.min(end);
    let char_start = rope.byte_to_char(start);
    let char_end = rope.byte_to_char(end);
    let trimmed_url = new_url.trim();
    let insert = if new_label.is_empty() {
        String::new()
    } else if trimmed_url.is_empty() {
        new_label.to_owned()
    } else {
        format!("[{new_label}]({trimmed_url})")
    };
    let caret = char_start + insert.chars().count();
    EditPlan {
        replace: char_start..char_end,
        insert,
        selection: Selection::point(caret),
        paste: false,
        slide: false,
    }
}

/// 取消链接，仅保留可见链接文本。
pub fn plan_link_unlink(rope: &Rope, span_bytes: Range<usize>, label: &str) -> EditPlan {
    let end = span_bytes.end.min(rope.len_bytes());
    let start = span_bytes.start.min(end);
    let char_start = rope.byte_to_char(start);
    let char_end = rope.byte_to_char(end);
    let caret = char_start + label.chars().count();
    EditPlan {
        replace: char_start..char_end,
        insert: label.to_owned(),
        selection: Selection::point(caret),
        paste: false,
        slide: false,
    }
}

/// 编辑时沿用原文的 LaTeX 或美元定界符，清空时删除整个公式。
pub fn plan_math_edit(
    rope: &Rope,
    span_bytes: Range<usize>,
    new_tex: &str,
    display: bool,
) -> EditPlan {
    let end = span_bytes.end.min(rope.len_bytes());
    let start = span_bytes.start.min(end);
    let char_start = rope.byte_to_char(start);
    let char_end = rope.byte_to_char(end);
    let tex = new_tex.trim();
    let formula = rope.slice(char_start..char_end);
    let latex = formula.len_chars() >= 4
        && formula.slice(..2) == if display { r"\[" } else { r"\(" }
        && formula.slice(formula.len_chars() - 2..) == if display { r"\]" } else { r"\)" };
    let insert = if tex.is_empty() {
        String::new()
    } else if latex && display {
        format!("\\[\n{tex}\n\\]")
    } else if latex {
        format!("\\({tex}\\)")
    } else if display {
        format!("$$\n{tex}\n$$")
    } else {
        format!("${tex}$")
    };
    let caret = char_start + insert.chars().count();
    EditPlan {
        replace: char_start..char_end,
        insert,
        selection: Selection::point(caret),
        paste: false,
        slide: false,
    }
}

fn slice_leaf(rope: &Rope, leaf: &LiveLeaf) -> Option<(usize, usize, String)> {
    let range = crate::mapping::snap_byte_range(rope, leaf.leaf.clone());
    if range.start >= range.end {
        return None;
    }
    let text = rope.byte_slice(range.clone()).to_string();
    Some((range.start, range.end, text))
}

fn expand_empty_wrappers(
    analysis: &LeafAnalysis,
    char_range: Range<usize>,
    already_crossed_hidden: bool,
) -> Option<(usize, usize, usize)> {
    let mut del_start = char_range.start;
    let mut del_end = char_range.end;
    let mut touched_syntax = already_crossed_hidden;

    // 向外迭代扩展：每当某个包裹的唯一可见内容被本次删除掏空时，把左右定界符或链接壳一并消除。
    loop {
        let mut expanded = false;
        for m in &analysis.marks {
            if del_start == m.open.end && del_end == m.close.start {
                del_start = m.open.start;
                del_end = m.close.end;
                touched_syntax = true;
                expanded = true;
                break;
            }
        }
        if expanded {
            continue;
        }
        for l in &analysis.links {
            if (!l.prefix.is_empty() || !l.suffix.is_empty())
                && del_start == l.text.start
                && del_end == l.text.end
            {
                del_start = l.full.start;
                del_end = l.full.end;
                touched_syntax = true;
                expanded = true;
                break;
            }
        }
        if !expanded {
            break;
        }
    }

    // 只有本次删除真正跨越了隐藏定界符，或清除了被掏空的格式/链接壳时，才接管并返回方案；
    // 普通正文中的单个字符删除返回 None，继续走常规文本删除。
    touched_syntax.then_some((del_start, del_end, del_start))
}

/// 在单块正文中对非空选区 `sel_rel` 进行带格式定界符配平的删除或替换。
fn plan_balanced_replace(
    rope: &Rope,
    leaf_start: usize,
    leaf_text: &str,
    analysis: &LeafAnalysis,
    sel_rel: Range<usize>,
    insert: &str,
    keep_insert_inside_start: bool,
) -> Option<EditPlan> {
    let mut replace_start = sel_rel.start;
    let mut replace_end = sel_rel.end;

    // 1. 选区不能停留在块级前缀中间。
    if let Some(prefix) = analysis.hidden.iter().find(|h| {
        h.range.start <= replace_start
            && replace_start < h.range.end
            && h.kind == super::spans::HiddenKind::BlockPrefix
    }) {
        replace_start = prefix.range.end;
    }

    // 2. 部分落入原子公式/图片/脚注或隐藏注释时，整段吞并该项。
    for h in &analysis.hidden {
        if matches!(
            h.kind,
            super::spans::HiddenKind::MathAtomic
                | super::spans::HiddenKind::ImageAtomic
                | super::spans::HiddenKind::FootnoteAtomic
                | super::spans::HiddenKind::Comment
        ) && h.range.start < replace_end
            && replace_start < h.range.end
        {
            replace_start = replace_start.min(h.range.start);
            replace_end = replace_end.max(h.range.end);
        }
    }

    // 3. 若选区吞掉了某个可编辑链接的全部可见标签，或碰到了不可编辑原子链接，同时清除完整壳。
    for l in &analysis.links {
        if (l.editable && replace_start <= l.text.start && l.text.end <= replace_end)
            || (!l.editable && l.full.start < replace_end && replace_start < l.full.end)
        {
            replace_start = replace_start.min(l.full.start);
            replace_end = replace_end.max(l.full.end);
        }
    }

    // 4. 若选区跨越某个可编辑链接的一半边界（只吞了前缀/后缀中的一边），拒绝只删掉半截 `]`/`(`，保持选区在 `[text]` 内侧完整。
    for l in &analysis.links {
        if l.editable && l.full.start < replace_end && replace_start < l.full.end {
            let covers_all = replace_start <= l.full.start && l.full.end <= replace_end;
            let inside_text = l.text.start <= replace_start && replace_end <= l.text.end;
            if !covers_all && !inside_text {
                return Some(plan_cross_link_partial(
                    rope,
                    leaf_start,
                    leaf_text,
                    analysis,
                    l,
                    replace_start..replace_end,
                    insert,
                ));
            }
        }
    }

    let crossed_mark = analysis.marks.iter().any(|m| {
        let touches_open = m.open.start < replace_end && replace_start < m.open.end;
        let touches_close = m.close.start < replace_end && replace_start < m.close.end;
        let wraps_edge = (m.open.end <= replace_start && replace_start < m.close.start)
            != (m.open.end < replace_end && replace_end <= m.close.start);
        touches_open || touches_close || wraps_edge
    });
    if !crossed_mark && replace_start == sel_rel.start && replace_end == sel_rel.end {
        return None;
    }

    let start_marks: Vec<&MarkSpan> = analysis.marks_covering(replace_start).into_iter().collect();
    let end_marks: Vec<&MarkSpan> = analysis.marks_covering(replace_end).into_iter().collect();

    // 当左半边只剩下空的 open 定界符且该格式在右端未继续保持时，连同 open 定界符一起删除。
    let shared_prefix_len = start_marks
        .iter()
        .zip(end_marks.iter())
        .take_while(|(a, b)| a.delimiter(leaf_text) == b.delimiter(leaf_text))
        .count();

    let mut drop_start_count = 0usize;
    for (idx, m) in start_marks.iter().enumerate().rev() {
        if idx < shared_prefix_len {
            break;
        }
        if m.open.end == replace_start {
            replace_start = m.open.start;
            drop_start_count += 1;
        } else {
            break;
        }
    }

    let mut drop_end_count = 0usize;
    for (idx, m) in end_marks.iter().enumerate().rev() {
        if idx < shared_prefix_len {
            break;
        }
        if replace_end == m.close.start {
            replace_end = m.close.end;
            drop_end_count += 1;
        } else {
            break;
        }
    }

    let kept_start_end = start_marks.len().saturating_sub(drop_start_count);
    let kept_end_end = end_marks.len().saturating_sub(drop_end_count);

    // 重新计算外层共享前缀（剥除多余空壳后仍对称保持的格式）。
    let shared_after = start_marks[..kept_start_end]
        .iter()
        .zip(end_marks[..kept_end_end].iter())
        .take_while(|(a, b)| a.delimiter(leaf_text) == b.delimiter(leaf_text))
        .count();

    let mut closers = String::new();
    for m in start_marks[shared_after..kept_start_end].iter().rev() {
        closers.push_str(m.delimiter(leaf_text));
    }

    let mut openers = String::new();
    for m in &end_marks[shared_after..kept_end_end] {
        openers.push_str(m.delimiter(leaf_text));
    }

    let replacement = if insert.is_empty() {
        format!("{closers}{openers}")
    } else if keep_insert_inside_start {
        format!("{insert}{closers}{openers}")
    } else {
        format!("{closers}{openers}{insert}")
    };

    let char_start = rope.byte_to_char(leaf_start + replace_start);
    let char_end = rope.byte_to_char(leaf_start + replace_end);
    let caret_chars = if insert.is_empty() {
        char_start + closers.chars().count()
    } else if keep_insert_inside_start {
        char_start + insert.chars().count()
    } else {
        char_start + closers.chars().count() + openers.chars().count() + insert.chars().count()
    };

    Some(EditPlan {
        replace: char_start..char_end,
        insert: replacement,
        selection: Selection::point(caret_chars),
        paste: false,
        slide: false,
    })
}

fn plan_cross_link_partial(
    rope: &Rope,
    leaf_start: usize,
    leaf_text: &str,
    _analysis: &LeafAnalysis,
    link: &LinkSpan,
    sel_rel: Range<usize>,
    insert: &str,
) -> EditPlan {
    // 若选区只切掉可编辑链接的一部分文字（如 `"foo [bar](url)"` 选了 `"foo [b"` 或 `"ar](url) baz"`），
    // 保留剩下的另一半可见文字并摘掉残缺链接壳，避免产生损坏的 `[` / `](` 语法。
    let kept_left_text = if sel_rel.start > link.text.start && sel_rel.start < link.text.end {
        &leaf_text[link.text.start..sel_rel.start]
    } else {
        ""
    };
    let kept_right_text = if sel_rel.end > link.text.start && sel_rel.end < link.text.end {
        &leaf_text[sel_rel.end..link.text.end]
    } else {
        ""
    };
    let replace_start = sel_rel.start.min(link.full.start);
    let replace_end = sel_rel.end.max(link.full.end);
    let replacement = format!("{kept_left_text}{insert}{kept_right_text}");
    let char_start = rope.byte_to_char(leaf_start + replace_start);
    let char_end = rope.byte_to_char(leaf_start + replace_end);
    let caret = char_start + kept_left_text.chars().count() + insert.chars().count();
    EditPlan {
        replace: char_start..char_end,
        insert: replacement,
        selection: Selection::point(caret),
        paste: false,
        slide: false,
    }
}
