//! 编辑会话层：实时编辑状态、可见光标导航与折行归属。
//!
//! 本模块不依赖窗口系统或宿主应用，负责维护光标交互状态（[`LiveState`]）以及基于
//! 排版几何（[`Laid`]）的纯导航查询（跳过隐藏标记、折行归属、行首/行尾与上下行定位）。

mod boundary;
pub use boundary::GeneratedBoundary;

use std::ops::Range;

use plinth_core::Selection;
use plinth_markdown::Markdown;
use ropey::Rope;

use crate::commands::{EditPlan, ParagraphRetraction};
use crate::mapping::{SourceBridge, line_end};
use crate::{
    ByteOffset, CharOffset, CharRange,
    layout::{Laid, blank_separator_at},
};

/// 文档快照与光标偏移的联合键：用于追踪光标跟随位置与单光标排版锚点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DocCursor<D> {
    document: D,
    source: ByteOffset,
    revision: u64,
}

/// 导航与点击瞬态记忆：竖直目标横坐标、折行行尾归属与单击锚点抑制。
#[derive(Debug, Default, Clone, Copy)]
struct NavMemory {
    /// ↑↓ 移动的目标横坐标（相对内容左边）、对应字符位置与文档版本号。
    goal: Option<(f32, CharOffset, u64)>,
    /// 折行处光标位于上一显示行末尾的归属标记 `(char_pos, revision)`。
    upstream_line_end: Option<(CharOffset, u64)>,
    /// 最近一次单击落点（原文字节偏移），用于抑制单击当帧的滚动锚定。
    pending_click_anchor: Option<ByteOffset>,
}

/// 最近一次有效单击快照（带文档与版本号约束），防止双击期间因标记展开引起落点漂移。
#[derive(Debug, Clone, Copy)]
struct LastClick<D> {
    document: D,
    revision: u64,
    at: web_time::Instant,
    x: f32,
    y: f32,
    source: ByteOffset,
}

impl NavMemory {
    fn clear(&mut self) {
        self.goal = None;
        self.upstream_line_end = None;
        self.pending_click_anchor = None;
    }
}

/// 空段、空子项和虚拟尾行绑定当前位置，表格修改标记绑定文档版本。
#[derive(Debug, Default)]
enum EditTransient<D> {
    #[default]
    None,
    /// 回车或文末点击刚创建的空段，按退格时可整段收回。
    EmptyParagraph {
        document: D,
        revision: u64,
        retract: ParagraphRetraction,
        caret: CharOffset,
    },
    /// Tab 刚创建的空子项。原地反缩进时一并撤回临时分隔行。
    NestedEmpty {
        document: D,
        revision: u64,
        caret: Selection,
        restore: Box<EditPlan>,
    },
    /// 表格工具刚修改的文档版本：后台排版接手时保持页面滚动位置。
    TableEdit { document: D, revision: u64 },
    /// Virtual blank line at the bottom of the document without mutating Rope or dirtying state.
    VirtualTail { document: D, revision: u64 },
}

/// 可编辑 Markdown 预览的交互与导航状态。
///
/// 收口为三组显式状态单元：
/// - `editing` + `followed` / `layout_caret`（`DocCursor`）：实时编辑态与当前帧光标/排版锚点；
/// - `nav`（`NavMemory`）：行间/折行导航与单击当帧抑制瞬态；
/// - `transient`（`EditTransient`）：互斥的位置状态或表格修改记录。
///
/// 类型参数 `D` 为宿主文档标识（如 `plinth_editor::DocumentId`），使内核与宿主文档表解耦。
pub struct LiveState<D> {
    /// 已进入编辑态的文档（光标所在块显示原文）。
    editing: Option<D>,
    /// 曾经进入实时编辑态的文档集合（切走再切回同一标签页时恢复编辑态与选区呈现）。
    editing_docs: Vec<D>,
    /// 上一帧跟踪的文档、光标原文位置与版本号。
    followed: Option<DocCursor<D>>,
    /// 屏幕上最后一次实际显示的标记位置，仅供指针按下时读取。
    layout_caret: Option<DocCursor<D>>,
    selection_reveal_lock: Option<(D, u64, Option<ByteOffset>)>,
    gesture_selection: Option<(D, u64, Selection, CharRange)>,
    /// 导航与点击瞬态记忆。
    nav: NavMemory,
    /// 最近一次单击的防漂移记录。
    last_click: Option<LastClick<D>>,
    /// 互斥的编辑瞬态（空段收回 / 表格工具版本标记）。
    transient: EditTransient<D>,
    /// 只记自动产生的边界种类和范围。撤销版本之间不复制原文或逆操作。
    boundaries: crate::lifecycle::HistoryMarks<D, boundary::Recorded>,
}

impl<D> Default for LiveState<D> {
    fn default() -> Self {
        Self {
            editing: None,
            editing_docs: Vec::new(),
            followed: None,
            layout_caret: None,
            selection_reveal_lock: None,
            gesture_selection: None,
            nav: NavMemory::default(),
            last_click: None,
            transient: EditTransient::None,
            boundaries: Default::default(),
        }
    }
}

impl<D: Copy + Eq> LiveState<D> {
    /// 切换文档时清除仅对当前文档有效的全部瞬态（跨文档零残留）。
    pub fn reset_doc(&mut self) {
        self.boundaries.clear();
        self.layout_caret = None;
        self.selection_reveal_lock = None;
        self.gesture_selection = None;
        self.nav.clear();
        self.last_click = None;
        self.transient = EditTransient::None;
    }

    /// 离开预览模式时清除全部编辑态、跟随记录与瞬态记忆。
    pub fn leave_mode(&mut self) {
        self.editing = None;
        self.editing_docs.clear();
        self.followed = None;
        self.reset_doc();
    }

    /// 单个文档离开实时预览模式时仅清除该文档的编辑态记忆及当前视图瞬态。
    pub fn leave_doc_mode(&mut self, doc: D) {
        self.editing_docs.retain(|d| *d != doc);
        self.editing = None;
        self.followed = None;
        self.reset_doc();
    }

    fn remember_editing_doc(&mut self, doc: Option<D>) {
        if let Some(doc) = doc {
            if let Some(pos) = self.editing_docs.iter().position(|d| *d == doc) {
                self.editing_docs.remove(pos);
            }
            self.editing_docs.push(doc);
            if self.editing_docs.len() > 64 {
                self.editing_docs.remove(0);
            }
        }
    }

    /// 清除已关闭文档的编辑态记忆。
    pub fn forget_doc(&mut self, doc: D) {
        self.boundaries.forget(doc);
        match &self.transient {
            EditTransient::EmptyParagraph { document, .. }
            | EditTransient::NestedEmpty { document, .. }
            | EditTransient::TableEdit { document, .. }
            | EditTransient::VirtualTail { document, .. }
                if *document == doc =>
            {
                self.transient = EditTransient::None
            }
            _ => {}
        }
        self.editing_docs.retain(|d| *d != doc);
        if self.editing == Some(doc) {
            self.editing = None;
        }
    }

    /// 清除竖直移动目标列、折行行尾归属与单击锚点抑制。
    pub fn clear_navigation(&mut self) {
        self.nav.clear();
    }

    /// 结束一次编辑命令：重置目标列与单击抑制并标记当前文档进入实时编辑态。
    pub fn finish_edit(&mut self, doc: Option<D>, clear_line_end: bool) {
        self.nav.goal = None;
        self.nav.pending_click_anchor = None;
        if clear_line_end {
            self.nav.upstream_line_end = None;
        }
        self.editing = doc;
        self.remember_editing_doc(doc);
    }

    /// 记录水平/拖动移动后的折行行尾归属。
    pub fn set_line_end(&mut self, upstream: bool, pos: usize, revision: u64) {
        self.nav.upstream_line_end = upstream.then_some((CharOffset(pos), revision));
    }

    // 换行移动和跳到行端都会使当前位置的逆操作失效。表格的滚动锚点仍由版本控制。
    fn finish_navigation(&mut self, doc: Option<D>) {
        self.nav.pending_click_anchor = None;
        match self.transient {
            EditTransient::EmptyParagraph { .. }
            | EditTransient::NestedEmpty { .. }
            | EditTransient::VirtualTail { .. } => self.transient = EditTransient::None,
            EditTransient::TableEdit { .. } | EditTransient::None => {}
        }
        self.editing = doc;
        self.remember_editing_doc(doc);
    }

    /// 完成行首/行尾跳转：写入折行归属、清空目标列与空段瞬态并进入编辑态。
    pub fn finish_line_end_move(
        &mut self,
        doc: Option<D>,
        wrapped: bool,
        pos: usize,
        revision: u64,
    ) {
        self.nav.upstream_line_end = wrapped.then_some((CharOffset(pos), revision));
        self.nav.goal = None;
        self.finish_navigation(doc);
    }

    /// 完成竖直方向移动：更新折行归属、目标横坐标、清理空段瞬态并进入编辑态。
    pub fn finish_vertical_move(
        &mut self,
        doc: Option<D>,
        upstream: bool,
        pos: usize,
        revision: u64,
        goal: f32,
    ) {
        self.nav.upstream_line_end = upstream.then_some((CharOffset(pos), revision));
        self.nav.goal = Some((goal, CharOffset(pos), revision));
        self.finish_navigation(doc);
    }

    /// 解析单/双/三击的落点原文偏移：同文档同版本下在 500ms 与容差半径内的双击
    /// 沿用初次单击的源码字节位置，避免语法标记展开后第二次点击位置发生漂移。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn resolve_click_source(
        &mut self,
        doc: D,
        revision: u64,
        count: u8,
        x: f32,
        y: f32,
        source: usize,
        slop: f32,
        max_bytes: usize,
    ) -> usize {
        self.resolve_click_source_at(
            doc,
            revision,
            count,
            x,
            y,
            source,
            slop,
            max_bytes,
            web_time::Instant::now(),
        )
    }

    /// 供无头单测显式传入时间戳的 [`Self::resolve_click_source`] 变体。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn resolve_click_source_at(
        &mut self,
        doc: D,
        revision: u64,
        count: u8,
        x: f32,
        y: f32,
        source: usize,
        slop: f32,
        max_bytes: usize,
        now: web_time::Instant,
    ) -> usize {
        if count == 1 {
            self.last_click = Some(LastClick {
                document: doc,
                revision,
                at: now,
                x,
                y,
                source: ByteOffset(source),
            });
            return source;
        }
        if count == 2
            && let Some(prev) = self.last_click
            && prev.document == doc
            && prev.revision == revision
            && now.saturating_duration_since(prev.at) <= std::time::Duration::from_millis(500)
            && (x - prev.x).hypot(y - prev.y) <= slop
            && prev.source.0 <= max_bytes
        {
            return prev.source.0;
        }
        self.last_click = None;
        source
    }

    /// 记录单击落点与折行行尾归属，清除互斥编辑瞬态，同时标记文档进入实时编辑态。
    pub fn record_click(
        &mut self,
        doc: D,
        source: usize,
        upstream: bool,
        pos: usize,
        revision: u64,
    ) {
        self.nav.upstream_line_end = upstream.then_some((CharOffset(pos), revision));
        self.nav.goal = None;
        self.nav.pending_click_anchor = Some(ByteOffset(source));
        self.transient = EditTransient::None;
        self.editing = Some(doc);
        self.remember_editing_doc(Some(doc));
    }

    /// 清除单光标排版锚点。
    pub fn clear_layout_caret(&mut self) {
        self.layout_caret = None;
    }

    /// 记录单光标排版锚点。
    pub fn set_layout_caret(&mut self, id: D, revision: u64, at: usize) {
        self.layout_caret = Some(DocCursor {
            document: id,
            source: ByteOffset(at),
            revision,
        });
    }

    /// 若单光标排版锚点仍属于当前文档与版本，返回其原文字节偏移。
    pub fn layout_caret_for(&self, id: D, revision: u64) -> Option<usize> {
        if let Some((doc, rev, at)) = self.selection_reveal_lock
            && doc == id
            && rev == revision
        {
            return at.map(|offset| offset.0);
        }
        self.layout_caret
            .filter(|c| c.document == id && c.revision == revision)
            .map(|c| c.source.0)
    }

    /// 键盘选取从刚才的插入点开始，即使它还来不及显示。
    /// 屏幕上最后一次绘制的位置单独留给指针命中。
    pub fn begin_key_selection(&mut self, doc: D, revision: u64, at: Option<ByteOffset>) {
        self.gesture_selection = None;
        self.selection_reveal_lock = Some((doc, revision, at));
    }

    /// 组字即将覆盖已有选区。沿用起选时的显隐判断和拖选范围，
    /// 含当前没有展开标记的情况。新的指针手势仍从最新画面开始。
    pub fn preserve_selection_reveal(&mut self, doc: D, revision: u64) {
        let at = self.layout_caret_for(doc, revision).map(ByteOffset);
        self.selection_reveal_lock = Some((doc, revision, at));
    }

    /// 冻结指针按下时的显隐锚点，含未展开任何标记的情况。
    pub fn begin_reveal_gesture(&mut self, doc: D, revision: u64) {
        self.selection_reveal_lock = None;
        self.gesture_selection = None;
        self.preserve_selection_reveal(doc, revision);
    }

    /// 指针抬起或键盘选区收回后释放显隐快照。
    pub fn end_reveal_gesture(&mut self) {
        self.selection_reveal_lock = None;
    }

    /// 保存按下时显隐快照计算出的操作范围，保留屏幕上的拖选端点。
    pub fn remember_gesture_selection(
        &mut self,
        doc: D,
        revision: u64,
        visual: Selection,
        source: Range<usize>,
    ) {
        self.gesture_selection = Some((
            doc,
            revision,
            visual,
            CharOffset(source.start)..CharOffset(source.end),
        ));
    }

    /// 仅在原手势选区和文档版本仍匹配时使用规范化的操作范围。
    pub fn gesture_selection_for(
        &self,
        doc: D,
        revision: u64,
        visual: Selection,
    ) -> Option<Range<usize>> {
        let (id, rev, selection, range) = self.gesture_selection.as_ref()?;
        (*id == doc && *rev == revision && *selection == visual)
            .then_some(range.start.0..range.end.0)
    }

    /// 记录表格工具修改的文档版本（与空段收回瞬态互斥）。
    pub fn record_table_edit(&mut self, id: D, revision: u64) {
        self.transient = EditTransient::TableEdit {
            document: id,
            revision,
        };
    }

    /// 判断 `(id, revision)` 是否正处于刚由表格结构操作提交后的版本上。
    pub fn is_table_edit(&self, id: D, revision: u64) -> bool {
        matches!(
            self.transient,
            EditTransient::TableEdit { document, revision: rev }
                if document == id && rev == revision
        )
    }

    /// 重排前检查是否需要保持该光标在屏幕上的位置不动，同时消费掉单次点击标记。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub fn allow_caret_anchor(
        &mut self,
        caret: usize,
        keyed: bool,
        source_changed: bool,
        doc: Option<(D, u64)>,
    ) -> bool {
        let clicked = self.nav.pending_click_anchor.take();
        if clicked == Some(ByteOffset(caret)) && !keyed {
            return false;
        }
        // 同一份原文也会因移动光标而重排。只有上次跟随的原文位置仍然相同，
        // 才能用旧几何抵消高度变化。真正移动时由新画面的可见性决定是否滚动。
        let Some((id, revision)) = doc else {
            return false;
        };
        !(source_changed && self.is_table_edit(id, revision))
            && self.followed
                == Some(DocCursor {
                    document: id,
                    source: ByteOffset(caret),
                    revision,
                })
    }

    /// 判断当前光标位置是否命中上一显示行末尾归属。
    pub fn is_upstream(&self, head: usize, revision: u64) -> bool {
        self.nav.upstream_line_end == Some((CharOffset(head), revision))
    }

    /// 计算本次竖直移动应沿用的目标横坐标（匹配当前字符位置与文档版本号）。
    pub fn goal_x_for(&self, head: usize, revision: u64, fallback_x: f32) -> f32 {
        match self.nav.goal {
            Some((goal, at, rev)) if at.0 == head && rev == revision => goal,
            _ => fallback_x,
        }
    }

    /// 当前活动文档是否应显示实时编辑光标。
    pub fn caret_shown_for(&self, doc: Option<D>) -> bool {
        doc.is_some_and(|id| self.editing == Some(id) || self.editing_docs.contains(&id))
    }

    /// 显式将文档置入实时编辑态；切换文档时同步清理过期瞬态与导航记忆。
    pub fn begin_editing(&mut self, doc: Option<D>) {
        if self.editing != doc {
            self.transient = EditTransient::None;
            self.nav.clear();
            self.last_click = None;
        }
        self.editing = doc;
        self.remember_editing_doc(doc);
    }

    /// 真实输入已经发生。提交可能刚创建空段、目标列或表格记录，不能
    /// 再按一次“重新进入文档”清空它们。导航测量和绘制均不应调用。
    pub fn note_input(&mut self, id: D) {
        if self.editing != Some(id) {
            self.editing = Some(id);
            self.remember_editing_doc(Some(id));
        }
    }

    /// 供只上报位置变更的宿主显式同步。Plinth 桌面端按输入事件调用
    /// [`Self::note_input`]，排版过程中只查询 [`Self::caret_shown_for`]。
    pub fn sync_editing(&mut self, id: D, source: usize, revision: u64) -> bool {
        let now = DocCursor {
            document: id,
            source: ByteOffset(source),
            revision,
        };
        if self.editing_docs.contains(&id)
            || self.followed.is_some_and(|f| f.document == id && f != now)
        {
            self.note_input(id);
        }
        self.editing == Some(id)
    }

    /// 排版后更新光标跟随记录，返回本帧是否发生了需要滚动跟随的光标移动。
    pub fn advance_followed(&mut self, current: Option<(D, usize, u64)>) -> bool {
        let Some((document, source, revision)) = current else {
            self.followed = None;
            return false;
        };
        let now = DocCursor {
            document,
            source: ByteOffset(source),
            revision,
        };
        let moved = self
            .followed
            .is_some_and(|f| f.document == document && f != now);
        self.followed = Some(now);
        moved && self.caret_shown_for(Some(document))
    }

    /// 编程改写源码（任务框勾选、图片缩放）后保持原有编辑态并同步光标跟踪。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub fn sync_after_programmatic_edit(
        &mut self,
        was_editing: bool,
        clear_editing: bool,
        current: Option<(D, usize, u64)>,
    ) {
        if !was_editing {
            if clear_editing {
                self.editing = None;
                if let Some((document, _, _)) = current {
                    self.editing_docs.retain(|d| *d != document);
                }
            }
            if let Some((document, source, revision)) = current {
                self.followed = Some(DocCursor {
                    document,
                    source: ByteOffset(source),
                    revision,
                });
            } else if clear_editing {
                self.followed = None;
            }
        }
    }

    /// 记录刚刚由回车或文末点击创建的可编辑空段（与表格编辑瞬态互斥）。
    pub fn remember_empty(
        &mut self,
        document: D,
        revision: u64,
        retract: ParagraphRetraction,
        caret: usize,
    ) {
        self.transient = EditTransient::EmptyParagraph {
            document,
            revision,
            retract,
            caret: CharOffset(caret),
        };
    }

    /// 仅在空子项的缩进已经成功写入后记录逆操作。
    pub fn remember_nested_empty(
        &mut self,
        document: D,
        revision: u64,
        caret: Selection,
        restore: Box<EditPlan>,
    ) {
        self.transient = EditTransient::NestedEmpty {
            document,
            revision,
            caret,
            restore,
        };
    }

    /// 其他文档、光标或原文版本均不能复用这次生成的分隔行。
    pub fn nested_empty_outdent(
        &self,
        id: D,
        version: u64,
        selection: Selection,
    ) -> Option<EditPlan> {
        match &self.transient {
            EditTransient::NestedEmpty {
                document,
                revision,
                caret,
                restore,
            } if *document == id && *revision == version && selection == *caret => {
                Some((**restore).clone())
            }
            _ => None,
        }
    }

    /// 清除可编辑空段记录（输入未产生新版本时调用）。
    pub fn clear_empty(&mut self) {
        if matches!(self.transient, EditTransient::EmptyParagraph { .. }) {
            self.transient = EditTransient::None;
        }
    }

    /// 仅在原文、版本和光标均匹配时允许原地收回空段。
    pub fn matching_empty_paragraph(
        &self,
        id: D,
        revision: u64,
        selection: Selection,
        has_cursors: bool,
    ) -> Option<ParagraphRetraction> {
        let EditTransient::EmptyParagraph {
            document,
            revision: rev,
            retract,
            caret,
        } = &self.transient
        else {
            return None;
        };
        if id != *document
            || revision != *rev
            || selection != Selection::point(caret.0)
            || has_cursors
        {
            return None;
        }
        Some(retract.clone())
    }

    /// 收回空段后清除记录、重置目标列并维持编辑态。
    pub fn finish_empty_paragraph_backspace(&mut self, doc: Option<D>) {
        self.transient = EditTransient::None;
        self.nav.goal = None;
        self.editing = doc;
        self.remember_editing_doc(doc);
    }

    /// Enter a non-mutating virtual trailing blank line at the bottom of `document`.
    pub fn enter_virtual_tail(&mut self, document: D, revision: u64) {
        self.transient = EditTransient::VirtualTail { document, revision };
        self.editing = Some(document);
        self.remember_editing_doc(Some(document));
        self.nav.clear();
    }

    /// Whether `document` at `revision` currently has the virtual trailing blank line active.
    pub fn is_virtual_tail(&self, document: D, revision: u64) -> bool {
        matches!(
            self.transient,
            EditTransient::VirtualTail {
                document: d,
                revision: r
            } if d == document && r == revision
        )
    }

    /// Leave the virtual trailing blank line without mutating the document.
    pub fn clear_virtual_tail(&mut self) {
        if matches!(self.transient, EditTransient::VirtualTail { .. }) {
            self.transient = EditTransient::None;
        }
    }
}

/// 光标跟随时需要执行的纵向滚动指令。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScrollFollow {
    /// 平滑滚动到目标纵向偏移（打字机模式）。
    Glide(f32),
    /// 立即滚动到目标纵向偏移（常规视口边界跟随）。
    Jump(f32),
}

/// 计算光标位置 `(y, h)` 在当前视口 `(scroll, view)` 下的纵向跟随目标。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn follow_caret_scroll(
    y: f32,
    h: f32,
    scroll: f32,
    view: f32,
    typewriter: bool,
    keyed: bool,
) -> Option<ScrollFollow> {
    if typewriter && keyed {
        let to = (y + h / 2.0 - view / 2.0).max(0.0);
        return ((to - scroll).abs() >= 1.0).then_some(ScrollFollow::Glide(to));
    }
    // 图片可能高过视口。两边的光标都已可见时，左右移动不要在图顶、图底间来回跳。
    if h >= view && y < scroll + view && y + h > scroll {
        return None;
    }
    let margin = if keyed {
        h.min(view / 4.0).min(((view - h) * 0.5).max(0.0))
    } else {
        0.0
    };
    if y - margin < scroll {
        Some(ScrollFollow::Jump(y - margin))
    } else if y + h + margin > scroll + view {
        Some(ScrollFollow::Jump(y + h + margin - view))
    } else {
        None
    }
}

/// 在指定块之外找可见行，文档首尾没有同向落点时退回另一侧。
pub fn caret_outside_block(
    bridge: &SourceBridge<'_>,
    laid: &Laid,
    range: Range<usize>,
    forward: bool,
    body_start: usize,
) -> Option<usize> {
    let rope = bridge.rope;
    let first = rope.byte_to_line(range.start.min(rope.len_bytes()));
    let last = rope.byte_to_line(range.end.saturating_sub(1).min(rope.len_bytes()));
    let visible = |pos: usize| {
        let byte = rope.char_to_byte(pos);
        pos >= body_start
            && blank_separator_at(bridge.parsed, rope, byte, bridge.paragraph_starts).is_none()
            && laid.caret_point(byte).is_some()
    };
    let above = || {
        (0..first)
            .rev()
            .map(|line| line_end(rope, line))
            .find(|&p| visible(p))
    };
    let below = || {
        (last + 1..rope.len_lines())
            .map(|line| rope.line_to_char(line))
            .find(|&p| visible(p))
    };
    if forward {
        below().or_else(above)
    } else {
        above().or_else(below)
    }
}

/// 光标落在不显示的块标记或块间分隔行时，返回移动方向上最近的可见位置（字符偏移）。
///
/// 向后（`forward`）时取该行内容的开头；向前时优先停在上方可编辑的空行，否则取上一行文字的末尾。
pub fn visible_position(
    bridge: &SourceBridge<'_>,
    laid: Option<&Laid>,
    pos: usize,
    forward: bool,
    body_start: usize,
) -> usize {
    let rope = bridge.rope;
    let md = bridge.parsed;
    let mut pos = plinth_core::movement::snap_rope_to_grapheme(
        rope,
        pos.max(body_start).min(rope.len_chars()),
    );
    // 段间分隔和空续段前缀可能都在列表叶子内部，不一定进入解析器的空行表。
    if let Some(gap) = crate::commands::list_paragraph_gap(bridge, rope.char_to_byte(pos)) {
        return if forward {
            rope.byte_to_char(gap.end)
        } else {
            let above = rope.byte_to_line(gap.start).saturating_sub(1);
            line_end(rope, above).max(body_start)
        };
    }
    if !bridge.is_fresh() {
        if let Some(leaf) = bridge.leaf_at(rope.char_to_byte(pos))
            && !laid.and_then(|l| l.block_at(leaf.block)).is_some_and(|b| {
                b.source_drawer_at(rope.char_to_byte(pos).saturating_sub(leaf.range.start))
                    .is_some()
            })
            && let Some((start, local, parsed)) = bridge.navigation_window(&leaf)
        {
            let base = rope.byte_to_char(start);
            let starts = bridge.paragraph_starts;
            let a = starts.partition_point(|&p| p < start);
            let b = starts.partition_point(|&p| p <= start + local.len_bytes());
            let local_starts: Vec<_> = starts[a..b].iter().map(|&p| p - start).collect();
            return base
                + visible_position(
                    &SourceBridge::current(&local, &parsed).with_paragraph_starts(&local_starts),
                    None,
                    pos - base,
                    forward,
                    body_start.saturating_sub(base),
                );
        }
        return pos;
    }
    let byte = rope.char_to_byte(pos);
    if let Some(separator) = blank_separator_at(md, rope, byte, bridge.paragraph_starts) {
        if !forward {
            match rope.byte_to_line(separator.start).checked_sub(1) {
                Some(above) => {
                    pos = plinth_core::movement::snap_rope_to_grapheme(
                        rope,
                        line_end(rope, above).max(body_start),
                    );
                }
                None => return body_start,
            }
        } else {
            pos = plinth_core::movement::snap_rope_to_grapheme(
                rope,
                rope.byte_to_char(separator.end),
            );
        }
    }
    let byte = rope.char_to_byte(pos);
    let leaf = bridge.leaf_at(byte);
    if let Some(leaf) = &leaf {
        let block = laid.and_then(|laid| laid.block_at(leaf.block));
        if block.is_some_and(|b| {
            b.source_drawer_at(byte.saturating_sub(leaf.range.start))
                .is_some()
        }) {
            return pos;
        }
        if let Some(image) = bridge.image_range_at(leaf, byte) {
            if image.start == byte {
                return pos;
            }
            return rope.byte_to_char(if forward { image.end } else { image.start });
        }
        // 单独成块的 <img> 也有可编辑的右边界，不应被下方的 HTML 跳过逻辑吞掉。
        if !leaf.kind.is_prose()
            && !leaf.kind.is_table()
            && byte > 0
            && rope.get_byte(byte - 1) == Some(b'>')
            && bridge
                .image_range_at(leaf, byte - 1)
                .is_some_and(|image| image.end == byte)
        {
            return pos;
        }
        // 换行处没有字形，不能据此判定普通代码行被隐藏。只有闭合的嵌入块需要跨越。
        if !leaf.kind.is_prose()
            && !leaf.kind.is_table()
            && let (Some(laid), Some(block)) = (laid, block)
            && (block.source_targets().iter().any(|target| {
                use plinth_typeset::SourceBlockKind;
                let start = leaf.range.start + target.rel_range.start as usize;
                matches!(
                    target.kind,
                    SourceBlockKind::Math
                        | SourceBlockKind::Mermaid
                        | SourceBlockKind::Base
                        | SourceBlockKind::Html
                ) && (target.rel_range.end == u32::MAX || leaf.leaf.contains(&start))
            }) || rope
                .byte_slice(crate::mapping::snap_byte_range(rope, leaf.leaf.clone()))
                .chars()
                .find(|c| !c.is_whitespace())
                == Some('<'))
        {
            return caret_outside_block(bridge, laid, leaf.leaf.clone(), forward, body_start)
                .unwrap_or(body_start);
        }
    }
    // Skip table delimiter lines (`| --- | --- |`) during horizontal navigation.
    let line = rope.char_to_line(pos);
    if let Some(leaf) = leaf
        && leaf.kind.is_table()
        && line == rope.byte_to_line(leaf.leaf.start) + 1
    {
        let clamp_to_header_end = || {
            line.checked_sub(1).and_then(|prev| {
                let prev_line = crate::mapping::line_text(rope, prev);
                crate::commands::table_row_cells(
                    rope,
                    &leaf.leaf,
                    md.parse_options,
                    prev,
                    &prev_line,
                )
                .last()
                .map(|last| rope.line_to_char(prev) + prev_line[..last.content.end].chars().count())
            })
        };
        if forward {
            if line + 1 < rope.len_lines() {
                let next_byte = rope.line_to_byte(line + 1);
                let next_line = crate::mapping::line_text(rope, line + 1);
                if next_byte < leaf.leaf.end
                    && !next_line.trim().is_empty()
                    && let Some(first) = crate::commands::table_row_cells(
                        rope,
                        &leaf.leaf,
                        md.parse_options,
                        line + 1,
                        &next_line,
                    )
                    .first()
                {
                    return rope.line_to_char(line + 1)
                        + next_line[..first.content.start].chars().count();
                }
                let has_after = !next_line.trim().is_empty()
                    || line + 2 < rope.len_lines()
                    || laid.is_some_and(|l| l.blank_point(next_byte).is_some());
                if has_after {
                    pos = plinth_core::movement::snap_rope_to_grapheme(
                        rope,
                        rope.line_to_char(line + 1),
                    );
                    if let Some(separator) = blank_separator_at(
                        md,
                        rope,
                        rope.char_to_byte(pos),
                        bridge.paragraph_starts,
                    ) {
                        pos = plinth_core::movement::snap_rope_to_grapheme(
                            rope,
                            rope.byte_to_char(separator.end),
                        );
                    }
                } else if let Some(target) = clamp_to_header_end() {
                    return target.max(body_start);
                }
            } else if let Some(target) = clamp_to_header_end() {
                return target.max(body_start);
            }
        } else if let Some(target) = clamp_to_header_end() {
            return target.max(body_start);
        }
    }
    let line = rope.char_to_line(pos);
    let mapped =
        |line| laid.is_some_and(|laid| laid.blank_point(rope.line_to_byte(line)).is_some());
    if mapped(line) {
        return pos;
    }
    let start = rope.line_to_char(line);
    let hidden = bridge.hidden_prefix_chars(line);
    if pos - start >= hidden || laid.is_some_and(|laid| laid.shows_source(rope.char_to_byte(pos))) {
        return pos;
    }
    if !forward {
        let visible = |l| mapped(l) || !rope.line(l).chars().all(char::is_whitespace);
        if let Some(above) = (0..line).rev().find(|&l| visible(l)) {
            return line_end(rope, above).max(body_start);
        }
    }
    plinth_core::movement::snap_rope_to_grapheme(rope, start + hidden)
}

/// 原文位置 `source` 位于折行处时，判断内容纵坐标 `content_y` 是否更接近上一显示行。
///
/// 折行处的位置同时是上一行的末尾和下一行的开头：在上一行的右端点击、从上方按 ↓ 移到
/// 行尾时，光标应留在上一行。
pub fn row_affinity(laid: &Laid, source: usize, content_y: f32) -> bool {
    let far = |p: Option<(f32, f32, f32)>| p.map(|(_, top, h)| (top + h / 2.0 - content_y).abs());
    let below = laid.caret_point_with_affinity(source, false);
    let above = laid.caret_point_with_affinity(source, true);
    // 图片上沿可能比图片中心更靠近上一行的文字，仍应落在图片一侧。
    if let Some((_, top, h)) = below
        && h > laid.body_line.height()
        && (top..top + h).contains(&content_y)
    {
        return false;
    }
    match (far(above), far(below)) {
        (Some(a), Some(b)) => a + 0.5 < b,
        _ => false,
    }
}

/// 计算竖直方向（↑/↓ 或翻页）移动后的目标原文位置（字节偏移）与折行行尾归属。
///
/// 找不到更远的行（已在第一行或最后一行）时返回 `None`，由调用方回退到文档首尾或追加新段。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
pub fn vertical_move_target(
    laid: &Laid,
    area_y: f32,
    scroll: f32,
    y: f32,
    h: f32,
    goal_x: f32,
    down: bool,
    by: Option<f32>,
) -> Option<(usize, bool)> {
    // 从高图边缘向外试探半行，而非从中心跨过一整张图的高度。
    let probe_height = h.min(laid.body_line.height()).max(1.0);
    let step = by.unwrap_or((h + probe_height) * 0.5);
    let sign = if down { 1.0 } else { -1.0 };
    let height = laid.height();
    let screen_x = laid.column_bounds().0 + goal_x;
    let screen_top = area_y - scroll;
    let center = y + h / 2.0;
    let mut prev = center;
    let mut target = center + sign * step;
    loop {
        let probe = if by.is_none() {
            laid.limit_blank_step(prev, target)
        } else {
            target
        };
        if !(0.0..=height).contains(&probe) {
            return None;
        }
        let screen_y = screen_top + probe;
        let found = laid
            .source_at(area_y, scroll, screen_x, screen_y)
            .and_then(|source| {
                let upstream = row_affinity(laid, source, probe);
                let point = laid.caret_point_with_affinity(source, upstream);
                point
                    .is_none_or(|(_, row_y, _)| (row_y - y).abs() >= 0.5)
                    .then_some((source, upstream))
            });
        if found.is_some() || by.is_some() {
            return found;
        }
        if (probe - target).abs() > 0.5 && (probe - prev) * sign > 0.0 {
            prev = probe + sign * 1.0;
            continue;
        }
        if !(0.0..=height).contains(&target) {
            return None;
        }
        prev = target;
        target += sign * probe_height / 2.0;
    }
}

/// 从显示文字向外走一步，越过完整的定界符。反向进入、扩选、
/// 在链接地址里移动仍然逐字进行。只在可能紧邻标记时核对当前语法。
fn inline_exit(bridge: &SourceBridge<'_>, head: usize, right: bool) -> Option<usize> {
    use crate::mapping::COMMAND_PARSE_BYTES;
    let rope = bridge.rope;
    let marker = if right { head } else { head.checked_sub(1)? };
    if !matches!(
        rope.get_char(marker)?,
        '*' | '_' | '`' | '~' | '=' | '[' | ']'
    ) {
        return None;
    }
    if right && let Some(exit) = bridge.reference_exit(head) {
        return Some(exit);
    }
    let at = rope.char_to_byte(head);
    let range = bridge.prose_range(at)?;
    if range.len() > COMMAND_PARSE_BYTES {
        return None;
    }
    let start = range.start;
    let text = std::borrow::Cow::<str>::from(rope.get_byte_slice(range)?);
    let syntax = plinth_markdown::syntax::inspect_inline_syntax(&text, bridge.parsed.parse_options);
    let edge = |inner: &Range<usize>, outer: &Range<usize>| {
        let (from, to) = if right {
            (inner.end, outer.end)
        } else {
            (inner.start, outer.start)
        };
        (from == at - start && from != to).then_some(to)
    };
    let target = syntax
        .marks
        .iter()
        .find_map(|m| edge(&m.visible, &m.full))
        .or_else(|| {
            syntax
                .links
                .iter()
                .find_map(|link| edge(&link.text, &link.full))
        })?;
    rope.try_byte_to_char(start + target).ok()
}

/// 计算水平方向（←/→）跨越隐藏标记与分隔行时的目标字符偏移；落在普通可见文字时返回 `None`。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn horizontal_move_target(
    bridge: &SourceBridge<'_>,
    laid: Option<&Laid>,
    selection: Selection,
    right: bool,
    extend: bool,
    body_start: usize,
) -> Option<usize> {
    if !selection.is_empty() && !extend {
        return None;
    }
    if !extend && let Some(exit) = inline_exit(bridge, selection.head, right) {
        return Some(exit.max(body_start));
    }
    let rope = bridge.rope;
    let next = if right {
        plinth_core::movement::next_grapheme(rope, selection.head)
    } else {
        plinth_core::movement::prev_grapheme(rope, selection.head)
    };
    let target = visible_position(bridge, laid, next, right, body_start);
    if target == next || next == selection.head {
        return None;
    }
    // 已在列表标记的空格中编辑时原文会显露。尚未重绘的上一帧可能
    // 没有这个字形，此时扩选仍应逐字移动，不能跳到上一行。
    if laid.is_some_and(|l| !l.key.hide_syntax)
        && matches!(rope.get_char(selection.head), Some(' ' | '\t'))
        && let line = rope.char_to_line(selection.head)
        && line == rope.char_to_line(next)
        && let text = crate::mapping::line_text(rope, line)
        && let Some(prefix) = plinth_markdown::line_prefix::list_prefix(&text)
        && plinth_markdown::line_prefix::task_body_start(&text).is_none()
        && let start = rope.line_to_byte(line)
        && prefix.contains(&(rope.char_to_byte(selection.head) - start))
        && prefix.contains(&(rope.char_to_byte(next) - start))
    {
        return Some(next);
    }
    Some(target)
}

/// 在常规移动命令执行后，将落入隐藏块前缀或分隔行中的光标吸附到移动方向上的最近可见位置。
pub fn settle_caret_target(
    bridge: &SourceBridge<'_>,
    laid: Option<&Laid>,
    before: usize,
    selection: Selection,
    body_start: usize,
) -> Option<Selection> {
    if selection.head == before {
        return None;
    }
    let head = visible_position(
        bridge,
        laid,
        selection.head,
        selection.head > before,
        body_start,
    );
    if head == selection.head {
        return None;
    }
    let anchor = if selection.is_empty() {
        head
    } else {
        selection.anchor
    };
    Some(Selection::new(anchor, head))
}

/// 排版可能省略行尾空格及紧邻它的闭合标记。只补到当前物理行末，
/// 不跨过折行、表格单元格或仍然可单独命中的空格。
fn trailing_target(
    line: &str,
    at: usize,
    opts: plinth_markdown::ParseOptions,
    visible: impl Fn(usize) -> bool,
) -> Option<usize> {
    if at >= line.len() {
        return None;
    }
    let body = line.trim_end_matches([' ', '\t']);
    if body.is_empty() {
        return None;
    }
    if at < body.len() {
        crate::seamless::trailing_closing_syntax_end(body, at, opts)?;
    }
    if visible(at) {
        return None;
    }
    if at < body.len() && body.len() < line.len() && visible(body.len()) {
        return Some(body.len());
    }
    Some(line.len())
}

/// 计算将光标跳到当前显示行首/尾（`end`）后的目标字符偏移与折行行尾归属标记。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn line_edge_target(
    rope: &Rope,
    laid: &Laid,
    area_y: f32,
    area_w: f32,
    scroll: f32,
    source: usize,
    upstream: bool,
    end: bool,
    parse_options: plinth_markdown::ParseOptions,
) -> Option<(usize, bool)> {
    let (_, y, h) = laid.caret_point_with_affinity(source, upstream)?;
    let mid = y + h / 2.0;
    let cell = laid.cell_line_range(source, mid);
    let mut found = if let Some(range) = &cell {
        if end { range.end } else { range.start }
    } else {
        let (col_left, col_right) = laid.column_bounds();
        let x = if end {
            col_right + area_w
        } else {
            col_left - area_w
        };
        laid.source_at(area_y, scroll, x, area_y - scroll + mid)?
    };
    let wrapped = end && row_affinity(laid, found, mid);
    if end && !wrapped && cell.is_none() {
        let clamped = found.min(rope.len_bytes());
        let line = rope.byte_to_line(clamped);
        let line_start = rope.line_to_byte(line);
        let line_str = crate::line_text(rope, line);
        let rel = (clamped - line_start).min(line_str.len());
        if let Some(tail_end) = trailing_target(&line_str, rel, parse_options, |_| false) {
            found = line_start + tail_end;
        }
    }
    let pos = plinth_core::movement::snap_rope_to_grapheme(
        rope,
        rope.byte_to_char(found.min(rope.len_bytes())),
    );
    Some((pos, wrapped))
}

/// 若原文字节位置 `source` 之后直到行尾只剩省略的空格或折叠不可见（未占用正向显示字形）的闭合行内语法定界符
/// （如 `` `status: Done` `` 的右反引号），返回行尾字节偏移；已展开可见时保持原位。
pub fn snap_folded_trailing_syntax(
    rope: &Rope,
    laid: &Laid,
    source: usize,
    parse_options: plinth_markdown::ParseOptions,
) -> usize {
    let source = source.min(rope.len_bytes());
    let line = rope.byte_to_line(source);
    let line_start = rope.line_to_byte(line);
    let line_str = crate::line_text(rope, line);
    let rel = (source - line_start).min(line_str.len());
    trailing_target(&line_str, rel, parse_options, |at| {
        laid.shows_source(line_start + at)
    })
    .map_or(source, |end| line_start + end)
}

/// 判断区间是否恰好只覆盖行尾省略的空白和折叠的闭合标记。
pub fn is_folded_trailing_syntax_range(
    rope: &Rope,
    laid: &Laid,
    from_byte: usize,
    to_byte: usize,
    parse_options: plinth_markdown::ParseOptions,
) -> bool {
    if from_byte >= to_byte || to_byte > rope.len_bytes() {
        return false;
    }
    let line = rope.byte_to_line(from_byte);
    if line != rope.byte_to_line(to_byte) {
        return false;
    }
    let line_start = rope.line_to_byte(line);
    let line_str = crate::line_text(rope, line);
    let from_rel = (from_byte - line_start).min(line_str.len());
    let to_rel = (to_byte - line_start).min(line_str.len());
    trailing_target(&line_str, from_rel, parse_options, |at| {
        laid.shows_source(line_start + at)
    }) == Some(to_rel)
}

/// 解析竖直导航结果（含首末行边界回退），返回 `(target_char, upstream_line_end)`。
///
/// 在首行继续向上（`moved == None && !down`）时通过 [`visible_position`] 越过首行隐藏块前缀。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn resolve_vertical_position(
    rope: &Rope,
    parsed: Option<&Markdown>,
    laid: Option<&Laid>,
    fresh: bool,
    moved: Option<(usize, bool)>,
    down: bool,
    body_start: usize,
) -> (usize, bool) {
    match moved {
        Some((source, upstream)) => {
            let pos = plinth_core::movement::snap_rope_to_grapheme(
                rope,
                rope.byte_to_char(source.min(rope.len_bytes())),
            )
            .max(body_start);
            (pos, upstream)
        }
        None if down => (rope.len_chars().max(body_start), false),
        None => (
            parsed.map_or_else(
                || {
                    plinth_core::movement::snap_rope_to_grapheme(
                        rope,
                        body_start.min(rope.len_chars()),
                    )
                },
                |md| {
                    visible_position(
                        &SourceBridge::new(rope, md, 0, fresh.then_some(0)),
                        laid,
                        body_start,
                        true,
                        body_start,
                    )
                },
            ),
            false,
        ),
    }
}

#[cfg(test)]
mod tests;

struct CachedLeafAnalysis<D> {
    doc_id: D,
    revision: u64,
    leaf_range: crate::ByteRange,
    parse_options: plinth_markdown::ParseOptions,
    analysis: std::sync::Arc<crate::seamless::LeafAnalysis>,
}

/// 无窗口的富文本文档会话。解析与装饰可在卸载视图期间保留。
pub struct DocumentSession<D> {
    /// 当前绑定的宿主文档。
    pub doc_id: Option<D>,
    /// 正文交互和导航记忆。
    pub live: LiveState<D>,
    /// 文档装饰与位置迁移。
    pub decorations: crate::DecorationSet,
    /// 当前交互的浮层所有权。
    pub overlays: crate::overlay::OverlayState<D>,
    /// 按文档标识保存的可折叠标题状态机（切换视图时保留）。
    pub folds: crate::folds::HeadingFolds<D>,
    /// 源码抽屉打开态与分栏布局偏好。
    pub drawer: crate::drawer::SourceDrawerState<D>,
    /// 最近完成的解析快照。首次异步解析完成前为空。
    pub parsed: Option<std::sync::Arc<Markdown>>,
    /// [`Self::parsed`] 对应的文档版本号。
    pub checked_revision: Option<u64>,
    /// 解析结果提交或失效的单调代数，供排版缓存判旧。
    pub parse_serial: usize,
    parse_options: plinth_markdown::ParseOptions,
    leaf_analysis: Option<CachedLeafAnalysis<D>>,
    /// 已挂载的排版视图。
    pub layout: Option<Laid>,
}

/// 宿主可重放的会话输入。
pub enum SessionInput<'a> {
    /// 对最新原文进行一次结算，变更范围表示整个用户操作。
    ///
    /// 下例在句首插入一个汉字。旧的字节范围仍可读取，已指向别的内容。
    /// 要保留搜索高亮，请提供这次替换前后的范围，若命中词本身被修改还须重新搜索。
    /// 该输入没有宿主修订号，不能把结果当作已校验的异步快照。
    ///
    /// ```rust
    /// use plinth_render::Color;
    /// use plinth_richtext::{
    ///     ByteOffset, Decoration, DecorationId, DecorationLayer, DocumentSession,
    ///     MarkStyle, SessionInput,
    /// };
    /// use ropey::Rope;
    ///
    /// let mut doc = Rope::from_str("春天 **读书**");
    /// let mut session = DocumentSession::<u64>::default();
    /// session.reset(Some(1));
    /// session.dispatch(SessionInput::Settle { rope: &doc, edit: None });
    ///
    /// let start = doc.to_string().find("读书").unwrap();
    /// let old = start..start + "读书".len();
    /// assert_eq!(old, 9..15);
    /// let id = DecorationId(1);
    /// session.decorations.upsert(Decoration::mark(
    ///     id, DecorationLayer::Search, ByteOffset::range(old.clone()),
    ///     MarkStyle::Background(Color::hex(0xffe58f)),
    /// ));
    ///
    /// doc.insert(0, "新");
    /// session.dispatch(SessionInput::Settle {
    ///     rope: &doc,
    ///     edit: Some((ByteOffset::range(0..0), ByteOffset::range(0.."新".len()))),
    /// });
    /// let mark = session.decorations.get(id).unwrap();
    /// let mapped = ByteOffset::raw_range(&mark.range);
    /// assert_eq!(mapped, 12..18);
    /// assert_eq!(doc.byte_slice(old), " **读");
    /// assert_eq!(doc.byte_slice(mapped), "读书");
    /// assert_eq!(session.checked_revision, None);
    /// ```
    Settle {
        /// 原文的最新状态。
        rope: &'a Rope,
        /// 同一起点的前后 UTF-8 替换范围。省略时只校正装饰边界，不推断词的位置。
        edit: Option<(crate::ByteRange, crate::ByteRange)>,
    },
    /// 编辑器正文触发的会话取消。
    DismissOverlay,
    /// 附带结构化句柄的视图点击。
    Control(crate::overlay::ControlHandle),
    /// 富文本的无副作用按键路由。
    Key {
        /// 平台无关按键。
        key: crate::LiveKey,
        /// 修饰键。
        modifiers: crate::LiveKeyModifiers,
        /// 光标是否位于表格内。
        in_table: bool,
    },
}

/// 会话交给宿主的编辑或界面指令。
pub enum SessionEffect {
    /// 安装可由宿主应用到原文的有序编辑方案。
    ApplyPlans(Vec<crate::EditPlan>),
    /// 将光标移入视口。
    EnsureCaretVisible(ScrollFollow),
    /// 处理正文命令的路由结果。
    LiveKey(crate::LiveKeyAction),
    /// 打开或执行结构化控件。
    DispatchControl(crate::overlay::ControlHandle),
    /// 导航到文档中的链接目标。
    NavigateLink {
        /// Markdown 链接目标。
        target: String,
    },
}

impl<D> Default for DocumentSession<D> {
    fn default() -> Self {
        Self {
            doc_id: None,
            live: LiveState::default(),
            decorations: crate::DecorationSet::new(),
            overlays: crate::overlay::OverlayState::default(),
            folds: crate::folds::HeadingFolds::default(),
            drawer: crate::drawer::SourceDrawerState::default(),
            parsed: None,
            checked_revision: None,
            parse_serial: 0,
            parse_options: plinth_markdown::ParseOptions::default(),
            leaf_analysis: None,
            layout: None,
        }
    }
}

impl<D: Copy + Eq> DocumentSession<D> {
    /// 切换文档，清除上一文档的解析和交互数据。
    pub fn reset(&mut self, doc_id: Option<D>) {
        self.doc_id = doc_id;
        self.live.reset_doc();
        self.decorations.clear();
        self.overlays.activate(crate::overlay::ActiveOverlay::None);
        self.drawer.open = None;
        self.leaf_analysis = None;
        self.clear_parse();
    }

    fn clear_parse(&mut self) {
        self.parsed = None;
        self.leaf_analysis = None;
        self.invalidate_parsed();
        self.unmount_view();
    }

    /// 按 `(doc_id, revision, leaf_range, parse_options)` 缓存当前聚焦叶子块的语法分析结果。
    pub fn leaf_analysis(
        &mut self,
        doc_id: D,
        revision: u64,
        leaf_range: crate::ByteRange,
        leaf_text: &str,
    ) -> std::sync::Arc<crate::seamless::LeafAnalysis> {
        if let Some(cached) = &self.leaf_analysis
            && cached.doc_id == doc_id
            && cached.revision == revision
            && cached.leaf_range == leaf_range
            && cached.parse_options == self.parse_options
        {
            return std::sync::Arc::clone(&cached.analysis);
        }
        let analysis =
            std::sync::Arc::new(crate::seamless::analyze_leaf(leaf_text, self.parse_options));
        self.leaf_analysis = Some(CachedLeafAnalysis {
            doc_id,
            revision,
            leaf_range,
            parse_options: self.parse_options,
            analysis: std::sync::Arc::clone(&analysis),
        });
        analysis
    }

    /// 会话请求的开关。解析快照另存应用严格模式后实际生效的开关。
    pub fn parse_options(&self) -> plinth_markdown::ParseOptions {
        self.parse_options
    }

    /// 设置软换行是否按硬换行解析。
    pub fn set_preserve_line_breaks(&mut self, preserve: bool) {
        self.set_parse_options(plinth_markdown::ParseOptions {
            preserve_line_breaks: preserve,
            ..self.parse_options
        });
    }

    /// 开关变化会影响未编辑的段落，旧解析和排版都不能复用。返回是否发生变化。
    pub fn set_parse_options(&mut self, opts: plinth_markdown::ParseOptions) -> bool {
        if self.parse_options == opts {
            return false;
        }
        self.parse_options = opts;
        self.clear_parse();
        true
    }

    fn advance_parse(&mut self, revision: Option<u64>) {
        self.checked_revision = revision;
        self.parse_serial = self.parse_serial.wrapping_add(1);
    }

    /// 提交一次完整的解析结果，并同步推进版本号与单调代数。
    pub fn commit_parsed(&mut self, revision: u64, parsed: Option<Markdown>) {
        self.parsed = parsed.map(std::sync::Arc::new);
        self.advance_parse(Some(revision));
    }

    /// 在 [`Self::reparse`] 成功原位推进解析结果后记录已校验版本与单调代数。
    pub fn commit_reparse(&mut self, revision: u64) {
        self.advance_parse(Some(revision));
    }

    /// 使当前解析版本号失效并推进代数（如扩展宏表变化时）。
    pub fn invalidate_parsed(&mut self) {
        self.advance_parse(None);
    }

    /// 挂载宿主已排版的视图。
    pub fn mount_view(&mut self, layout: Laid) {
        self.layout = Some(layout);
    }

    /// 释放排版视图，同时保留文档解析和交互状态。
    pub fn unmount_view(&mut self) -> Option<Laid> {
        self.layout.take()
    }

    /// 处理一次宿主输入并返回待执行的效果。
    pub fn dispatch(&mut self, input: SessionInput<'_>) -> Option<SessionEffect> {
        match input {
            SessionInput::DismissOverlay => {
                self.overlays.activate(crate::overlay::ActiveOverlay::None);
                None
            }
            SessionInput::Control(handle) => Some(SessionEffect::DispatchControl(handle)),
            SessionInput::Key {
                key,
                modifiers,
                in_table,
            } => crate::commands::route_live_key(key, modifiers, in_table)
                .map(SessionEffect::LiveKey),
            SessionInput::Settle { rope, edit } => {
                let mut parsed = false;
                let at = edit.as_ref().map(|(_, new)| new.end.0);
                if let Some((old, new)) = edit {
                    let old_raw = crate::ByteOffset::raw_range(&old);
                    let new_raw = crate::ByteOffset::raw_range(&new);
                    parsed = self.reparse(rope, old, new, usize::MAX, true);
                    self.decorations.map(&crate::ByteChangeMap::single(
                        crate::ByteOffset(old_raw.start),
                        old_raw.len(),
                        new_raw.len(),
                    ));
                } else if !self.decorations.is_empty() {
                    let len = rope.len_bytes();
                    self.decorations.sanitize_for_text(len, |b| {
                        rope.char_to_byte(rope.byte_to_char(b.min(len)))
                    });
                }
                if !parsed {
                    let text = rope.to_string();
                    self.parsed = Some(std::sync::Arc::new(match at {
                        Some(at) => {
                            plinth_markdown::parse_for_editing(&text, self.parse_options, at)
                        }
                        None => plinth_markdown::parse_with_options(&text, self.parse_options),
                    }));
                }
                // Settle 没有宿主修订号，不能沿用上一次提交的版本。
                self.advance_parse(None);
                None
            }
        }
    }

    /// 尝试在宿主提供的同步时间预算内推进解析快照。
    pub fn reparse(
        &mut self,
        rope: &Rope,
        old_edit: crate::ByteRange,
        new_edit: crate::ByteRange,
        max_window_bytes: usize,
        allow_shared_clone: bool,
    ) -> bool {
        let Some(snapshot) = &mut self.parsed else {
            return false;
        };
        let parsed = if allow_shared_clone {
            std::sync::Arc::make_mut(snapshot)
        } else if let Some(parsed) = std::sync::Arc::get_mut(snapshot) {
            parsed
        } else {
            return false;
        };
        let bytes = rope.len_bytes();
        let old_raw = crate::ByteOffset::raw_range(&old_edit);
        let new_raw = crate::ByteOffset::raw_range(&new_edit);
        plinth_markdown::reparse_for_editing(
            parsed,
            old_raw,
            new_raw,
            bytes,
            |at| rope.byte_to_line(at.min(bytes)),
            |range| {
                rope.byte_slice(crate::mapping::snap_byte_range(rope, range))
                    .to_string()
            },
            max_window_bytes,
        )
    }
}
