//! 统一活跃拖拽仲裁器与跨模块共享的纯几何拖拽原语。
//!
//! 将原本散落在 `pointer.drag`、`panels.tree.drag`、`tabs.drag`、`terminal.strip` 与
//! `panels.drop_plan` 中的活跃状态收敛到一个互斥查询/取消入口，并统一拖动阈值与边缘滚动曲线。

use super::*;

/// 判定为拖动的默认移动距离阈值（逻辑像素）：小于此值时松开仍视为单击。
pub(in crate::app) const DRAG_THRESHOLD: f32 = 4.0;

/// 判断指针从 `origin` 移动到 `pos` 是否已超过统一拖动阈值 [`DRAG_THRESHOLD`]。
#[inline]
pub(in crate::app) fn exceeded_drag_threshold(origin: (f32, f32), pos: (f32, f32)) -> bool {
    (pos.0 - origin.0).hypot(pos.1 - origin.1) >= DRAG_THRESHOLD
}

/// 计算拖到容器两端边缘热区时的单帧滚动步长（逻辑像素）。
///
/// 鼠标在 `[start + zone, end - zone]` 内返回 `0.0`；越接近边缘（或越出边界），
/// 返回值按线性比例趋向 `-max_speed` / `+max_speed`。
pub(in crate::app) fn edge_scroll_step(
    coord: f32,
    start: f32,
    end: f32,
    zone: f32,
    max_speed: f32,
) -> f32 {
    if zone <= 0.0 {
        return 0.0;
    }
    let push = if coord < start + zone {
        (coord - (start + zone)).clamp(-zone, 0.0)
    } else if coord > end - zone {
        (coord - (end - zone)).clamp(0.0, zone)
    } else {
        0.0
    };
    push / zone * max_speed
}

/// 鼠标超出视口边缘 `outside_units` 个逻辑单位（行/列）时的每秒滚动速度（单位/秒）。
///
/// 紧贴边缘时为 6/秒，每远一单位递增 6/秒，上限 120/秒。
pub(in crate::app) fn outside_scroll_speed(outside_units: f32) -> f32 {
    (6.0 + 6.0 * outside_units).min(120.0)
}

/// 当前互斥的活跃拖拽域。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActiveDragKind {
    /// 编辑器拖选、滚动条、分隔条、Markdown 块/表/选区、设置滑块等指针拖动。
    Pointer,
    /// 侧栏文件树或平铺/置顶笔记列表拖拽。
    Tree,
    /// 编辑器标签栏拖拽。
    Tab,
    /// 终端标签栏拖拽。
    TerminalTab,
    /// 来自系统或另一窗口的外部拖入悬停。
    ExternalDrop,
}

impl App {
    /// 返回当前处于活跃态的拖拽域；仅按下未越过阈值时返回 `None`。
    pub(crate) fn active_drag_kind(&self) -> Option<ActiveDragKind> {
        if self.tree_dragging().is_some() {
            Some(ActiveDragKind::Tree)
        } else if self.tab_dragging() {
            Some(ActiveDragKind::Tab)
        } else if self.terminal.strip.moving() {
            Some(ActiveDragKind::TerminalTab)
        } else if self.pointer.drag != Drag::None {
            Some(ActiveDragKind::Pointer)
        } else if self.panels.drop_plan.is_some() {
            Some(ActiveDragKind::ExternalDrop)
        } else {
            None
        }
    }

    /// 是否存在任何已按下或已进入活跃态的拖拽（用于防止全屏查看器等拦截进行中的手势）。
    pub(in crate::app) fn has_pending_or_active_drag(&self) -> bool {
        self.pointer.drag != Drag::None
            || self.panels.tree.drag.is_some()
            || self.tabs.drag.is_some()
            || self.terminal.strip.dragging()
            || self.panels.drop_plan.is_some()
    }

    /// 开始某个拖拽域前清理其余域上残留的拖拽/悬停状态，保持全局单活跃互斥。
    pub(in crate::app) fn begin_exclusive_drag(&mut self, domain: ActiveDragKind) {
        if domain != ActiveDragKind::Tree && self.panels.tree.drag.is_some() {
            self.cancel_tree_drag();
        }
        if domain != ActiveDragKind::Tab && self.tabs.drag.is_some() {
            self.cancel_tab_drag();
        }
        if domain != ActiveDragKind::TerminalTab && self.terminal.strip.dragging() {
            self.terminal.strip.cancel_drag();
        }
        if domain != ActiveDragKind::Pointer {
            if self.pointer.drag != Drag::None {
                let _ = self.cancel_block_drag();
                let _ = self.cancel_table_drag();
                self.pointer.drag = Drag::None;
            }
            self.preview.markdown.live_drag = None;
        }
        if domain != ActiveDragKind::ExternalDrop && self.panels.drop_plan.is_some() {
            self.end_file_hover();
        }
    }

    /// 取消当前活跃拖拽（按下 `Esc` 时调用），返回是否确实取消了某个拖拽。
    pub(in crate::app) fn cancel_active_drag_session(&mut self) -> bool {
        if self.tree_dragging().is_some() {
            self.cancel_tree_drag();
            return true;
        }
        if self.tab_dragging() {
            self.cancel_tab_drag();
            self.refresh_pointer_hover();
            self.update_cursor_icon();
            return true;
        }
        if self.terminal.strip.moving() {
            self.cancel_terminal_tab_drag();
            self.refresh_pointer_hover();
            self.update_cursor_icon();
            self.request_redraw();
            return true;
        }
        if self.cancel_block_drag() || self.cancel_table_drag() {
            return true;
        }
        if self.cancel_pointer_drag() {
            return true;
        }
        if self.panels.drop_plan.is_some() {
            self.end_file_hover();
            return true;
        }
        if self.pointer.armed_press.take().is_some() {
            self.request_overlay_redraw();
            self.request_redraw();
            return true;
        }
        false
    }

    fn cancel_pointer_drag(&mut self) -> bool {
        match std::mem::replace(&mut self.pointer.drag, Drag::None) {
            Drag::Editor(EditorDrag::Scrollbar { bar, .. }) => {
                if let Some((saved_bar, offset)) = self.pointer.drag_scroll_restore.take()
                    && saved_bar == bar
                {
                    if bar == Scrollbar::ExtensionDetail {
                        self.settings.extension_detail_scroll = offset as f32;
                    } else if bar == Scrollbar::Settings {
                        self.settings.scroll = offset as f32;
                    } else if bar == Scrollbar::RightPanel {
                        self.panels.right_sidebar.plugin.scroll = offset as f32;
                        self.panels.right_sidebar.plugin.reveal = false;
                    } else if bar == Scrollbar::Terminal {
                        if let Some(tab) = self.terminal.tab_mut() {
                            tab.scroll = offset.round() as usize;
                        }
                    } else if bar == Scrollbar::MarkdownToc {
                        self.preview
                            .markdown
                            .toc
                            .set_shift_rows(offset.round() as isize);
                    } else if let Some(target) = match bar {
                        Scrollbar::Tree => Some(crate::app::ScrollTarget::Tree),
                        Scrollbar::Panel => Some(crate::app::ScrollTarget::Results),
                        Scrollbar::Markdown => Some(crate::app::ScrollTarget::Markdown),
                        Scrollbar::Picker => Some(crate::app::ScrollTarget::Picker),
                        Scrollbar::Pdf => Some(crate::app::ScrollTarget::Pdf),
                        Scrollbar::Editor => self
                            .editor
                            .active()
                            .map(|d| crate::app::ScrollTarget::Editor(d.id)),
                        _ => None,
                    } {
                        self.set_pane_scroll(target, offset as f32);
                    }
                }
                self.refresh_pointer_hover();
                self.update_cursor_icon();
                self.request_redraw();
                true
            }
            Drag::Divider(div) => {
                match div {
                    DividerDrag::Splitter { start_width, .. } => {
                        self.panels.sidebar.width = start_width;
                    }
                    DividerDrag::RightSplitter { start_width, .. } => {
                        self.panels.right_sidebar.width = start_width;
                    }
                    DividerDrag::Terminal { size, .. } => {
                        if self.terminal_drawn_right() {
                            self.terminal.width = size;
                        } else {
                            self.terminal.height = size;
                        }
                        self.terminal_dragging(false);
                    }
                    DividerDrag::Split { start_left, .. } => {
                        let total = self.layout.editor.w + self.layout.split.w + 1.0;
                        if total > 0.0 {
                            self.preview.split_share = Some((start_left / total).clamp(0.0, 1.0));
                        }
                    }
                    DividerDrag::Pane { .. } => {}
                }
                self.relayout();
                self.update_cursor_icon();
                self.request_redraw();
                true
            }
            Drag::Markdown(MarkdownDrag::TableColResize { .. }) => {
                self.preview.markdown.table_col_resize = None;
                self.update_cursor_icon();
                self.request_redraw();
                true
            }
            Drag::Preview(PreviewDrag::BaseColumn { .. }) => {
                self.preview.base.col_width_preview = None;
                self.update_cursor_icon();
                self.request_redraw();
                true
            }
            Drag::Settings(
                SettingsDrag::FontChain { .. }
                | SettingsDrag::Slider { .. }
                | SettingsDrag::SidebarTransparency { .. }
                | SettingsDrag::StudioColorPicker { .. },
            ) => {
                self.update_cursor_icon();
                self.request_redraw();
                true
            }
            other => {
                self.pointer.drag = other;
                false
            }
        }
    }

    /// 失焦或窗口切换时统一清除所有本地拖拽域状态及本窗口发出的远端标签悬停提示。
    pub(in crate::app) fn drop_all_drags(&mut self) {
        self.cancel_tree_drag();
        self.cancel_tab_drag();
        self.terminal.strip.cancel_drag();
        self.cancel_block_drag();
        self.cancel_table_drag();
        self.preview.markdown.live_drag = None;
        self.pointer.drag = Drag::None;
        self.pointer.close_pressed = None;
        self.pointer.control_pressed = None;
        self.pointer.armed_press = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exceeded_drag_threshold_uses_euclidean_distance() {
        assert!(!exceeded_drag_threshold((10.0, 10.0), (12.0, 12.0)));
        assert!(exceeded_drag_threshold((10.0, 10.0), (14.0, 10.0)));
        assert!(exceeded_drag_threshold((0.0, 0.0), (3.0, 4.0)));
    }

    #[test]
    fn edge_scroll_step_interpolates_and_clamps_both_ends() {
        assert_eq!(edge_scroll_step(50.0, 0.0, 100.0, 20.0, 10.0), 0.0);
        assert_eq!(edge_scroll_step(10.0, 0.0, 100.0, 20.0, 10.0), -5.0);
        assert_eq!(edge_scroll_step(-20.0, 0.0, 100.0, 20.0, 10.0), -10.0);
        assert_eq!(edge_scroll_step(90.0, 0.0, 100.0, 20.0, 10.0), 5.0);
        assert_eq!(edge_scroll_step(140.0, 0.0, 100.0, 20.0, 10.0), 10.0);
        assert_eq!(edge_scroll_step(5.0, 0.0, 100.0, 0.0, 10.0), 0.0);
    }

    #[test]
    fn outside_scroll_speed_ramps_linearly_and_caps() {
        assert_eq!(outside_scroll_speed(0.0), 6.0);
        assert_eq!(outside_scroll_speed(5.0), 36.0);
        assert_eq!(outside_scroll_speed(50.0), 120.0);
    }
}
