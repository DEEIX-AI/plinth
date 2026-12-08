//! R1：富文本编辑行为覆盖矩阵（纯内核无 GUI 测试）。
//!
//! 对照 `docs/specs/richtext-matrix.md` 中的 M-1 ~ M-7 行为矩阵，系统化检验
//! `plinth-richtext` 与 `plinth-preview::markdown` 的结构编辑、行内显隐、坐标映射、
//! 装饰层、会话导航、输入规则、表格剪贴板以及中文 / Emoji / CRLF / 增量解析契约。

use std::ops::Range;

use plinth_core::{Change, History, LineEnding, Selection};
use plinth_markdown::{
    self as markdown,
    paragraph::Kind as ParagraphKind,
    reparse_local,
    reveal::{include_hidden_paragraph_markers, reveal, reveal_blocks},
};
use plinth_render::Color;
use plinth_richtext::{
    Assoc, BackspaceAction, ChangeMap, CopyPayload, Decoration, DecorationId, DecorationLayer,
    DecorationSet, DeleteAction, EditPlan, EnterPlan, FenceEnterRule, InputRulePlan, LiveKey,
    LiveKeyAction, LiveKeyModifiers, LiveLeaf, LiveState, MarkStyle, PasteSpot, SourceBridge,
    WidgetStyle, WritingCommand, clipboard, commands, input_rules, is_image_url, is_url, line_end,
    line_text, paragraph_lines, visible_position,
};
use ropey::Rope;

fn apply_edit_plan(text: &str, plan: &EditPlan) -> (Rope, Selection) {
    let mut rope = Rope::from_str(text);
    rope.remove(plan.replace.clone());
    rope.insert(plan.replace.start, &plan.insert);
    (rope, plan.selection)
}

fn apply_enter_plan(
    text: &str,
    caret: usize,
    plan: EnterPlan,
    ending: LineEnding,
) -> (Rope, History, Selection) {
    let mut rope = Rope::from_str(text);
    let mut history = History::default();
    let tx = plan.into_transaction(&rope, Selection::point(caret), ending);
    let after = tx.after;
    tx.apply(&mut rope);
    history.push(tx);
    (rope, history, after)
}

fn apply_rule(text: &str, plan: InputRulePlan) -> (Rope, History, Selection) {
    let mut rope = Rope::from_str(text);
    let mut history = History::default();
    plan.raw.apply(&mut rope);
    history.push(plan.raw);
    plan.transform.apply(&mut rope);
    let sel = plan.transform.after;
    history.push(plan.transform);
    (rope, history, sel)
}

fn apply_bs(text: &str, action: BackspaceAction) -> String {
    match action {
        BackspaceAction::Consume | BackspaceAction::MoveCaret(_) => text.to_owned(),
        BackspaceAction::Replace { range, insert, .. } => {
            let mut rope = Rope::from_str(text);
            rope.remove(range.clone());
            rope.insert(range.start, &insert);
            rope.to_string()
        }
    }
}

fn enter_at(text: &str, caret: usize, shift: bool, ending: LineEnding) -> Option<EnterPlan> {
    let rope = Rope::from_str(text);
    let parsed = markdown::parse(text);
    let byte = rope.char_to_byte(caret.min(rope.len_chars()));
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(byte);
    commands::plan_enter(
        &rope,
        leaf.as_ref(),
        Selection::point(caret),
        None,
        shift,
        ending,
    )
}

fn inline_text_of(block: &markdown::Block) -> String {
    match block {
        markdown::Block::Paragraph(inline) | markdown::Block::Heading(_, inline) => {
            inline.text.clone()
        }
        other => panic!("期望段落或标题块，实际为 {other:?}"),
    }
}

mod core;
mod extended;
mod regression;
mod stage2;
mod stage3;
mod stage4;
