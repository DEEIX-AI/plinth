//! 预编辑的显示与提交分开。只保留一次组字的目标，不记录候选词或编辑副本。

use super::ImeState;
use crate::app::{App, Focus, editor::edit_point};
use plinth_core::Selection;
use plinth_editor::{Document, DocumentId};
use plinth_richtext::lifecycle::EditPoint;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::Ime;

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Target {
    // 只记录位置。主光标不变也可能增加、移除或调换副选区。
    Document(EditPoint<DocumentId>, Box<[Selection]>),
    // 同一焦点也可能先后指向不同输入框，例如链接的标题与地址。
    Field(Focus, u64),
    Other(Focus),
    Menu,
    // 收到清空预编辑后仍有可能收到旧提交。新的组字、直接键入或输入法重启可以结束等待。
    Cancelled,
}

impl Target {
    fn document(doc: &Document, virtual_tail: bool) -> Self {
        Self::Document(edit_point(doc, virtual_tail), doc.extra_selections().into())
    }

    fn matches_document(&self, doc: &Document, virtual_tail: bool) -> bool {
        matches!(self, Self::Document(point, extra)
            if *point == edit_point(doc, virtual_tail) && extra.as_ref() == doc.extra_selections())
    }
}

impl ImeState {
    /// 测试只对照提交归属，不保存候选文字或活动文档编号。
    /// None 表示没有待核对的提交，Some(false) 表示当前文档落点不可接收。
    #[cfg(test)]
    pub(in crate::app) fn pending_for(&self, doc: &Document, virtual_tail: bool) -> Option<bool> {
        self.composition
            .as_ref()
            .map(|owner| owner.matches_document(doc, virtual_tail))
    }

    fn clear_display(&mut self) {
        self.preedit_cursor = None;
        self.preedit.clear();
        self.field_preedit.clear();
    }

    /// 保存时编辑器主动整理行尾，且已为每个选区计算了新落点。只让整理前仍有效的
    /// 候选跟随这个结果。任意替换及撤销均不可借此恢复旧候选。
    pub(in crate::app) fn tidy_with_composition(
        &mut self,
        doc: &mut Document,
        tidy: impl FnOnce(&mut Document) -> bool,
    ) {
        let active = match &self.composition {
            Some(owner @ Target::Document(at, _))
                if owner.matches_document(doc, at.virtual_tail) =>
            {
                Some(at.virtual_tail)
            }
            _ => None,
        };
        if tidy(doc)
            && let Some(virtual_tail) = active
        {
            self.composition = Some(Target::document(doc, virtual_tail));
        }
    }
}

impl App {
    /// 属性框用 Esc 放弃这轮输入。正文由输入法确认是否上屏，不能只因显示清空就丢字。
    pub(super) fn dismiss_composition_on_escape(&mut self) -> bool {
        if self.ime.field_preedit.is_empty() && self.ime.preedit.is_empty() {
            return false;
        }
        self.ime.clear_display();
        if self.overlays.picker.property.is_some()
            && matches!(self.ime.composition, Some(Target::Field(Focus::Picker, _)))
        {
            self.ime.composition = Some(Target::Cancelled);
        }
        true
    }

    fn ime_document(&self) -> Option<&Document> {
        if self.focus != Focus::Editor
            || self.has_seamless_popover()
            || self.popup().is_some_and(|p| p.filterable())
        {
            return None;
        }
        self.editor.active()
    }

    fn still_composing_here(&self, owner: &Target) -> bool {
        self.ime_document()
            .is_some_and(|doc| owner.matches_document(doc, self.virtual_tail_active()))
    }

    fn accepts_commit(&mut self, owner: &Target) -> bool {
        match owner {
            Target::Document(..) => self.still_composing_here(owner),
            _ => *owner == self.ime_target(),
        }
    }

    fn ime_target(&mut self) -> Target {
        if let Some(doc) = self.ime_document() {
            return Target::document(doc, self.virtual_tail_active());
        }
        if self.popup().is_some_and(|p| p.filterable()) {
            return Target::Menu;
        }
        let focus = self.focus;
        if let Some(field) = self.focused_field()
            && field.ime_mark != 0
        {
            return Target::Field(focus, field.ime_mark);
        }
        Target::Other(focus)
    }

    fn begin_composition(&mut self) -> Target {
        let focus = self.focus;
        let next = self.ime.field_sequence.wrapping_add(1).max(1);
        if let Some(field) = self.focused_field() {
            field.ime_mark = next;
            self.ime.field_sequence = next;
            Target::Field(focus, next)
        } else {
            let target = self.ime_target();
            if let Target::Document(point, _) = &target {
                self.cancel_pending_text_jump();
                if !point.selection.is_empty() && self.markdown_live() {
                    self.preview
                        .markdown
                        .session
                        .live
                        .preserve_selection_reveal(point.document, point.revision);
                }
            }
            target
        }
    }

    /// 处理输入法事件 `ime`。
    ///
    /// `Preedit` 仅提供候选显示和提交目标。`Commit` 仍在原目标时才进入编辑和撤销历史。
    /// 没有组字的直接提交仍发送给当前输入位置。
    pub(in crate::app) fn on_ime(&mut self, ime: Ime) {
        let observation = self.trace_ime(&ime);
        self.dispatch_ime(ime);
        self.trace_result(observation);
    }

    fn dispatch_ime(&mut self, ime: Ime) {
        self.motion.caret_glide = None;
        match &ime {
            Ime::Preedit(s, _) if s.is_empty() => {
                // winit 在提交前会先清掉候选。此刻不清归属，也不靠绘制或定时器结算。
                if self.ime.composition == Some(Target::Cancelled) {
                    return;
                }
            }
            Ime::Commit(_) => {
                if let Some(start) = self.ime.composition.take()
                    && !self.accepts_commit(&start)
                {
                    self.ime.clear_display();
                    self.request_redraw();
                    return;
                }
            }
            Ime::Enabled | Ime::Disabled => self.ime.composition = None,
            Ime::Preedit(..) => {}
        }
        if self.popup_ime(&ime) {
            if matches!(&ime, Ime::Preedit(s, _) if !s.is_empty()) {
                self.ime.composition = Some(Target::Menu);
            }
            return;
        }
        if self.focus == Focus::Editor
            && self.start_page_shown()
            && matches!(&ime, Ime::Preedit(s, _) | Ime::Commit(s) if !s.is_empty())
        {
            self.open_picker();
        }
        match ime {
            // 组字文字只属于焦点所在的一处，另一处的清空。
            Ime::Preedit(text, range) => {
                // 一串非空预编辑只确定一次落点。空串之后可以开始新的组字。
                if !text.is_empty()
                    && self.ime.preedit.is_empty()
                    && self.ime.field_preedit.is_empty()
                {
                    self.ime.composition = Some(self.begin_composition());
                }
                self.ime.preedit_cursor = range.map(|(start, _)| start);
                if self.focus.is_field() || self.has_seamless_popover() {
                    self.ime.field_preedit = text;
                    self.ime.preedit.clear();
                } else {
                    // 尚未在预览上点击就开始组字时，预览同样显示光标和组字文字。
                    if !text.is_empty() && self.focus == Focus::Editor && self.markdown_live() {
                        self.start_live_editing();
                    }
                    self.ime.preedit = text;
                    self.ime.field_preedit.clear();
                }
            }
            Ime::Commit(text) => {
                self.ime.clear_display();
                self.scroll.keyed = true;

                let focus = self.focus;
                match focus {
                    focus if focus.is_field() || self.has_seamless_popover() => {
                        self.edit_field(|field| field.insert(&text))
                    }
                    Focus::Editor if self.diff_edit_text(&text) => {}
                    Focus::Editor => self.insert_typed_text(text),
                    Focus::Terminal => self.terminal_commit(&text),
                    _ => {}
                }
            }
            Ime::Disabled => {
                self.ime.clear_display();
            }
            Ime::Enabled => self.ime.last_area = None,
        }

        self.request_redraw();
    }

    /// 光标、选区或焦点一旦离开过组字的目标，稍后即使回到同一处，
    /// 也不能用相等的原文坐标恢复旧候选。只检查一次操作的最终落点。
    pub(in crate::app) fn discard_displaced_composition(&mut self) {
        let Some(owner @ Target::Document(..)) = &self.ime.composition else {
            return;
        };
        if self.still_composing_here(owner) {
            return;
        }
        if self.ime.preedit.is_empty() {
            // 系统已清空显示，仍可能随后提交一次。无需重启输入法。
            self.ime.composition = Some(Target::Cancelled);
        } else {
            self.cancel_document_composition();
        }
    }

    pub(in crate::app) fn cancel_popover_composition(&mut self) {
        if matches!(self.ime.composition, Some(Target::Field(Focus::Editor, _))) {
            self.cancel_document_composition();
        }
    }

    /// 取消正文或它的行内编辑框的组字。换文档时，查找框或命令面板可能还在接收同一次输入。
    pub(in crate::app) fn cancel_document_composition(&mut self) {
        if matches!(
            self.ime.composition,
            Some(Target::Document(..) | Target::Field(Focus::Editor, _))
        ) {
            self.ime.clear_display();
            self.ime.composition = Some(Target::Cancelled);
            if let Some(window) = &self.window.handle {
                window.set_ime_allowed(false);
                self.ime.allowed = Some(false);
            }
        }
        if self.ime.field_preedit.is_empty() {
            self.ime.preedit_cursor = None;
            self.ime.cursor = None;
            self.ime.last_area = None;
        }
    }

    /// 输入法正在组字的文字，只在焦点位于 `focus` 时返回。
    ///
    /// 组字文字显示在焦点所在的一处：编辑区、可编辑的预览和终端都读取同一份文字，各自只在
    /// 持有焦点时显示。
    pub(crate) fn preedit_at(&self, focus: Focus) -> &str {
        if self.focus == focus {
            &self.ime.preedit
        } else {
            ""
        }
    }

    /// 焦点所在的位置是否可以输入文字：输入框、未结束的终端，或者可以编辑文字的文档（含光标
    /// 位于差异中）。输入法只在这些位置生效。
    pub(in crate::app) fn takes_text(&self) -> bool {
        if self
            .popup()
            .is_some_and(|popup| popup.search_placeholder.is_some())
        {
            return true;
        }
        match self.focus {
            Focus::Terminal => self.terminal.tab().is_some_and(|t| t.ended.is_none()),
            Focus::Editor if self.start_page_shown() => true,
            Focus::Editor => self.editor.active().is_some_and(|doc| {
                let diff = doc.diff.as_deref();
                doc.edits_text() || diff.is_some_and(|v| v.editing || v.read_caret().is_some())
            }),
            focus => focus.is_field(),
        }
    }

    /// 让输入法的状态与焦点一致，并把候选窗的位置（`ImeState::cursor`，逻辑像素）同步给窗口。
    ///
    /// 焦点不在可以输入文字的位置时停用输入法：按键按原样送达，不进入组字，候选窗也不会出现在
    /// 上一次输入的位置。位置没有变化时不重复设置；窗口按系统的逻辑坐标接收位置，界面的逻辑
    /// 像素乘以界面缩放倍数后传入。
    pub(in crate::app) fn update_ime_area(&mut self) {
        let allowed = self.takes_text();
        if self.ime.allowed != Some(allowed)
            && let Some(window) = &self.window.handle
        {
            window.set_ime_allowed(allowed);
            self.ime.allowed = Some(allowed);
            // 重新启用后再告知一次候选窗的位置。
            self.ime.last_area = None;
        }
        if !allowed && !(self.ime.preedit.is_empty() && self.ime.field_preedit.is_empty()) {
            self.ime.clear_display();
            self.request_redraw();
        }
        if let (Some(area), Some(window)) = (self.ime.cursor, &self.window.handle)
            && self.ime.last_area != Some(area)
        {
            self.ime.last_area = Some(area);
            let zoom = f64::from(self.zoom());
            window.set_ime_cursor_area(
                LogicalPosition::new(f64::from(area.x) * zoom, f64::from(area.y) * zoom),
                LogicalSize::new(f64::from(area.w) * zoom, f64::from(area.h) * zoom),
            );
        }
    }
}
