//! 鼠标位置的目标判断：点击与悬停共用的目标判断、悬停高亮和指针样式。

use super::*;
use crate::app::input::{HeaderAction, HeaderHit};
use crate::app::{ChromeHover, SidebarHover};

impl App {
    /// 在重排之前取原来的命中。保留期间，新移到指针下方的按钮不能抢走悬停和点击。
    pub(super) fn track_header_hit(&mut self, x: f32, y: f32) {
        if let Some(hit) = self.pointer.header_hit {
            if (x - hit.origin.0).hypot(y - hit.origin.1) <= self.repeat_slop() {
                return;
            }
            self.pointer.header_hit = None;
        }
        let fx = &self.motion.module_fx;
        let left = fx.closed_header_tools.moving();
        let right = fx.terminal_hover.moving();
        if !(left || right)
            || self.has_active_drag()
            || self.settings.open
            || self.overlays.form_dialog.is_some()
            || self.overlays.alert.is_some()
            || self.overlays.picker.open
        {
            return;
        }
        let action = match self.hover_at(x, y) {
            Hover::Chrome(ChromeHover::NewTab) => Some(HeaderAction::NewTab),
            Hover::Chrome(ChromeHover::TabList) if right => Some(HeaderAction::TabList),
            Hover::Chrome(ChromeHover::Preview(mode)) if right => self
                .editor
                .active()
                .map(|doc| HeaderAction::Preview(doc.id, mode)),
            Hover::Chrome(ChromeHover::DocAction(button)) if right => self
                .editor
                .active()
                .map(|doc| HeaderAction::DocAction(doc.id, button)),
            Hover::Chrome(ChromeHover::Browser) if right => self
                .editor
                .active()
                .map(|doc| HeaderAction::Browser(doc.id)),
            Hover::Chrome(ChromeHover::Tab(i, close)) if left => {
                self.editor.documents.get(i).map(|doc| HeaderAction::Tab {
                    index: i,
                    id: doc.id,
                    offset: x - self.tabs.view.x,
                    close,
                })
            }
            _ => None,
        };
        self.pointer.header_hit = action.map(|action| HeaderHit {
            origin: (x, y),
            action,
        });
    }

    fn right_panel_target_at(&self, x: f32, y: f32) -> Target {
        if self.right_sidebar_open() || self.panels.right_sidebar.peek {
            if let Some((track, content)) = self.hits.panel.scrollbar
                && track.contains(x, y)
                && x >= track.right() - SCROLLBAR_HIT
                && let Some(thumb) =
                    scrollbar_thumb(track, self.panels.right_sidebar.plugin.scroll, content)
            {
                return Target::Scrollbar(Scrollbar::RightPanel, thumb_grab(y, thumb.y, thumb.h));
            }
            self.hits
                .panel
                .at(x, y)
                .map_or(Target::Blocked, Target::PluginPanel)
        } else {
            Target::Blocked
        }
    }

    // 移出又进入可能发生在下一帧之前，此时上一帧的操作按钮已失效。
    fn folder_action_at(&self, x: f32, y: f32) -> Option<Target> {
        if !self.tree_rows_visible() {
            return None;
        }
        self.hits
            .tree_row_actions
            .at(x, y)
            .copied()
            .filter(|&(row, _)| self.folder_actions_visible(row))
            .map(|(row, a)| Target::TreeRowAction(row, a))
    }

    /// 返回窗口坐标 (`x`, `y`)（逻辑像素）处最上层的可交互目标。
    ///
    /// 悬停（[`App::hover_at`]）与左键按下（[`App::on_mouse_down`]）都以此为准。判断顺序与绘制
    /// 层次相反，上层的部件先判断；顺序只在此处定义，新增部件只需在此处放到正确的位置。
    ///
    /// 只依据位置，不区分按键；设置浮层、右键和中键由调用方先行处理。
    pub(super) fn target_at(&self, x: f32, y: f32) -> Target {
        let l = &self.layout;
        // 窗口最外圈的细边用于改变窗口大小，位于所有部件之上；窗口按钮位于顶栏右端。
        if let Some(direction) = self.resize_edge_at(x, y) {
            return Target::ResizeEdge(direction);
        }
        if let Some(control) = self.window_control_at(x, y) {
            return Target::WindowControl(control);
        }
        if y < l.title_menu.height {
            if l.sidebar_button.contains(x, y) {
                return Target::SidebarButton;
            }
            if let Some(&crate::app::hits::TopBarHit::History(step)) = self.hits.top_bar.at(x, y) {
                return Target::WorkspaceHistory(step);
            }
            return l
                .title_menu_at(x, y)
                .map_or(Target::TitleBar, Target::TitleMenu);
        }
        // 链接地址的补全列表浮在文字上。
        if self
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
            return Target::Blocked;
        }
        if let Some(&hit) = self.hits.suggest.at(x, y) {
            return match hit {
                crate::app::hits::SuggestHit::Row(index) => Target::Suggest(index),
                crate::app::hits::SuggestHit::Card => Target::Blocked,
            };
        }
        if let Some(&hit) = self.hits.selection_bar.at(x, y) {
            return match hit {
                crate::app::hits::SelectionBarHit::Tool(tool) => Target::SelectionTool(tool),
                crate::app::hits::SelectionBarHit::Card => Target::Blocked,
            };
        }
        // 浮于编辑区之上的提示条：只响应其中的按钮，卡片的其余区域遮挡下方的部件。
        if let Some(&hit) = self.hits.notice.at(x, y) {
            return match hit {
                crate::app::hits::NoticeHit::Button => Target::NoticeButton,
                crate::app::hits::NoticeHit::Card => Target::Blocked,
            };
        }
        if let Some(&hit) = self.hits.conflict_card.at(x, y) {
            return match hit {
                crate::app::hits::ConflictHit::Card => Target::Blocked,
                crate::app::hits::ConflictHit::Action(action) => Target::Conflict(action),
            };
        }
        if let Some(&hit) = self.hits.deleted_card.at(x, y) {
            return match hit {
                crate::app::hits::DeletedHit::Card => Target::Blocked,
                crate::app::hits::DeletedHit::Action(action) => Target::Deleted(action),
            };
        }
        // 快速打开面板位于编辑区和侧栏之上。
        if self.overlays.picker.open && (l.picker.contains(x, y) || self.property_input_at(x, y)) {
            if let Some((list, content)) = self.picker_scrollbar()
                && list.contains(x, y)
                && x >= list.right() - SCROLLBAR_HIT
                && let Some(thumb) = scrollbar_thumb(list, self.overlays.picker.scroll, content)
            {
                let grab = thumb_grab(y, thumb.y, thumb.h);
                return Target::Scrollbar(Scrollbar::Picker, grab);
            }
            return Target::Picker;
        }
        if self.panels.sidebar.peek
            && !self.sidebar_open()
            && l.sidebar.right() > 0.0
            && (l.sidebar.contains(x, y)
                || self.in_tree_overflow(x, y)
                || self.in_result_overflow(x, y))
        {
            return self.peek_sidebar_target_at(x, y);
        }
        if self.right_sidebar_button_shown() && l.right_sidebar_button.contains(x, y) {
            return Target::RightSidebarButton;
        }
        if self.panels.right_sidebar.peek
            && !self.right_sidebar_open()
            && l.right_sidebar.x < l.window.right()
            && l.right_sidebar.contains(x, y)
        {
            return self.right_panel_target_at(x, y);
        }
        if self.hits.sidebar_header.at(x, y) == Some(&crate::app::hits::SidebarHeaderHit::More) {
            return Target::TreeMore;
        }
        // 搜索结果列表的滚动条位于行的右端，先于行判断。显示全名的那一行覆盖在滚动条
        // 之上：鼠标移到这一行的右端时全名保持显示，按下作用于这一行。
        let over_result_row = self.over_result_overflow_row(y);
        let side = |bar| matches!(bar, Scrollbar::Panel);
        if let Some((bar, grab)) = self.scrollbar_at(x, y).filter(|(bar, _)| side(*bar))
            && !(over_result_row && bar == Scrollbar::Panel)
        {
            return Target::Scrollbar(bar, grab);
        }
        if let Some(hover) = self.panel_hover_at(x, y) {
            return Target::Panel(hover);
        }
        // 跳转条绘制在查找条之上（窄窗口中两者会重叠）；正在输入名称的行位于文件树中。
        if (self.bars.goto_input.is_some() && self.prompt_bar().contains(x, y))
            || self.name_input_rect().is_some_and(|r| r.contains(x, y))
        {
            return Target::Prompt;
        }
        if l.search.contains(x, y) {
            return Target::Search;
        }
        // 名称显示不全而展开的行（文件树）覆盖在分隔条上，该行优先；
        // 其余各行仍可拖动分隔条。
        let over_row = self.over_tree_overflow_row(y);
        let over_any = over_row || over_result_row;
        if self.panels.sidebar.visible && !over_any && l.splitter.contains(x, y) {
            return Target::Splitter;
        }
        if self.panels.right_sidebar.visible && l.right_splitter.contains(x, y) {
            return Target::RightSplitter;
        }
        if self.right_sidebar_present() && l.right_sidebar.contains(x, y) {
            if y < l.caption_bottom()
                && !self.panels.right_sidebar.peek
                && self.hits.panel.at(x, y).is_none()
            {
                return Target::TitleBar;
            }
            return self.right_panel_target_at(x, y);
        }
        if let Some(&crate::app::hits::SidebarHeaderHit::Tool(tool)) =
            self.hits.sidebar_header.at(x, y)
        {
            return Target::TreeTool(tool);
        }
        if self.hits.sidebar_header.at(x, y) == Some(&crate::app::hits::SidebarHeaderHit::Project) {
            return Target::ProjectName;
        }
        if l.app_menu_button.contains(x, y) {
            return Target::AppMenuButton;
        }
        if (x, y) == self.pointer.mouse
            && let Some((action, _)) = self.header_target()
        {
            return match action {
                HeaderAction::NewTab => Target::NewTab,
                HeaderAction::TabList => Target::TabList,
                HeaderAction::Preview(_, mode) => Target::Preview(mode),
                HeaderAction::Browser(_) => Target::Browser,
                HeaderAction::DocAction(_, button) => Target::DocAction(button),
                HeaderAction::Tab { index, close, .. } => Target::Tab(index, close),
            };
        }
        if self.sidebar_button_shown() && l.sidebar_button.contains(x, y) {
            return Target::SidebarButton;
        }
        if let Some(&crate::app::hits::TopBarHit::History(step)) = self.hits.top_bar.at(x, y) {
            return Target::WorkspaceHistory(step);
        }
        if self.tabs.new_tab.contains(x, y) {
            return Target::NewTab;
        }
        if self.tabs.list.is_some_and(|r| r.contains(x, y)) {
            return Target::TabList;
        }
        // 切换到不可预览的文件后，三段切换收起的动画过程中不响应点击。
        if l.preview.contains(x, y) && self.preview_switch_available() {
            use plinth_editor::PreviewMode::*;
            let segments = crate::layout::preview_segments(l.preview);
            // 按钮之间的空隙归属于距离较近的一段，否则点击空隙时没有响应。
            let gap = |s: &plinth_render::Rect| (s.x - x).max(x - s.right()).max(0.0);
            let at = (0..3)
                .min_by(|&a, &b| gap(&segments[a]).total_cmp(&gap(&segments[b])))
                .unwrap_or(0);
            return Target::Preview([Source, Split, Preview][at]);
        }
        // 切换到非网页文件后，按钮收起的动画过程中不响应点击。
        if l.browser.contains(x, y) && self.browser_page().is_some() {
            return Target::Browser;
        }
        // 关闭终端模块后，按钮收起的动画过程中不响应点击。
        if l.terminal_button.contains(x, y) && self.terminal_enabled() {
            return Target::TerminalButton;
        }
        if l.doc_actions.contains(x, y) {
            if let Some((_, button)) = self
                .doc_action_positions()
                .find(|(rect, _)| rect.contains(x, y))
            {
                return Target::DocAction(button);
            }
            return Target::Blocked;
        }
        if let Some(&index) = self.hits.crumbs.at(x, y) {
            return Target::Crumb(index);
        }
        if l.view_header.contains(x, y) {
            return Target::Blocked;
        }
        if let Some((index, on_close)) = self.tab_at(x, y) {
            return Target::Tab(index, on_close);
        }
        if let Some(action) = self.folder_action_at(x, y) {
            return action;
        }
        // 展开的行覆盖文件树的滚动条，鼠标进入滚动条时该行不收起；展开的标题列表覆盖宽表格的
        // 水平滚动条，鼠标经过该滚动条时列表同样不收起。
        let over_toc =
            self.preview.markdown.area.contains(x, y) && self.hits.markdown_toc.at(x, y).is_some();
        if let Some((bar, grab)) = self.scrollbar_at(x, y).filter(|(bar, _)| {
            !(over_row && *bar == Scrollbar::Tree || over_toc && *bar == Scrollbar::MarkdownTable)
        }) {
            return Target::Scrollbar(bar, grab);
        }
        if l.minimap.contains(x, y) {
            return Target::Minimap;
        }
        if let Some(&hit) = self.hits.status.at(x, y) {
            return match hit {
                crate::app::hits::StatusHit::Item(item) => Target::Status(item),
                crate::app::hits::StatusHit::Capsule => Target::Blocked,
            };
        }
        // 终端面板位于右侧时，其标签栏和分隔间距位于顶栏所在的行，需要先于「按下拖动窗口」判断。
        if l.terminal_divider.contains(x, y) {
            return Target::TerminalDivider;
        }
        if l.split_divider.contains(x, y) {
            return Target::SplitDivider;
        }
        if let Some(index) = self.pane_divider_at(x, y) {
            return Target::PaneDivider(index);
        }
        if let Some(&hit) = self.hits.terminal.at(x, y) {
            use crate::app::terminal::HeaderHit;
            if let HeaderHit::Close(i) = hit
                && self
                    .terminal_tab_list()
                    .is_some_and(|list| list.contains(x, y))
                && self
                    .terminal
                    .tabs
                    .get(i)
                    .is_some_and(|t| !self.terminal_close_visible(t.id))
            {
                return Target::TerminalHeader(HeaderHit::Tab(i));
            }
            return Target::TerminalHeader(hit);
        }
        if y < l.caption_bottom() || l.top_bar.contains(x, y) {
            return Target::TitleBar;
        }
        if l.terminal.contains(x, y) {
            if self
                .terminal_tab_list()
                .is_some_and(|list| list.contains(x, y))
            {
                return Target::Blocked;
            }
            return match self.terminal_block_hit(x, y) {
                Some(hit) => Target::TerminalBlock(hit),
                None => Target::Terminal,
            };
        }
        if let Some(target) = self.tree_target_at(x, y) {
            return target;
        }
        self.content_target_at(x, y)
    }

    /// 返回主编辑/预览区域内的命中目标（在顶栏、侧栏、终端及浮层判断之后调用）。
    fn content_target_at(&self, x: f32, y: f32) -> Target {
        let l = &self.layout;
        if let Some(target) = self.json_at(x, y) {
            return Target::Json(target);
        }
        if let Some(target) = self.base_at(x, y) {
            return Target::Base(target);
        }
        if let Some(&action) = self.hits.placeholder.at(x, y) {
            return Target::Placeholder(action);
        }
        if let Some(&target) = self.hits.diff.at(x, y) {
            return Target::Diff(target);
        }
        if let Some(&action) = self.hits.start.at(x, y) {
            return Target::Start(action);
        }
        if let Some(row) = self.sticky_at(x, y) {
            return Target::Sticky(row);
        }
        if let Some(line) = self.folded_at(x, y) {
            return Target::Folded(line);
        }
        if let Some(&line) = self.hits.long_lines.at(x, y) {
            return Target::LongLine(line);
        }
        if let Some(&action) = self.hits.source_table_actions.at(x, y) {
            return Target::SourceTableAction(action);
        }
        if let Some(&action) = self.hits.source_fence_actions.at(x, y) {
            return Target::SourceFenceAction(action);
        }
        if self.editor.active.is_some()
            && self.active_shows_text()
            && let Some(&char_pos) = self.hits.source_tasks.at(x, y)
        {
            return Target::SourceTask(char_pos);
        }
        if self.editor.active.is_some()
            && self.active_shows_text()
            && l.gutter.contains(x, y)
            && y >= l.text.y
        {
            return Target::Gutter;
        }
        // 标题指示条和展开的标题列表覆盖在预览文字与行内控件之上，先于它们判断。
        if let Some(target) = self
            .preview
            .markdown
            .area
            .contains(x, y)
            .then(|| self.hits.markdown_toc.at(x, y).copied())
            .flatten()
        {
            return Target::MarkdownToc(target);
        }
        // 悬停或已展开顶部源码抽屉的右上角按钮优先于调整把手、表格边缘热区和正文。
        if let Some(btn) = self.source_button_at(x, y) {
            return Target::SourceButton(btn.button);
        }
        let cmd_held = if cfg!(target_os = "macos") {
            self.pointer.modifiers.super_key()
        } else {
            self.pointer.modifiers.control_key()
        };
        if let Some(index) = self
            .hits
            .markdown_remote_images
            .iter()
            .rposition(|(rect, _)| rect.contains(x, y))
        {
            // Keep the enclosing link reachable without letting an ordinary
            // click on Settings or Retry navigate away from the document.
            if cmd_held && let Some(link) = self.markdown_link_at(x, y) {
                return Target::MarkdownLink(link);
            }
            return if matches!(
                self.hits.markdown_remote_images[index].1,
                plinth_typeset::RemoteImage::Loading(_)
            ) {
                Target::Blocked
            } else {
                Target::RemoteImage(index)
            };
        }
        // 表格边缘按钮与 `+` 插入热区优先于表格列分隔线拖拽。
        if let Some(link) = self.markdown_link_at(x, y)
            && self.markdown_link_is_control(link)
        {
            return Target::MarkdownLink(link);
        }
        if let Some((block, col)) = self.table_col_resize_at(x, y) {
            return Target::TableColResize(block, col);
        }
        // 可编辑的预览中默认单击正文链接用于放置光标编辑文字、按住 `⌘`/`Ctrl` 单击打开，
        // 设为「直接打开」时相反；预览控件与 `[TOC]` 目录项始终保持直接单击生效。
        let open_on_click =
            self.config.markdown_link_click == Some(plinth_config::LinkClickBehavior::Open);
        if let Some(link) = self.markdown_link_at(x, y)
            && (!self.markdown_live()
                || self.markdown_link_is_control(link)
                || self.markdown_link_is_anchor(link)
                || (open_on_click ^ cmd_held))
        {
            return Target::MarkdownLink(link);
        }
        if let Some(image) = self.image_at(x, y) {
            return Target::MarkdownImage(image);
        }
        if let Some(&tool) = self.hits.pdf_tools.at(x, y) {
            return Target::PdfTool(tool);
        }
        if self.preview.pdf.strip.contains(x, y) {
            return self
                .hits
                .pdf_thumbs
                .at(x, y)
                .map_or(Target::Blocked, |&to| Target::PdfThumb(to));
        }
        // 表格或行内链接之外的可折叠标题按钮。
        if let Some(fold) = self.heading_fold_at(x, y) {
            return Target::HeadingFold(fold);
        }
        // 表格或行内链接之外的块级左侧手柄。
        if let Some(handle) = self.block_handle_at(x, y) {
            return Target::BlockHandle(handle);
        }
        // 在预览上按下时选择文字并获得焦点，以便用键盘滚动和复制。可编辑的预览中停在链接上时
        // 记下是哪个链接，用来提示地址。
        if self.preview.markdown.area.contains(x, y) {
            return Target::MarkdownText(self.markdown_link_at(x, y));
        }
        if self.picture_at(x, y) {
            return Target::Picture;
        }
        if l.editor.contains(x, y) && self.editor.active.is_some() {
            return Target::Editor;
        }
        Target::None
    }

    /// 纵坐标 `y` 是否位于正在显示完整名称的行上；该行位于最上层，覆盖分隔条和文件树的滚动条。
    ///
    /// 只有已展开的行优先。沿边缘上下移动到其他行时，该行尚未展开，滚动条正常响应。
    pub(in crate::app) fn over_tree_overflow_row(&self, y: f32) -> bool {
        self.panels
            .tree
            .overflow
            .is_some_and(|(rect, _)| (rect.y..rect.bottom()).contains(&y))
    }

    /// 返回浮动自动唤出侧栏（peek sheet）内部的命中目标；命中遮罩空白时拦截下层编辑区。
    fn peek_sidebar_target_at(&self, x: f32, y: f32) -> Target {
        let l = &self.layout;
        if l.app_menu_button.contains(x, y) {
            return Target::AppMenuButton;
        }
        if self.sidebar_button_shown() && l.sidebar_button.contains(x, y) {
            return Target::SidebarButton;
        }
        if self.name_input_rect().is_some_and(|r| r.contains(x, y)) {
            return Target::Prompt;
        }
        if self.hits.sidebar_header.at(x, y) == Some(&crate::app::hits::SidebarHeaderHit::More) {
            return Target::TreeMore;
        }
        let over_row = self.over_tree_overflow_row(y);
        let over_result_row = self.over_result_overflow_row(y);
        if let Some((bar, grab)) = self.scrollbar_at(x, y).filter(|(bar, _)| {
            matches!(bar, Scrollbar::Tree | Scrollbar::Panel)
                && !(over_row && *bar == Scrollbar::Tree)
                && !(over_result_row && *bar == Scrollbar::Panel)
        }) {
            return Target::Scrollbar(bar, grab);
        }
        if let Some(hover) = self.panel_hover_at(x, y) {
            return Target::Panel(hover);
        }
        if let Some(&crate::app::hits::SidebarHeaderHit::Tool(tool)) =
            self.hits.sidebar_header.at(x, y)
        {
            return Target::TreeTool(tool);
        }
        if self.hits.sidebar_header.at(x, y) == Some(&crate::app::hits::SidebarHeaderHit::Project) {
            return Target::ProjectName;
        }
        if let Some(action) = self.folder_action_at(x, y) {
            return action;
        }
        if let Some(target) = self.tree_target_at(x, y) {
            return target;
        }
        Target::Blocked
    }

    /// 返回文件树（或浮动溢出全名行）处的命中目标。
    fn tree_target_at(&self, x: f32, y: f32) -> Option<Target> {
        if !self.tree_rows_visible() {
            return None;
        }
        let l = &self.layout;
        if !(l.tree.contains(x, y) || self.in_tree_overflow(x, y)) {
            return None;
        }
        let row = self.tree_row_at(y);
        if self.notebook_sidebar()
            && l.tree.contains(x, y)
            && let Some(row) = row
            && let Some(entry) = self.sidebar_tree().and_then(|ws| ws.rows().get(row))
            && entry.kind == plinth_editor::EntryKind::Dir
        {
            let columns = self.tree_columns(l.tree.x, entry.depth + self.tree_depth_offset());
            if columns.hits_disclosure(x) {
                return Some(Target::TreeDisclosure(row));
            }
        }
        Some(Target::Tree(row))
    }

    /// 返回侧栏顶部切换按钮、搜索面板中的悬停目标；不在这些位置时返回 `None`。
    pub(super) fn panel_hover_at(&self, x: f32, y: f32) -> Option<Hover> {
        let sidebar = self.layout.sidebar;

        let spilled = self.in_result_overflow(x, y);
        if sidebar.right() <= 0.0 || !(sidebar.contains(x, y) || spilled) {
            return None;
        }

        if let Some(view) = hit(&self.sidebar_tabs(), x, y) {
            return Some(Hover::Sidebar(SidebarHover::ViewTab(view)));
        }
        if let Some(target) = self.notebook_sidebar_at(x, y) {
            return Some(Hover::Sidebar(SidebarHover::NotebookNav(target)));
        }
        // 第二行的项目和分支，三个视图都一样。
        if self.hits.sidebar_header.at(x, y) == Some(&crate::app::hits::SidebarHeaderHit::Project) {
            return Some(Hover::Sidebar(SidebarHover::ProjectName));
        }

        // 面板只负责顶栏以下、分隔条以左的区域；侧栏开关和分隔条由后面的判断处理。写全名的结果行
        // 覆盖在分隔条和滚动条之上，伸出侧栏的那一段同样属于这一行。
        let panel = self.panel_rect();
        let over_overflow = self.over_result_overflow_row(y);
        let on_splitter =
            self.panels.sidebar.visible && self.layout.splitter.contains(x, y) && !over_overflow;
        let in_panel = panel.contains(x, y) || self.in_result_overflow(x, y);

        if !self.panel_shown() || !in_panel || on_splitter {
            return None;
        }

        let parts = self.panel_parts();
        let g = &self.panels.global;

        if let Some(button) = parts.button_at(x, y, g.replace_open) {
            return Some(Hover::Sidebar(SidebarHover::Panel(button)));
        }

        if parts.results.contains(x, y) || (over_overflow && self.in_result_overflow(x, y)) {
            let index = self.result_row_at(y)?;
            if self.notebook_sidebar() && !g.replace_open {
                return Some(Hover::Sidebar(SidebarHover::Result(index)));
            }
            let (replace, dismiss) = self.result_actions(index);

            return Some(if dismiss.contains(x, y) {
                Hover::Sidebar(SidebarHover::RowAction(index, RowAction::Dismiss))
            } else if replace.is_some_and(|r| r.contains(x, y)) {
                Hover::Sidebar(SidebarHover::RowAction(index, RowAction::Replace))
            } else {
                Hover::Sidebar(SidebarHover::Result(index))
            });
        }

        Some(Hover::None)
    }

    /// 返回鼠标所在输入框对应的焦点；只考虑正在显示的输入框。
    pub(in crate::app) fn field_at(&self, x: f32, y: f32) -> Option<Focus> {
        let visible = [
            (Focus::Search, self.bars.find.open, &self.bars.find.input),
            (
                Focus::Replace,
                self.bars.find.open && self.bars.find.replace_open,
                &self.bars.find.replace_input,
            ),
        ];
        let prompt = self
            .bars
            .goto_input
            .as_ref()
            .map(|f| (Focus::Prompt, true, f));
        let rename = self.terminal.rename.as_ref().map(|(id, field)| {
            let shown = self.hits.terminal.entries().any(|(rect, hit)| {
                matches!(hit, crate::app::terminal::HeaderHit::Tab(index)
                    if rect.contains(x, y)
                        && self.terminal.tabs.get(*index).is_some_and(|tab| tab.id == *id))
            });
            (Focus::TerminalRename, shown, field)
        });
        let terminal_find =
            (self.terminal.find.as_ref()).map(|f| (Focus::TerminalFind, true, &f.field));
        let shown = self.panel_shown();
        let g = &self.panels.global;
        let panel = [
            (Focus::GlobalQuery, shown, &g.query),
            (Focus::GlobalReplace, shown && g.replace_open, &g.replace),
            (Focus::GlobalInclude, shown && g.details_open, &g.include),
            (Focus::GlobalExclude, shown && g.details_open, &g.exclude),
        ];

        let base_cell = self
            .preview
            .base
            .cell_edit
            .as_ref()
            .map(|e| (Focus::BaseCell, true, &e.field));
        let base_search = self
            .preview
            .base
            .active_search_field_ref()
            .map(|f| (Focus::BaseSearch, self.base_visible(), f));
        let base_filter = self
            .preview
            .base
            .active_filter_field_ref()
            .map(|f| (Focus::BaseFilterValue, self.base_visible(), f));

        let picker_main_shown = self.overlays.picker.open
            && self.overlays.picker.places.is_none()
            && !self.overlays.picker.has_open_popover()
            && self
                .overlays
                .picker
                .property
                .as_ref()
                .is_none_or(|p| !p.calendar());
        let picker_fields = [
            (
                Focus::Picker,
                picker_main_shown,
                &self.overlays.picker.input,
            ),
            (
                Focus::Picker,
                self.overlays.picker.open && self.overlays.picker.folder_dropdown_open,
                &self.overlays.picker.folder_query,
            ),
        ];

        visible
            .into_iter()
            .chain(picker_fields)
            .chain(prompt)
            .chain(rename)
            .chain(terminal_find)
            .chain(base_cell)
            .chain(base_search)
            .chain(base_filter)
            .chain(panel)
            .find(|(_, shown, f)| *shown && f.view.area.contains(x, y))
            .map(|(focus, ..)| focus)
    }
}

/// 窗口中某一点上最上层的可交互目标，见 [`App::target_at`]。
#[derive(Debug, Clone, Copy)]
pub(super) enum Target {
    /// 遮挡下方但此处没有按钮的区域：提示条、卡片的空白处。
    ///
    /// 点击时不做任何操作，也不传给下方的部件。
    Blocked,
    NoticeButton,
    Conflict(crate::app::editor::conflict::ConflictAction),
    Deleted(crate::app::editor::conflict::DeletedAction),
    /// 快速打开面板内。
    Picker,
    TreeMore,
    /// 滚动条，以及按下时抓住滑块的位置。
    Scrollbar(Scrollbar, f32),
    /// 侧栏中由视图切换、项目名、分支、搜索和提交面板处理的区域，参数为悬停目标。
    Panel(Hover),
    /// PDF 预览缩略图栏中的一页，参数为点击后正文滚动到的位置（逻辑像素）。
    PdfThumb(f32),
    /// PDF 预览右下角工具栏上的按钮。
    PdfTool(crate::app::preview::pdf::PdfTool),
    /// 跳转条，或正在输入名称的行。
    Prompt,
    Search,
    Splitter,
    RightSplitter,
    TreeTool(crate::layout::TreeTool),
    ProjectName,
    AppMenuButton,
    TitleMenu(usize),
    SidebarButton,
    RightSidebarButton,
    PluginPanel(crate::app::hits::PanelHit),
    WorkspaceHistory(crate::app::HistoryStep),
    Json(crate::app::preview::json::Target),
    Base(crate::app::preview::base::Target),
    NewTab,
    /// 标签栏无法容纳全部标签时显示在最右端的「⌄」。
    TabList,
    /// 标签栏右端「源代码 / 分栏 / 预览」三段切换中的一段。
    Preview(plinth_editor::PreviewMode),
    /// 标签栏右端「在浏览器中打开」。
    Browser,
    /// 顶栏右端的终端面板开关按钮。
    TerminalButton,
    /// 文档操作按钮（`⋯`）。
    DocAction(crate::app::workspace::doc_chrome::DocActionButton),
    /// Markdown 预览左侧的标题指示条或展开的标题列表。
    MarkdownToc(crate::app::preview::markdown::TocTarget),
    /// Markdown 预览中的链接，参数为其在本帧 `links` 中的下标。
    MarkdownLink(usize),
    RemoteImage(usize),
    /// 链接地址补全列表的一行，参数为行号。
    Suggest(usize),
    /// 格式工具栏中的按钮。
    SelectionTool(crate::app::preview::markdown::toolbar::Tool),
    /// Markdown 预览中可以选择文字的区域；参数为鼠标下的链接（可编辑的预览中单击链接放置
    /// 光标，不打开它）。
    MarkdownText(Option<usize>),
    /// 顶部源码抽屉或悬停目标右上角的快捷按钮。
    SourceButton(crate::app::hits::SourceButtonKind),
    /// Markdown 表格列的右边界分隔线（块序号，列序号）。
    TableColResize(usize, usize),
    /// Markdown 预览中的图片主体。
    MarkdownImage(crate::app::preview::markdown::resize::ImageAt),
    /// 可折叠标题旁的展开/收起按钮或收起态 `⋯` 徽章，参数为 `heading_fold_hits` 下标。
    HeadingFold(usize),
    /// 可编辑的预览中左侧块级手柄，参数为本帧 `blocks.hits` 下标。
    BlockHandle(usize),
    /// 标签，参数为标签下标与是否位于关闭按钮上。
    Tab(usize, bool),
    /// 状态栏路径中的一段，参数为段号（从 0 起）。
    Crumb(usize),
    /// 状态栏右侧的一项。
    Status(crate::app::StatusItem),
    /// 顶栏空白处，按下后拖动窗口。
    TitleBar,
    /// 应用绘制的标题栏上的窗口按钮。
    WindowControl(WindowControl),
    /// 可拖动以改变窗口大小的边缘，参数为方向。
    ResizeEdge(winit::window::ResizeDirection),
    /// 文件树（含向右展开显示全名的区域），参数为鼠标所在的行。
    Tree(Option<usize>),
    /// Directory row hover quick action button (`+` or `…`).
    TreeRowAction(usize, crate::app::TreeRowAction),
    TreeDisclosure(usize),
    Placeholder(crate::app::PlaceholderAction),
    Diff(crate::app::DiffTarget),
    Start(crate::app::StartAction),
    Sticky(crate::app::editor::sticky::StickyRow),
    /// 折叠处，参数为行号（从 0 起）。
    Folded(usize),
    /// 超长行截断说明中的「显示整行」，参数为行号（从 0 起）。
    LongLine(usize),
    /// 源码模式表格列名胶囊操作按钮。
    SourceTableAction(crate::app::hits::SourceTableAction),
    /// 源码模式围栏代码块右上角浮动按钮。
    SourceFenceAction(crate::app::hits::SourceFenceAction),
    /// 源码模式任务复选框 `[ ]` / `[x]`（参数为内部字符偏移）。
    SourceTask(usize),
    /// 行号栏（包含折叠箭头）。
    Gutter,
    Editor,
    /// 图片或 SVG 的预览区域。
    Picture,
    /// 终端面板。
    Terminal,
    /// 编辑区与终端面板之间的间距。
    TerminalDivider,
    /// 分栏预览中间的分隔线。
    SplitDivider,
    /// 编辑区窗格之间的第几道分隔线。
    PaneDivider(usize),
    /// 编辑区右侧的缩略图。
    Minimap,
    /// 终端面板标签栏上的按钮。
    TerminalHeader(crate::app::terminal::HeaderHit),
    /// 终端中命令块的色带与吸顶的命令行。
    TerminalBlock(crate::app::terminal::BlockHit),
    None,
}
