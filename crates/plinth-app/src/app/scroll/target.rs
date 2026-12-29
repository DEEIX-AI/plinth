//! 滚动的目标：按位置确定滚轮、触控板和触摸惯性滚动的区域，并按区域滚动、限制范围。
//!
//! 判断（[`App::scroll_target_at`]）与滚动（[`App::scroll_target_by`]）分开：滚轮过渡和惯性在
//! 开始时记下目标，此后各帧按记下的目标滚动，不随鼠标的移动改变。

use super::*;

use crate::app::workspace::picker::picker_parts;

/// 滚轮、触控板和触摸惯性滚动的区域。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollTarget {
    /// 窗口内的提示框打开时不滚动任何内容。
    Blocked,
    /// 窗口内的菜单：滚动鼠标所在的一级。
    Popup,
    /// 设置浮层。用起点区分分类栏与正文。
    Settings,
    /// 终端查找条；`true` 表示位于输入框上，文字过长时横向滚动输入框。
    TerminalFind(bool),
    /// `⌘P` 面板的列表。
    Picker,
    /// 编辑区的标签栏。
    Tabs,
    /// 文件视图底部的大纲列表。
    Outline,
    PluginPanel,
    /// 全局搜索的结果列表。
    Results,
    /// 文件树。
    Tree,
    /// 终端面板的标签条。
    TerminalStrip,
    /// 终端的回滚缓冲，或终端中接收滚轮的程序。
    Terminal,
    /// Markdown 预览。
    Markdown,
    /// PDF 预览的缩略图栏。
    PdfStrip,
    /// PDF 预览的正文。
    Pdf,
    /// 图片预览。
    Picture,
    /// 表格预览。
    Table,
    /// JSON 结构图（记下当前文档，防止惯性滚动影响其他标签）。
    Json(DocumentId),
    /// Obsidian Bases 数据库预览（记下当前文档，防止惯性滚动影响其他标签）。
    Base(DocumentId),
    /// 编辑区中显示的文档。
    Editor(DocumentId),
    /// 不在任何可滚动的区域上。
    Nothing,
}

impl App {
    /// 返回窗口坐标 (`x`, `y`)（逻辑像素）处的滚动目标。
    ///
    /// 只做判断，不改变任何状态。浮层与对话框优先于下方的区域；三栏合并的两侧按中间的文档
    /// 处理。
    pub(crate) fn scroll_target_at(&self, x: f32, y: f32) -> ScrollTarget {
        let target = self.wheel_target_at(x, y);
        // 惯性滚动会保存目标，不能把标题栏上的手势合并到正文。
        if target == ScrollTarget::Settings {
            let layout = self.settings_layout();
            if !layout.body.contains(x, y) && !layout.nav_list_clip.contains(x, y) {
                return ScrollTarget::Blocked;
            }
        }
        target
    }

    /// 即时滚动把设置内的命中判断留到应用位移时，与滚动范围共用一次布局。
    pub(super) fn wheel_target_at(&self, x: f32, y: f32) -> ScrollTarget {
        let l = self.layout;
        if self.overlays.alert.is_some() {
            return ScrollTarget::Blocked;
        }
        if self.popup().is_some() {
            return ScrollTarget::Popup;
        }
        if self.overlays.form_dialog.is_some() {
            return ScrollTarget::Blocked;
        }
        if self.settings.open {
            return ScrollTarget::Settings;
        }
        if !self.overlays.picker.open
            && !(self.right_sidebar_present() && l.right_sidebar.contains(x, y))
            && self
                .terminal_find_bar()
                .is_some_and(|bar| bar.contains(x, y))
        {
            return ScrollTarget::TerminalFind(self.field_at(x, y) == Some(Focus::TerminalFind));
        }
        if self.overlays.picker.open {
            if self.overlays.picker.add_filter_menu.is_some() {
                return ScrollTarget::Blocked;
            }
            if self.overlays.picker.folder_dropdown_open {
                let pop = self.search_dialog_folder_popover_rect(l.picker, l.picker.x + 120.0);
                return if pop.contains(x, y) {
                    ScrollTarget::Picker
                } else {
                    ScrollTarget::Blocked
                };
            }
            if self.product_search_dialog() {
                let parts = picker_parts(self, l.picker);
                return if parts.list.contains(x, y)
                    || parts.preview.is_some_and(|r| r.contains(x, y))
                {
                    ScrollTarget::Picker
                } else {
                    ScrollTarget::Blocked
                };
            }
            return if l.picker.contains(x, y) {
                ScrollTarget::Picker
            } else {
                ScrollTarget::Blocked
            };
        }
        if self.over_corner_card(x, y)
            || self.hits.selection_bar.at(x, y).is_some()
            || self
                .preview
                .markdown
                .link_hover
                .as_ref()
                .is_some_and(|h| h.card.contains(x, y))
            || self
                .preview
                .markdown
                .link_popover
                .as_ref()
                .is_some_and(|p| p.card.contains(x, y))
            || self
                .preview
                .markdown
                .math_popover
                .as_ref()
                .is_some_and(|p| p.card.contains(x, y))
        {
            return ScrollTarget::Blocked;
        }
        let terminal_header = l.terminal.y + crate::app::terminal::header_height(l.terminal);
        if self.right_sidebar_present() && l.right_sidebar.contains(x, y) {
            if self.plugin_panel_interactive() {
                ScrollTarget::PluginPanel
            } else {
                ScrollTarget::Blocked
            }
        } else if l.tabs.contains(x, y) {
            ScrollTarget::Tabs
        } else if self.outline_shown()
            && self.layout.outline.contains(x, y)
            && !(self.panels.sidebar.peek
                && !self.panels.sidebar.visible
                && l.sidebar.contains(x, y))
        {
            ScrollTarget::Outline
        } else if self.panel_shown() && l.sidebar.contains(x, y) {
            ScrollTarget::Results
        } else if l.sidebar.contains(x, y) || self.in_tree_overflow(x, y) {
            ScrollTarget::Tree
        } else if self
            .terminal_tab_list()
            .is_some_and(|list| list.contains(x, y))
            || (l.terminal.contains(x, y) && y < terminal_header)
        {
            ScrollTarget::TerminalStrip
        } else if l.terminal.contains(x, y) {
            ScrollTarget::Terminal
        } else if self.preview.markdown.area.contains(x, y) {
            ScrollTarget::Markdown
        } else if self.preview.pdf.strip.contains(x, y) {
            ScrollTarget::PdfStrip
        } else if self.preview.pdf.area.contains(x, y) {
            ScrollTarget::Pdf
        } else if self.picture_at(x, y) {
            ScrollTarget::Picture
        } else if self.table_at(x, y) {
            ScrollTarget::Table
        } else if self.json_at(x, y).is_some()
            && let Some(doc) = self.editor.active()
        {
            ScrollTarget::Json(doc.id)
        } else if self.base_at(x, y).is_some()
            && let Some(target) = self.base_scroll_target()
        {
            let in_popover = self
                .preview
                .base
                .cell_edit
                .as_ref()
                .is_some_and(|e| !e.choice_hits.is_empty() && e.popover_rect.contains(x, y))
                || (!matches!(
                    self.preview.base.popover,
                    crate::app::preview::base::BasePopover::None
                ) && self.preview.base.layout.popover_rect.contains(x, y));
            if in_popover {
                ScrollTarget::Blocked
            } else {
                target
            }
        } else if l.editor.contains(x, y)
            && let Some(doc) = self.editor.active()
        {
            ScrollTarget::Editor(doc.id)
        } else {
            ScrollTarget::Nothing
        }
    }

    /// 按目标 `target` 滚动 `dx`、`dy`（逻辑像素，向右、向下滚动为负）。
    ///
    /// `origin` 是确定目标时的位置，用于需要位置的区域（菜单的层级、表格、Markdown 中的宽表格）；
    /// `shift` 表示竖直滚动按横向处理（按住 `Shift` 转动鼠标滚轮）。滚动后按鼠标的当前位置重新
    /// 判断悬停目标。
    pub(crate) fn scroll_target_by(
        &mut self,
        target: ScrollTarget,
        origin: (f32, f32),
        shift: bool,
        (dx, dy): (f32, f32),
    ) {
        let (x, y) = origin;
        // 补全列表浮在编辑区之上，滚轮落在列表上时滚动列表。
        if !matches!(target, ScrollTarget::PluginPanel | ScrollTarget::Blocked)
            && self.scroll_suggest(origin, dy)
        {
            return;
        }
        // 可以横向滚动的区域按住 `Shift` 时改为横向滚动；列表仍按竖直方向滚动。
        let (sx, sy) = if shift { (dy, 0.0) } else { (dx, dy) };
        // 竖直滚动同样用于横向排列的标签栏、标签条和输入框。
        let along = if dx.abs() > dy.abs() { dx } else { dy };
        match target {
            ScrollTarget::Blocked | ScrollTarget::Nothing => {
                return;
            }
            ScrollTarget::Popup => {
                // 菜单按鼠标位置选择滚动的层级。
                let mouse = std::mem::replace(&mut self.pointer.mouse, origin);
                self.popup_wheel(dy);
                self.pointer.mouse = mouse;
            }
            ScrollTarget::Settings => {
                let layout = self.settings_layout();
                if layout.nav_list_clip.contains(x, y) {
                    let offset =
                        (self.settings.nav_scroll - dy).clamp(0.0, layout.nav_max_scroll());
                    if offset != self.settings.nav_scroll {
                        self.settings.nav_scroll = offset;
                        self.request_redraw();
                    }
                    return;
                }
                if !layout.body.contains(x, y) {
                    return;
                }
                if let Some(fonts) = &layout.font_subpage_layout
                    && fonts.panel.is_none()
                    && fonts.chain_max_scroll > 0.
                    && fonts.chain_card.contains(x, y)
                    && let Some(sub) = self.settings.font_subpage_mut()
                {
                    sub.chain_scroll = (fonts.chain_offset - dy).clamp(0., fonts.chain_max_scroll);
                    self.request_redraw();
                    return;
                }
                let in_source_editor = layout
                    .theme_studio_layout
                    .as_ref()
                    .and_then(|s| s.source_editor_rect())
                    .is_some_and(|r| r.contains(x, y));
                if in_source_editor && let Some(studio) = self.settings.theme_studio_mut() {
                    let view = &mut studio.source_editor.view;
                    let max = view.max_multiline_scroll();
                    view.scroll = (view.scroll - dy).clamp(0.0, max);
                } else {
                    self.settings_scroll_by_at(&layout, (x, y), dy);
                }
            }
            ScrollTarget::TerminalFind(on_field) => {
                if let Some(find) = self.terminal.find.as_mut().filter(|_| on_field) {
                    find.field.wheel_scroll(-along);
                }
            }
            ScrollTarget::Picker if self.overlays.picker.folder_dropdown_open => {
                self.scroll_folder_dropdown(dy);
            }
            ScrollTarget::Picker if self.overlays.picker.places.is_some() => self.step_places(dy),
            ScrollTarget::Picker
                if self.product_search_shows_preview()
                    && self.state.quick_search_preview
                    && !self.overlays.picker.has_open_popover() =>
            {
                let parts = crate::app::workspace::picker::picker_parts(self, self.picker_rect());
                if let Some(preview) = parts.preview.filter(|r| r.contains(x, y)) {
                    let max = self
                        .overlays
                        .picker
                        .preview_cache
                        .as_ref()
                        .map_or(0.0, |c| {
                            (c.total_height() - (preview.h - 90.0).max(40.0)).max(0.0)
                        });
                    self.overlays.picker.preview_scroll =
                        (self.overlays.picker.preview_scroll - dy).clamp(0.0, max);
                    self.request_redraw();
                    return;
                }
                self.scroll_pane_by(target, dy);
            }
            ScrollTarget::Picker if self.overlays.picker.input.is_multiline() => {
                let view = &mut self.overlays.picker.input.view;
                let max = view.max_multiline_scroll();
                view.scroll = (view.scroll - dy).clamp(0.0, max);
            }
            ScrollTarget::Tabs => self.scroll_pane_by(target, along),
            ScrollTarget::Tree => self.scroll_pane_by(target, sy),
            ScrollTarget::TerminalStrip => {
                let delta = if self.terminal_tab_list().is_some() {
                    dy
                } else {
                    along
                };
                self.terminal.strip.wheel(delta);
            }
            ScrollTarget::Terminal => self.terminal_wheel(dy),
            ScrollTarget::Markdown => {
                // 横向滚动落在比正文宽的表格上时滚动该表格，其余按竖直方向滚动预览。
                let table = sx != 0.0 && self.scroll_markdown_table(x, y, sx);
                if !table {
                    self.scroll_pane_by(target, dy);
                }
            }
            ScrollTarget::PdfStrip => self.scroll_pdf_strip(dy),
            ScrollTarget::Pdf => self.scroll_pdf_by(sx, sy),
            ScrollTarget::Picture => self.scroll_picture_by(sx, sy),
            ScrollTarget::Table => self.scroll_table(sx, sy, origin),
            ScrollTarget::Json(id) => self.pan_json(id, sx, sy),
            ScrollTarget::Base(id) => {
                if self.preview.base.doc == Some(id) {
                    self.scroll_base(sx, sy);
                }
            }
            ScrollTarget::Editor(id) => self.scroll_editor_by_pixels(id, sx, sy),
            ScrollTarget::PluginPanel => {
                // 惯性滚动可能晚于面板切换或浮层关闭。
                if !self.plugin_panel_interactive() {
                    return;
                }
                let panel = &mut self.panels.right_sidebar.plugin;
                let next = (panel.scroll - dy).clamp(0., self.hits.panel.max_scroll);
                if (panel.scroll - next).abs() > f32::EPSILON {
                    panel.scroll = next;
                    panel.reveal = false;
                    self.hits.panel.keyboard = None;
                }
            }
            ScrollTarget::Picker | ScrollTarget::Outline | ScrollTarget::Results => {
                self.scroll_pane_by(target, dy)
            }
        }
        self.sync_scrolled_row(target);
        self.request_redraw();
    }

    /// 位置浮窗按整行滚动 `dy`（逻辑像素），始终只显示完整的行。
    ///
    /// 滚动量累计满一行才滚动一行，触控板的小幅滑动不会使行只显示一部分。
    fn step_places(&mut self, dy: f32) {
        self.overlays.picker.places_wheel += dy;
        let steps = (self.overlays.picker.places_wheel / PICKER_ROW).trunc();
        self.overlays.picker.places_wheel -= steps * PICKER_ROW;
        let max = (self.pane_max(ScrollTarget::Picker) / PICKER_ROW).ceil() * PICKER_ROW;
        self.overlays.picker.scroll =
            (self.overlays.picker.scroll - steps * PICKER_ROW).clamp(0.0, max);
    }

    /// 把区域 `target` 的滚动位置减少 `delta`（逻辑像素），限制在有效范围内。
    fn scroll_pane_by(&mut self, target: ScrollTarget, delta: f32) {
        if let Some(scroll) = self.pane_scroll(target) {
            self.set_pane_scroll(target, scroll - delta);
        }
    }

    /// 返回区域 `target` 的竖直滚动位置（逻辑像素）；`target` 不是只保存一个竖直滚动位置的区域
    /// （列表、文件树、标签栏、预览），或该区域当前没有内容时返回 `None`。
    pub(crate) fn pane_scroll(&self, target: ScrollTarget) -> Option<f32> {
        match target {
            ScrollTarget::Picker => Some(self.overlays.picker.scroll),
            ScrollTarget::Tabs => Some(self.tabs.scroll),
            ScrollTarget::Outline => Some(self.panels.outline.scroll),
            ScrollTarget::Results => Some(self.panels.global.scroll),
            ScrollTarget::Tree => Some(if self.sidebar_flat_list() {
                self.panels.sidebar.flat_notes.scroll
            } else {
                self.panels.tree.scroll
            }),
            ScrollTarget::Markdown => self
                .preview
                .markdown
                .session
                .doc_id
                .map(|_| self.preview.markdown.scroll()),
            ScrollTarget::Pdf => Some(self.preview.pdf.scroll),
            ScrollTarget::Base(id) if self.preview.base.doc == Some(id) => self.base_pane_scroll(),
            _ => None,
        }
    }

    /// 返回区域 `target` 的最大竖直滚动位置（逻辑像素），不小于 0。
    pub(crate) fn pane_max(&self, target: ScrollTarget) -> f32 {
        let max = match target {
            ScrollTarget::Picker => {
                let rows = self.overlays.picker.hits.len();
                let parts = picker_parts(self, self.picker_rect());
                parts.extent(rows) - parts.list.h
            }
            ScrollTarget::Tabs => self.tabs.max_scroll(),
            ScrollTarget::Outline => self.outline_max_scroll(),
            ScrollTarget::Results => self.results_max_scroll(),
            ScrollTarget::Tree => self.sidebar_viewport().metrics().max_offset(),
            ScrollTarget::Markdown => self.preview.markdown.max_scroll(),
            ScrollTarget::Pdf => self.preview.pdf.max_scroll(),
            ScrollTarget::Base(id) if self.preview.base.doc == Some(id) => self.base_pane_max(),
            _ => 0.0,
        };
        max.max(0.0)
    }

    /// 把区域 `target` 的竖直滚动位置设为 `scroll`（逻辑像素），限制在 0 到 [`Self::pane_max`]
    /// 之间。
    ///
    /// Markdown 预览分栏显示时，左侧文字随之滚动到对应的位置（见 `App::scroll_markdown_to`）。
    pub(crate) fn set_pane_scroll(&mut self, target: ScrollTarget, scroll: f32) {
        let scroll = scroll.clamp(0.0, self.pane_max(target));
        match target {
            ScrollTarget::Markdown => self.scroll_markdown_to(scroll),
            _ => self.set_pane_raw(target, scroll),
        }
    }

    /// 把区域 `target` 的竖直滚动位置设为 `scroll`，不限制范围，也不同步其他区域。
    ///
    /// 供绘制前换入过渡中的位置、绘制后恢复目标位置使用（见 [`glide`](super::glide)）。
    pub(crate) fn set_pane_raw(&mut self, target: ScrollTarget, scroll: f32) {
        match target {
            ScrollTarget::Picker => self.overlays.picker.scroll = scroll,
            ScrollTarget::Tabs => self.tabs.scroll = scroll,
            ScrollTarget::Outline => self.panels.outline.scroll = scroll,
            ScrollTarget::Results => self.panels.global.scroll = scroll,
            ScrollTarget::Tree => {
                if self.sidebar_flat_list() {
                    self.panels.sidebar.flat_notes.scroll = scroll;
                } else {
                    self.panels.tree.scroll = scroll;
                }
            }
            ScrollTarget::Markdown => self.preview.markdown.set_scroll(scroll),
            ScrollTarget::Pdf => self.preview.pdf.scroll = scroll,
            ScrollTarget::Base(id) if self.preview.base.doc == Some(id) => {
                self.set_base_pane_scroll(scroll);
            }
            _ => {}
        }
    }
}
