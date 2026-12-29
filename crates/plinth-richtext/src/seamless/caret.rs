//! 纯净写作模式下的瞬态待输入格式与隐藏语法光标导航。

use std::ops::Range;

use plinth_core::Selection;
use plinth_markdown::ParseOptions;
use ropey::Rope;

use crate::layout::Laid;
use crate::mapping::{LiveLeaf, SourceBridge};
use crate::session::visible_position;

use super::spans::{LeafAnalysis, analyze_leaf};

/// 光标停留在普通文字上按下 `⌘B` / `⌘I` 等快捷键时记录的待应用行内格式（不污染原文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingMarks<D> {
    /// 所属文档标识。
    pub document: D,
    /// 创建时的文档版本号。
    pub revision: u64,
    /// 创建时的光标字符偏移。
    pub head: usize,
    /// 按按下顺序待包裹的定界符列表（如 `["**", "*"]`）。
    pub marks: Vec<&'static str>,
}

impl<D: Eq> PendingMarks<D> {
    fn matches(&self, document: D, revision: u64, head: usize) -> bool {
        self.document == document && self.revision == revision && self.head == head
    }
}

/// 纯净写作模式的会话状态（独立于主干 `LiveState`，可随模式关闭瞬间清空）。
#[derive(Debug)]
pub struct SeamlessState<D> {
    pending: Option<PendingMarks<D>>,
}

impl<D> Default for SeamlessState<D> {
    fn default() -> Self {
        Self { pending: None }
    }
}

impl<D: Copy + Eq> SeamlessState<D> {
    /// 清空所有待输入格式状态。
    pub fn clear(&mut self) {
        self.pending = None;
    }

    /// 返回当前恰好匹配 `(document, revision, head)` 的待应用定界符切片。
    pub fn active_pending(&self, document: D, revision: u64, head: usize) -> &[&'static str] {
        self.pending
            .as_ref()
            .filter(|p| p.matches(document, revision, head))
            .map_or(&[], |p| p.marks.as_slice())
    }

    /// 光标/版本变动后清理失效的待应用格式。
    pub fn prune(&mut self, document: D, revision: u64, selection: Selection) {
        if let Some(p) = &self.pending
            && (!selection.is_empty() || !p.matches(document, revision, selection.head))
        {
            self.pending = None;
        }
    }

    /// 切换一项待应用的行内格式，返回切换后当前位置生效的全部待应用定界符。
    pub fn toggle_pending(
        &mut self,
        document: D,
        revision: u64,
        head: usize,
        mark: &'static str,
    ) -> &[&'static str] {
        let same = self
            .pending
            .as_ref()
            .is_some_and(|p| p.matches(document, revision, head));
        if !same {
            self.pending = Some(PendingMarks {
                document,
                revision,
                head,
                marks: vec![mark],
            });
            return self.pending.as_ref().map_or(&[], |p| p.marks.as_slice());
        }
        if let Some(p) = &mut self.pending {
            if let Some(pos) = p.marks.iter().position(|&m| m == mark) {
                p.marks.remove(pos);
            } else {
                p.marks.push(mark);
            }
            if p.marks.is_empty() {
                self.pending = None;
            }
        }
        self.pending.as_ref().map_or(&[], |p| p.marks.as_slice())
    }
}

/// 纯净写作模式下按左/右方向键（加 `Shift` 扩选）移动光标：一键跨越隐藏定界符与前缀，单步越过公式与图片。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn plan_horizontal_move(
    bridge: &SourceBridge<'_>,
    laid: Option<&Laid>,
    selection: Selection,
    right: bool,
    extend: bool,
    body_start: usize,
    opts: ParseOptions,
) -> Option<Selection> {
    let rope = bridge.rope;
    let leaf = bridge.leaf_at(rope.char_to_byte(selection.head));
    let parsed = bridge.is_fresh().then_some(bridge.parsed);
    if !selection.is_empty() && !extend {
        return None;
    }
    if let Some(leaf) = &leaf
        && leaf.kind.is_prose()
        && let Some(target_char) = step_within_leaf(rope, leaf, selection.head, right, opts)
    {
        return Some(selection.moved_to(target_char, extend));
    }

    let next = if right {
        plinth_core::movement::next_grapheme(rope, selection.head)
    } else {
        plinth_core::movement::prev_grapheme(rope, selection.head)
    };
    let settled = visible_position(bridge, laid, next, right, body_start);
    let adjusted = if let Some(parsed) = parsed
        && let Some(target_leaf) = crate::mapping::leaf_at_or_before(
            parsed,
            rope.char_to_byte(settled.min(rope.len_chars())),
        )
        && target_leaf.kind.is_prose()
    {
        snap_in_leaf(rope, target_leaf.range.clone(), settled, right, opts)
    } else {
        settled
    };
    (adjusted != selection.head).then(|| selection.moved_to(adjusted, extend))
}

/// 在常规移动命令（上下行、点击、Home/End）后，把落入隐藏语法中的光标吸附到最近可见位置。
pub fn plan_settle_caret(
    bridge: &SourceBridge<'_>,
    laid: Option<&Laid>,
    before: usize,
    selection: Selection,
    body_start: usize,
    opts: ParseOptions,
) -> Option<Selection> {
    let rope = bridge.rope;
    let leaf = bridge.leaf_at(rope.char_to_byte(selection.head));
    let parsed = bridge.is_fresh().then_some(bridge.parsed);
    let forward = selection.head >= before;
    let base = crate::session::settle_caret_target(bridge, laid, before, selection, body_start)
        .unwrap_or(selection);
    let head_byte = rope.char_to_byte(base.head.min(rope.len_chars()));
    let active_range = leaf
        .filter(|l| l.kind.is_prose() && l.leaf.start <= head_byte && head_byte <= l.leaf.end)
        .map(|l| l.leaf)
        .or_else(|| {
            parsed
                .and_then(|p| crate::mapping::leaf_at_or_before(p, head_byte))
                .filter(|l| l.kind.is_prose())
                .map(|l| l.range.clone())
        });
    let final_head = if let Some(range) = active_range {
        snap_in_leaf(rope, range, base.head, forward, opts)
    } else {
        base.head
    };
    if final_head == selection.head {
        return None;
    }
    let anchor = if selection.is_empty() {
        final_head
    } else {
        selection.anchor
    };
    Some(Selection::new(anchor, final_head))
}

pub(super) fn snap_in_leaf(
    rope: &Rope,
    leaf_range: Range<usize>,
    char_pos: usize,
    forward: bool,
    opts: ParseOptions,
) -> usize {
    let range = crate::mapping::snap_byte_range(rope, leaf_range);
    let (leaf_start, leaf_end) = (range.start, range.end);
    let byte = rope.char_to_byte(char_pos.min(rope.len_chars()));
    if byte < leaf_start || byte > leaf_end {
        return char_pos;
    }
    let leaf_text = rope.byte_slice(leaf_start..leaf_end).to_string();
    let analysis = analyze_leaf(&leaf_text, opts);
    let rel = byte - leaf_start;
    let snapped = analysis.snap_visible_byte(&leaf_text, rel, forward);
    let abs = (leaf_start + snapped).min(rope.len_bytes());
    plinth_core::movement::snap_rope_to_grapheme(rope, rope.byte_to_char(abs))
}

fn step_within_leaf(
    rope: &Rope,
    leaf: &LiveLeaf,
    caret_char: usize,
    right: bool,
    opts: ParseOptions,
) -> Option<usize> {
    let range = crate::mapping::snap_byte_range(rope, leaf.leaf.clone());
    let (leaf_start, leaf_end) = (range.start, range.end);
    let head = caret_char.min(rope.len_chars());
    let head_byte = rope.char_to_byte(head);
    if head_byte < leaf_start || head_byte > leaf_end {
        return None;
    }
    let leaf_text = rope.byte_slice(leaf_start..leaf_end).to_string();
    let analysis = analyze_leaf(&leaf_text, opts);
    let rel = analysis.snap_visible_byte(&leaf_text, head_byte - leaf_start, right);

    let next_rel = step_rel(&leaf_text, &analysis, rel, right)?;
    let target_abs = leaf_start + next_rel;
    Some(plinth_core::movement::snap_rope_to_grapheme(
        rope,
        rope.byte_to_char(target_abs.min(rope.len_bytes())),
    ))
}

fn step_rel(leaf_text: &str, analysis: &LeafAnalysis, rel: usize, right: bool) -> Option<usize> {
    let content_end = leaf_text.trim_end_matches(['\r', '\n']).len();
    if right {
        if rel >= content_end {
            return None;
        }
        // 在无后续可见内容的闭合标记前允许迈出标记外侧，从而在行尾退出粗体/斜体等样式。
        let skipped = analysis.skip_adjacent_hidden(rel, true);
        if skipped > rel && skipped >= content_end {
            return Some(skipped.min(content_end));
        }
        let cursor = skipped.min(content_end);
        if let Some(atomic) = analysis.adjacent_atomic(cursor, true) {
            return Some(atomic.range.end.min(content_end));
        }
        let next = next_grapheme_byte(leaf_text, cursor).min(content_end);
        if leaf_text[cursor..next].contains('\n') {
            return Some(analysis.snap_visible_byte(leaf_text, next, true));
        }
        (next > cursor).then_some(analysis.snap_visible_byte(leaf_text, next, true))
    } else {
        let after_hidden = analysis.skip_adjacent_hidden(rel, false);
        if after_hidden == 0 {
            return None;
        }
        // 若跳过了一段整行块前缀且跨越到行首，退回跨块逻辑进入上一块末尾。
        let line_start = leaf_text[..rel].rfind('\n').map_or(0, |n| n + 1);
        if after_hidden <= line_start && line_start == 0 {
            return None;
        }
        if let Some(atomic) = analysis.adjacent_atomic(after_hidden, false) {
            return Some(atomic.range.start);
        }
        let prev = prev_grapheme_byte(leaf_text, after_hidden);
        if prev < line_start && leaf_text[prev..line_start].ends_with('\n') {
            return None;
        }
        let snapped = analysis.snap_visible_byte(leaf_text, prev, false);
        Some(snapped)
    }
}

pub(super) fn next_grapheme_byte(text: &str, byte: usize) -> usize {
    let clamped = byte.min(text.len());
    let rest = &text[clamped..];
    let Some(ch) = rest.chars().next() else {
        return clamped;
    };
    let base = ropey::Rope::from_str(text);
    let char_idx = base.byte_to_char(clamped);
    let next_char = plinth_core::movement::next_grapheme(&base, char_idx);
    if next_char > char_idx {
        base.char_to_byte(next_char)
    } else {
        clamped + ch.len_utf8()
    }
}

pub(super) fn prev_grapheme_byte(text: &str, byte: usize) -> usize {
    let clamped = byte.min(text.len());
    if clamped == 0 {
        return 0;
    }
    let base = ropey::Rope::from_str(text);
    let char_idx = base.byte_to_char(clamped);
    let prev_char = plinth_core::movement::prev_grapheme(&base, char_idx);
    if prev_char < char_idx {
        base.char_to_byte(prev_char)
    } else {
        text[..clamped]
            .char_indices()
            .next_back()
            .map_or(0, |(idx, _)| idx)
    }
}
