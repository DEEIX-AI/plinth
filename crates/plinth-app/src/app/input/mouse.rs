//! 鼠标：悬停、点击、拖动和滚轮。
//!
//! 绘制每帧把可点击的区域记入 `*_hits` 表（标签、文件树、编辑区、按钮等），鼠标事件按当前
//! 焦点和这些表找到目标。拖动包括标签排序、文件树拖动、滚动条和文本选区。

mod click;
mod cursor;
mod drag;
pub(in crate::app) mod drag_session;
pub(in crate::app) mod drag_state;
pub(in crate::app) mod hover;
pub(in crate::app) mod hover_tools;
mod regions;
mod scrollbar_hit;
mod target;
mod window_hit;

use scrollbar_hit::thumb_grab;
use target::*;

use web_time::Instant;

use winit::event::{MouseButton, MouseScrollDelta, TouchPhase};
use winit::window::CursorIcon;

use plinth_core::{Lines, Selection, movement};
use plinth_render::Renderer;

use crate::app::settings::FontSizeTarget;
use crate::app::{
    App, Click, DOUBLE_CLICK, DividerDrag, Drag, EditorDrag, Focus, Hover, MarkdownDrag,
    PreviewDrag, SettingsDrag, TreeDrag, WindowControl, resize_cursor,
};
use crate::layout::{
    RowAction, Scrollbar, SearchParts, SettingControl, SettingsPart, SidebarView, hit,
    hscrollbar_thumb, scroll_for_thumb, scrollbar_thumb, settings_thumb, settings_track,
};
use crate::theme::*;

/// 触控板调整字号时，每调整一档所需的滚动距离（逻辑像素）。
///
/// 取自调参，只影响触控板调整字号的灵敏度。
pub(in crate::app) const ZOOM_WHEEL_PIXELS: f32 = 48.0;

impl App {
    /// 处理菜单双模式松开及按下后等待确认的离散按钮提交；返回 `true` 时提前结束 `on_mouse_up`。
    fn finish_armed_mouse_up(&mut self, button: MouseButton) -> bool {
        if self.popup_mouse_up(button) {
            return true;
        }
        if self.overlays.alert.is_some() {
            if button == MouseButton::Left
                && let Some(armed) = self.pointer.armed_press.take()
            {
                let (x, y) = self.pointer.mouse;
                if let crate::app::input::ArmedPress::AlertButton(i) = armed
                    && self
                        .overlays
                        .alert
                        .as_ref()
                        .is_some_and(|a| a.part_at(x, y) == Some(crate::app::AlertPart::Button(i)))
                {
                    self.press_alert(i);
                } else {
                    self.request_overlay_redraw();
                }
            }
            return true;
        }
        if self.overlays.form_dialog.is_some()
            && button == MouseButton::Left
            && let Some(crate::app::input::ArmedPress::DialogButton(part)) =
                self.pointer.armed_press.take()
        {
            let (x, y) = self.pointer.mouse;
            if self.dialog_part_at(x, y) == Some(part) {
                self.press_form_part(part);
            } else {
                self.request_overlay_redraw();
            }
            return true;
        }
        if button == MouseButton::Left
            && let Some(armed) = self.pointer.armed_press
        {
            // 侧栏动画结束后，取消置顶仍靠按下时的文档确认目标。先取命中再清除按压。
            let header = self.header_target();
            self.pointer.armed_press = None;
            let (x, y) = self.pointer.mouse;
            match armed {
                crate::app::input::ArmedPress::Notebook(target) => {
                    if matches!(self.target_at(x,y),Target::Panel(Hover::Sidebar(crate::app::SidebarHover::NotebookNav(hit))) if hit == target)
                    {
                        self.press_notebook_sidebar(target);
                    }
                }
                crate::app::input::ArmedPress::SidebarTab {
                    tool,
                    origin,
                    dragging,
                } => {
                    use crate::app::hits::PanelHit;
                    if let Target::PluginPanel(PanelHit::Tool(to)) = self.target_at(x, y) {
                        // macOS can deliver the release position without a hover update.
                        if dragging || drag_session::exceeded_drag_threshold(origin, (x, y)) {
                            self.move_sidebar_tool(tool, to);
                        } else if tool == to {
                            self.click_plugin_panel(PanelHit::Tool(tool));
                        }
                    }
                    self.refresh_pointer_hover();
                    self.request_redraw();
                }
                crate::app::input::ArmedPress::SidebarTool(hit) => {
                    if matches!(self.target_at(x,y),Target::PluginPanel(current) if current == hit)
                    {
                        self.click_plugin_panel(hit);
                    }
                }
                crate::app::input::ArmedPress::NoticeButton => {
                    if matches!(self.target_at(x, y), Target::NoticeButton) {
                        self.run_notice_action();
                    }
                }
                crate::app::input::ArmedPress::ConflictAction(action) => {
                    if matches!(self.target_at(x, y), Target::Conflict(a) if a == action) {
                        self.resolve_conflict(action);
                    }
                }
                crate::app::input::ArmedPress::DeletedAction(action) => {
                    if matches!(self.target_at(x, y), Target::Deleted(a) if a == action) {
                        self.resolve_deleted(action);
                    }
                }
                crate::app::input::ArmedPress::UnpinTab(id) => {
                    let released = match header {
                        Some((
                            super::HeaderAction::Tab {
                                index, close: true, ..
                            },
                            _,
                        )) => Some(index),
                        _ => self
                            .tab_at(x, y)
                            .and_then(|(i, on_close)| on_close.then_some(i)),
                    };
                    self.pointer.header_hit = None;
                    if let Some(index) = released
                        && self
                            .editor
                            .documents
                            .get(index)
                            .is_some_and(|d| d.id == id && d.is_pinned())
                    {
                        self.set_tab_pinned(id, false);
                    }
                }
                crate::app::input::ArmedPress::TerminalTabClose(id) => {
                    if let Some(&crate::app::terminal::HeaderHit::Close(idx)) =
                        self.hits.terminal.at(x, y)
                        && self.terminal.tabs.get(idx).is_some_and(|t| t.id == id)
                    {
                        self.close_terminal_tab(idx);
                    }
                }
                crate::app::input::ArmedPress::AlertButton(_)
                | crate::app::input::ArmedPress::DialogButton(_) => {}
            }
            self.request_redraw();
        }
        false
    }

    /// 处理鼠标按键 `button` 松开：结束拖动，并在需要时关闭标签或执行窗口按钮。
    ///
    /// 左键按在关闭按钮上、或中键按在标签上之后，松开时鼠标仍在同一个标签上才关闭该标签；
    /// 左键按在窗口按钮上之后，松开时鼠标仍在同一个按钮上才执行该按钮。
    pub(in crate::app) fn on_mouse_up(&mut self, button: MouseButton) {
        if self.finish_armed_mouse_up(button) {
            return;
        }
        // 拖动标签时悬停目标被清除，松开后重新判断鼠标下方的部件。
        if let Drag::Settings(SettingsDrag::FontChain { from, active, .. }) = self.pointer.drag {
            if button == MouseButton::Left {
                self.pointer.drag = Drag::None;
                let (x, y) = self.pointer.mouse;
                if active
                    && let Some(to) = self
                        .settings_layout()
                        .font_subpage_layout
                        .and_then(|sub| sub.drop_index(x, y))
                {
                    self.font_subpage_move(from, to);
                }
                self.update_cursor_icon();
                self.request_redraw();
            }
            return;
        }
        let was_tab = self.tab_dragging();
        self.pointer.drag_scrolled_at = None;
        if button == MouseButton::Left {
            self.diagram_view_mouse_up();
            self.release_tree_item();
            self.release_tab();
        }

        if matches!(button, MouseButton::Left | MouseButton::Middle)
            && let Some(id) = self.pointer.close_pressed
        {
            let released = match self.header_target() {
                Some((
                    super::HeaderAction::Tab {
                        index, close: true, ..
                    },
                    _,
                )) => Some(index),
                _ => self
                    .tab_at(self.pointer.mouse.0, self.pointer.mouse.1)
                    .map(|(i, _)| i),
            };
            self.pointer.close_pressed = None;
            self.pointer.header_hit = None;
            if let Some(index) = released
                && self
                    .editor
                    .documents
                    .get(index)
                    .is_some_and(|d| d.id == id && !d.is_pinned())
            {
                self.tabs.width_lock = self.tabs.widths.get(index).map(|&w| (index, w));
                self.close_tab(index);
            }
        }

        if button == MouseButton::Left
            && let Some(control) = self.pointer.control_pressed.take()
            && self.window_control_at(self.pointer.mouse.0, self.pointer.mouse.1) == Some(control)
        {
            self.press_window_control(control);
        }

        self.terminal_mouse_up();
        self.release_terminal_tab();
        let was_scrollbar = matches!(
            self.pointer.drag,
            Drag::Editor(EditorDrag::Scrollbar { .. })
        );
        let was_studio_picker = matches!(
            self.pointer.drag,
            Drag::Settings(SettingsDrag::StudioColorPicker { .. })
        );
        let was_divider = matches!(
            self.pointer.drag,
            Drag::Divider(DividerDrag::Splitter { .. })
                | Drag::Divider(DividerDrag::RightSplitter { .. })
                | Drag::Divider(DividerDrag::Terminal { .. })
                | Drag::Divider(DividerDrag::Split { .. })
                | Drag::Divider(DividerDrag::Pane { .. })
        );
        if matches!(
            self.pointer.drag,
            Drag::Divider(DividerDrag::Terminal { .. })
        ) {
            self.terminal_dragging(false);
        }
        if matches!(button, MouseButton::Left)
            && matches!(
                self.pointer.drag,
                Drag::Divider(DividerDrag::Splitter { .. })
            )
        {
            self.remember_panel_width();
        }
        if matches!(button, MouseButton::Left)
            && matches!(
                self.pointer.drag,
                Drag::Divider(DividerDrag::RightSplitter { .. })
            )
        {
            self.remember_right_panel_width();
        }
        let finish_table_drag =
            matches!(self.pointer.drag, Drag::Markdown(MarkdownDrag::TableHandle));
        let finish_col_resize = matches!(
            self.pointer.drag,
            Drag::Markdown(MarkdownDrag::TableColResize { .. })
        );
        // A divider overlaps the text hit area. Resolve a stationary press as
        // one normal cell click before completing the text gesture below.
        if button == MouseButton::Left
            && let Drag::Markdown(MarkdownDrag::TableColResize {
                click: Some((x, y)),
            }) = self.pointer.drag
            && let Some(resize) = &self.preview.markdown.table_col_resize
            && self.markdown_live()
            && self.markdown_version_matches(Some(resize.doc))
            && self.table_col_resize_at(x, y) == Some((resize.block, resize.col))
            && self.table_cell_at(x, y).is_some()
        {
            let last = self.pointer.last_click;
            self.click_markdown(x, y, Some(1));
            self.pointer.last_click = last;
        }
        let finish_base_col = match self.pointer.drag {
            Drag::Preview(PreviewDrag::BaseColumn { col_idx, .. }) => Some(col_idx),
            _ => None,
        };
        let finish_block_drag =
            matches!(self.pointer.drag, Drag::Markdown(MarkdownDrag::BlockHandle));
        let finish_marquee = matches!(
            self.pointer.drag,
            Drag::Markdown(MarkdownDrag::MarginMarquee)
        );
        let mut pending_link = None;
        let mut pending_image = None;
        if button == MouseButton::Left {
            match self.pointer.drag {
                Drag::Markdown(MarkdownDrag::Text) => {
                    self.finish_markdown_drag();
                    self.offer_selection_toolbar();
                }
                Drag::Markdown(MarkdownDrag::Link {
                    version,
                    ref target,
                    start,
                    ..
                }) if self.markdown_version_matches(version) => {
                    // 滚动后相同位置的链接下标可能被另一个地址复用。
                    pending_link = self
                        .markdown_link_at(start.0, start.1)
                        .filter(|&i| self.hits.link_target(i) == Some(target));
                }
                Drag::Markdown(MarkdownDrag::Image { image, .. }) => {
                    pending_image = Some(image);
                }
                _ => {}
            }
        }
        let is_slider_drag = matches!(
            self.pointer.drag,
            Drag::Settings(SettingsDrag::SidebarTransparency { .. })
                | Drag::Settings(SettingsDrag::Slider { .. })
        );
        if button != MouseButton::Left && is_slider_drag {
            return;
        }
        let transparency = (button == MouseButton::Left)
            .then(|| self.dragged_sidebar_transparency())
            .flatten();
        let ended_slider = button == MouseButton::Left
            && matches!(
                self.pointer.drag,
                Drag::Settings(SettingsDrag::Slider { .. })
            );
        let commit_slider = button == MouseButton::Left
            && matches!(
                self.pointer.drag,
                Drag::Settings(SettingsDrag::Slider { dirty: true, .. })
            );
        self.pointer.drag = Drag::None;
        if let Some(value) = transparency {
            self.set_sidebar_transparency(Some(value));
            self.refresh_pointer_hover();
            self.request_redraw();
        }
        if ended_slider {
            if commit_slider {
                self.save_config();
            }
            self.refresh_pointer_hover();
            self.request_redraw();
        }
        if button == MouseButton::Left && was_studio_picker {
            self.theme_studio_picker_end_drag();
        }
        if button == MouseButton::Left && finish_table_drag {
            self.finish_table_handle_drag();
        }
        if button == MouseButton::Left && finish_col_resize {
            self.finish_table_col_resize();
        }
        if button == MouseButton::Left
            && let Some(col_idx) = finish_base_col
        {
            self.finish_base_col_resize(col_idx);
        }
        if button == MouseButton::Left && finish_block_drag {
            self.finish_block_handle_drag();
        }
        if button == MouseButton::Left && finish_marquee {
            self.finish_margin_marquee();
        }
        if let Some(link) = pending_link {
            self.open_markdown_link(link);
        }
        if let Some(image) = pending_image {
            self.open_image_view(image);
        }
        // 拖动分隔条期间不重新断行（`sync_wrap`）；松开后重绘，重绘前的布局按最终宽度断行。
        if was_divider {
            self.request_redraw();
        }
        if was_scrollbar || was_tab || finish_block_drag || finish_marquee || finish_col_resize {
            self.refresh_pointer_hover();
        }
        self.update_cursor_icon();
    }

    /// 处理窗口的滚轮事件：按住主修饰键时调整字号（见 [`Self::wheel_zoom`]），否则滚动。
    ///
    /// 触控板的手势阶段 `phase` 用于区分两次手势：调整字号与滚动的方向都在手势开始时确定。
    pub(in crate::app) fn on_wheel_event(&mut self, delta: MouseScrollDelta, phase: TouchPhase) {
        self.dismiss_tooltip();
        self.pointer.header_hit = None;
        let fresh = self.note_wheel_gesture(delta, phase);
        let (x, y) = self.pointer.mouse;
        let over_right = self.right_sidebar_present() && self.layout.right_sidebar.contains(x, y);
        let wheel = move |app: &mut App| {
            if over_right || (!app.wheel_json(delta) && !app.wheel_zoom(delta, fresh)) {
                app.scroll_by_wheel(delta, true);
            }
            if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                app.scroll.wheel.zooming = false;
                app.scroll.wheel.zoom = 0.0;
                app.scroll.wheel.release_gesture();
            }
        };
        // 在前台以外的窗格上滚动：滚动或缩放那个窗格，前台不变。
        if over_right {
            wheel(self);
        } else if let Some(pane) = self.background_pane_at(x, y) {
            self.with_pane(pane, wheel);
            self.refresh_pointer_hover();
            self.request_redraw();
        } else if let Some(at) = self.terminal_pane_at(x, y) {
            self.with_terminal_pane(at, wheel);
            self.request_redraw();
        } else {
            wheel(self);
        }
    }

    /// 只按住主修饰键滚动时，调整鼠标所在的源码编辑区、Markdown 实时排版/预览或终端的
    /// 字号，或缩放 PDF、图片，返回事件是否已处理。
    ///
    /// 触控板的一次手势是否调整字号在手势开始时确定：滚动途中按下修饰键仍是滚动，调整途中
    /// 松开修饰键后余下的滚动量丢弃。每个事件至多调整一档。`fresh` 表示触控板开始了新的手势。
    fn wheel_zoom(&mut self, delta: MouseScrollDelta, fresh: bool) -> bool {
        let (x, y) = self.pointer.mouse;
        if self.settings.open
            || self.overlays.alert.is_some()
            || self.overlays.form_dialog.is_some()
            || self.overlays.picker.open
            || self.popup().is_some()
            || self.over_corner_card(x, y)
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
            || self
                .preview
                .markdown
                .diagram
                .as_ref()
                .is_some_and(|view| view.area.contains(x, y))
        {
            self.scroll.wheel.zoom = 0.0;
            self.scroll.wheel.zooming = false;
            return false;
        }
        let keys = self.pointer.modifiers;
        let held = self.command_held()
            && keys.control_key() != keys.super_key()
            && !keys.shift_key()
            && !keys.alt_key();
        let zoomed = match self.target_at(x, y) {
            Target::Editor if self.on_pdf_body() => Some(Zoomed::Pdf),
            Target::Picture => Some(Zoomed::Picture),
            Target::MarkdownText(_)
            | Target::MarkdownLink(_)
            | Target::MarkdownImage(_)
            | Target::RemoteImage(_)
            | Target::HeadingFold(_)
            | Target::BlockHandle(_)
            | Target::TableColResize(_, _)
            | Target::SourceButton(_)
            | Target::Scrollbar(Scrollbar::Markdown, _) => Some(Zoomed::Markdown),
            Target::Editor
                if self
                    .markdown_shown_area()
                    .is_some_and(|area| area.contains(x, y)) =>
            {
                Some(Zoomed::Markdown)
            }
            Target::Editor
            | Target::Gutter
            | Target::Sticky(_)
            | Target::Folded(_)
            | Target::LongLine(_)
            | Target::Scrollbar(Scrollbar::Editor, _) => Some(Zoomed::Editor),
            Target::Terminal
            | Target::TerminalBlock(_)
            | Target::Scrollbar(Scrollbar::Terminal, _) => Some(Zoomed::Terminal),
            _ => None,
        };
        let amount = match delta {
            MouseScrollDelta::LineDelta(_, y) => {
                if !held || zoomed.is_none() {
                    self.scroll.wheel.zoom = 0.0;
                    return false;
                }
                // macOS 按滚动速度给出不足一格的量，每个事件按一格计；横向滚轮（y == 0）忽略。
                if y == 0.0 {
                    0.0
                } else if cfg!(target_os = "macos") {
                    y.signum()
                } else {
                    y
                }
            }
            MouseScrollDelta::PixelDelta(delta) => {
                if fresh {
                    self.scroll.wheel.zooming = held && zoomed.is_some();
                    self.scroll.wheel.zoom = 0.0;
                }
                if !self.scroll.wheel.zooming {
                    return false;
                }
                if !held {
                    return true;
                }
                let scale = self
                    .frame
                    .renderer
                    .as_ref()
                    .map_or(1.0, Renderer::scale_factor);
                delta.y as f32 / scale / ZOOM_WHEEL_PIXELS
            }
        };
        let Some(zoomed) = zoomed else {
            return true;
        };
        self.scroll.wheel.zoom += amount;
        if self.scroll.wheel.zoom.abs() >= 1.0 {
            let up = self.scroll.wheel.zoom > 0.0;
            self.scroll.wheel.zoom = 0.0;
            // PDF 和图片缩放时鼠标处的内容保持在原位。
            match zoomed {
                Zoomed::Pdf => drop(self.zoom_pdf(Some(up), Some(self.pointer.mouse))),
                Zoomed::Picture => drop(self.zoom_picture(Some(up), Some(self.pointer.mouse))),
                Zoomed::Markdown => self.step_font_size_in(FontSizeTarget::Markdown, Some(up)),
                Zoomed::Terminal => self.step_font_size_in(FontSizeTarget::Terminal, Some(up)),
                Zoomed::Editor => {
                    // 调整字号会把光标滚入视野；这里保持编辑区顶部的行不变。
                    let top = self.editor.active().map(|doc| doc.scroll_line);
                    self.step_font_size_in(FontSizeTarget::Editor, Some(up));
                    if let Some(top) = top {
                        self.set_active_scroll(top);
                        self.clamp_scroll();
                    }
                }
            }
        }
        true
    }

    /// 处理顶栏空白处的点击：拖动窗口；双击时按系统设置缩放或最小化窗口。
    pub(super) fn click_title_bar(&mut self, x: f32, y: f32) {
        if self.title_bar_pressed(x, y) && self.title_bar_zooms_at(x) {
            self.title_bar_double_click();
        } else if let Some(window) = &self.window.handle {
            let _ = window.drag_window();
        }
    }

    /// 是否在双击顶栏空白处横坐标 `x`（逻辑像素）的位置时执行标题栏的双击动作。
    ///
    /// macOS 上该动作由系统偏好决定，任何位置都执行；其他系统上见
    /// [`Self::title_bar_double_click_zooms`]。
    pub(in crate::app) fn title_bar_zooms_at(&self, x: f32) -> bool {
        cfg!(target_os = "macos") || self.title_bar_double_click_zooms(x)
    }

    /// 记录顶栏空白处按下的位置和时刻，返回本次按下是否构成双击。
    ///
    /// 构成双击时清除记录，下一次按下重新计数。鼠标点击与触摸点按共用该判断。
    pub(in crate::app) fn title_bar_pressed(&mut self, x: f32, y: f32) -> bool {
        let slop = self.repeat_slop();
        let double = self.pointer.title_click.take().is_some_and(|c| {
            c.at.elapsed() < DOUBLE_CLICK && (c.x - x).abs() < slop && (c.y - y).abs() < slop
        });

        if double {
            return true;
        }

        self.pointer.title_click = Some(Click {
            at: Instant::now(),
            x,
            y,
            count: 1,
        });

        false
    }

    /// 记录这次点击并返回连击次数：1 为单击，2 为双击，3 为三击，再点击则重新从 1 开始。
    ///
    /// 相邻两次点击的间隔小于 `DOUBLE_CLICK`，且横纵坐标之差均小于 [`App::repeat_slop`]
    /// 返回的容差时，计为连击。
    pub(in crate::app) fn click_count(&mut self, x: f32, y: f32) -> u8 {
        let slop = self.repeat_slop();
        let count = match self.pointer.last_click {
            Some(c)
                if c.at.elapsed() < DOUBLE_CLICK
                    && (c.x - x).abs() < slop
                    && (c.y - y).abs() < slop =>
            {
                c.count % 3 + 1
            }
            _ => 1,
        };
        self.pointer.last_click = Some(Click {
            at: Instant::now(),
            x,
            y,
            count,
        });
        count
    }
}

/// 按住主修饰键滚动时调整的对象。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Zoomed {
    Editor,
    Markdown,
    Terminal,
    Pdf,
    Picture,
}
