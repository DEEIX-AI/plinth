//! 5 步聚光灯新手引导（事件驱动过渡动画，无常驻空转刷新）。

use plinth_i18n::t;
use plinth_render::Rect;
use web_time::Duration;
use winit::keyboard::{Key, NamedKey};

use super::animation::Clock;
use super::*;

/// 新手引导的总步数（工作区切换 → 纯文本写作 → ⌘P 统一面板 → 大纲与自动滑出 → 设置与同步）。
pub(crate) const TOUR_STEP_COUNT: usize = 5;

/// 新手引导步骤切换时的过渡时钟时长（仅在切换步骤的 ~160ms 内触发重绘）。
const TOUR_STEP_TRANSITION: Duration = Duration::from_millis(160);

/// 聚光灯新手引导状态。
#[derive(Debug, Default)]
pub(crate) struct TourState {
    pub(crate) active: bool,
    pub(crate) step: usize,
    pub(crate) clock: Option<Clock>,
    pub(crate) skip_rect: Rect,
    pub(crate) prev_rect: Rect,
    pub(crate) next_rect: Rect,
}

impl App {
    /// 启动或从第 1 步重播 5 步新手引导。
    pub(crate) fn start_tour(&mut self) {
        if self.settings.open {
            self.close_settings();
        }
        if self.overlays.picker.open {
            self.close_picker();
        }
        self.overlays.context_menu = None;
        self.tour.active = true;
        self.tour.step = 0;
        self.tour.clock = self.clock(TOUR_STEP_TRANSITION);
        self.request_redraw();
    }

    /// 前进到下一步；在最后一步时完成并标记已看过引导。
    pub(crate) fn tour_next(&mut self) {
        if !self.tour.active {
            return;
        }
        if self.tour.step + 1 >= TOUR_STEP_COUNT {
            self.tour_finish();
            return;
        }
        self.tour.step += 1;
        self.tour.clock = self.clock(TOUR_STEP_TRANSITION);
        self.request_redraw();
    }

    /// 返回上一步（第 1 步保持不变）。
    pub(crate) fn tour_prev(&mut self) {
        if !self.tour.active || self.tour.step == 0 {
            return;
        }
        self.tour.step -= 1;
        self.tour.clock = self.clock(TOUR_STEP_TRANSITION);
        self.request_redraw();
    }

    /// 结束或跳过新手引导，将 `tour_seen` 持久化到 `state.json`。
    pub(crate) fn tour_finish(&mut self) {
        self.tour.active = false;
        self.tour.clock = None;
        self.tour.skip_rect = Rect::default();
        self.tour.prev_rect = Rect::default();
        self.tour.next_rect = Rect::default();
        self.update_state(|state| state.tour_seen = true);
        self.focus = Focus::Editor;
        self.request_redraw();
    }

    /// 处理引导进行期间的键盘导航（`←`/`→`/`Enter`/`Esc`）。
    pub(crate) fn tour_key(&mut self, key: &Key) -> bool {
        if !self.tour.active {
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) => self.tour_finish(),
            Key::Named(NamedKey::ArrowLeft) => self.tour_prev(),
            Key::Named(NamedKey::ArrowRight | NamedKey::Enter) => self.tour_next(),
            _ => {}
        }
        true
    }

    /// 处理引导浮层上的点击事件；引导开启期间屏蔽下层编辑区点击。
    pub(crate) fn tour_click(&mut self, x: f32, y: f32) -> bool {
        if !self.tour.active {
            return false;
        }
        if self.tour.skip_rect.contains(x, y) {
            self.tour_finish();
        } else if self.tour.prev_rect.contains(x, y) {
            self.tour_prev();
        } else if self.tour.next_rect.contains(x, y) {
            self.tour_next();
        }
        true
    }

    /// 返回当前引导步在窗口坐标中的聚光灯目标矩形与双语标题/正文。
    pub(crate) fn tour_step_content(&self) -> (Rect, &'static str, &'static str) {
        let l = &self.layout;
        let win = l.window;
        match self.tour.step {
            0 => {
                let target = if self.panels.sidebar.navigation.folder_menu.w > 0.0 {
                    self.panels.sidebar.navigation.folder_menu
                } else if l.sidebar_header.w > 0.0 && l.sidebar_header.x >= 0.0 {
                    l.sidebar_header
                } else {
                    l.sidebar_button
                };
                (target, t!("tour-step-1-title"), t!("tour-step-1-desc"))
            }
            1 => {
                let editor = if l.editor.w > 0.0 { l.editor } else { win };
                let target = editor.inset(24.0, 24.0);
                (target, t!("tour-step-2-title"), t!("tour-step-2-desc"))
            }
            2 => {
                let target = if self.panels.sidebar.navigation.search.w > 0.0 {
                    self.panels.sidebar.navigation.search
                } else {
                    let w = 480.0_f32.min((win.w - 48.0).max(160.0));
                    Rect::new(((win.w - w) / 2.0).round(), TOP_BAR_END + 8.0, w, 46.0)
                };
                (target, t!("tour-step-3-title"), t!("tour-step-3-desc"))
            }
            3 => {
                let target = if l.outline.w > 0.0 && l.outline.h > 0.0 {
                    l.outline
                } else if l.doc_outline_toggle.w > 0.0 && l.doc_outline_toggle.h > 0.0 {
                    l.doc_outline_toggle
                } else if l.sidebar.w > 0.0 && l.sidebar.right() > 0.0 {
                    l.sidebar
                } else {
                    Rect::new(0.0, TOP_BAR_END, 12.0, (win.h - TOP_BAR_END).max(120.0))
                };
                (target, t!("tour-step-4-title"), t!("tour-step-4-desc"))
            }
            _ => {
                let target = Rect::new((win.right() - 220.0).max(0.0), 8.0, 200.0, 36.0);
                (target, t!("tour-step-5-title"), t!("tour-step-5-desc"))
            }
        }
    }
}
