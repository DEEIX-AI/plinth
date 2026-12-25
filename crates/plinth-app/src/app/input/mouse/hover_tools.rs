//! 悬停才出现的操作控件。短暂经过时仍能点击原来的行或图片，停留后再一起显示并启用按钮。

use super::*;
use crate::app::terminal::HeaderHit;
use crate::app::{DocumentId, EntryKind};
use crate::app::{MarkdownHover, SidebarHover, TerminalHover};
use web_time::Duration;

/// 允许指针穿过大纲刻度、行末和图片角落。停留时间与是否开启动画无关。
const REVEAL_DELAY: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Folder(usize),
    Terminal(u16),
    Image(DocumentId, usize, usize),
    Outline(DocumentId),
}

#[derive(Clone, Copy)]
pub(in crate::app) struct HoverTools {
    owner: Owner,
    due: Option<Instant>,
}

impl App {
    fn controls_visible(&self, owner: Owner) -> bool {
        self.pointer
            .hover_tools
            .is_some_and(|h| h.owner == owner && h.due.is_none())
    }

    pub(crate) fn folder_actions_visible(&self, row: usize) -> bool {
        self.controls_visible(Owner::Folder(row))
    }

    pub(crate) fn terminal_close_visible(&self, id: u16) -> bool {
        self.controls_visible(Owner::Terminal(id))
    }

    pub(in crate::app) fn outline_hover_ready(&self) -> bool {
        self.editor
            .active()
            .is_some_and(|d| self.controls_visible(Owner::Outline(d.id)))
    }

    pub(in crate::app) fn track_hover_tools(&mut self, hover: Hover, x: f32, y: f32) {
        let image = self
            .image_hovered(x, y)
            .filter(|_| self.preview.markdown.diagram.is_none());
        let owner = match hover {
            Hover::Sidebar(SidebarHover::TreeRow(row))
            | Hover::Sidebar(SidebarHover::TreeRowAction(row, _))
            | Hover::Sidebar(SidebarHover::CloudBadge(row)) => self
                .sidebar_tree()
                .and_then(|ws| ws.rows().get(row))
                .filter(|e| e.kind == EntryKind::Dir && self.notebook_sidebar())
                .map(|_| Owner::Folder(row)),
            Hover::Terminal(TerminalHover::Header(HeaderHit::Tab(i) | HeaderHit::Close(i)))
                if self.terminal_tab_list().is_some() =>
            {
                self.terminal.tabs.get(i).map(|t| Owner::Terminal(t.id))
            }
            _ if self.preview.markdown.diagram.is_none()
                && self.layout.outline_rail.contains(x, y)
                && !self.panels.outline.popover_open =>
            {
                self.editor.active().map(|d| Owner::Outline(d.id))
            }
            Hover::None
            | Hover::Markdown(MarkdownHover::Image)
            | Hover::Markdown(MarkdownHover::Link(_))
            | Hover::Markdown(MarkdownHover::LinkText(_))
            | Hover::Markdown(MarkdownHover::SourceButton(_)) => image
                .zip(self.editor.active())
                .map(|(i, d)| Owner::Image(d.id, i.block, i.item)),
            _ => None,
        };
        // 同一行内移动，或从行移动到刚出现的按钮，不重新计时。
        if self.pointer.hover_tools.map(|h| h.owner) != owner {
            self.pointer.hover_tools = owner.map(|owner| HoverTools {
                owner,
                due: Some(Instant::now() + REVEAL_DELAY),
            });
        }
        let shown = match owner {
            Some(owner @ Owner::Image(..)) if self.controls_visible(owner) => image.map(|i| i.rect),
            _ => None,
        };
        if self.preview.markdown.image_hover != shown {
            self.preview.markdown.image_hover = shown;
            self.request_redraw();
        }
    }

    pub(in crate::app) fn hover_tools_tick(&mut self, now: Instant) -> Option<Instant> {
        let tools = self.pointer.hover_tools.as_mut()?;
        let due = tools.due?;
        if now < due {
            return Some(due);
        }
        tools.due = None;
        if !self.pointer.cursor_inside
            || self.has_active_drag()
            || self.settings.open
            || self.overlays.picker.open
            || self.overlays.form_dialog.is_some()
            || self.overlays.alert.is_some()
            || self.popup().is_some()
        {
            self.pointer.hover_tools = None;
            return None;
        }
        let (x, y) = self.pointer.mouse;
        if self.outline_hover_ready() {
            self.update_outline_hover(x, y);
        }
        self.refresh_pointer_hover();
        self.request_redraw();
        None
    }
}
