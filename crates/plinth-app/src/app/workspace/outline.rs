//! Linear 风格的 Markdown 页内大纲：仅在 Markdown 文档中启用，默认以左侧极简刻度线呈现，
//! 悬停平滑浮出目录卡片，并支持固定为无边框常驻边栏；窄窗或源码模式自动降级为浮层或边缘触发。

use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use web_time::{Duration, Instant};

use plinth_editor::DocumentId;
use plinth_editor::symbols::{self, Symbol, SymbolKind};
use plinth_i18n::t;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::animation::Clock;

/// 同一文档内容连续变化时，等待该时长后再重新提取标题。
pub(crate) const OUTLINE_DELAY: Duration = super::global::SEARCH_DELAY;
/// 大纲列表每行的高度（逻辑像素）。
pub(crate) const OUTLINE_ROW_H: f32 = 24.0;
/// 大纲卡片与列表上下的内边距（逻辑像素）。
pub(crate) const OUTLINE_PAD_Y: f32 = 10.0;

const OUTLINE_TOP_OFFSET: f32 = 72.0;
const OUTLINE_BOTTOM_MARGIN: f32 = 32.0;
const OUTLINE_HOVER_LEAVE_DELAY: Duration = Duration::from_millis(140);
const OUTLINE_POPOVER_ANIM: Duration = crate::app::animation::OUTLINE_POPOVER;
const DOCK_X_INSET: f32 = 14.0;
const DOCK_HANDLE_CLEARANCE: f32 = 28.0;
const DOCK_MIN_W: f32 = 110.0;
const DOCK_MAX_W: f32 = 212.0;
const POPOVER_CARD_W: f32 = 216.0;
const TICK_X_INSET: f32 = 16.0;
/// 绘制左侧刻度线所需的最小正文左边距：`TICK_X_INSET(16) + H1刻度(16) + 间距(2) + 块手柄(16) + 光标安全区(6)`。
const TICKS_MIN_MARGIN: f32 = 56.0;

/// 大纲中可点击的目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineTarget {
    /// 标题列表中的第几行（`OutlineState::items` 下标）。
    Row(usize),
    /// 固定 / 取消固定按钮。
    Pin,
}

/// 当前窗口宽度与模式决定的大纲显示形态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutlineDisplay {
    /// 不适用（非 Markdown、标题不足两个或设置中已关闭）。
    #[default]
    Hidden,
    /// 超窄窗口：不画刻度线，仅在左边缘保留细触发区。
    EdgeOnly,
    /// 未固定（或边距不足以停靠）：左侧极简刻度线。
    Ticks,
    /// 悬停或快捷键唤出的圆角浮层卡片。
    Popover,
    /// 固定且左侧边距充足：无边框透明停靠列表。
    Docked,
}

/// Markdown 大纲状态。
pub struct OutlineState {
    /// 当前 Markdown 文档提取出的标题列表。
    pub items: Vec<Symbol>,
    /// 最近一次开始提取的文档及版本号。
    source: Option<(DocumentId, u64)>,
    /// 当前列表所属文档。
    shown: Option<DocumentId>,
    /// 后台提取通道（大文件时使用）。
    pending: Option<Receiver<(DocumentId, u64, Vec<Symbol>)>>,
    /// 最近一次观测到的文档及版本号（用于防抖）。
    seen: Option<(DocumentId, u64)>,
    /// 防抖到期时间。
    due: Option<Instant>,
    /// 用户是否开启了「固定停靠」偏好（持久化到 `state.sidebar_outline`）。
    pub pinned: bool,
    /// 鼠标当前是否位于固定停靠的大纲区域内（控制显示取消固定按钮）。
    pub dock_hovered: bool,
    /// 浮层卡片是否逻辑上处于打开状态。
    pub popover_open: bool,
    /// 是否由快捷键主动唤出（点击外部或跳转后关闭）。
    pub popover_forced: bool,
    /// 浮层展开/收起过渡动画：`(起点进度, 时钟)`。
    pub popover_motion: Option<(f32, Clock)>,
    /// 鼠标离开触发区后的延迟关闭时刻。
    leave_at: Option<Instant>,
    /// 当前列表滚动偏移（逻辑像素）。
    pub scroll: f32,
    /// 键盘聚焦时的选中行下标。
    pub selected: Option<usize>,
    /// 上一次自动滚动对齐的当前标题下标。
    revealed: Option<usize>,
    /// 当前编辑区左侧留白是否足够容纳无边框停靠大纲。
    pub can_dock: bool,
    /// 当前布局下是否允许绘制左侧极简刻度线（窄窗 `EdgeOnly` 浮层动画期间保持为 `false`）。
    pub ticks_visible: bool,
    /// 当前显示形态。
    pub display: OutlineDisplay,
    /// 当前可见大纲在画布中的边界（供重绘与避让使用）。
    pub visual_rect: Rect,
    /// 文档中的最小标题级别（1..=6），用于归一化缩进深度。
    pub min_heading: u8,
}

impl OutlineState {
    /// 单个标题仍保留在提取结果中，但没有其他章节可跳转。
    fn has_sections(&self) -> bool {
        self.items.len() >= 2
    }
}

impl Default for OutlineState {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            source: None,
            shown: None,
            pending: None,
            seen: None,
            due: None,
            pinned: false,
            dock_hovered: false,
            popover_open: false,
            popover_forced: false,
            popover_motion: None,
            leave_at: None,
            scroll: 0.0,
            selected: None,
            revealed: None,
            can_dock: false,
            ticks_visible: false,
            display: OutlineDisplay::Hidden,
            visual_rect: Rect::default(),
            min_heading: 1,
        }
    }
}

impl App {
    /// 即使用户关闭了页内大纲，状态栏也可能需要当前位置的章节名。
    fn needs_status_headings(&self) -> bool {
        self.writing_workspace()
            && self.status_bar_shown()
            && self.status_bar_show_position()
            && !self.settings.standalone
            && self.editor.active().is_some_and(|doc| {
                doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                    && doc.holds_file_text()
                    && !doc.is_large()
            })
    }

    /// 允许状态栏在连续输入期间沿用同一文档的章节名，仅供显示。
    pub(in crate::app) fn displayed_headings(&self) -> Option<&[Symbol]> {
        let outline = &self.panels.outline;
        (outline.shown == Some(self.editor.active()?.id)).then_some(&outline.items)
    }

    /// source 在派发时即更新。在途任务结束前不能把旧列表当成新版本的标题。
    pub(in crate::app) fn current_headings(&self) -> Option<&[Symbol]> {
        let doc = self.editor.active()?;
        let outline = &self.panels.outline;
        if outline.source != Some((doc.id, doc.revision)) || outline.pending.is_some() {
            return None;
        }
        self.displayed_headings()
    }

    /// 当前文档是否需要提取标题，与上一次提取到的标题数量无关。
    pub(crate) fn markdown_outline_eligible(&self) -> bool {
        self.config.outline != Some(false)
            && !self.settings.standalone
            && self.active_is_markdown()
            && self.editor.active().is_some_and(|d| {
                d.reading.is_none() && d.diff.is_none() && !d.is_large() && d.edits_text()
            })
    }

    pub(in crate::app) fn outline_view_available(&self) -> bool {
        self.markdown_outline_eligible() && self.panels.outline.has_sections()
    }

    /// 当前大纲内容所在的画布区域，以及是否为分栏/源码模式。
    fn outline_host_area(&self) -> Option<(Rect, bool)> {
        let doc = self.editor.active()?;
        match doc.preview_mode() {
            plinth_editor::PreviewMode::Source => Some((self.layout.editor, true)),
            plinth_editor::PreviewMode::Split if self.layout.split.w > 0.0 => {
                Some((self.layout.split, false))
            }
            _ => Some((self.layout.editor, false)),
        }
    }

    /// 浮层卡片当前动画进度（0.0 = 收起，1.0 = 完全展开）。
    pub(crate) fn outline_popover_progress(&self) -> f32 {
        let target = if self.panels.outline.popover_open {
            1.0
        } else {
            0.0
        };
        self.panels
            .outline
            .popover_motion
            .map_or(target, |(from, clock)| clock.between(from, target))
    }

    /// 大纲列表是否当前可见（固定停靠或浮层卡片正在显示）。
    pub(crate) fn outline_shown(&self) -> bool {
        self.preview.markdown.diagram.is_none()
            && self.layout.outline.w > 0.0
            && self.outline_list().h > 0.0
    }

    /// 供块拖拽手柄避让的左侧 x 边界（为 0.0 表示无需避让）。
    pub(crate) fn outline_left_exclusion_x(&self) -> f32 {
        match self.panels.outline.display {
            OutlineDisplay::Docked => (self.layout.outline.right() + 4.0).max(0.0),
            OutlineDisplay::Ticks | OutlineDisplay::Popover
                if self.panels.outline.ticks_visible =>
            {
                if self.layout.outline_rail.w > 0.0 {
                    self.layout.outline_rail.right() + 2.0
                } else {
                    let area_x = self
                        .outline_host_area()
                        .map_or(self.layout.editor.x, |(a, _)| a.x);
                    area_x + 32.0
                }
            }
            OutlineDisplay::EdgeOnly | OutlineDisplay::Popover
                if self.layout.outline_rail.w > 0.0 =>
            {
                self.layout.outline_rail.right() + 2.0
            }
            OutlineDisplay::Ticks
            | OutlineDisplay::Popover
            | OutlineDisplay::EdgeOnly
            | OutlineDisplay::Hidden => 0.0,
        }
    }

    /// 供 Markdown 滚动像素搬运（scroll blit）排除的左侧固定大纲条宽度。
    pub(crate) fn markdown_outline_visual_left_width(&self, area: Rect) -> f32 {
        let rect = self.panels.outline.visual_rect;
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return 0.0;
        }
        (rect.right() + 2.0 - area.x).clamp(0.0, area.w)
    }

    /// 计算大纲浮层/停靠卡片与触发条的几何矩形，不改动编辑区正文宽度或坐标。
    pub(crate) fn place_outline(&mut self) {
        self.layout.outline = Rect::default();
        self.layout.outline_rail = Rect::default();
        self.panels.outline.can_dock = false;
        self.panels.outline.ticks_visible = false;
        self.panels.outline.display = OutlineDisplay::Hidden;
        self.panels.outline.visual_rect = Rect::default();

        if self.palette.outline_minimap == plinth_theme::OutlineMinimap::Hidden {
            return;
        }
        if !self.markdown_outline_eligible() {
            if !self.needs_status_headings()
                && (!self.panels.outline.items.is_empty() || self.panels.outline.source.is_some())
            {
                self.clear_outline_state();
            }
            return;
        }
        if !self.panels.outline.has_sections() {
            return;
        }
        let Some((area, is_source_mode)) = self.outline_host_area() else {
            return;
        };
        if area.w <= 0.0 || area.h <= 0.0 {
            return;
        }

        let left_margin = if is_source_mode {
            0.0
        } else {
            (self.markdown_column(area).left - area.x).max(0.0)
        };

        let dock_w = (left_margin - DOCK_X_INSET - DOCK_HANDLE_CLEARANCE).min(DOCK_MAX_W);
        let can_dock = !is_source_mode && dock_w >= DOCK_MIN_W && area.h >= 160.0;
        self.panels.outline.can_dock = can_dock;

        let top = (area.y + OUTLINE_TOP_OFFSET).min((area.bottom() - 90.0).max(area.y + 12.0));
        let max_h = (area.bottom() - top - OUTLINE_BOTTOM_MARGIN).max(80.0);
        let ideal_h = (self.panels.outline.items.len() as f32 * OUTLINE_ROW_H
            + OUTLINE_PAD_Y * 2.0)
            .min(max_h);

        let popover_active =
            self.panels.outline.popover_open || self.panels.outline.popover_motion.is_some();

        let display = if self.panels.outline.pinned && can_dock {
            OutlineDisplay::Docked
        } else if popover_active {
            OutlineDisplay::Popover
        } else if !is_source_mode && left_margin >= TICKS_MIN_MARGIN {
            OutlineDisplay::Ticks
        } else if !is_source_mode && area.w >= 260.0 {
            OutlineDisplay::EdgeOnly
        } else {
            OutlineDisplay::Hidden
        };
        self.panels.outline.display = display;

        let ticks_rect = || -> Rect {
            let avail_ticks_h = (max_h - 20.0).max(24.0);
            let count = self.panels.outline.items.len();
            let step = if count <= 1 {
                10.0
            } else {
                (avail_ticks_h / count as f32).clamp(6.0, 10.0)
            };
            let max_ticks = (avail_ticks_h / step).floor().max(1.0) as usize;
            let visible = count.min(max_ticks);
            let ticks_h = visible as f32 * step;
            let ticks_top = top + OUTLINE_PAD_Y;
            let rail_w = (left_margin - 26.0).clamp(28.0, 44.0);
            Rect::new(
                area.x,
                (ticks_top - 14.0).max(area.y + 8.0),
                rail_w,
                (ticks_h + 28.0).min((area.bottom() - ticks_top + 14.0).max(28.0)),
            )
        };

        let edge_rail = || -> Rect { Rect::new(area.x, top, 12.0, ideal_h.max(48.0).min(max_h)) };

        match display {
            OutlineDisplay::Docked => {
                let dock_rect = Rect::new(area.x + DOCK_X_INSET, top, dock_w.round(), ideal_h);
                self.layout.outline = dock_rect;
                self.panels.outline.visual_rect = dock_rect;
                self.panels.outline.popover_open = false;
                self.panels.outline.popover_forced = false;
                self.panels.outline.popover_motion = None;
                self.panels.outline.leave_at = None;
            }
            OutlineDisplay::Popover => {
                let card_w = POPOVER_CARD_W.min((area.w - 24.0).max(140.0));
                let card_rect = Rect::new(area.x + 12.0, top, card_w, ideal_h);
                if self.panels.outline.popover_open {
                    self.layout.outline = card_rect;
                }
                if !is_source_mode && left_margin >= TICKS_MIN_MARGIN {
                    self.layout.outline_rail = ticks_rect();
                    self.panels.outline.ticks_visible = true;
                } else if !is_source_mode && area.w >= 260.0 {
                    self.layout.outline_rail = edge_rail();
                }
                self.panels.outline.visual_rect = card_rect;
            }
            OutlineDisplay::Ticks => {
                let rail = ticks_rect();
                self.layout.outline_rail = rail;
                self.panels.outline.ticks_visible = true;
                self.panels.outline.visual_rect =
                    Rect::new(area.x + TICK_X_INSET - 2.0, rail.y, 20.0, rail.h);
            }
            OutlineDisplay::EdgeOnly => {
                self.layout.outline_rail = edge_rail();
            }
            OutlineDisplay::Hidden => {}
        }
    }

    /// 返回当前浮层卡片的视觉矩形（即使在关闭动画中也有值，供渲染使用）。
    pub(crate) fn outline_popover_rect(&self) -> Rect {
        if self.layout.outline.w > 0.0 {
            return self.layout.outline;
        }
        let Some((area, _)) = self.outline_host_area() else {
            return Rect::default();
        };
        let top = (area.y + OUTLINE_TOP_OFFSET).min((area.bottom() - 90.0).max(area.y + 12.0));
        let max_h = (area.bottom() - top - OUTLINE_BOTTOM_MARGIN).max(80.0);
        let ideal_h = (self.panels.outline.items.len() as f32 * OUTLINE_ROW_H
            + OUTLINE_PAD_Y * 2.0)
            .min(max_h);
        let card_w = POPOVER_CARD_W.min((area.w - 24.0).max(140.0));
        Rect::new(area.x + 12.0, top, card_w, ideal_h)
    }

    /// 浮出动画中卡片可以横向平移；滚动范围始终只包含标题列表。
    pub(crate) fn outline_viewport(&self, rect: Rect) -> crate::ui::ScrollViewport {
        let list = if rect.w <= 0.0 || rect.h <= OUTLINE_PAD_Y * 2.0 {
            Rect::default()
        } else {
            rect.inset(0.0, OUTLINE_PAD_Y)
        };
        let content = self.panels.outline.items.len() as f32 * OUTLINE_ROW_H;
        self.scroll_viewport(
            ScrollTarget::Outline,
            list,
            content,
            self.panels.outline.scroll,
        )
    }

    pub(crate) fn outline_list(&self) -> Rect {
        self.outline_viewport(self.layout.outline).clip()
    }

    pub(crate) fn outline_max_scroll(&self) -> f32 {
        let metrics = self.outline_viewport(self.layout.outline).metrics();
        if metrics.can_scroll() {
            metrics.max_offset()
        } else {
            0.0
        }
    }

    /// 在鼠标移动时更新大纲悬停触发与停靠区取消固定按钮显隐。
    pub(in crate::app) fn update_outline_hover(&mut self, x: f32, y: f32) {
        let blocked = self.settings.open
            || self.overlays.form_dialog.is_some()
            || self.overlays.picker.open
            || self.overlays.context_menu.is_some()
            || self.popup().is_some()
            || self.preview.markdown.diagram.is_some()
            || (self.panels.sidebar.peek
                && !self.sidebar_open()
                && self.layout.sidebar.contains(x, y));

        if blocked || !self.outline_view_available() {
            if self.panels.outline.dock_hovered {
                self.panels.outline.dock_hovered = false;
                self.request_redraw();
            }
            if self.panels.outline.popover_open && !self.panels.outline.popover_forced {
                self.schedule_outline_leave();
            }
            return;
        }

        if self.panels.outline.display == OutlineDisplay::Docked {
            let hovered = self.layout.outline.contains(x, y);
            if hovered != self.panels.outline.dock_hovered {
                self.panels.outline.dock_hovered = hovered;
                self.request_redraw();
            }
            return;
        }

        if self.panels.outline.dock_hovered {
            self.panels.outline.dock_hovered = false;
        }

        let in_trigger = self.layout.outline_rail.contains(x, y);
        let in_card = self.panels.outline.popover_open && self.layout.outline.contains(x, y);
        if in_trigger || in_card {
            self.panels.outline.leave_at = None;
            if !self.panels.outline.popover_open && self.outline_hover_ready() {
                let from = self.outline_popover_progress();
                self.panels.outline.popover_open = true;
                self.panels.outline.popover_motion =
                    self.clock(OUTLINE_POPOVER_ANIM).map(|c| (from, c));
                self.relayout();
                self.request_redraw();
            }
        } else if self.panels.outline.popover_open && !self.panels.outline.popover_forced {
            self.schedule_outline_leave();
        }
    }

    fn schedule_outline_leave(&mut self) {
        if self.panels.outline.leave_at.is_none() {
            self.panels.outline.leave_at = Some(Instant::now() + OUTLINE_HOVER_LEAVE_DELAY);
        }
    }

    /// 鼠标离开窗口时清理悬停状态。
    pub(in crate::app) fn clear_outline_hover(&mut self) {
        if self.panels.outline.dock_hovered {
            self.panels.outline.dock_hovered = false;
            self.request_redraw();
        }
        if self.panels.outline.popover_open && !self.panels.outline.popover_forced {
            self.schedule_outline_leave();
        }
    }

    /// 定时检查浮层离开延迟是否到期，到期后平滑收起浮层卡片。
    pub(in crate::app) fn outline_hover_tick(&mut self, now: Instant) -> Option<Instant> {
        let due = self.panels.outline.leave_at?;
        if now < due {
            return Some(due);
        }
        self.panels.outline.leave_at = None;
        if self.panels.outline.popover_open && !self.panels.outline.popover_forced {
            let from = self.outline_popover_progress();
            self.panels.outline.popover_open = false;
            self.panels.outline.popover_motion =
                self.clock(OUTLINE_POPOVER_ANIM).map(|c| (from, c));
            self.relayout();
            self.request_redraw();
        }
        None
    }

    /// 立即收起浮层卡片（点击画布外部或按 `Esc` 时调用）。
    pub(in crate::app) fn dismiss_outline_popover(&mut self) {
        self.panels.outline.leave_at = None;
        self.panels.outline.popover_forced = false;
        if self.panels.outline.popover_open {
            let from = self.outline_popover_progress();
            self.panels.outline.popover_open = false;
            self.panels.outline.popover_motion =
                self.clock(OUTLINE_POPOVER_ANIM).map(|c| (from, c));
            if self.focus == Focus::Outline {
                self.focus = Focus::Editor;
            }
            self.relayout();
            self.request_redraw();
        }
    }

    /// 设置中关闭大纲开关时清理大纲状态。
    pub(in crate::app) fn outline_disabled(&mut self) {
        self.clear_outline_state();
        self.place_outline();
    }

    /// 快捷键 `⌘7` / 菜单命令：切换固定停靠（宽屏）或浮层目录（窄窗/源码模式）。
    pub(in crate::app) fn show_outline(&mut self) {
        if self.config.outline == Some(false) {
            self.flash(t!("workspace-outline-off"));
            return;
        }
        if self.palette.outline_minimap == plinth_theme::OutlineMinimap::Hidden {
            return;
        }
        if !self.markdown_outline_eligible() {
            return;
        }
        self.sync_outline(Instant::now());
        self.place_outline();
        if !self.panels.outline.has_sections() {
            return;
        }

        if self.panels.outline.can_dock {
            let pinned = !self.panels.outline.pinned;
            self.panels.outline.pinned = pinned;
            self.remember_sidebar_outline(pinned);
            self.panels.outline.popover_forced = false;
            self.panels.outline.popover_open = false;
            self.panels.outline.popover_motion = None;
            self.panels.outline.leave_at = None;
            self.focus = if pinned {
                Focus::Outline
            } else {
                Focus::Editor
            };
        } else {
            let open = !self.panels.outline.popover_open;
            let from = self.outline_popover_progress();
            self.panels.outline.popover_open = open;
            self.panels.outline.popover_forced = open;
            self.panels.outline.leave_at = None;
            self.panels.outline.popover_motion =
                self.clock(OUTLINE_POPOVER_ANIM).map(|c| (from, c));
            self.focus = if open { Focus::Outline } else { Focus::Editor };
        }
        self.panels.outline.selected = None;
        self.relayout();
        self.request_redraw();
    }

    /// 从全局持久化状态恢复「大纲是否固定停靠」偏好。
    pub(crate) fn restore_sidebar_view(&mut self) {
        self.panels.outline.pinned = self.state.sidebar_outline;
        if self.markdown_outline_eligible() {
            self.sync_outline(Instant::now());
            self.place_outline();
        }
    }

    /// 文档或排版源发生变化后，标记下一帧重新同步大纲。
    pub(in crate::app) fn outline_source_changed(&mut self) {
        self.panels.outline.source = None;
        self.request_redraw();
    }

    /// 按当前 Markdown 文档同步提取标题；非 Markdown 文档立即清空大纲状态。
    pub(crate) fn sync_outline(&mut self, now: Instant) -> Option<Instant> {
        let show_outline = self.palette.outline_minimap != plinth_theme::OutlineMinimap::Hidden
            && self.markdown_outline_eligible();
        if !show_outline && !self.needs_status_headings() {
            if !self.panels.outline.items.is_empty() || self.panels.outline.source.is_some() {
                self.clear_outline_state();
                self.place_outline();
            }
            return None;
        }
        if self.editor.active().is_some_and(|doc| doc.is_pending()) {
            return None;
        }
        let current = self.editor.active().map(|doc| (doc.id, doc.revision));
        let o = &mut self.panels.outline;
        if current == o.source {
            o.due = None;
            return None;
        }
        let switched = current.map(|c| c.0) != o.source.map(|s| s.0);
        if !switched {
            if current != o.seen {
                o.seen = current;
                o.due = Some(now + OUTLINE_DELAY);
            }
            if let Some(due) = o.due.filter(|&due| now < due) {
                return Some(due);
            }
        }
        self.refresh_outline(false);
        None
    }

    fn clear_outline_state(&mut self) {
        let o = &mut self.panels.outline;
        o.items.clear();
        o.source = None;
        o.shown = None;
        o.pending = None;
        o.seen = None;
        o.due = None;
        o.min_heading = 1;
        self.reset_outline_interaction();
    }

    fn reset_outline_interaction(&mut self) {
        let o = &mut self.panels.outline;
        o.popover_open = false;
        o.popover_forced = false;
        o.popover_motion = None;
        o.leave_at = None;
        o.dock_hovered = false;
        o.scroll = 0.0;
        o.selected = None;
        o.revealed = None;
        o.display = OutlineDisplay::Hidden;
        o.visual_rect = Rect::default();
        self.hits.outline.clear();
        if self.focus == Focus::Outline {
            self.focus = Focus::Editor;
        }
    }

    /// 原生菜单一旦打开就不能再更换跳转目标。只有在用户主动点开且大纲落后时才立即补齐。
    pub(in crate::app) fn prepare_heading_menu(&mut self) {
        if self.needs_status_headings() && self.current_headings().is_none() {
            self.refresh_outline(true);
        }
    }

    fn refresh_outline(&mut self, immediate: bool) {
        let Some(doc) = self.editor.active() else {
            self.clear_outline_state();
            return;
        };
        let (id, revision) = (doc.id, doc.revision);
        let Some(rope) = doc.text().rope().cloned() else {
            self.clear_outline_state();
            return;
        };
        let language = if doc.highlighter.language().id == "markdown" {
            doc.highlighter.language()
        } else {
            plinth_syntax::find("markdown").unwrap_or(doc.highlighter.language())
        };
        let o = &mut self.panels.outline;
        o.source = Some((id, revision));
        o.seen = o.source;
        o.due = None;
        o.pending = None;

        const INLINE_OUTLINE_BYTES: usize = 64 * 1024;
        if immediate || self.link.proxy.is_none() || rope.len_bytes() <= INLINE_OUTLINE_BYTES {
            let mut items = symbols::symbols(&rope, language);
            items.retain(|s| s.kind == SymbolKind::Heading);
            self.apply_outline(Some(id), items);
            return;
        }
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let (sender, receiver) = mpsc::channel();
        plinth_editor::background::spawn(move || {
            let mut items = symbols::symbols(&rope, language);
            items.retain(|s| s.kind == SymbolKind::Heading);
            let _ = sender.send((id, revision, items));
            let _ = proxy.send_event(BackgroundJob::Outline.into());
        });
        self.panels.outline.pending = Some(receiver);
    }

    /// 接收后台提取的 Markdown 标题结果。
    pub(in crate::app) fn poll_outline(&mut self) {
        let Some(receiver) = self.panels.outline.pending.take() else {
            return;
        };
        match receiver.try_recv() {
            Ok((id, revision, items)) if self.panels.outline.source == Some((id, revision)) => {
                self.apply_outline(Some(id), items);
            }
            Ok(_) | Err(TryRecvError::Disconnected) => self.panels.outline.source = None,
            Err(TryRecvError::Empty) => self.panels.outline.pending = Some(receiver),
        }
    }

    fn apply_outline(&mut self, id: Option<DocumentId>, items: Vec<Symbol>) {
        let min_heading = items.iter().map(|s| s.heading.max(1)).min().unwrap_or(1);
        let o = &mut self.panels.outline;
        let switched = o.shown != id;
        o.items = items;
        o.min_heading = min_heading;
        o.shown = id;
        if !o.has_sections() {
            self.reset_outline_interaction();
        } else if switched {
            o.scroll = 0.0;
            o.selected = None;
            o.revealed = None;
        } else {
            o.selected = o.selected.filter(|&i| i < o.items.len());
        }
        self.place_outline();
        self.request_redraw();
    }

    /// 保留原有会话保存接口；旧符号折叠树已移除，此处返回工作区原有记录以保持文件格式兼容。
    pub(in crate::app) fn outline_session(&self, root: &Path) -> Vec<(PathBuf, Vec<String>)> {
        self.state
            .session_for(root)
            .map(|s| s.outline.clone())
            .unwrap_or_default()
    }

    /// 返回当前阅读位置或光标所在标题的下标。
    pub(crate) fn outline_current(&self) -> Option<usize> {
        let doc = self.editor.active()?;
        let items = &self.panels.outline.items;
        if items.is_empty() {
            return None;
        }
        if doc.preview_mode() != plinth_editor::PreviewMode::Source
            && let Some(laid) = self.preview.markdown.session.layout.as_ref()
            && let Some(rope) = doc.text().rope()
        {
            let md = &self.preview.markdown;
            let (scroll, max, area_h) = (md.scroll(), md.max_scroll(), md.area.h);
            let probe = if max > 0.0 && scroll >= max - 1.0 {
                scroll + area_h * 0.5
            } else {
                scroll + 24.0
            };
            let line_count = doc.text().line_count();
            return Some(heading_at_probe(items, |item| {
                let line = item.line.min(line_count.saturating_sub(1));
                let byte = rope.line_to_byte(line);
                let raw = laid
                    .source_top(byte)
                    .unwrap_or_else(|| laid.y_of_line(line as f32, line_count));
                laid.content_y(raw).max(0.0) <= probe
            }));
        }

        let line = doc.text().pos_to_line_col(doc.selection.head).0;
        Some(heading_at_probe(items, |item| item.line <= line))
    }

    /// 当前高亮行：键盘选中优先，否则为当前阅读/光标标题。
    pub(crate) fn outline_highlight(&self) -> Option<usize> {
        let selected = self
            .panels
            .outline
            .selected
            .filter(|&i| i < self.panels.outline.items.len());
        selected.or_else(|| self.outline_current())
    }

    /// 自动将当前活跃标题滚动到列表可见范围内。
    pub(crate) fn reveal_outline_current(&mut self, active: Option<usize>) {
        let Some(current) = active else {
            return;
        };
        if self.panels.outline.revealed == Some(current) || self.panels.outline.selected.is_some() {
            return;
        }
        self.panels.outline.revealed = Some(current);
        self.scroll_outline_to(current);
    }

    fn scroll_outline_to(&mut self, row: usize) {
        let list = self.outline_list();
        if list.h <= 0.0 {
            return;
        }
        let max = self.outline_max_scroll();
        let top = row as f32 * OUTLINE_ROW_H;
        let before = self.panels.outline.scroll;
        let o = &mut self.panels.outline;
        if top < o.scroll {
            o.scroll = top;
        } else if top + OUTLINE_ROW_H > o.scroll + list.h {
            o.scroll = top + OUTLINE_ROW_H - list.h;
        }
        o.scroll = o.scroll.clamp(0.0, max);
        self.glide_pane(ScrollTarget::Outline, before);
    }

    /// 点击大纲中的某一行跳转到对应标题。
    pub(in crate::app) fn jump_to_outline(&mut self, i: usize) {
        let Some(symbol) = self.panels.outline.items.get(i) else {
            return;
        };
        let (line, col, len) = (symbol.line, symbol.col, symbol.name.chars().count());
        self.panels.outline.selected = None;
        self.panels.outline.revealed = Some(i);
        if self.markdown_shown_area().is_some()
            && self
                .editor
                .active()
                .is_some_and(|d| d.preview_mode() != plinth_editor::PreviewMode::Source)
        {
            self.focus = Focus::Editor;
            self.when_loaded(move |app| app.jump_to_markdown_heading(line, col, len));
        } else {
            self.jump_to(line, col, len);
        }
        if self.panels.outline.popover_forced {
            self.dismiss_outline_popover();
        }
    }

    /// 响应大纲区域的点击目标。
    pub(in crate::app) fn press_outline(&mut self, target: OutlineTarget) {
        match target {
            OutlineTarget::Row(i) => self.jump_to_outline(i),
            OutlineTarget::Pin => {
                let pinned = !self.panels.outline.pinned;
                self.panels.outline.pinned = pinned;
                self.remember_sidebar_outline(pinned);
                self.panels.outline.popover_forced = false;
                self.panels.outline.leave_at = None;
                self.panels.outline.popover_motion = None;
                if pinned && self.panels.outline.can_dock {
                    self.panels.outline.popover_open = false;
                    self.panels.outline.dock_hovered = true;
                } else if !pinned {
                    self.panels.outline.popover_open = true;
                    self.panels.outline.dock_hovered = false;
                }
                self.relayout();
                self.request_redraw();
            }
        }
    }

    /// 键盘焦点在大纲上时处理方向键、回车与 `Esc`。
    pub(in crate::app) fn outline_key(&mut self, key: &Key) {
        let len = self.panels.outline.items.len();
        if len == 0 {
            if matches!(key, Key::Named(NamedKey::Escape)) {
                self.dismiss_outline_popover();
                self.focus = Focus::Editor;
            }
            return;
        }
        let at = self.outline_highlight().unwrap_or(0).min(len - 1);
        let target = match key {
            Key::Named(NamedKey::ArrowUp) => Some(at.saturating_sub(1)),
            Key::Named(NamedKey::ArrowDown) => Some((at + 1).min(len - 1)),
            Key::Named(NamedKey::Home) => Some(0),
            Key::Named(NamedKey::End) => Some(len - 1),
            Key::Named(NamedKey::Enter) => {
                self.jump_to_outline(at);
                return;
            }
            Key::Named(NamedKey::Escape) => {
                self.dismiss_outline_popover();
                self.focus = Focus::Editor;
                self.request_redraw();
                return;
            }
            _ => None,
        };
        if let Some(target) = target {
            self.panels.outline.selected = Some(target);
            self.scroll_outline_to(target);
            self.request_redraw();
        }
    }
}

// 标题按原文行号排列。首个标题之前仍高亮第一项，相同位置取最后一项。
fn heading_at_probe<T>(items: &[T], reached: impl FnMut(&T) -> bool) -> usize {
    items.partition_point(reached).saturating_sub(1)
}

#[test]
fn scroll_pacing_outline_work_is_bounded_even_at_document_end() {
    let count: usize = 100_000;
    let items: Vec<_> = (0..count).collect();
    for reached in [0, 1, 2, 50_000, count - 1, count] {
        let mut probes = 0;
        let current = heading_at_probe(&items, |&idx| {
            probes += 1;
            idx < reached
        });
        assert_eq!(current, reached.saturating_sub(1));
        assert!(probes <= 18, "visited {probes} of {count} headings");
    }
}
