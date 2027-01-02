//! 鼠标移动：悬停、各类拖动，以及拖选文字时的边缘自动滚动。

use super::*;

use crate::app::ScrollTarget;
use crate::app::scroll::set_scroll_line;
use crate::app::{DividerDrag, EditorDrag, MarkdownDrag, PreviewDrag, SettingsDrag, TerminalDrag};
use crate::app::{EditorHover, OverlayHover};
use crate::layout::APP_SCROLLBAR;

impl App {
    /// 是否有非全屏查看器的拖动正在进行（分隔条、滚动条、文件树、标签、终端标签或外部拖入）。
    pub(crate) fn has_active_drag(&self) -> bool {
        self.has_pending_or_active_drag()
    }

    /// 活跃拖拽期间清理与拖拽无关的悬停浮层与手柄状态，防止扫过编辑区时误弹工具条。
    fn suspend_ambient_hover(&mut self) {
        let block_changed = self.preview.markdown.blocks.hover_unit.take().is_some()
            || self.preview.markdown.blocks.hover_on_handle
            || self.preview.markdown.blocks.hover_shown;
        self.preview.markdown.blocks.hover_on_handle = false;
        self.preview.markdown.blocks.hover_since = None;
        self.preview.markdown.blocks.hover_shown = false;
        let link_changed = self.preview.markdown.link_hover.take().is_some();
        let tools_changed = self.pointer.hover_tools.take().is_some();
        if block_changed || link_changed || tools_changed {
            self.request_redraw();
        }
        self.dismiss_tooltip();
    }

    /// 按下滚动条 `bar`，抓住滑块 `grab` 处开始拖；点在轨道上时滑块立即跳到鼠标处，
    /// 无需等待鼠标移动。
    pub(super) fn grab_scrollbar(&mut self, bar: Scrollbar, grab: f32) {
        self.settle_glides();
        self.pointer.drag_scroll_restore = match bar {
            Scrollbar::ExtensionDetail => {
                Some((bar, f64::from(self.settings.extension_detail_scroll)))
            }
            Scrollbar::Settings => Some((bar, f64::from(self.settings.scroll))),
            Scrollbar::Terminal => self.terminal.tab().map(|t| (bar, t.scroll as f64)),
            Scrollbar::Tree => self
                .pane_scroll(ScrollTarget::Tree)
                .map(|s| (bar, f64::from(s))),
            Scrollbar::Panel => self
                .pane_scroll(ScrollTarget::Results)
                .map(|s| (bar, f64::from(s))),
            Scrollbar::RightPanel => {
                Some((bar, f64::from(self.panels.right_sidebar.plugin.scroll)))
            }
            Scrollbar::Markdown => self
                .pane_scroll(ScrollTarget::Markdown)
                .map(|s| (bar, f64::from(s))),
            Scrollbar::MarkdownToc => Some((bar, self.preview.markdown.toc.shift_rows() as f64)),
            Scrollbar::Picker => self
                .pane_scroll(ScrollTarget::Picker)
                .map(|s| (bar, f64::from(s))),
            Scrollbar::Pdf => self
                .pane_scroll(ScrollTarget::Pdf)
                .map(|s| (bar, f64::from(s))),
            Scrollbar::Editor => self.editor.active().map(|d| {
                (
                    bar,
                    f64::from(self.pane_scroll(ScrollTarget::Editor(d.id)).unwrap_or(0.0)),
                )
            }),
            _ => None,
        };
        self.begin_exclusive_drag(drag_session::ActiveDragKind::Pointer);
        self.pointer.drag = Drag::Editor(EditorDrag::Scrollbar { bar, grab });
        let (x, y) = self.pointer.mouse;
        self.on_mouse_move(x, y);
    }

    /// 拖动设置页滚动条的滑块到纵坐标 `y`；`grab` 为按下点相对滑块上沿的距离。
    fn drag_settings_scrollbar(&mut self, bar: Scrollbar, y: f32, grab: f32) {
        let (area, max) = if bar == Scrollbar::ExtensionDetail {
            let ext = self.extensions_layout_in(&self.settings_layout());
            let Some(area) = ext.detail else {
                return;
            };
            (area, ext.detail_max)
        } else {
            self.settings_scroll_area()
        };
        let Some(thumb) = settings_thumb(area, 0.0, max) else {
            return;
        };
        let track = settings_track(area);
        let offset = scroll_for_thumb(track.y, track.h, thumb.h, y, grab, max);
        if bar == Scrollbar::ExtensionDetail {
            self.settings.extension_detail_scroll = offset;
        } else {
            self.settings.scroll = offset;
        }
        self.settings.scrolled_at = Some(Instant::now());
        self.request_redraw();
    }

    /// 记录鼠标所在的 Markdown 预览代码块和表格悬停控件。
    pub(in crate::app) fn track_code_hover(&mut self, x: f32, y: f32) {
        let code = (self.hits.markdown_codes.iter()).position(|r| r.contains(x, y));
        if code != self.preview.markdown.code_hover {
            self.preview.markdown.code_hover = code;
            self.request_redraw();
        }
        let table =
            (self.markdown_live() && self.overlays.context_menu.is_none() && !self.dragging())
                .then(|| {
                    crate::app::preview::markdown::table::hover_at(
                        &self.hits.markdown_tables,
                        self.preview.markdown.area,
                        x,
                        y,
                    )
                })
                .flatten();
        if table != self.preview.markdown.table_hover {
            self.preview.markdown.table_hover = table;
            self.request_redraw();
        }
        let src_hover = self.source_target_hovered(x, y).map(|t| t.range);
        if src_hover != self.preview.markdown.source_hover {
            self.preview.markdown.source_hover = src_hover;
            self.request_redraw();
        }
    }

    /// 处理鼠标移动到窗口坐标 (`x`, `y`)（逻辑像素）：更新悬停、指针样式和进行中的拖动。
    pub(in crate::app) fn on_mouse_move(&mut self, x: f32, y: f32) {
        self.panes.dropped_into = None;
        let prev_pointer = self.pointer.cursor_inside.then_some(self.pointer.mouse);
        let modality_flipped = self.pointer.modality != crate::ui::InputModality::Mouse;
        if prev_pointer != Some((x, y)) && self.diff.review_focus.take().is_some() {
            self.request_redraw();
        }
        self.pointer.cursor_inside = true;
        self.pointer.modality = crate::ui::InputModality::Mouse;
        let prev_top = self.pointer.mouse.1 <= TOP_BAR_END + 12.0;
        let prev_header_tools = self.closed_header_tools_present();
        let prev_terminal_hover = self.terminal_button_present();
        let prev_sidebar_locate = self.sidebar_locate_present();
        self.pointer.mouse = (x, y);
        if self.markdown_layout_guides()
            && (self.preview.markdown.area.contains(x, y)
                || prev_pointer.is_some_and(|(px, py)| self.preview.markdown.area.contains(px, py)))
        {
            self.request_redraw();
        }
        if self.markdown_focus() && (y <= TOP_BAR_END + 12.0) != prev_top {
            self.request_redraw();
        }
        let header_changed = self.closed_header_tools_present() != prev_header_tools
            || self.terminal_button_present() != prev_terminal_hover;
        if header_changed {
            self.track_modules();
            self.pointer.header_hit = None;
        }
        // 指针可能先经过空白处触发动画，随后才移到按钮上。
        if header_changed || prev_pointer != Some((x, y)) {
            self.track_header_hit(x, y);
        }
        if header_changed {
            self.relayout();
            self.request_redraw();
        } else if self.sidebar_locate_present() != prev_sidebar_locate {
            self.track_modules();
            self.request_redraw();
        }
        if let Some(crate::app::input::ArmedPress::SidebarTab {
            origin, dragging, ..
        }) = &mut self.pointer.armed_press
            && (*dragging || drag_session::exceeded_drag_threshold(*origin, (x, y)))
        {
            *dragging = true;
            self.dismiss_tooltip();
            self.request_redraw();
            return;
        }
        self.update_scrollbar_hover(x, y);
        self.track_pdf_tools(x, y);

        // 鼠标离开顶栏时解除关闭标签期间锁定的宽度，标签重新排布。
        if y >= self.layout.top_bar.bottom().max(TOP_BAR_END)
            && self.tabs.width_lock.take().is_some()
        {
            self.request_redraw();
        }

        // 窗口内的提示框和菜单位于最上层，打开期间只有它们响应悬停。
        if self.alert_mouse_move(prev_pointer, (x, y), modality_flipped)
            || self.popup_mouse_move(x, y)
        {
            return;
        }
        // 对话框和设置浮层覆盖整个窗口：下方的按钮和文件树不响应悬停，只判断浮层内的各部分。
        if self.overlays.form_dialog.is_some() {
            self.hover_form_dialog(prev_pointer, (x, y), modality_flipped);
            return;
        }
        if self.settings.open {
            self.on_mouse_move_settings(x, y, modality_flipped);
            return;
        }

        if !self.has_active_drag()
            && self.preview.markdown.suggest.code_badge.is_some()
            && self.hits.suggest_card().is_some_and(|r| r.contains(x, y))
        {
            let hover = self.hover_here(x, y);
            self.set_hover(hover);
            self.update_cursor_icon();
            return;
        }

        // 鼠标位于全屏查看的图上或正在拖动图时，被遮住的部件不响应悬停；
        // 正在拖动侧栏分隔条、滚动条、标签等外部部件时不截断拖动。
        if !self.has_active_drag() && self.diagram_view_mouse_move(x, y) {
            return;
        }

        if self.panels.tree.drag.is_some() {
            self.drag_tree_item(x, y);
        }
        if self.tabs.drag.is_some() {
            self.drag_tab((x, y));
        }
        self.drag_terminal_tab(self.terminal.strip.along((x, y)));

        if !self.dragging() {
            let over_toc = self.preview.markdown.area.contains(x, y)
                && self.hits.markdown_toc.at(x, y).is_some();
            if over_toc {
                if self.preview.markdown.hover_heading_fold.take().is_some()
                    || self.preview.markdown.hover_heading_row.take().is_some()
                {
                    self.request_redraw();
                }
            } else {
                self.update_heading_fold_hover(x, y);
                self.update_block_hover(x, y);
                self.update_seamless_link_hover(x, y);
            }
            self.update_status_floating_hover(x, y);
        } else {
            self.suspend_ambient_hover();
        }
        let hover = self.hover_here(x, y);
        if self.state.quick_search_preview
            && self.product_search_shows_preview()
            && !self.dragging()
            && prev_pointer != Some((x, y))
            && !self.overlays.picker.has_open_popover()
            && let Hover::Overlay(OverlayHover::PickerRow(row)) = hover
            && row < self.overlays.picker.hits.len()
            && self.overlays.picker.selected != row
        {
            self.overlays.picker.select_quick_row(row);
            self.overlays.picker.armed_confirm = None;
            self.overlays.picker.default = None;
            if self.picker_backdrop_eligible() {
                self.request_overlay_redraw();
            } else {
                self.request_redraw();
            }
        }
        self.set_hover(hover);
        let next_gutter_line = (self.pointer.hover == Hover::Editor(EditorHover::Gutter))
            .then(|| {
                let doc = self.editor.active()?;
                let row = self.editor_row_at(doc, y);
                (row < doc.row_count()).then(|| doc.line_of_row(row))
            })
            .flatten();
        if next_gutter_line != self.motion.gutter_hover_line {
            self.motion.gutter_hover_line = next_gutter_line;
            self.request_redraw();
        }
        let next_fence = if self.writing_markdown_source() && self.layout.editor.contains(x, y) {
            self.hits
                .source_fence_actions
                .at(x, y)
                .map(|a| a.open_line())
                .or_else(|| self.hits.source_fence_blocks.at(x, y).copied())
        } else {
            None
        };
        if next_fence != self.motion.source_hover_fence {
            self.motion.source_hover_fence = next_fence;
            self.request_redraw();
        }
        let next_focus_line =
            if self.markdown_focus() && self.active_shows_text() && self.layout.text.contains(x, y)
            {
                self.editor.active().and_then(|doc| {
                    let row = self.editor_row_at(doc, y);
                    (row < doc.row_count()).then(|| doc.line_of_row(row))
                })
            } else {
                None
            };
        if next_focus_line != self.motion.focus_hover_line {
            self.motion.focus_hover_line = next_focus_line;
            self.request_redraw();
        }
        let next_hover_pos = if self.writing_markdown_source()
            && !self.has_active_drag()
            && self.layout.text.contains(x, y)
        {
            self.pos_at(x, y).and_then(|pos| {
                let doc = self.editor.active()?;
                let (line, col) = doc.text().pos_to_line_col(pos);
                let slice = doc
                    .text()
                    .line_prefix(line, plinth_core::text::MAX_LINE_BYTES);
                slice
                    .slice()
                    .chars()
                    .any(|c| matches!(c, '[' | '!'))
                    .then_some((line, col))
            })
        } else {
            None
        };
        if next_hover_pos != self.motion.source_hover_pos {
            let had = self.motion.source_hover_pos.is_some();
            self.motion.source_hover_pos = next_hover_pos;
            if had || next_hover_pos.is_some() {
                self.request_redraw();
            }
        }
        self.track_tree_segment();
        if self.terminal.link.is_some() || self.layout.terminal.contains(x, y) {
            self.update_terminal_link();
        }
        self.update_cursor_icon();

        self.update_active_drag(x, y);
        if self.has_active_drag() {
            self.discard_displaced_composition();
        }
    }

    fn on_mouse_move_settings(&mut self, x: f32, y: f32, modality_flipped: bool) {
        // 拖动滚动条时下方的设置项不高亮；滑块在拖动和悬停时加深颜色。
        let dragging = match self.pointer.drag {
            Drag::Editor(EditorDrag::Scrollbar {
                bar: bar @ (Scrollbar::Settings | Scrollbar::ExtensionDetail),
                grab,
            }) => {
                self.drag_settings_scrollbar(bar, y, grab);
                true
            }
            Drag::Settings(SettingsDrag::FontChain {
                from,
                start,
                active,
            }) => {
                if !active && drag_session::exceeded_drag_threshold(start, (x, y)) {
                    self.pointer.drag = Drag::Settings(SettingsDrag::FontChain {
                        from,
                        start,
                        active: true,
                    });
                }
                if let Some(layout) = self.settings_layout().font_subpage_layout
                    && let Some(sub) = self.settings.font_subpage_mut()
                {
                    let r = layout.chain_card;
                    if layout.drop_index(x, y).is_some() {
                        let dy = if y < r.y + 10. {
                            -8.
                        } else if y > r.bottom() - 10. {
                            8.
                        } else {
                            0.
                        };
                        sub.chain_scroll =
                            (layout.chain_offset + dy).clamp(0., layout.chain_max_scroll);
                    }
                }
                self.request_redraw();
                true
            }
            Drag::Settings(SettingsDrag::Card { grab }) => {
                self.drag_settings_card(x, y, grab);
                true
            }
            Drag::Settings(SettingsDrag::SidebarTransparency { track, .. }) => {
                self.drag_sidebar_transparency(track, x);
                true
            }
            Drag::Settings(SettingsDrag::Slider { setting, track, .. }) => {
                self.drag_setting_slider(setting, track, x);
                true
            }
            Drag::Settings(SettingsDrag::StudioColorPicker { channel, rect }) => {
                self.theme_studio_picker_drag(channel, rect, x, y);
                true
            }
            _ => false,
        };
        let (part, on_bar) = if dragging {
            let on_bar = matches!(
                self.pointer.drag,
                Drag::Editor(EditorDrag::Scrollbar {
                    bar: Scrollbar::Settings | Scrollbar::ExtensionDetail,
                    ..
                })
            );
            (None, on_bar)
        } else {
            let layout = self.settings_layout();
            let part = self.settings_part_in(&layout, x, y);
            self.track_preview_hover(&layout, part);
            if modality_flipped {
                self.request_overlay_redraw();
            }
            let on_bar = part.is_none() && self.settings_scrollbar_in(&layout, x, y).is_some();
            (part, on_bar)
        };
        if part != self.settings.hover {
            self.preview_colorway(part);
            self.settings.hover = part;
            self.request_redraw();
        } else if !dragging
            && !self.settings_searching()
            && self.settings.selected.page() == Some(crate::layout::SettingsPage::About)
            && self.clock(std::time::Duration::from_millis(1)).is_some()
        {
            // 「关于」页小隙眼神实时跟随鼠标位置，无空闲计时器开销。
            self.request_redraw();
        }
        self.set_hover(if on_bar {
            Hover::Editor(EditorHover::Scrollbar(Scrollbar::Settings))
        } else {
            Hover::None
        });

        if dragging {
            self.update_cursor_icon();
        } else {
            self.update_settings_cursor(part);
        }

        if self.pointer.drag == Drag::Editor(EditorDrag::Field)
            && let Some(field) = self.focused_field()
        {
            let pos = field.view.position_at_point(x, y);
            field.set_caret(pos, true);
            self.request_redraw();
        }
    }

    fn drag_right_splitter(&mut self, start_width: f32, delta: f32) {
        let width = start_width + delta;
        if width < MIN_RIGHT_PANEL_WIDTH / 2.0 {
            if self.panels.right_sidebar.visible {
                self.panels.right_sidebar.width = start_width;
                self.set_right_sidebar(false);
            }
            return;
        }
        self.panels.right_sidebar.width =
            width.clamp(MIN_RIGHT_PANEL_WIDTH, self.max_right_sidebar_width());
        if self.panels.right_sidebar.visible {
            self.relayout();
            self.request_redraw();
        } else {
            self.set_right_sidebar(true);
        }
    }

    fn update_active_drag(&mut self, x: f32, y: f32) {
        match self.pointer.drag {
            Drag::Preview(PreviewDrag::Picture { at }) => self.drag_picture(x, y, at),
            Drag::Preview(PreviewDrag::Json { at }) => self.drag_json((x, y), at),
            Drag::Terminal(TerminalDrag::Select) | Drag::Terminal(TerminalDrag::Mouse(_)) => {
                self.terminal_mouse_drag(x, y)
            }
            Drag::None if !self.dragging() && self.layout.terminal.contains(x, y) => {
                self.terminal_mouse_hover(x, y)
            }
            Drag::Editor(EditorDrag::Select { by_word, origin }) => {
                self.drag_select(x, y, by_word, origin)
            }
            Drag::Editor(EditorDrag::SelectLine { line }) => self.drag_select_line(x, y, line),
            Drag::Editor(EditorDrag::Columns { anchor }) => self.drag_columns(x, y, anchor),
            Drag::Editor(EditorDrag::AddSelect { origin }) => self.drag_add_selection(x, y, origin),
            Drag::Preview(PreviewDrag::DiffSelect { unit, origin, add }) => {
                self.drag_diff_select(x, y, unit, origin, add);
            }
            Drag::Preview(PreviewDrag::DiffColumns { anchor }) => {
                self.drag_diff_columns(x, y, anchor)
            }
            Drag::Preview(PreviewDrag::DiffSelectRead { side, unit, origin }) => {
                self.drag_diff_select_read(x, y, side, unit, origin);
            }
            Drag::Divider(DividerDrag::Splitter {
                start_x,
                start_width,
            }) => {
                // 宽度拖到最小宽度的一半以下时收起侧栏，拖回该阈值以上时重新打开。
                // 收起时宽度恢复为拖动前的值，之后用 `⌘B` 打开时仍为拖动前的宽度。
                let width = start_width + x - start_x;
                if width < MIN_PANEL_WIDTH / 2.0 {
                    if self.panels.sidebar.visible {
                        self.panels.sidebar.width = start_width;
                        self.set_sidebar(false);
                        if self.focus_in_sidebar() {
                            self.focus = Focus::Editor;
                        }
                    }
                    return;
                }
                let max = crate::layout::sidebar_width_limit(self.layout.window.w);
                self.panels.sidebar.width = width.clamp(MIN_PANEL_WIDTH, max);
                if self.panels.sidebar.visible {
                    self.relayout();
                    self.request_redraw();
                } else {
                    self.set_sidebar(true);
                }
            }
            Drag::Divider(DividerDrag::RightSplitter {
                start_x,
                start_width,
            }) => {
                self.drag_right_splitter(start_width, start_x - x);
            }
            Drag::Divider(DividerDrag::Terminal { start, size }) => {
                // 向上（面板在右侧时向左）拖动使面板变大；按排版允许的范围限制后再记录，
                // 使记录的尺寸等于绘制的尺寸。拖过编辑区最小尺寸的一半时吸附为最大化，往回拖
                // 又松开吸附，从最大的平常尺寸接着拖。
                let right = self.terminal_drawn_right();
                let wanted = if right {
                    size - (x - start)
                } else {
                    size - (y - start)
                };
                let keep = if right {
                    crate::app::terminal::EDITOR_MIN_WIDTH
                } else {
                    crate::app::terminal::EDITOR_MIN
                };
                // 按平常的大小量一次，量的时候不算正在进行的吸附过渡。
                let was = self.terminal.maximized;
                let grow = self.terminal.grow.take();
                self.terminal.maximized = false;
                if right {
                    self.terminal.width = wanted;
                } else {
                    self.terminal.height = wanted;
                }
                self.relayout();
                let drawn = if right {
                    self.layout.terminal.w
                } else {
                    self.layout.terminal.h
                };
                if right {
                    self.terminal.width = drawn;
                } else {
                    self.terminal.height = drawn;
                }
                // 吸附、松开吸附时和 ⌘⇧↩ 一样过渡；状态不变时接着原来的过渡。
                let snap = drawn > 0.0 && wanted - drawn > keep / 2.0;
                self.terminal.maximized = snap;
                self.terminal.grow = grow;
                if snap != was {
                    self.start_terminal_grow();
                }
                self.relayout();
                self.request_redraw();
            }
            Drag::Divider(DividerDrag::Pane { index }) => self.drag_pane_divider(index, (x, y)),
            Drag::Divider(DividerDrag::Split {
                start_x,
                start_left,
            }) => {
                // 比例按分栏前编辑区的总宽度计算，排版时再限制在两侧的最小宽度之间。
                let total = self.layout.editor.w + self.layout.split.w + 1.0;
                if total > 0.0 {
                    let left = start_left + (x - start_x);
                    self.preview.split_share = Some((left / total).clamp(0.0, 1.0));
                    self.relayout();
                    self.request_redraw();
                }
            }
            Drag::Editor(EditorDrag::Scrollbar {
                bar: bar @ (Scrollbar::Tree | Scrollbar::Panel | Scrollbar::Markdown),
                grab,
            }) => {
                let (target, view) = match bar {
                    Scrollbar::Tree => (ScrollTarget::Tree, self.sidebar_viewport()),
                    Scrollbar::Panel => (ScrollTarget::Results, self.results_viewport()),
                    _ => (ScrollTarget::Markdown, self.markdown_viewport()),
                };
                if let Some(to) = view.drag_to(APP_SCROLLBAR, y, grab) {
                    self.set_pane_scroll(target, to);
                    self.request_redraw();
                }
            }
            Drag::Editor(EditorDrag::Scrollbar {
                bar: Scrollbar::RightPanel,
                grab,
            }) => {
                if let Some((track, content)) = self.hits.panel.scrollbar
                    && let Some(thumb) = scrollbar_thumb(track, 0.0, content)
                {
                    let max = (content - track.h).max(0.0);
                    let next = scroll_for_thumb(track.y, track.h, thumb.h, y, grab, max);
                    self.panels.right_sidebar.plugin.scroll = next;
                    self.panels.right_sidebar.plugin.reveal = false;
                    self.hits.panel.keyboard = None;
                    self.request_redraw();
                }
            }
            Drag::Editor(EditorDrag::Scrollbar {
                bar: Scrollbar::Picker,
                grab,
            }) => {
                if let Some((list, content)) = self.picker_scrollbar()
                    && let Some(thumb) = scrollbar_thumb(list, 0.0, content)
                {
                    self.overlays.picker.scroll =
                        scroll_for_thumb(list.y, list.h, thumb.h, y, grab, content - list.h);
                }
                self.request_redraw();
            }
            Drag::Editor(EditorDrag::Scrollbar {
                bar: Scrollbar::Terminal,
                grab,
            }) => self.drag_terminal_scrollbar(y, grab),
            Drag::Editor(EditorDrag::Scrollbar {
                bar: Scrollbar::MarkdownTable,
                grab,
            }) => self.drag_markdown_table_scrollbar(x, grab),
            Drag::Editor(EditorDrag::Scrollbar {
                bar: Scrollbar::MarkdownToc,
                grab,
            }) => self.drag_toc_scrollbar(y, grab),
            Drag::Editor(EditorDrag::Scrollbar {
                bar: bar @ (Scrollbar::Table | Scrollbar::TableHorizontal),
                grab,
            }) => self.drag_table_scrollbar(bar == Scrollbar::TableHorizontal, (x, y), grab),
            Drag::Editor(EditorDrag::Scrollbar {
                bar: bar @ (Scrollbar::Base | Scrollbar::BaseHorizontal),
                grab,
            }) => self.drag_base_scrollbar(bar == Scrollbar::BaseHorizontal, (x, y), grab),
            Drag::Editor(EditorDrag::Scrollbar {
                bar: Scrollbar::PdfStrip,
                grab,
            }) => {
                let (strip, content) = (self.preview.pdf.strip, self.preview.pdf.strip_height);
                if let Some(thumb) = scrollbar_thumb(strip, 0.0, content) {
                    let max = (content - strip.h).max(0.0);
                    self.preview.pdf.strip_scroll =
                        scroll_for_thumb(strip.y, strip.h, thumb.h, y, grab, max);
                    self.request_redraw();
                }
            }
            Drag::Editor(EditorDrag::Scrollbar {
                bar: Scrollbar::Pdf,
                grab,
            }) => {
                let area = self.preview.pdf.area;
                if let Some(thumb) = scrollbar_thumb(area, 0.0, self.preview.pdf.height) {
                    let max = self.preview.pdf.max_scroll();
                    self.preview.pdf.scroll =
                        scroll_for_thumb(area.y, area.h, thumb.h, y, grab, max);
                    self.request_redraw();
                }
            }
            Drag::Editor(EditorDrag::Scrollbar {
                bar: Scrollbar::Editor,
                grab,
            }) => {
                let track = self.scroll_track();
                let max = self.max_scroll_line();

                if let Some(thumb) = scrollbar_thumb(track, 0.0, self.content_height())
                    && let Some(doc) = self.editor.active_mut()
                {
                    let at = scroll_for_thumb(track.y, track.h, thumb.h, y, grab, 1.0);
                    set_scroll_line(doc, f64::from(at) * max);
                }

                self.request_redraw();
            }
            Drag::Editor(EditorDrag::Scrollbar {
                bar: Scrollbar::EditorHorizontal,
                grab,
            }) => {
                let track = self.text_hscroll_track();
                let content = self.text_content_w;
                if let Some(doc) = self.editor.active_mut()
                    && let Some(thumb) = hscrollbar_thumb(track, doc.scroll_x, content)
                {
                    let max = content - track.w;
                    doc.scroll_x = scroll_for_thumb(track.x, track.w, thumb.w, x, grab, max);
                }
                self.request_redraw();
            }
            Drag::Editor(EditorDrag::Scrollbar {
                bar: bar @ (Scrollbar::DiffLeftHorizontal | Scrollbar::DiffRightHorizontal),
                grab,
            }) => {
                let side = usize::from(bar == Scrollbar::DiffRightHorizontal);
                if let Some(bars) = self.diff_hscroll()
                    && let Some((track, thumb)) = bars.thumb(side, 0.0)
                    && let Some(doc) = self.editor.active_mut()
                {
                    doc.scroll_x = scroll_for_thumb(track.x, track.w, thumb.w, x, grab, bars.max);
                }
                self.request_redraw();
            }
            // 设置浮层打开时已在前面的分支处理，不会执行到此处。
            Drag::Editor(EditorDrag::Scrollbar {
                bar: Scrollbar::Settings | Scrollbar::ExtensionDetail,
                ..
            }) => {}
            Drag::Editor(EditorDrag::Minimap { from, scroll }) => {
                self.drag_minimap(y, from, scroll)
            }
            Drag::Markdown(_) => self.update_markdown_drag(x, y),
            Drag::Preview(PreviewDrag::BaseColumn {
                col_idx,
                start_x,
                start_w,
            }) => {
                if (x - start_x).abs() >= drag_session::DRAG_THRESHOLD {
                    self.drag_base_col_resize(col_idx, start_x, start_w, x);
                }
            }
            Drag::Editor(EditorDrag::Field) => {
                if let Some(field) = self.focused_field() {
                    let pos = field.view.position_at_point(x, y);
                    field.set_caret(pos, true);
                }

                self.request_redraw();
            }
            // 设置卡片在上面设置浮层打开时的分支中拖动；浮层已关闭时不再处理。
            Drag::None
            | Drag::Settings(SettingsDrag::FontChain { .. })
            | Drag::Settings(SettingsDrag::Card { .. })
            | Drag::Settings(SettingsDrag::SidebarTransparency { .. })
            | Drag::Settings(SettingsDrag::Slider { .. })
            | Drag::Settings(SettingsDrag::StudioColorPicker { .. }) => {}
        }
    }

    fn update_markdown_drag(&mut self, x: f32, y: f32) {
        match self.pointer.drag {
            Drag::Markdown(MarkdownDrag::Text) => self.drag_markdown(x, y),
            Drag::Markdown(MarkdownDrag::Link {
                start, click_count, ..
            })
            | Drag::Markdown(MarkdownDrag::Image {
                start, click_count, ..
            }) => {
                if drag_session::exceeded_drag_threshold(start, (x, y)) {
                    self.click_markdown(start.0, start.1, click_count);
                    self.drag_markdown(x, y);
                }
            }
            Drag::Markdown(MarkdownDrag::TableColResize { click }) => {
                if click.is_none_or(|start| drag_session::exceeded_drag_threshold(start, (x, y))) {
                    self.pointer.drag =
                        Drag::Markdown(MarkdownDrag::TableColResize { click: None });
                    self.drag_table_col_resize(x);
                }
            }
            Drag::Markdown(MarkdownDrag::TableCells) => self.drag_table(x, y),
            Drag::Markdown(MarkdownDrag::TableHandle) => self.drag_table_handle(x, y),
            Drag::Markdown(MarkdownDrag::BlockHandle) => self.drag_block_handle(x, y),
            Drag::Markdown(MarkdownDrag::MarginMarquee) => self.drag_margin_marquee(x, y),
            _ => {}
        }
    }

    /// 处理拖选：鼠标拖到编辑区上下边缘之外时自动滚动。
    ///
    /// `by_word` 为 `true` 时按词扩展选区；`origin` 为拖选起始范围的起点和终点（字符偏移）。
    fn drag_select(&mut self, x: f32, y: f32, by_word: bool, origin: (usize, usize)) {
        let t = self.layout.text;
        let scrolled = self.scroll_while_dragging(Some(x), y);

        if let Some(pos) = self.pos_at(
            x.clamp(t.x, t.right()),
            y.clamp(t.y, (t.bottom() - 1.0).max(t.y)),
        ) && let Some(doc) = self.editor.active_mut()
        {
            doc.selection = if !by_word {
                Selection::new(origin.0, pos)
            } else if pos < origin.0 {
                Selection::new(origin.1, movement::word_at(doc.text(), pos).0)
            } else {
                Selection::new(origin.0, movement::word_at(doc.text(), pos).1)
            };
        }

        // 只有拖出边缘并随之滚动时，才需要重新计算横向可滚动的范围
        // （需要测量所有可见行的宽度）。
        if scrolled {
            self.clamp_scroll();
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// 拖选时鼠标位于编辑区边缘之外，按超出的距离滚动；返回鼠标是否在边缘之外。
    ///
    /// `x` 为 `None` 时只按上下边缘滚动（拖选整行）。
    ///
    /// 滚动量按经过的时间计算（速度见 [`drag_scroll_speed`]），而不按鼠标事件的次数，因此鼠标
    /// 停在边缘外不动时仍逐帧滚动（[`App::drag_autoscrolling`]），滚动速度也不受鼠标晃动快慢影响。
    pub(in crate::app) fn scroll_while_dragging(&mut self, x: Option<f32>, y: f32) -> bool {
        let t = self.layout.text;
        let outside = if y < t.y {
            y - t.y
        } else if y > t.bottom() {
            y - t.bottom()
        } else {
            0.0
        };
        let right = self.text_hscroll_track().right();
        let outside_x = x.map_or(0.0, |x| {
            if x < t.x {
                x - t.x
            } else if x > right {
                x - right
            } else {
                0.0
            }
        });
        if outside == 0.0 && outside_x == 0.0 {
            self.pointer.drag_scrolled_at = None;
            return false;
        }
        let now = Instant::now();
        // 刚拖出边缘时立即滚动一帧的量；距上次滚动的间隔（如主线程阻塞后）最多按 100 ms 计算。
        let elapsed = self
            .pointer
            .drag_scrolled_at
            .map_or(self.frame.frame_interval, |at| now - at)
            .min(std::time::Duration::from_millis(100));
        self.pointer.drag_scrolled_at = Some(now);
        let lh = self.editor_line_height();
        let cell = self.metrics.cell;
        let seconds = elapsed.as_secs_f32();
        let max = self.max_scroll_line();
        if let Some(doc) = self.editor.active_mut() {
            if outside != 0.0 {
                let step = drag_session::outside_scroll_speed(outside.abs() / lh) * seconds;
                let row = doc.scroll_line + f64::from(step.copysign(outside));
                set_scroll_line(doc, row.clamp(0.0, max));
            }
            if outside_x != 0.0 {
                let step =
                    drag_session::outside_scroll_speed(outside_x.abs() / cell) * cell * seconds;
                doc.scroll_x = (doc.scroll_x + step.copysign(outside_x)).max(0.0);
            }
        }
        true
    }

    /// 每帧绘制前调用：拖选停在编辑区边缘之外时，即使鼠标不动也按经过的时间滚动并扩展选区。
    pub(in crate::app) fn continue_drag_scroll(&mut self) {
        if self.drag_autoscrolling() {
            let (x, y) = self.pointer.mouse;
            self.on_mouse_move(x, y);
        }
    }

    /// 是否需要逐帧自动滚动：正在拖选或列选择，鼠标位于编辑区边缘之外，且该方向仍可滚动。
    pub(in crate::app) fn drag_autoscrolling(&self) -> bool {
        if self.pointer.drag == Drag::Terminal(TerminalDrag::Select) {
            let view = self.terminal_view();
            let y = self.pointer.mouse.1;
            let Some((position, limit)) = self.terminal.tab().map(|t| t.scroll_position()) else {
                return false;
            };
            return (y < view.y && position < limit) || (y >= view.bottom() && position > 0.0);
        }
        let md_drag = matches!(self.pointer.drag, Drag::Markdown(MarkdownDrag::Text))
            || (self.pointer.drag == Drag::Markdown(MarkdownDrag::MarginMarquee)
                && self
                    .preview
                    .markdown
                    .blocks
                    .marquee
                    .as_ref()
                    .is_some_and(|m| m.active))
            || (self.pointer.drag == Drag::Markdown(MarkdownDrag::BlockHandle)
                && self
                    .preview
                    .markdown
                    .blocks
                    .drag
                    .as_ref()
                    .is_some_and(|d| d.dragging));
        if md_drag {
            let area = self.preview.markdown.area;
            let y = self.pointer.mouse.1;
            let scroll = self.preview.markdown.scroll();
            let max = self.preview.markdown.max_scroll();
            return (y < area.y && scroll > 0.0) || (y > area.bottom() && scroll < max);
        }
        let selecting = matches!(
            self.pointer.drag,
            Drag::Editor(EditorDrag::Select { .. })
                | Drag::Editor(EditorDrag::SelectLine { .. })
                | Drag::Editor(EditorDrag::Columns { .. })
                | Drag::Editor(EditorDrag::AddSelect { .. })
        );
        let (t, (x, y)) = (self.layout.text, self.pointer.mouse);
        let Some(doc) = self.editor.active() else {
            return false;
        };
        // 拖选整行与横向位置无关。
        let sideways = !matches!(
            self.pointer.drag,
            Drag::Editor(EditorDrag::SelectLine { .. })
        );
        let track = self.text_hscroll_track();
        selecting
            && ((y < t.y && doc.scroll_line > 0.0)
                || (y > t.bottom() && doc.scroll_line < self.max_scroll_line())
                || (sideways && x < t.x && doc.scroll_x > 0.0)
                || (sideways && x > track.right() && doc.scroll_x < self.text_content_w - track.w))
    }

    /// 鼠标在 Markdown 预览拖选或拖块过程中超出视口上下边缘时，按经过时间平滑滚动，
    /// 返回是否实际推动了滚动位置。
    pub(in crate::app) fn scroll_markdown_while_dragging(&mut self, y: f32) -> bool {
        let area = self.preview.markdown.area;
        let outside = if y < area.y {
            y - area.y
        } else if y > area.bottom() {
            y - area.bottom()
        } else {
            0.0
        };
        if outside == 0.0 {
            self.pointer.drag_scrolled_at = None;
            return false;
        }
        let lh = (self.markdown_base_size() * 1.65).max(16.0);
        let lines = self.drag_scroll_lines(outside.abs() / lh);
        let delta = (lines * lh).copysign(outside);
        let before = self.preview.markdown.scroll();
        self.scroll_markdown(-delta);
        (self.preview.markdown.scroll() - before).abs() > 0.01
    }

    /// 拖选整行：三击或点击行号栏之后，按光标所在行与按下的那一行重选整段行。
    fn drag_select_line(&mut self, x: f32, y: f32, anchor: usize) {
        let t = self.layout.text;
        let scrolled = self.scroll_while_dragging(None, y);

        if let Some(pos) = self.pos_at(x, y.clamp(t.y, (t.bottom() - 1.0).max(t.y)))
            && let Some(doc) = self.editor.active_mut()
        {
            let line = doc.text().pos_to_line_col(pos).0;
            let (first, last) = if line < anchor {
                (line, anchor)
            } else {
                (anchor, line)
            };
            let start = doc.text().line_start(first);
            let end = doc.text().line_span(last).end;
            doc.selection = Selection::new(start, end);
        }

        if scrolled {
            self.clamp_scroll();
        }
        self.reset_blink();
        self.request_redraw();
    }
}

impl App {
    /// 返回拖选超出边缘 `lines` 行时这一帧滚动的行数；距上次滚动的间隔最多按 100 ms 计算。
    pub(in crate::app) fn drag_scroll_lines(&mut self, lines: f32) -> f32 {
        let now = Instant::now();
        let elapsed = self
            .pointer
            .drag_scrolled_at
            .map_or(self.frame.frame_interval, |at| now - at)
            .min(std::time::Duration::from_millis(100));
        self.pointer.drag_scrolled_at = Some(now);
        drag_session::outside_scroll_speed(lines) * elapsed.as_secs_f32()
    }
}
