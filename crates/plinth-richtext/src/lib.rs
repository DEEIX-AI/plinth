//! Plinth 富文本编辑器内核。
//!
//! 以 Markdown 原文为唯一数据源，按蓝图划分为清晰的层次边界，不依赖窗口系统与顶层应用：
//! - [`mapping`]：文本与坐标层（位置映射 [`ChangeMap`]、坐标桥 [`SourceBridge`]、围栏与行边界查询）；
//! - [`decorations`]：非侵入式装饰层（[`DecorationSet`]、区间标记、行内虚文字与块级虚拟区块）；
//! - [`layout`]：排版与几何层（[`Laid`] 整篇块级缓存排版与视图坐标 ↔ 原文位置双向定位）；
//! - [`session`]：编辑会话状态与可见光标导航（[`LiveState`]、隐藏标记跳过、折行归属与竖直导航）；
//! - [`selection`]：无窗口指针选区单位、拖拽扩展与空行归属判定（[`LiveDrag`]、[`SelectionUnit`]）；
//! - [`table`]：可编辑表格悬停控件、列宽调整、手柄拖拽与单元格范围夹紧（[`TableHit`]、[`TableSelection`]）；
//! - [`commands`]：无副作用的结构化编辑命令、按键路由与写作命令规划器；
//! - [`input_rules`]：可单步撤销的两段式输入规则引擎（[`InputRulePlan`]）；
//! - [`clipboard`]：隐藏标记选区扩展、富文本复制载荷与智能粘贴改写规划器。

pub mod blocks;
pub mod cjk;
pub mod clipboard;
pub mod commands;
pub mod context;
pub mod coords;
pub mod decorations;
pub mod drawer;
pub mod folds;
pub mod input_rules;
pub mod layout;
pub mod mapping;
pub mod overlay;
pub mod paragraph;
pub mod seamless;
pub mod selection;
pub mod session;
pub mod spell;
pub mod table;

pub use blocks::{BlockSelection, DropSlot, MarginMarquee};
pub use cjk::{
    CjkInsertOptions, format_cjk_spacing, is_cjk, plan_cjk_insert_rule, plan_cjk_pair_backspace,
    plan_cjk_pair_skip, protected_ranges, sentence_range_at,
};
pub use clipboard::{CopyPayload, PasteSpot};
pub use commands::{
    Alert, BackspaceAction, CalloutBadgeTarget, CodeLanguageBadgeTarget, DeleteAction, EditPlan,
    EnterPlan, ExpandedSnippet, InlineTrigger, LinkTarget, LiveKey, LiveKeyAction,
    LiveKeyModifiers, ParagraphKind, TableStepPlan, TriggerKind, VirtualTailKeyAction, WikiTarget,
    WritingCommand, detect_inline_trigger, expand_snippet, extract_atx_headings,
    inline_link_active, inline_mark_active, locate_callout_badge, locate_code_language_badge,
    plan_accept_callout, plan_accept_code_language, plan_select_all, plan_table_line_break,
    plan_table_paste, route_virtual_tail_key,
};
pub use context::inline_context;
pub use coords::{ByteOffset, ByteRange, CharOffset, CharRange, VisualOffset};
pub use decorations::{
    Decoration, DecorationId, DecorationKind, DecorationLayer, DecorationSet, MarkStyle,
    WidgetAction, WidgetStyle,
};
pub use drawer::{OpenSourceDrawer, SourceDrawerState};
pub use folds::{HeadingFoldCommand, HeadingFolds};
pub use input_rules::{
    FenceEnterRule, InputRulePlan, is_protected_inline_prefix, plan_smart_dash_rule,
    plan_smart_quote_rule, plan_smart_quote_skip, plan_text_replacement_rule,
};
pub use layout::{
    BASE_RATIO, Before, CALLOUT, COPY, DETAILS, EXPAND, Fading, Key, LAYOUT_BUDGET, Laid,
    LaidWidget, Later, LayoutInput, Leaving, MAX_WIDTH, Memo, Moves, NARROW_WIDTH, NEAR_BLOCKS,
    Near, PAD, PAD_NARROW, PAD_X, PAD_X_MEDIUM, PAD_X_NARROW, Point, SHED_BLOCKS, TABLE, TASK,
    WIDE_WIDTH, WIDGET_GAP, horizontal_pad, interpolate, line_box,
};
pub use mapping::{
    Assoc, ByteChangeMap, ChangeMap, ChangeSeq, CharChangeMap, Fenced, LiveKey as LayoutLiveKey,
    LiveLeaf, SourceBridge, fenced_lines, in_fence, is_image_url, is_url, leaf_at_or_before,
    line_end, line_text, paragraph_lines, sentence_byte_range, sentence_char_range,
};
pub use selection::{
    LiveDrag, SelectionTarget, SelectionUnit, caret_on_blank_line, selection_from_click,
    selection_target, selection_unit_for_click, virtual_tail_caret_point,
};
pub use session::{
    DocumentSession, LiveState, ScrollFollow, SessionEffect, SessionInput, follow_caret_scroll,
    horizontal_move_target, is_folded_trailing_syntax_range, line_edge_target,
    resolve_vertical_position, row_affinity, settle_caret_target, snap_folded_trailing_syntax,
    vertical_move_target, visible_position,
};
pub use table::{
    BlockSelectionKeyAction, TableBar, TableColResize, TableHandleDrag, TableHit, TableHover,
    TableSelection, TableSelectionKeyAction, TableStep, copy_table_column, copy_table_row,
    route_block_selection_key, route_table_selection_key, table_cell_at, table_cell_caret_byte,
};
