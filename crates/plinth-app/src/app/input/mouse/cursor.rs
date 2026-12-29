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
        if self
            .preview
            .markdown
            .diagram
            .as_ref()
            .is_some_and(|view| view.area.contains(x, y))
            && !matches!(self.target_at(x, y), Target::Splitter)
        {
            return Hover::None;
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
        // 新建工作树对话框打开时只判断对话框自身：
        // 名称输入框上显示文本光标（I 形），其余位置显示箭头。
        if self.overlays.form_dialog.is_some() {
            let icon = if self.dialog_part_at(x, y) == Some(crate::layout::DialogPart::Branch) {
                CursorIcon::Text
            } else {
                CursorIcon::Default
            };
            self.set_cursor_icon(icon);
            return;
        }
        // 窗口内的弹出菜单位于最上层：搜索栏显示文本光标，可选项与按钮显示手形，其余位置显示箭头，
        // 避免底层设置控件或编辑器漏出指针样式。
        if let Some(popup) = self.popup() {
            let icon = match popup.hit(x, y) {
                Some((level, row)) => {
                    if popup.levels[level].hits.at(x, y).is_some() {
                        CursorIcon::Pointer
                    } else if let Some(row) = row {
                        match popup.levels[level].rows.get(row) {
                            Some(crate::app::PopupRow::Query(_)) => CursorIcon::Text,
                            Some(r) if r.selectable() => CursorIcon::Pointer,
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
        // 位于全屏查看的图片上时，工具栏按钮处显示手形指针，其余位置显示表示可拖动的抓手指针；
        // 正在拖动外部部件（如侧栏分隔条）跨越查看区域时保留原拖动光标。
        if let Some(view) = &self.preview.markdown.diagram
            && (view.grab.is_some() || (!self.has_active_drag() && view.area.contains(x, y)))
            && !self.settings.open
            && self.overlays.form_dialog.is_none()
        {
            let icon = if view.grab.is_some() {
                CursorIcon::Grabbing
            } else if view.hover.is_some() {
                CursorIcon::Pointer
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
        let in_capsule = self.hits.status.at(x, y).is_some();
        let in_text = !in_capsule
            && (self.editor.active.is_some()
                && self.active_shows_text()
                && !matches!(
                    self.pointer.hover,
                    Hover::Sidebar(SidebarHover::TreeRow(_))
                        | Hover::Editor(EditorHover::Sticky(_))
                        | Hover::Editor(EditorHover::Folded(_))
                        | Hover::Editor(EditorHover::LongLine(_))
                        | Hover::Editor(EditorHover::SourceTableAction(_))
                        | Hover::Editor(EditorHover::SourceFenceAction(_))
                        | Hover::Editor(EditorHover::SourceTask(_))
                )
                && self.layout.text.contains(x, y)
                && !self.layout.search.contains(x, y)
                && !(self.overlays.picker.open && self.layout.picker.contains(x, y))
                && !self.over_corner_card(x, y)
                && x < self.layout.editor.right() - SCROLLBAR_HIT
                || self.over_diff_text(x, y) && x < self.layout.editor.right() - SCROLLBAR_HIT);
        let in_field = self.field_at(x, y).is_some()
            || matches!(self.pointer.drag, Drag::Markdown(MarkdownDrag::Text))
            || (!in_capsule
                && self.preview.markdown.area.contains(x, y)
                && self.preview.markdown.in_content_at(x, y)
                && !self.layout.outline.contains(x, y)
                && !self.layout.outline_rail.contains(x, y)
                && self.markdown_link_at(x, y).is_none());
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
                Target::Blank => CursorIcon::Default,
                Target::Canvas => CursorIcon::Grab,
                _ => CursorIcon::Pointer,
            }
        } else if let Hover::Preview(PreviewHover::Base(hit)) = self.pointer.hover {
            use crate::app::preview::base::Target;
            match hit {
                Target::Body | Target::FilterPanel | Target::PropertiesPanel => CursorIcon::Default,
                Target::Search | Target::CellEdit(..) | Target::FilterValue(_) => CursorIcon::Text,
                Target::ColumnResize(_) => CursorIcon::ColResize,
                _ => CursorIcon::Pointer,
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
        } else if matches!(
            self.pointer.hover,
            Hover::Markdown(MarkdownHover::HeadingFold(_))
        ) {
            CursorIcon::Pointer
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
            Hover::Terminal(TerminalHover::Block(_))
                | Hover::Preview(PreviewHover::Diff(
                    crate::app::DiffTarget::Sticky(..)
                        | crate::app::DiffTarget::Resolve(..)
                        | crate::app::DiffTarget::Later(_)
                ))
                | Hover::Markdown(MarkdownHover::Link(_))
                | Hover::Markdown(MarkdownHover::RemoteImage(_))
                | Hover::Markdown(MarkdownHover::SourceButton(_))
                | Hover::Editor(EditorHover::SourceTableAction(_))
                | Hover::Editor(EditorHover::SourceFenceAction(_))
                | Hover::Editor(EditorHover::SourceTask(_))
                | Hover::Overlay(OverlayHover::PickerPart(_))
                | Hover::Overlay(OverlayHover::Start(_))
                | Hover::Overlay(OverlayHover::Placeholder(_))
                | Hover::Chrome(ChromeHover::DocAction(_))
                | Hover::Status(StatusHover::Crumb(_))
                | Hover::Status(StatusHover::Item(_))
                | Hover::Editor(EditorHover::Scrollbar(
                    Scrollbar::Tree | Scrollbar::Panel | Scrollbar::Outline
                ))
                | Hover::Sidebar(SidebarHover::TreeRowAction(..))
                | Hover::Sidebar(SidebarHover::PluginPanel(_))
                | Hover::Sidebar(SidebarHover::Outline(
                    crate::app::OutlineTarget::Row(_) | crate::app::OutlineTarget::Pin,
                ))
        ) || self.terminal.link.is_some()
        {
            // 终端中命令块的色带和吸顶的命令行同样可点击。
            CursorIcon::Pointer
        } else if self.pointer.hover == Hover::Markdown(MarkdownHover::Image)
            && !matches!(self.pointer.drag, Drag::Markdown(MarkdownDrag::Text))
        {
            CursorIcon::ZoomIn
        } else if matches!(
            self.pointer.drag,
            Drag::Preview(PreviewDrag::Picture { .. })
        ) {
            CursorIcon::Grabbing
        } else if self.picture_pannable() && matches!(self.target_at(x, y), Target::Picture) {
            // 图片超出预览区域时可以按住拖动。
            CursorIcon::Grab
        } else if self.over_mermaid_preview(x, y)
            && !matches!(self.pointer.drag, Drag::Markdown(MarkdownDrag::Text))
        {
            CursorIcon::Pointer
        } else if in_text || in_field {
            CursorIcon::Text
        } else {
            CursorIcon::Default
        };

        self.set_cursor_icon(icon);
    }

    fn settings_cursor_icon(&self, part: Option<SettingsPart>) -> CursorIcon {
        // 设置浮层打开时只判断浮层自身：字体名输入框、搜索框和正在编辑的输入框上显示文本光标，
        // 可点击控件上显示手形，其余位置显示箭头。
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
            #[cfg(not(target_arch = "wasm32"))]
            Some(SettingsPart::ExtensionToggle(_) | SettingsPart::Plugin(_)) => CursorIcon::Pointer,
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
            Some(SettingsPart::ThemeStudio(
                crate::app::settings::theme_studio::ThemeStudioPart::PickerBody,
            )) => CursorIcon::Default,
            Some(SettingsPart::PreviewBody) => CursorIcon::Default,
            Some(SettingsPart::TypographyReset) => {
                if self.typography_is_default() {
                    CursorIcon::Default
                } else {
                    CursorIcon::Pointer
                }
            }
            Some(SettingsPart::SourceDiffReset) => {
                if self.source_diff_is_default() {
                    CursorIcon::Default
                } else {
                    CursorIcon::Pointer
                }
            }
            Some(SettingsPart::FontCatalogRow(i))
                if self
                    .settings
                    .font_subpage()
                    .is_some_and(|s| s.tab == crate::app::settings::FontTab::Online)
                    && crate::font_library::PACKAGES.get(i).is_some_and(|pkg| {
                        plinth_render::find_installed_family(pkg.family).is_none()
                    }) =>
            {
                CursorIcon::Default
            }
            Some(
                SettingsPart::Close
                | SettingsPart::EditActiveTheme
                | SettingsPart::Preview(_)
                | SettingsPart::SubpageBack
                | SettingsPart::SearchClear
                | SettingsPart::KeySearchClear
                | SettingsPart::Page(_)
                | SettingsPart::NavToggle(_)
                | SettingsPart::NavSection(..)
                | SettingsPart::About(_)
                | SettingsPart::Result(_)
                | SettingsPart::Switch(_)
                | SettingsPart::StatusBarReset
                | SettingsPart::MotionReset
                | SettingsPart::Action(_)
                | SettingsPart::FontMenu(_)
                | SettingsPart::Field(_)
                | SettingsPart::Segment(..)
                | SettingsPart::SidebarTransparency
                | SettingsPart::Slider(_)
                | SettingsPart::Decrease(_)
                | SettingsPart::Increase(_)
                | SettingsPart::Copy(_)
                | SettingsPart::Link(_)
                | SettingsPart::Record
                | SettingsPart::KeyRow(_)
                | SettingsPart::KeyClear
                | SettingsPart::KeyReset(_)
                | SettingsPart::KeyResetAll
                | SettingsPart::KeySave
                | SettingsPart::KeyCancel
                | SettingsPart::ThemeMixShuffle
                | SettingsPart::ThemeMixSave
                | SettingsPart::ThemeMixReset
                | SettingsPart::Colorway(..)
                | SettingsPart::ThemeStudio(_)
                | SettingsPart::SyncFolderOpen(_)
                | SettingsPart::SyncFolderRename(_)
                | SettingsPart::SyncFolderPin(_)
                | SettingsPart::SyncFolderRemove(_)
                | SettingsPart::FontChainReset
                | SettingsPart::FontChainRemove(_)
                | SettingsPart::FontSampleClear
                | SettingsPart::FontFacet(_)
                | SettingsPart::FontCatalogSearchClear
                | SettingsPart::FontFilters
                | SettingsPart::FontImport
                | SettingsPart::FontTab(_)
                | SettingsPart::FontPackageAction(_)
                | SettingsPart::FontCatalogRefresh
                | SettingsPart::FontCatalogFilter(_)
                | SettingsPart::FontCatalogRow(_),
            ) => CursorIcon::Pointer,
            None => CursorIcon::Default,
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
