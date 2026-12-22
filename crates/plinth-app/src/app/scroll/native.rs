//! macOS 的垂直触控板滚动。`AppKit` 决定逐帧位置；这里负责把合法位置交给原来的
//! 文档或面板，越界部分只用于绘制和命中测试。

use super::elastic::{Owner, ScrollDriver};
use super::*;
use crate::macos::scroll::{Gesture, GesturePhase, ScrollView};

pub(super) struct NativeSession {
    view: ScrollView,
    pub(super) track: Track,
}

pub(super) struct Track {
    pub(super) owner: Owner,
    metrics: crate::ui::ScrollMetrics,
    pub(super) offset: f32,
}

impl Track {
    fn new(app: &App, target: ScrollTarget) -> Option<Self> {
        // 目录动画每帧改变可见高度。此时直接消费位移，避免不断重建原生视图并丢弃其回调。
        if target == ScrollTarget::Tree
            && !app.sidebar_flat_list()
            && app.panels.tree.motion.is_some()
        {
            return None;
        }
        let metrics = app.scroll_metrics(target)?;
        // 超出 f32 的逐像素精度时，保留编辑器原有的 f64 行坐标滚动。
        if metrics.max_offset() >= (1u32 << f32::MANTISSA_DIGITS) as f32 {
            return None;
        }
        Some(Self {
            owner: Owner::of(app, target),
            metrics,
            offset: 0.0,
        })
    }

    // 异步回调到达时可能已跳转、重排、切换文档。旧视图不能把当前位置改回去。
    fn valid(&self, app: &App) -> bool {
        let target = self.owner.target();
        self.owner == Owner::of(app, target)
            && app.scroll_metrics(target).is_some_and(|m| {
                (m.offset - self.metrics.offset).abs() < 0.5
                    && m.content == self.metrics.content
                    && m.viewport == self.metrics.viewport
            })
    }

    fn sample(&mut self, app: &mut App, y: f32) -> bool {
        if !y.is_finite() || !self.valid(app) {
            return false;
        }
        let pos = self.metrics.clamp(y);
        let offset = (pos - y).round();
        if pos != self.metrics.offset || offset != self.offset {
            if pos != self.metrics.offset {
                if let ScrollTarget::Editor(id) = self.owner.target() {
                    app.scroll_editor_by_pixels(id, 0.0, self.metrics.offset - pos);
                } else {
                    app.set_pane_scroll(self.owner.target(), pos);
                }
            }
            self.metrics.offset = pos;
            self.offset = offset;
            app.request_redraw();
        }
        true
    }
}

impl App {
    /// 只在直接操控时选择滚动区域。惯性可以延续已有手势，不能启动新手势或打断跳转。
    fn route_gesture(&mut self, target: ScrollTarget, dy: f32, phase: GesturePhase) {
        let momentum = phase == GesturePhase::Momentum;
        if !momentum {
            self.interrupt_glide(target);
        }
        let owner = Owner::of(self, target);
        let keep = match &self.scroll.wheel.driver {
            ScrollDriver::Native(session) => {
                (momentum || session.track.owner == owner)
                    && self.can_stretch()
                    && session.track.valid(self)
            }
            ScrollDriver::Direct(prev) => *prev == owner && phase != GesturePhase::Began,
            _ => false,
        };
        if keep {
            return;
        }
        if self.cancel_elastic() {
            self.request_redraw();
        }
        // 取消之后仍可能收到位移为零的抬手事件，它也不能重新建立归属。
        if momentum || (phase == GesturePhase::Contact && dy == 0.0) {
            return;
        }
        self.scroll.wheel.driver = if self.can_stretch()
            && let Some(track) = Track::new(self, target)
            && let Some(window) = self.window.handle.as_ref()
            && let Some(view) = ScrollView::new(window, track.metrics)
        {
            ScrollDriver::Native(NativeSession { view, track })
        } else {
            ScrollDriver::Direct(owner)
        };
    }

    pub(super) fn native_delta(
        &mut self,
        target: ScrollTarget,
        dy: f32,
        event: Option<Gesture>,
    ) -> Option<f32> {
        let Some(event) = event else {
            self.interrupt_glide(target);
            self.cancel_elastic();
            return Some(dy);
        };
        self.route_gesture(target, dy, event.phase);
        match &self.scroll.wheel.driver {
            ScrollDriver::Native(session) => {
                session.view.forward(&event);
                None
            }
            ScrollDriver::Direct(_) => Some(dy),
            _ => None,
        }
    }

    pub(super) fn sample_native_scroll(&mut self) {
        let ScrollDriver::Native(mut session) = std::mem::take(&mut self.scroll.wheel.driver)
        else {
            return;
        };
        let Some(y) = session.view.take_position() else {
            self.scroll.wheel.driver = ScrollDriver::Native(session);
            return;
        };
        if !self.motion_on(plinth_config::Motion::ScrollBounce) {
            return;
        }
        let track = &mut session.track;
        let target = track.owner.target();
        let before = (track.metrics.offset, track.offset);
        let valid = match track.owner {
            Owner::Pane(pane, ..) if pane != self.editor.panes.focused => {
                self.with_pane(pane, |app| track.sample(app, y))
            }
            _ => track.sample(self, y),
        };
        if valid {
            let moved = before != (track.metrics.offset, track.offset);
            self.scroll.wheel.driver = ScrollDriver::Native(session);
            if moved {
                self.sync_scrolled_row(target);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanding_tree_scrolls_without_a_changing_native_range() {
        let dir = crate::app::snapshot::sample_folder("tree-during-scroll");
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&dir);
        app.layout.tree.h = 64.0;
        let target = ScrollTarget::Tree;
        assert!(Track::new(&app, target).is_some());
        app.panels.tree.motion = Some(TreeMotion {
            parent: 0,
            count: 1,
            expanding: true,
            removed: Vec::new(),
            clock: Clock::frozen(Duration::from_millis(40), Duration::from_millis(160)),
        });
        assert!(Track::new(&app, target).is_none());
        app.route_gesture(target, -12.0, GesturePhase::Began);
        assert!(matches!(app.scroll.wheel.driver, ScrollDriver::Direct(_)));
        app.scroll_target_by(target, (0.0, 0.0), false, (0.0, -12.0));
        assert_eq!(app.panels.tree.scroll, 12.0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn momentum_cannot_restart_scrolling_after_a_switch_or_cancel() {
        let mut app = crate::app::snapshot::blank_app(false);
        let target = ScrollTarget::Markdown;
        app.editor.new_untitled_note();
        app.route_gesture(target, -10.0, GesturePhase::Began);
        app.route_gesture(target, -5.0, GesturePhase::Momentum);
        assert!(matches!(app.scroll.wheel.driver, ScrollDriver::Direct(_)));

        app.editor.new_untitled_note();
        app.route_gesture(target, -4.0, GesturePhase::Momentum);
        assert!(matches!(app.scroll.wheel.driver, ScrollDriver::Idle));

        app.route_gesture(target, -10.0, GesturePhase::Began);
        app.cancel_elastic();
        app.route_gesture(target, 0.0, GesturePhase::Contact);
        app.route_gesture(target, -2.0, GesturePhase::Momentum);
        assert!(matches!(app.scroll.wheel.driver, ScrollDriver::Idle));
    }

    #[test]
    fn native_bounds_never_save_overscroll_or_override_a_jump() {
        let mut app = crate::app::snapshot::blank_app(false);
        app.editor.new_untitled_note();
        app.preview
            .markdown
            .session
            .reset(app.editor.active().map(|d| d.id));
        app.preview.markdown.area = app.layout.editor;
        app.preview.markdown.height = app.layout.editor.h + 400.0;
        let mut track = Track::new(&app, ScrollTarget::Markdown).unwrap();
        for (raw, scroll, offset) in [
            (-21.0, 0.0, 21.0),
            (0.0, 0.0, 0.0),
            (40.5, 40.5, 0.0),
            (437.0, 400.0, -37.0),
            (400.0, 400.0, 0.0),
        ] {
            assert!(track.sample(&mut app, raw));
            assert_eq!(app.preview.markdown.scroll(), scroll);
            assert_eq!(track.offset, offset);
        }
        app.preview.markdown.set_scroll(100.0);
        assert!(!track.sample(&mut app, 390.0));
        assert_eq!(app.preview.markdown.scroll(), 100.0);
    }
}
