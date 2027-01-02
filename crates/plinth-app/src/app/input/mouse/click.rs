//! 按下鼠标：先按焦点和浮层分，再落到各区域；连击的判断。

use super::*;
use crate::app::{DividerDrag, MarkdownDrag};

impl App {
    /// 处理鼠标按键 `button` 在当前鼠标位置按下。
    pub(in crate::app) fn on_mouse_down(&mut self, button: MouseButton) {
        self.panes.dropped_into = None;
        self.on_mouse_down_with_click_count(button, None);
    }

    /// 处理按下事件，并在可编辑的 Markdown 里采用系统提供的连击次数。
    pub(in crate::app) fn on_mouse_down_with_click_count(
        &mut self,
        button: MouseButton,
        native_click_count: Option<u8>,
    ) {
        self.panes.dropped_into = None;
        // 按屏幕上可见的位置命中行，再取消回弹，避免点中相邻文件或文字。
        let from = if button == MouseButton::Left {
            self.caret_click_origin()
        } else {
            None
        };
        self.motion.caret_glide = None;
        let observation = self.trace_click(button, native_click_count);
        self.dispatch_mouse_down(button, native_click_count);
        self.discard_displaced_composition();
        self.trace_result(observation);
        // 关闭标签或取消置顶在松开时执行，按下与松开之间仍要跟随同一文档。
        if self.pointer.close_pressed.is_none()
            && !matches!(
                self.pointer.armed_press,
                Some(crate::app::input::ArmedPress::UnpinTab(_))
            )
        {
            self.pointer.header_hit = None;
        }
        if let Some(from) = from {
            self.start_caret_glide(from);
        }
        if self.cancel_elastic() {
            self.request_redraw();
        }
    }

    fn dispatch_mouse_down(&mut self, button: MouseButton, native_click_count: Option<u8>) {
        let (x, y) = self.pointer.mouse;
        if self.pointer.modality != crate::ui::InputModality::Mouse {
            self.pointer.modality = crate::ui::InputModality::Mouse;
            if self.overlays.alert.is_some()
                || self.overlays.form_dialog.is_some()
                || self.overlays.picker.open
            {
                self.request_overlay_redraw();
            }
        }
        let on_link_tooltip = self
            .link_tooltip_at(x, y)
            .is_some_and(|card| card.contains(x, y));
        if !on_link_tooltip {
            self.dismiss_tooltip();
        }
        if self.overlays.context_menu.is_none()
            && (!self.overlays.picker.open
                || (!self.layout.picker.contains(x, y) && !self.property_input_at(x, y)))
        {
            self.preview.markdown.property_focus = None;
        }
        self.taps.clear();
        self.diff.review_focus = None;
        self.scroll.keyed = false;
        if self.preview.markdown.suggest.code_badge.is_some()
            && !self
                .hits
                .suggest_card()
                .is_some_and(|card| card.contains(x, y))
            && !self
                .preview
                .markdown
                .suggest
                .anchor
                .is_some_and(|r| r.contains(x, y))
        {
            self.clear_markdown_trigger();
            self.request_redraw();
        }
        // 折叠动画期间绘制的是展开状态，而点击按的是折叠后的布局：先取消动画，使显示直接到位。
        self.motion.fold_motion = None;
        // 跳转过渡期间绘制的是插值位置，而命中测试按滚动位置换算：过渡停在屏幕上显示的位置。
        self.settle_glides();
        self.scroll.fling = None;

        // 窗口内的提示框、菜单打开时，这次按下只交给它们：点在菜单外面即关掉菜单。
        if (button == MouseButton::Left && self.alert_mouse_down())
            || self.overlays.alert.is_some()
            || self.popup_mouse_down(button)
        {
            return;
        }
        if self
            .overlays
            .context_menu
            .as_ref()
            .is_some_and(|m| m.popup.is_none())
        {
            self.overlays.context_menu = None;
            self.overlays.menu_button = None;
            self.request_redraw();
        }
        if self.panels.sidebar.peek && !self.sidebar_open() {
            let in_sheet = self.layout.sidebar.contains(x, y)
                || self.in_tree_overflow(x, y)
                || self.in_result_overflow(x, y);
            let on_toggle =
                self.sidebar_button_shown() && self.layout.sidebar_button.contains(x, y);
            if !in_sheet && !on_toggle {
                self.close_sidebar_sheet();
            }
        }
        if self.panels.right_sidebar.peek && !self.right_sidebar_open() {
            let in_sheet = self.layout.right_sidebar.contains(x, y);
            let on_toggle = self.right_sidebar_button_shown()
                && self.layout.right_sidebar_button.contains(x, y);
            if !in_sheet && !on_toggle {
                self.close_right_sidebar_sheet();
            }
        }

        // The sheet overlays panes and the terminal. Route its content before either can take focus.
        if self.right_sidebar_mouse_down(button, x, y) {
            return;
        }

        // The card opens its own link, not whatever happens to sit behind it.
        if matches!(
            button,
            MouseButton::Left | MouseButton::Middle | MouseButton::Right
        ) && self
            .link_tooltip_at(x, y)
            .is_some_and(|card| card.contains(x, y))
        {
            if button == MouseButton::Left
                && let Some(tip) = self.overlays.tooltip.link.take()
            {
                self.open_link_tooltip(tip);
            }
            return;
        }
        self.dismiss_tooltip();

        // 点在前台以外的窗格里：先把它换到前台，这次按下按它的位置处理。
        if let Some(pane) = self.background_pane_at(x, y)
            && self.pane_divider_at(x, y).is_none()
        {
            self.focus_pane(pane);
        }
        // 点在终端标签里不在前台的终端上：同样先换到前台。
        self.focus_terminal_pane_at(x, y);
        // 点在标签上改名字的输入框以外：名字照输入的算。
        let _ = self.layout;

        // 鼠标侧面的两个键：后退、前进。
        if self.dispatch_non_left_mouse_down(button, x, y) {
            return;
        }

        if button != MouseButton::Left {
            return;
        }

        self.reset_blink();
        self.request_redraw();

        if self.overlays.picker.property.is_some()
            && !self.layout.picker.contains(x, y)
            && !self.property_input_at(x, y)
            && !self.finish_property_picker()
        {
            return;
        }

        if self.overlays.form_dialog.is_some() {
            self.click_form_dialog(x, y);
            return;
        }
        // 设置浮层位于最上层，打开时所有点击都先交给它。
        if self.settings.open {
            self.click_settings(x, y);
            return;
        }

        // 全屏查看的图位于编辑区上层，落在其范围内的点击只由查看器处理；侧栏分隔条跨越边界，优先于灯箱。
        let target = self.target_at(x, y);
        if !matches!(target, Target::Splitter) && self.diagram_view_mouse_down(x, y) {
            return;
        }
        if self.seamless_popover_mouse_down(x, y) {
            return;
        }
        // 点在预览以外：预览的选区和焦点不要了（`click_markdown` 再拿回来）。拖预览的滚动条不算。
        let keeps_preview = matches!(
            target,
            Target::MarkdownText(_)
                | Target::TableColResize(..)
                | Target::TreeDisclosure(_)
                | Target::Scrollbar(Scrollbar::Markdown | Scrollbar::MarkdownTable, _)
        );
        if !keeps_preview && self.preview.markdown.focused {
            self.preview.markdown.focused = false;
            self.preview.markdown.selection = None;
        }
        let table_control_link = matches!(target, Target::MarkdownLink(i)
            if matches!(self.hits.control(i), Some(plinth_richtext::overlay::ControlHandle::Table { .. })));
        // 移动图片名称输入框里的光标不改变粘贴目标。
        let keep_image_prompt = matches!(target, Target::Prompt)
            && matches!(&self.bars.prompt_kind,
                crate::app::PromptKind::ImageName { table_selection: Some(sel), .. }
                if self.preview.markdown.table_selection.as_ref() == Some(sel.as_ref()));
        // 缺列单元格没有对应的源码位置，勾选任务时也要保留它的插入点。
        let keep_missing_cell = matches!(target, Target::MarkdownLink(i)
            if matches!(
                self.hits.markdown_links.get(i),
                Some((_, crate::app::hits::MarkdownHit::Task(_)))
            ) && self.selected_missing_cell().is_some());
        // The sidebar can insert into the highlighted cell even when it has no source yet.
        if !matches!(
            target,
            Target::MarkdownText(_) | Target::HeadingFold(_) | Target::RightSidebarButton
        ) && !table_control_link
            && !keep_missing_cell
            && !keep_image_prompt
            && self.preview.markdown.table_selection.is_some()
        {
            self.clear_table_selection_overlay();
            self.request_redraw();
        }
        if self.preview.base.cell_edit.is_some() && !matches!(target, Target::Base(_)) {
            let _ = self.commit_base_cell();
        }
        if !matches!(target, Target::Base(_)) {
            self.close_base_popover();
        }
        if self.focus == Focus::BaseSearch
            && !matches!(
                target,
                Target::Base(
                    crate::app::preview::base::Target::Search
                        | crate::app::preview::base::Target::SearchClear
                )
            )
        {
            self.focus = Focus::Editor;
        }

        // 点击的目标由 `target_at` 决定（与悬停同一个顺序）；只有点击才有的规则写成前面的
        // 分支：快速打开面板开着时点其他位置关掉快速打开面板，正在输入名字时点其他位置
        // 先提交名字。
        self.dispatch_mouse_target(target, x, y, native_click_count);
    }

    fn right_sidebar_mouse_down(&mut self, button: MouseButton, x: f32, y: f32) -> bool {
        if self.right_sidebar_present()
            && self.layout.right_sidebar.contains(x, y)
            && !self.settings.open
            && !self.overlays.picker.open
            && self.overlays.form_dialog.is_none()
        {
            match self.target_at(x, y) {
                Target::Scrollbar(Scrollbar::RightPanel, grab) => {
                    if button == MouseButton::Left {
                        self.dismiss_tooltip();
                        self.grab_scrollbar(Scrollbar::RightPanel, grab);
                    }
                    return true;
                }
                Target::PluginPanel(hit) => {
                    let context = self.context_button(button);
                    if button == MouseButton::Left || context {
                        // The first click outside an inline rename belongs to that field.
                        // Submitting it can change the active document or open a dialog.
                        if !self.ime.field_preedit.is_empty() {
                            return true;
                        }
                        if self.panels.name_input.is_some() {
                            self.dismiss_or_submit_name_input();
                        } else if self.terminal.rename.is_some() {
                            self.finish_terminal_rename(true);
                        } else if context {
                            if !self.finish_property_picker() {
                                return true;
                            }
                            match hit {
                                crate::app::hits::PanelHit::Tool(tool) => {
                                    self.open_context_menu(
                                        crate::app::input::context_menu::MenuTarget::SidebarToolOptions(
                                            tool,
                                        ),
                                        (x, y),
                                    );
                                }
                                crate::app::hits::PanelHit::Item(i) => {
                                    use crate::app::workspace::right_sidebar::tools::Action;
                                    match self
                                        .panels
                                        .right_sidebar
                                        .tools
                                        .rows
                                        .get(i)
                                        .map(|r| r.action.clone())
                                    {
                                        Some(Action::Open(path)) => {
                                            self.open_context_menu(
                                                crate::app::input::context_menu::MenuTarget::Tree(
                                                    Some(path),
                                                ),
                                                (x, y),
                                            );
                                        }
                                        Some(Action::Edit(field_idx)) => {
                                            self.open_property_menu(Some(field_idx), (x, y));
                                        }
                                        Some(Action::Heading(heading_idx)) => {
                                            self.open_context_menu(
                                                crate::app::input::context_menu::MenuTarget::OutlineHeading(
                                                    heading_idx,
                                                ),
                                                (x, y),
                                            );
                                        }
                                        _ => {}
                                    }
                                }
                                _ => {}
                            }
                        } else {
                            self.dismiss_tooltip();
                            use crate::app::hits::PanelHit;
                            if let PanelHit::Tool(tool) = hit {
                                self.pointer.armed_press =
                                    Some(crate::app::input::ArmedPress::SidebarTab {
                                        tool,
                                        origin: (x, y),
                                        dragging: false,
                                    });
                                self.request_redraw();
                            } else if matches!(
                                hit,
                                PanelHit::LinksFilter(_)
                                    | PanelHit::Back
                                    | PanelHit::Tree
                                    | PanelHit::Sort
                                    | PanelHit::Item(_)
                                    | PanelHit::Fold(_)
                                    | PanelHit::Action(_)
                                    | PanelHit::Panel(_)
                            ) {
                                self.pointer.armed_press =
                                    Some(crate::app::input::ArmedPress::SidebarTool(hit));
                                self.request_redraw();
                            } else {
                                self.click_plugin_panel(hit);
                            }
                        }
                    }
                    return true;
                }
                Target::Blocked => return true,
                _ => {}
            }
        } else if self.focus == Focus::RightSidebar {
            self.release_right_panel();
        }
        false
    }

    /// macOS 也用 Control 加单击打开上下文菜单。
    fn context_button(&self, button: MouseButton) -> bool {
        button == MouseButton::Right
            || (cfg!(target_os = "macos")
                && button == MouseButton::Left
                && self.pointer.modifiers.control_key())
    }

    fn dispatch_non_left_mouse_down(&mut self, button: MouseButton, x: f32, y: f32) -> bool {
        let l = self.layout;
        if matches!(button, MouseButton::Back | MouseButton::Forward) {
            if !self.settings.open && self.overlays.form_dialog.is_none() {
                self.navigate(button == MouseButton::Forward);
            }
            return true;
        }

        // 点在标签上改名字的输入框以外：名字照输入的算。
        if self.terminal.rename.is_some() && self.field_at(x, y) != Some(Focus::TerminalRename) {
            self.finish_terminal_rename(true);
        }

        // 终端网格上的中键、右键：程序要了鼠标时上报给它（左键在下面按部件分发时处理）。
        if matches!(button, MouseButton::Middle | MouseButton::Right)
            && !self.settings.open
            && self.overlays.form_dialog.is_none()
            && self.terminal_view().contains(x, y)
            && !self
                .terminal_find_bar()
                .is_some_and(|bar| bar.contains(x, y))
            && self
                .terminal
                .tab()
                .is_some_and(|t| plinth_pty::input::wants_mouse(t.modes))
            && !self.pointer.modifiers.shift_key()
        {
            self.terminal_mouse_down(x, y, button);
            return true;
        }

        // 中键在编辑区的文字上拖动时进行列选择，效果等同于 `⇧⌥` 拖动。
        if button == MouseButton::Middle
            && !self.settings.open
            && self.overlays.form_dialog.is_none()
            && !self.overlays.picker.open
            && l.text.contains(x, y)
            && self.active_shows_text()
            && self.editor.active().is_some_and(|d| d.diff.is_none())
        {
            self.start_column_drag(x, y);
            return true;
        }
        // 差异里可编辑一侧的文字上同样框出一列。
        if button == MouseButton::Middle
            && !self.settings.open
            && self.overlays.form_dialog.is_none()
            && !self.overlays.picker.open
            && self.over_diff_editable(x, y)
        {
            self.start_diff_columns(x, y);
            return true;
        }

        // 中键点终端的标签：关闭它，与编辑区的标签相同。
        if button == MouseButton::Middle
            && let Some(&hit) = self.hits.terminal.at(x, y)
            && let crate::app::terminal::HeaderHit::Tab(index)
            | crate::app::terminal::HeaderHit::Close(index) = hit
        {
            self.close_terminal_tab(index);
            return true;
        }

        if button == MouseButton::Middle {
            if !self.settings.open
                && self.overlays.form_dialog.is_none()
                && !self.overlays.picker.open
                && let Target::Tree(Some(index)) = self.target_at(x, y)
                && let Some(path) = self
                    .sidebar_tree()
                    .and_then(|ws| ws.rows().get(index))
                    .filter(|row| row.kind == plinth_editor::EntryKind::File)
                    .map(|row| row.path.clone())
                && (!self.window.standalone_doc || self.may_be_file(&path))
            {
                self.open_file_with(&path, crate::app::workspace::OpenTabOptions::NEW_TAB);
                return true;
            }
            // 标签栏的位置取自上一帧的绘制：其间可能用快捷键关闭了标签，序号可能已不存在，
            // 因此用 `get` 取文档。
            self.pointer.close_pressed = self
                .tab_at(x, y)
                .and_then(|(index, _)| self.editor.documents.get(index))
                .filter(|d| !d.is_pinned())
                .map(|d| d.id);
            return true;
        }

        if self.context_button(button) {
            // 全屏查看的图上不提供右键菜单，被遮住的预览也不响应。
            if self
                .preview
                .markdown
                .diagram
                .as_ref()
                .is_some_and(|v| v.area.contains(x, y))
            {
                return true;
            }
            if self.finish_property_picker() {
                // 应用绘制标题栏时，顶栏空白处的右键弹出系统的窗口菜单；窗口系统不支持时没有菜单。
                if self.window.controls && self.over_title_bar(x, y) {
                    if self.panels.name_input.is_some()
                        && !self.name_input_rect().is_some_and(|r| r.contains(x, y))
                    {
                        self.submit_name_input();
                    }
                    if let Some(window) = &self.window.handle {
                        let zoom = f64::from(self.zoom());
                        let at = winit::dpi::LogicalPosition::new(
                            f64::from(x) * zoom,
                            f64::from(y) * zoom,
                        );
                        window.show_window_menu(at);
                    }
                    return true;
                }
                self.context_click(x, y);
            }
            return true;
        }

        false
    }

    fn click_right_splitter(&mut self, x: f32, y: f32) {
        if self.click_count(x, y) == 2 {
            self.panels.right_sidebar.width = crate::theme::DEFAULT_RIGHT_PANEL_WIDTH;
            self.remember_right_panel_width();
            self.relayout();
            self.request_redraw();
        } else {
            self.pointer.drag = Drag::Divider(DividerDrag::RightSplitter {
                start_x: x,
                start_width: self
                    .panels
                    .right_sidebar
                    .width
                    .min(self.max_right_sidebar_width()),
            });
        }
    }

    fn dispatch_mouse_target(
        &mut self,
        target: Target,
        x: f32,
        y: f32,
        native_click_count: Option<u8>,
    ) {
        match target {
            Target::NoticeButton => {
                self.pointer.armed_press = Some(crate::app::input::ArmedPress::NoticeButton);
                self.request_redraw();
            }
            Target::Conflict(action) => {
                self.pointer.armed_press =
                    Some(crate::app::input::ArmedPress::ConflictAction(action));
                self.request_redraw();
            }
            Target::Deleted(action) => {
                self.pointer.armed_press =
                    Some(crate::app::input::ArmedPress::DeletedAction(action));
                self.request_redraw();
            }
            Target::Picker => {
                self.click_picker(x, y);
            }
            Target::Scrollbar(Scrollbar::Picker, grab) => {
                self.grab_scrollbar(Scrollbar::Picker, grab)
            }
            _ if self.overlays.picker.open => self.dismiss_picker_or_popover(),
            Target::Blocked | Target::None => {}
            Target::Scrollbar(bar @ Scrollbar::Panel, grab) => {
                self.grab_scrollbar(bar, grab);
            }
            Target::Panel(_) => {
                self.click_panel(x, y);
            }
            Target::Prompt => {
                self.focus = Focus::Prompt;
                self.click_field(x, y);
            }
            _ if self.panels.name_input.is_some() => self.dismiss_or_submit_name_input(),
            Target::Search => self.click_search(x, y),
            // 双击分隔条恢复默认宽度。
            Target::Splitter if self.click_count(x, y) == 2 => {
                self.panels.sidebar.width = self.default_sidebar_width();
                self.remember_panel_width();
                self.relayout();
                self.request_redraw();
            }
            // 从看到的宽度开始拖：记下的宽度可能比这个窗口放得下的大，否则开头一段拖了没有反应。
            Target::Splitter => {
                let most = crate::layout::sidebar_width_limit(self.layout.window.w);
                self.pointer.drag = Drag::Divider(DividerDrag::Splitter {
                    start_x: x,
                    start_width: self.panels.sidebar.width.min(most),
                });
            }
            Target::RightSplitter => self.click_right_splitter(x, y),
            Target::TreeTool(tool) => self.run_tree_tool(tool),
            Target::TreeMore => self.open_tree_tools_menu(),
            Target::ProjectName => self.open_project_menu(),
            Target::TitleMenu(index) => self.open_title_menu(index),
            Target::AppMenuButton => self.toggle_app_menu(),
            Target::SidebarButton => self.toggle_sidebar(),
            Target::PluginPanel(hit) => self.click_plugin_panel(hit),
            Target::RightSidebarButton => self.toggle_right_sidebar(),
            Target::Json(target) => self.click_json(target, x, y),
            Target::Base(target) => self.click_base(target, x, y),
            Target::NewTab => self.new_tab(),
            Target::TabList => self.open_tab_list_menu(),
            Target::Preview(mode) => self.choose_preview_mode(mode),
            Target::Browser => self.open_in_browser(),
            Target::TerminalButton => self.click_terminal_button(),
            Target::DocAction(button) => self.click_doc_action(button),
            Target::MarkdownToc(target) => self.press_toc(target),
            Target::MarkdownLink(link) if self.start_table_handle_drag(link, (x, y)) => {}
            Target::MarkdownLink(link) if self.markdown_link_is_control(link) => {
                self.open_markdown_link(link);
            }
            Target::MarkdownLink(link) => {
                if let Some(target) = self.hits.link_target(link).cloned() {
                    self.pointer.drag = Drag::Markdown(MarkdownDrag::Link {
                        version: self.hits.markdown_version,
                        target,
                        start: (x, y),
                        click_count: native_click_count,
                    });
                }
            }
            Target::TableColResize(block, col) => {
                let count = if let Some(count) = native_click_count {
                    self.pointer.last_click = None;
                    count
                } else {
                    self.click_count(x, y)
                };
                if count >= 2 {
                    self.reset_table_col_widths(block);
                } else if self.start_table_col_resize(block, col, x) {
                    self.pointer.drag = Drag::Markdown(MarkdownDrag::TableColResize {
                        click: Some((x, y)),
                    });
                }
            }
            Target::MarkdownText(_) => self.click_markdown(x, y, native_click_count),
            Target::RemoteImage(index) => self.remote_image_action(index),
            Target::SourceButton(_) => {
                if let Some(btn) = self.source_button_at(x, y) {
                    self.run_source_button(btn);
                }
            }
            Target::MarkdownImage(image) => {
                if self.markdown_live() {
                    self.click_markdown(x, y, native_click_count);
                } else {
                    self.pointer.drag = Drag::Markdown(MarkdownDrag::Image {
                        image,
                        start: (x, y),
                        click_count: native_click_count,
                    });
                }
            }
            Target::HeadingFold(idx) => {
                self.toggle_heading_fold_hit(idx);
            }
            Target::BlockHandle(idx) => {
                self.start_block_handle_press(idx, (x, y));
            }
            Target::PdfThumb(to) => self.scroll_pdf_to(to),
            Target::PdfTool(tool) => self.press_pdf_tool(tool),
            Target::Tab(index, true) => {
                if let Some(doc) = self.editor.documents.get(index) {
                    let id = doc.id;
                    if doc.is_pinned() {
                        self.pointer.armed_press =
                            Some(crate::app::input::ArmedPress::UnpinTab(id));
                        self.request_redraw();
                    } else {
                        self.pointer.close_pressed = Some(id);
                    }
                }
            }
            Target::Tab(index, false) => {
                // 双击预览标签使其成为普通标签。
                let double = self.click_count(x, y) == 2;
                self.press_tab(index, (x, y));
                if double {
                    self.keep_tab(index);
                }
            }
            Target::Scrollbar(bar, grab) => self.grab_scrollbar(bar, grab),
            Target::Minimap => self.press_minimap(y),
            Target::Crumb(index) => self.open_crumb_menu(index),
            Target::WorkspaceHistory(step) => self.step_workspace_path(step),
            Target::Status(item) => self.open_status_menu(item),
            Target::TitleBar => self.click_title_bar(x, y),
            Target::WindowControl(control) => self.pointer.control_pressed = Some(control),
            Target::ResizeEdge(direction) => self.start_resize(direction),
            Target::TreeRowAction(row, action) => {
                let path = self
                    .sidebar_tree()
                    .and_then(|ws| ws.rows().get(row))
                    .map(|e| e.path.clone());
                if let Some(ws) = self.sidebar_tree_mut()
                    && let Some(p) = path.as_deref()
                {
                    ws.select_segment(row, Some(p));
                }
                self.focus = Focus::Tree;
                match action {
                    crate::app::TreeRowAction::NewNote => self.start_new_entry(false),
                    crate::app::TreeRowAction::More => {
                        if let Some(btn_rect) = self.hits.tree_row_actions.rect_of(&(row, action)) {
                            self.open_context_menu(
                                crate::app::input::context_menu::MenuTarget::Tree(path),
                                crate::app::input::context_menu::menu_below(btn_rect),
                            );
                        }
                    }
                }
            }
            Target::Tree(_) => self.click_tree(x, y),
            Target::TreeDisclosure(row) => {
                if self.pointer.modifiers.alt_key() {
                    self.toggle_dir_recursively(row);
                } else {
                    self.set_dir_expanded(row, None);
                }
            }
            Target::Placeholder(action) => self.run_placeholder_action(action),
            Target::Suggest(row) => self.accept_suggest(row),
            Target::SelectionTool(tool) => self.run_selection_tool(tool),
            // 刷新会把「重新比较」换成三个决定按钮，连击不能顺便确认新版本。
            Target::Diff(crate::app::DiffTarget::Resolve(..))
                if native_click_count.unwrap_or_else(|| self.click_count(x, y)) > 1 => {}
            Target::Diff(target) => self.press_diff(target),
            // 按住 `⌥` 点击最近的目录时在新窗口中打开，与项目菜单中 `⌥` 的含义保持统一。
            Target::Start(crate::app::StartAction::Recent(i))
                if self.pointer.modifiers.alt_key() =>
            {
                self.open_recent_in_new_window(i);
            }
            Target::Start(action) => self.run_start_action(action),
            Target::Sticky(row) => self.click_sticky(row, x),
            Target::Folded(line) => self.click_folded(line),
            Target::LongLine(line) => {
                self.focus = Focus::Editor;
                self.show_whole_line(line);
            }
            Target::SourceTableAction(crate::app::hits::SourceTableAction::Align) => {
                self.focus = Focus::Editor;
                self.format_markdown_source_table();
            }
            Target::SourceFenceAction(crate::app::hits::SourceFenceAction::Copy(open_line)) => {
                self.copy_source_fence(open_line);
            }
            Target::SourceFenceAction(crate::app::hits::SourceFenceAction::PreviewMermaid(
                open_line,
            )) => {
                self.preview_source_mermaid(open_line);
            }
            Target::SourceTask(pos) => {
                self.focus = Focus::Editor;
                self.toggle_source_task(pos);
            }
            // 行号栏：点折叠箭头折叠或展开，点行号选中整行（由编辑区处理）。
            Target::Gutter => match self.fold_at(x, y) {
                Some(line) => self.click_fold(line),
                None => self.click_editor(x, y),
            },
            Target::Editor => self.click_editor(x, y),
            Target::Picture => self.click_picture(x, y),
            Target::Terminal => {
                if self.terminal_view().contains(x, y) {
                    self.terminal_mouse_down(x, y, MouseButton::Left);
                } else {
                    self.focus = Focus::Terminal;
                    self.reset_blink();
                    self.request_redraw();
                }
            }
            Target::TerminalBlock(_) => self.terminal_mouse_down(x, y, MouseButton::Left),
            Target::TerminalHeader(_) if self.field_at(x, y) == Some(Focus::TerminalRename) => {
                self.focus = Focus::TerminalRename;
                self.click_field(x, y);
                self.request_redraw();
            }
            Target::TerminalHeader(_) if self.field_at(x, y) == Some(Focus::TerminalFind) => {
                self.focus = Focus::TerminalFind;
                self.click_field(x, y);
                self.request_redraw();
            }
            Target::TerminalHeader(crate::app::terminal::HeaderHit::Find(part)) => {
                self.press_terminal_find(part);
            }
            Target::TerminalHeader(hit) => self.click_terminal_header(hit, x, y),
            Target::PaneDivider(index) if self.click_count(x, y) >= 2 => {
                self.reset_pane_divider(index);
            }
            Target::PaneDivider(index) => {
                self.pointer.drag = Drag::Divider(DividerDrag::Pane { index });
            }
            // 双击分隔线恢复为左右各占一半，单击按住开始拖动。
            Target::SplitDivider if self.click_count(x, y) >= 2 => {
                self.preview.split_share = None;
                self.relayout();
                self.request_redraw();
            }
            Target::SplitDivider => {
                self.pointer.drag = Drag::Divider(DividerDrag::Split {
                    start_x: x,
                    start_left: self.layout.editor.w,
                });
            }
            Target::TerminalDivider => {
                // 最大化、还原途中按下时停在终点，从当前大小开始拖。
                self.terminal.grow = None;
                let l = self.layout.terminal;
                let (start, size) = if self.terminal_drawn_right() {
                    (x, l.w)
                } else {
                    (y, l.h)
                };
                self.pointer.drag = Drag::Divider(DividerDrag::Terminal { start, size });
                self.terminal_dragging(true);
            }
        }
    }

    /// 点在查找条上：点按钮时焦点留在原来的输入框里；点在第二行时编辑替换文字。
    fn click_search(&mut self, x: f32, y: f32) {
        let search = self.layout.search;
        match SearchParts::new(search).button_at(x, y) {
            Some(button) => {
                if !matches!(self.focus, Focus::Search | Focus::Replace) {
                    self.focus = Focus::Search;
                }
                self.press_search_button(button);
            }
            None => {
                self.focus = if y >= search.y + BAR_HEIGHT {
                    Focus::Replace
                } else {
                    Focus::Search
                };
                self.click_field(x, y);
            }
        }
    }

    /// 处理终端标签栏与结束提示栏按钮的左键按下。
    fn click_terminal_header(&mut self, hit: crate::app::terminal::HeaderHit, x: f32, y: f32) {
        use crate::app::terminal::HeaderHit;
        self.focus = Focus::Terminal;
        match hit {
            // 双击标签重命名。
            HeaderHit::Tab(i) if self.click_count(x, y) == 2 => {
                self.activate_terminal_tab(i);
                self.open_terminal_rename(i);
            }
            HeaderHit::Tab(i) => {
                let at = self.terminal.strip.along((x, y));
                self.press_terminal_tab(i, at);
            }
            HeaderHit::Close(i) => {
                if let Some(tab) = self.terminal.tabs.get(i) {
                    self.pointer.armed_press =
                        Some(crate::app::input::ArmedPress::TerminalTabClose(tab.id));
                    self.request_redraw();
                }
            }
            HeaderHit::New => self.new_terminal_tab(),
            HeaderHit::ShellMenu => self.open_terminal_shell_menu(),
            HeaderHit::Restart => self.request_terminal_restart(),
            HeaderHit::Position => self.toggle_terminal_position(),
            HeaderHit::Maximize => self.toggle_terminal_maximized(),
            HeaderHit::Hide => self.click_terminal_button(),
            HeaderHit::Find(_) => {}
        }
    }
}
