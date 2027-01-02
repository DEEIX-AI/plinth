//! 悬停目标映射、每帧悬停刷新与系统鼠标指针样式更新。

use super::*;
use crate::app::ScrollTarget;
use crate::app::{
    ChromeHover, EditorHover, MarkdownHover, OverlayHover, PreviewHover, SidebarHover, StatusHover,
    TerminalHover,
};
use crate::app::{DividerDrag, EditorDrag, MarkdownDrag, PreviewDrag, SettingsDrag};

impl App {
    /// 返回窗口坐标 (`x`, `y`)（逻辑像素）处的悬停目标。
    pub(in crate::app) fn hover_at(&self, x: f32, y: f32) -> Hover {
        let l = &self.layout;
        // 窗口内的菜单位于最上层，打开期间下方的部件不产生悬停。
        if self.popup().is_some() {
            return Hover::None;
        }

        // 拖动滚动条时鼠标会经过文件树的行和编辑区，悬停保持在这根滚动条上，下方的内容不高亮。
        // 拖动文件树中的项或标签时没有悬停目标；文件树中高亮的是放置目标目录，而不是鼠标所在的行。
        match self.pointer.drag {
            Drag::Editor(EditorDrag::Scrollbar { bar, .. }) => {
                return Hover::Editor(EditorHover::Scrollbar(bar));
            }
            _ if self.tree_dragging().is_some() || self.tab_dragging() => {
                return Hover::None;
            }
            _ => {}
        }

        if self.link_tooltip_at(x, y).is_some() {
            return self.pointer.hover;
        }
        if let Some(view) = &self.preview.markdown.diagram
            && view.area.contains(x, y)
            && !matches!(self.target_at(x, y), Target::Splitter)
        {
            if !self.has_active_drag()
                && let Some(&(_, tool)) = view.buttons.iter().rev().find(|(r, _)| r.contains(x, y))
                && !matches!(tool, crate::app::preview::markdown::DiagramTool::Thumb(_))
            {
                return Hover::Markdown(MarkdownHover::DiagramTool(tool));
            }
            return Hover::None;
        }
        if let Some(hover) = &self.preview.markdown.link_hover
            && hover.card.contains(x, y)
            && let Some(&(_, action)) = hover.buttons.iter().find(|(r, _)| r.contains(x, y))
        {
            return Hover::Markdown(MarkdownHover::LinkHover(action));
        }
        match self.target_at(x, y) {
            Target::WindowControl(control) => Hover::Chrome(ChromeHover::WindowControl(control)),
            Target::ResizeEdge(direction) => Hover::Chrome(ChromeHover::ResizeEdge(direction)),
            Target::NoticeButton => Hover::Chrome(ChromeHover::NoticeButton),
            Target::Conflict(action) => Hover::Chrome(ChromeHover::ConflictButton(action)),
            Target::Deleted(action) => Hover::Chrome(ChromeHover::DeletedButton(action)),
            Target::Picker if let Some(&part) = self.hits.picker_parts.at(x, y) => {
                Hover::Overlay(OverlayHover::PickerPart(part))
            }
            Target::Picker => self.picker_row_hover(x, y),
            Target::TreeMore => Hover::Sidebar(SidebarHover::TreeMore),
            Target::Scrollbar(bar, _) => Hover::Editor(EditorHover::Scrollbar(bar)),
            Target::Minimap => Hover::Editor(EditorHover::Minimap),
            Target::Panel(hover) => hover,
            Target::Search => SearchParts::new(l.search)
                .button_at(x, y)
                .map_or(Hover::None, |b| Hover::Editor(EditorHover::Search(b))),
            Target::Splitter => Hover::Editor(EditorHover::Splitter),
            Target::RightSplitter => Hover::Editor(EditorHover::RightSplitter),
            Target::TreeTool(tool) => Hover::Sidebar(SidebarHover::TreeTool(tool)),
            Target::ProjectName => Hover::Sidebar(SidebarHover::ProjectName),
            Target::TitleMenu(index) => Hover::Chrome(ChromeHover::TitleMenu(index)),
            Target::AppMenuButton => Hover::Chrome(ChromeHover::AppMenuButton),
            Target::SidebarButton => Hover::Chrome(ChromeHover::SidebarButton),
            Target::PluginPanel(hit) => Hover::Sidebar(SidebarHover::PluginPanel(hit)),
            Target::RightSidebarButton => Hover::Chrome(ChromeHover::RightSidebarButton),
            Target::WorkspaceHistory(step) => Hover::Chrome(ChromeHover::WorkspaceHistory(step)),
            Target::Json(target) => Hover::Preview(PreviewHover::Json(target)),
            Target::Base(target) => Hover::Preview(PreviewHover::Base(target)),
            Target::NewTab => Hover::Chrome(ChromeHover::NewTab),
            Target::TabList => Hover::Chrome(ChromeHover::TabList),
            Target::Preview(mode) => Hover::Chrome(ChromeHover::Preview(mode)),
            Target::Browser => Hover::Chrome(ChromeHover::Browser),
            Target::TerminalButton => Hover::Chrome(ChromeHover::TerminalButton),
            Target::DocAction(button) => Hover::Chrome(ChromeHover::DocAction(button)),
            Target::MarkdownToc(target) => Hover::Markdown(MarkdownHover::Toc(target)),
            Target::MarkdownLink(link) => Hover::Markdown(MarkdownHover::Link(link)),
            Target::Suggest(row) => Hover::Markdown(MarkdownHover::Suggest(row)),
            Target::SelectionTool(tool) => Hover::Markdown(MarkdownHover::SelectionTool(tool)),
            Target::MarkdownText(Some(link)) => Hover::Markdown(MarkdownHover::LinkText(link)),
            Target::RemoteImage(index) => Hover::Markdown(MarkdownHover::RemoteImage(index)),
            Target::SourceButton(button) => Hover::Markdown(MarkdownHover::SourceButton(button)),
            Target::MarkdownImage(_) => Hover::Markdown(MarkdownHover::Image),
            Target::TableColResize(block, col) => {
                Hover::Markdown(MarkdownHover::TableColResize(block, col))
            }
            Target::HeadingFold(idx) => Hover::Markdown(MarkdownHover::HeadingFold(idx)),
            Target::BlockHandle(_) => Hover::Markdown(MarkdownHover::BlockHandle),
            Target::MarkdownText(None) | Target::PdfThumb(_) | Target::Picture => Hover::None,
            Target::PdfTool(tool) => Hover::Preview(PreviewHover::PdfTool(tool)),
            Target::Tab(index, on_close) => Hover::Chrome(ChromeHover::Tab(index, on_close)),
            Target::Crumb(index) => Hover::Status(StatusHover::Crumb(index)),
            Target::Status(item) => Hover::Status(StatusHover::Item(item)),
            Target::TreeDisclosure(row) => Hover::Sidebar(SidebarHover::TreeRow(row)),
            Target::TreeRowAction(row, action) => {
                Hover::Sidebar(SidebarHover::TreeRowAction(row, action))
            }
            Target::Tree(row) => row.map_or(Hover::None, |row| {
                if self.hits.cloud_badges.at(x, y).is_some() {
                    Hover::Sidebar(SidebarHover::CloudBadge(row))
                } else {
                    Hover::Sidebar(SidebarHover::TreeRow(row))
                }
            }),
            Target::Placeholder(action) => Hover::Overlay(OverlayHover::Placeholder(action)),
            Target::Diff(target) => Hover::Preview(PreviewHover::Diff(target)),
            Target::Start(action) => Hover::Overlay(OverlayHover::Start(action)),
            Target::Sticky(row) => Hover::Editor(EditorHover::Sticky(row.depth)),
            Target::Folded(line) => Hover::Editor(EditorHover::Folded(line)),
            Target::LongLine(line) => Hover::Editor(EditorHover::LongLine(line)),
            Target::SourceTableAction(action) => {
                Hover::Editor(EditorHover::SourceTableAction(action))
            }
            Target::SourceFenceAction(action) => {
                Hover::Editor(EditorHover::SourceFenceAction(action))
            }
            Target::SourceTask(pos) => Hover::Editor(EditorHover::SourceTask(pos)),
            Target::Gutter => Hover::Editor(EditorHover::Gutter),
            Target::TerminalDivider => Hover::Editor(EditorHover::TerminalDivider),
            Target::SplitDivider => Hover::Editor(EditorHover::SplitDivider),
            Target::PaneDivider(index) => Hover::Editor(EditorHover::PaneDivider(index)),
            Target::TerminalHeader(hit) => Hover::Terminal(TerminalHover::Header(hit)),
            Target::TerminalBlock(hit) => Hover::Terminal(TerminalHover::Block(hit)),
            // 遮挡下方但没有按钮的区域，以及没有悬停效果的部件：输入条、顶栏空白、编辑区文字。
            Target::Blocked
            | Target::Prompt
            | Target::TitleBar
            | Target::Editor
            | Target::Terminal
            | Target::None => Hover::None,
        }
    }

    fn picker_row_hover(&self, x: f32, y: f32) -> Hover {
        let picker = &self.overlays.picker;
        if picker.has_open_popover() {
            return Hover::None;
        }
        let parts = crate::app::workspace::picker::picker_parts(self, self.layout.picker);
        if !parts.list.contains(x, y) {
            return Hover::None;
        }
        let scroll = if self.product_search_dialog() {
            crate::layout::drawn_scroll(picker.scroll)
        } else {
            picker.scroll
        };
        parts
            .row_at(y, scroll)
            .filter(|&i| i < picker.hits.len())
            .map_or(Hover::None, |i| Hover::Overlay(OverlayHover::PickerRow(i)))
    }

    /// 滚动时先让已有的行高亮跟上内容。依赖绘制结果的按钮、徽标等交给帧末的
    /// [`Self::refresh_hover`] 统一命中，避免在旧布局上再查一次整个窗口。
    pub(in crate::app) fn sync_scrolled_row(&mut self, target: ScrollTarget) {
        use crate::app::workspace::notebook::SidebarTarget;
        if !self.can_refresh_hover() {
            return;
        }
        let (x, y) = self.pointer.mouse;
        let next = match (target, self.pointer.hover) {
            (
                ScrollTarget::Tree,
                Hover::Sidebar(SidebarHover::TreeRow(i))
                | Hover::Sidebar(SidebarHover::CloudBadge(i))
                | Hover::Sidebar(SidebarHover::TreeRowAction(i, _)),
            ) => {
                let row = self.tree_row_at(y);
                if row == Some(i) {
                    return;
                }
                row.map_or(Hover::None, |r| Hover::Sidebar(SidebarHover::TreeRow(r)))
            }
            (
                ScrollTarget::Tree,
                Hover::Sidebar(SidebarHover::NotebookNav(SidebarTarget::FlatRow(_))),
            ) => self.flat_row_at(y).map_or(Hover::None, |i| {
                Hover::Sidebar(SidebarHover::NotebookNav(SidebarTarget::FlatRow(i)))
            }),
            (
                ScrollTarget::Results,
                Hover::Sidebar(SidebarHover::Result(_))
                | Hover::Sidebar(SidebarHover::RowAction(..)),
            ) => self.panel_hover_at(x, y).unwrap_or(Hover::None),
            (ScrollTarget::Picker, Hover::Overlay(OverlayHover::PickerRow(_))) => {
                self.picker_row_hover(x, y)
            }
            _ => return,
        };
        self.set_hover(next);
    }

    fn can_refresh_hover(&self) -> bool {
        self.pointer.cursor_inside && !self.settings.open && self.overlays.form_dialog.is_none()
    }

    /// 按鼠标当前位置重新判断悬停目标和指针样式；每绘制完一帧调用一次。
    ///
    /// 悬停通常只在鼠标移动时判断。界面因按键而变化（`Esc` 关闭面板、提示条到时消失、输入使
    /// 文字滚动）而鼠标未动时，原悬停目标可能已不存在或已换成其他部件；不重新判断时，下次打开
    /// 面板会高亮上次的行。判断依据刚绘制完的一帧记录的各矩形；悬停变化时再绘制一帧后即稳定。
    pub(in crate::app) fn refresh_hover(&mut self) {
        if !self.can_refresh_hover() {
            return;
        }
        let (x, y) = self.pointer.mouse;
        let hover = self.hover_at(x, y);
        if hover != self.pointer.hover {
            self.set_hover(hover);
            self.update_cursor_icon();
        }
        self.track_tree_segment();
    }

    /// 窗口重新获得焦点时同步指针位置与形态，防止跨窗切回后正文区停留在默认箭头。
    pub(in crate::app) fn sync_cursor_on_focus(&mut self) {
        self.pointer.cursor_icon_dirty = true;
        #[cfg(target_os = "macos")]
        if let Some(window) = &self.window.handle {
            let zoom = self.zoom();
            if self.under_cursor()
                && let Some((raw_x, raw_y)) = crate::macos::mouse_location(window)
            {
                let (x, y) = (raw_x / zoom, raw_y / zoom);
                if x >= 0.0 && y >= 0.0 && x < self.layout.window.w && y < self.layout.window.h {
                    self.pointer.mouse = (x, y);
                    self.pointer.cursor_inside = true;
                } else {
                    self.cursor_left();
                    return;
                }
            } else {
                self.cursor_left();
                return;
            }
        }
        if self.pointer.cursor_inside {
            let (x, y) = self.pointer.mouse;
            if !self.settings.open && self.overlays.form_dialog.is_none() {
                let hover = self.hover_at(x, y);
                self.set_hover(hover);
            }
            self.update_cursor_icon();
        }
    }

    /// `(x, y)` 是否位于编辑区右上角的卡片（冲突卡片、提示条）上。
    ///
    /// 卡片浮于文字之上，点击、右键和指针样式都不应作用于下方的文字。
    /// 根据鼠标位置和拖动状态更新鼠标指针的样式；鼠标在其他窗格上时按那个窗格判断。
    pub(in crate::app) fn update_cursor_icon(&mut self) {
        self.in_hovered_pane(|app| app.place_cursor_icon(None));
    }

    /// 本次移动已经命中过设置控件或空白处，沿用结果并保留上层弹窗的优先级。
    pub(super) fn update_settings_cursor(&mut self, part: Option<SettingsPart>) {
        self.place_cursor_icon(Some(self.settings_cursor_icon(part)));
    }

    fn place_cursor_icon(&mut self, settings_cursor: Option<CursorIcon>) {
        let (x, y) = self.pointer.mouse;
        // 应用内确认框打开时位于最上层，统一显示默认箭头，避免底层文本或链接光标残留。
        if self.overlays.alert.is_some() {
            self.set_cursor_icon(CursorIcon::Default);
            return;
        }
        // 表单对话框打开时只判断对话框自身：
        // 输入框上显示文本光标（I 形），其余位置显示箭头。
        if self.overlays.form_dialog.is_some() {
            let icon = if matches!(
                self.dialog_part_at(x, y),
                Some(
                    crate::layout::DialogPart::Branch
                        | crate::layout::DialogPart::Second
                        | crate::layout::DialogPart::Third
                )
            ) {
                CursorIcon::Text
            } else {
                CursorIcon::Default
            };
            self.set_cursor_icon(icon);
            return;
        }
        // 窗口内的弹出菜单位于最上层：搜索栏显示文本光标，菜单项、按钮与其余位置显示默认箭头，
        // 避免底层设置控件或编辑器漏出指针样式。
        if let Some(popup) = self.popup() {
            let icon = match popup.hit(x, y) {
                Some((level, row)) => {
                    if popup.levels[level].hits.at(x, y).is_some() {
                        CursorIcon::Default
                    } else if let Some(row) = row {
                        match popup.levels[level].rows.get(row) {
                            Some(crate::app::PopupRow::Query(_)) => CursorIcon::Text,
                            _ => CursorIcon::Default,
                        }
                    } else {
                        CursorIcon::Default
                    }
                }
                None => CursorIcon::Default,
            };
            self.set_cursor_icon(icon);
            return;
        }
        // 位于全屏查看的图片上时，工具栏按钮处显示默认箭头，其余图片区域显示表示可拖动的抓手指针；
        // 正在拖动外部部件（如侧栏分隔条）跨越查看区域时保留原拖动光标。
        if let Some(view) = &self.preview.markdown.diagram
            && (view.grab.is_some() || (!self.has_active_drag() && view.area.contains(x, y)))
            && !self.settings.open
            && self.overlays.form_dialog.is_none()
        {
            let icon = if view.grab.is_some() {
                CursorIcon::Grabbing
            } else if view.hover.is_some() {
                CursorIcon::Default
            } else if let crate::app::preview::markdown::ViewerContent::Image(img) = &view.content
                && img.shown_rect.w > 0.0
                && !img.shown_rect.contains(x, y)
            {
                CursorIcon::Default
            } else {
                CursorIcon::Grab
            };
            self.set_cursor_icon(icon);
            return;
        }
        if let Some(icon) = self.seamless_popover_cursor_at(x, y) {
            self.set_cursor_icon(icon);
            return;
        }
        if self.settings.open {
            let icon = settings_cursor
                .unwrap_or_else(|| self.settings_cursor_icon(self.settings_part_at(x, y)));
            self.set_cursor_icon(icon);
            return;
        }

        if self
            .link_tooltip_at(x, y)
            .is_some_and(|card| card.contains(x, y))
        {
            self.set_cursor_icon(CursorIcon::Pointer);
            return;
        }
        let target = self.target_at(x, y);
        let in_capsule = self.hits.status.at(x, y).is_some();
        let in_text = !in_capsule
            && matches!(target, Target::Editor)
            && x < self.layout.editor.right() - SCROLLBAR_HIT
            && ((self.editor.active.is_some()
                && self.active_shows_text()
                && self.layout.text.contains(x, y))
                || self.over_diff_text(x, y));
        let over_non_field_overlay = (self.overlays.picker.open
            && self.layout.picker.contains(x, y))
            || matches!(
                target,
                Target::Blocked
                    | Target::MarkdownToc(_)
                    | Target::Suggest(_)
                    | Target::SelectionTool(_)
                    | Target::NoticeButton
                    | Target::Conflict(_)
                    | Target::Deleted(_)
            );
        let in_field = (!over_non_field_overlay && self.field_at(x, y).is_some())
            || matches!(self.pointer.drag, Drag::Markdown(MarkdownDrag::Text))
            || (!in_capsule
                && matches!(target, Target::MarkdownText(_))
                && self.preview.markdown.area.contains(x, y)
                && self.preview.markdown.in_content_at(x, y));
        let in_property_field = self.focus == Focus::Picker
            && self.overlays.picker.property.is_some()
            && self.overlays.picker.input.view.area.contains(x, y);

        let icon = if let Hover::Chrome(ChromeHover::ResizeEdge(direction)) = self.pointer.hover {
            resize_cursor(direction)
        } else if matches!(
            self.pointer.drag,
            Drag::Markdown(MarkdownDrag::TableColResize { .. })
                | Drag::Preview(PreviewDrag::BaseColumn { .. })
        ) || matches!(
            self.pointer.hover,
            Hover::Markdown(MarkdownHover::TableColResize(..))
                | Hover::Preview(PreviewHover::Base(
                    crate::app::preview::base::Target::ColumnResize(_)
                ))
        ) {
            CursorIcon::ColResize
        } else if let Some(drag) = self.tree_dragging() {
            if self.pointer.modifiers.alt_key() && drag.target.is_some() {
                CursorIcon::Copy
            } else if drag.target.is_none() && self.layout.tree.contains(x, y) {
                CursorIcon::NotAllowed
            } else {
                CursorIcon::Default
            }
        } else if self.file_hover().is_some() {
            CursorIcon::Default
        } else if let Some(axis) = self.pane_divider_axis() {
            match axis {
                plinth_editor::panes::Axis::Row => CursorIcon::ColResize,
                plinth_editor::panes::Axis::Column => CursorIcon::RowResize,
            }
        } else if matches!(
            self.pointer.drag,
            Drag::Divider(DividerDrag::Terminal { .. })
        ) || self.pointer.hover == Hover::Editor(EditorHover::TerminalDivider)
        {
            // 面板位于下方时上下拖动，位于右侧时左右拖动。
            if self.terminal_drawn_right() {
                CursorIcon::ColResize
            } else {
                CursorIcon::RowResize
            }
        } else if matches!(
            self.pointer.drag,
            Drag::Divider(DividerDrag::Splitter { .. })
                | Drag::Divider(DividerDrag::RightSplitter { .. })
                | Drag::Divider(DividerDrag::Split { .. })
        ) || matches!(
            self.pointer.hover,
            Hover::Editor(EditorHover::Splitter)
                | Hover::Editor(EditorHover::RightSplitter)
                | Hover::Editor(EditorHover::SplitDivider)
        ) {
            CursorIcon::ColResize
        } else if matches!(self.pointer.drag, Drag::Preview(PreviewDrag::Json { .. })) {
            CursorIcon::Grabbing
        } else if let Hover::Preview(PreviewHover::Json(hit)) = self.pointer.hover {
            use crate::app::preview::json::Target;
            match hit {
                Target::Canvas => CursorIcon::Grab,
                _ => CursorIcon::Default,
            }
        } else if let Hover::Preview(PreviewHover::Base(hit)) = self.pointer.hover {
            use crate::app::preview::base::Target;
            match hit {
                Target::Search | Target::CellEdit(..) | Target::FilterValue(_) => CursorIcon::Text,
                Target::ColumnResize(_) => CursorIcon::ColResize,
                Target::NoteLink(_) => CursorIcon::Pointer,
                _ => CursorIcon::Default,
            }
        } else if in_property_field {
            CursorIcon::Text
        } else if matches!(self.pointer.drag, Drag::Markdown(MarkdownDrag::BlockHandle)) {
            if self
                .preview
                .markdown
                .blocks
                .drag
                .as_ref()
                .is_some_and(|d| d.dragging)
            {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            }
        } else if matches!(
            self.pointer.drag,
            Drag::Markdown(MarkdownDrag::MarginMarquee)
        ) {
            CursorIcon::Default
        } else if self.pointer.hover == Hover::Markdown(MarkdownHover::BlockHandle) {
            CursorIcon::Grab
        } else if matches!(
            self.pointer.hover,
            Hover::Overlay(OverlayHover::PickerPart(
                crate::app::PickerPart::FolderDropdownNoop
                    | crate::app::PickerPart::DismissFolderDropdown
            ))
        ) {
            CursorIcon::Default
        } else if matches!(
            self.pointer.hover,
            Hover::Overlay(OverlayHover::PickerPart(
                crate::app::PickerPart::SearchInput | crate::app::PickerPart::FolderDropdownInput
            ))
        ) {
            CursorIcon::Text
        } else if matches!(
            self.pointer.hover,
            Hover::Markdown(MarkdownHover::Link(i)) if !self.markdown_link_is_control(i)
        ) || self.terminal.link.is_some()
        {
            // 手形指针仅保留给真正的导航链接。
            CursorIcon::Pointer
        } else if matches!(
            self.pointer.hover,
            Hover::Markdown(
                MarkdownHover::Link(_)
                    | MarkdownHover::Toc(_)
                    | MarkdownHover::HeadingFold(_)
                    | MarkdownHover::RemoteImage(_)
                    | MarkdownHover::SourceButton(_)
            ) | Hover::Editor(
                EditorHover::Sticky(_)
                    | EditorHover::Folded(_)
                    | EditorHover::LongLine(_)
                    | EditorHover::SourceTableAction(_)
                    | EditorHover::SourceFenceAction(_)
                    | EditorHover::SourceTask(_)
            ) | Hover::Preview(PreviewHover::Diff(
                crate::app::DiffTarget::Sticky(..)
                    | crate::app::DiffTarget::Resolve(..)
                    | crate::app::DiffTarget::Later(_)
            ))
        ) || (self.over_mermaid_preview(x, y)
            && !matches!(self.pointer.drag, Drag::Markdown(MarkdownDrag::Text)))
        {
            // 覆盖在正文/预览区域上的非链接控件保持默认箭头，避免落入下方的文本光标分支。
            CursorIcon::Default
        } else if self.pointer.hover == Hover::Markdown(MarkdownHover::Image)
            && !matches!(self.pointer.drag, Drag::Markdown(MarkdownDrag::Text))
        {
            CursorIcon::ZoomIn
        } else if matches!(
            self.pointer.drag,
            Drag::Preview(PreviewDrag::Picture { .. })
        ) {
            CursorIcon::Grabbing
        } else if self.picture_pannable() && matches!(target, Target::Picture) {
            // 图片超出预览区域时可以按住拖动。
            CursorIcon::Grab
        } else if in_text || in_field {
            CursorIcon::Text
        } else {
            CursorIcon::Default
        };

        self.set_cursor_icon(icon);
    }

    pub(in crate::app) fn settings_cursor_icon(&self, part: Option<SettingsPart>) -> CursorIcon {
        // 设置浮层打开时只判断浮层自身：字体槽抓手显示抓手，输入框显示文本光标，取色器显示十字，
        // 外部链接入口显示手形，其余按钮与控件保持默认箭头。
        let editing = self.settings.editing.as_ref().map(|(s, _)| *s);
        match part {
            _ if matches!(
                self.pointer.drag,
                Drag::Settings(SettingsDrag::FontChain { .. })
            ) =>
            {
                CursorIcon::Grabbing
            }
            Some(SettingsPart::FontChainDrag(_)) => CursorIcon::Grab,
            Some(SettingsPart::Field(s))
                if matches!(s.control(), SettingControl::Font | SettingControl::Text)
                    || s.stepper_editable()
                    || editing == Some(s) =>
            {
                CursorIcon::Text
            }
            #[cfg(not(target_arch = "wasm32"))]
            Some(SettingsPart::Plugin(crate::layout::PluginAction::Search)) => CursorIcon::Text,
            Some(
                SettingsPart::KeySearch
                | SettingsPart::SearchField
                | SettingsPart::FontCatalogSearch
                | SettingsPart::FontSample
                | SettingsPart::ThemeStudio(
                    crate::app::settings::theme_studio::ThemeStudioPart::FieldEdit(_)
                    | crate::app::settings::theme_studio::ThemeStudioPart::SourceEditor,
                ),
            ) => CursorIcon::Text,
            Some(SettingsPart::ThemeStudio(
                crate::app::settings::theme_studio::ThemeStudioPart::PickerSv
                | crate::app::settings::theme_studio::ThemeStudioPart::PickerHue
                | crate::app::settings::theme_studio::ThemeStudioPart::PickerAlpha,
            )) => CursorIcon::Crosshair,
            Some(SettingsPart::Link(_))
            | Some(SettingsPart::About(
                crate::layout::AboutAction::Feedback
                | crate::layout::AboutAction::License
                | crate::layout::AboutAction::Privacy
                | crate::layout::AboutAction::Winc,
            )) => CursorIcon::Pointer,
            _ => CursorIcon::Default,
        }
    }

    fn set_cursor_icon(&mut self, icon: CursorIcon) {
        if icon != self.pointer.cursor_icon {
            self.pointer.cursor_icon = icon;
            self.pointer.cursor_icon_dirty = false;

            if let Some(window) = &self.window.handle {
                window.set_cursor(icon);
            }
        } else if self.pointer.cursor_icon_dirty {
            self.pointer.cursor_icon_dirty = false;

            if let Some(window) = &self.window.handle {
                #[cfg(target_os = "macos")]
                crate::macos::invalidate_cursor_rects(window);
                #[cfg(not(target_os = "macos"))]
                window.set_cursor(icon);
            }
        }
    }
}
