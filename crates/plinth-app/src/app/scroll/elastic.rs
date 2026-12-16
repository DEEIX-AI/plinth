//! 触控板触边时只移动内容的绘制原点。文档、会话、滑块仍使用合法的滚动位置。

use super::*;
use plinth_editor::panes::PaneId;

/// 有些输入源只发 Moved。短暂停顿后也应归位，不能一直维持动画。
const IDLE: Duration = Duration::from_millis(90);
const RELEASE: Duration = Duration::from_millis(300);

/// 同一手势只有一个位置来源。原生驱动由系统通知唤醒，合成回弹才需要持续请求帧。
#[derive(Default)]
pub(super) enum ScrollDriver {
    #[default]
    Idle,
    Spring(Pull),
    #[cfg(target_os = "macos")]
    Native(super::native::NativeSession),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Owner {
    Sidebar { flat: bool },
    Pane(PaneId, Option<DocumentId>, ScrollTarget),
}

impl Owner {
    pub(super) fn of(app: &App, target: ScrollTarget) -> Self {
        if target == ScrollTarget::Tree {
            Self::Sidebar {
                flat: app.sidebar_flat_list(),
            }
        } else {
            Self::Pane(
                app.editor.panes.focused,
                app.editor.active().map(|d| d.id),
                target,
            )
        }
    }

    pub(super) fn target(self) -> ScrollTarget {
        match self {
            Self::Sidebar { .. } => ScrollTarget::Tree,
            Self::Pane(_, _, target) => target,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Pull {
    owner: Owner,
    offset: f32,
    // 同一帧的绘制和点按共享一个采样值，避免两次读取时钟落在不同的行。
    shown: f32,
    release: Instant,
}

impl Pull {
    fn position(self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.release).as_secs_f32() / RELEASE.as_secs_f32();
        // 平滑起步、快速收敛，无反向越界。
        let t = t.min(1.0);
        self.offset * (1.0 + 5.0 * t) * (1.0 - t).powi(5)
    }
}

impl Wheel {
    pub(in crate::app) fn release_gesture(&mut self) {
        if let ScrollDriver::Spring(pull) = &mut self.driver {
            pull.release = pull.release.min(Instant::now());
        }
    }

    pub(in crate::app) fn needs_scroll_frame(&self) -> bool {
        matches!(self.driver, ScrollDriver::Spring(_))
    }

    fn displacement(&self) -> Option<(Owner, f32)> {
        match &self.driver {
            ScrollDriver::Idle => None,
            ScrollDriver::Spring(pull) => Some((pull.owner, pull.shown)),
            #[cfg(target_os = "macos")]
            ScrollDriver::Native(s) => Some((s.track.owner, s.track.offset)),
        }
    }
}

/// 反向时先收回屏幕上可见的位移，多出的距离继续正常滚动。
fn pull_delta(scroll: f32, max: f32, offset: f32, dy: f32, limit: f32) -> (f32, f32) {
    let mut delta = dy;
    let mut pulled = offset;
    if offset * dy < 0.0 {
        let recover = dy.abs().min(offset.abs()).copysign(dy);
        pulled += recover;
        delta -= recover;
    }
    let consumed = delta.clamp(scroll - max, scroll);
    let excess = delta - consumed;
    // 剩余行程越小阻力越大。指数曲线使一次大位移与多次小位移等效。
    let room = (limit - pulled.abs()).max(0.0);
    let stretch = room * (1.0 - (-0.48 * excess.abs() / limit).exp());
    (consumed, pulled + stretch.copysign(excess))
}

impl App {
    pub(super) fn scroll_metrics(&self, target: ScrollTarget) -> Option<crate::ui::ScrollMetrics> {
        let view = match target {
            ScrollTarget::Editor(id) => {
                let doc = self.editor.active().filter(|d| d.id == id)?;
                let pos = (doc.scroll_line * f64::from(self.fonts.line_height)) as f32;
                crate::ui::ScrollViewport::new(self.scroll_track(), self.content_height(), pos)
            }
            ScrollTarget::Markdown if self.preview.markdown.doc.is_some() => {
                self.markdown_viewport()
            }
            ScrollTarget::Tree => self.sidebar_viewport(),
            ScrollTarget::Outline => self.outline_viewport(self.layout.outline),
            _ => return None,
        };
        let m = view.metrics();
        (m.can_scroll() && m.viewport >= 24.0 && m.content.is_finite()).then_some(m)
    }

    pub(super) fn can_stretch(&self) -> bool {
        !self.dragging()
            && !self
                .hits
                .suggest_card
                .is_some_and(|r| r.contains(self.pointer.mouse.0, self.pointer.mouse.1))
            && self.animations_on()
    }

    /// 返回交给普通滚动的剩余位移。原生视图接管事件后由系统回调决定位置。
    pub(super) fn vertical_delta(&mut self, target: ScrollTarget, dy: f32) -> Option<f32> {
        #[cfg(target_os = "macos")]
        if self.window.handle.is_some() {
            return (!self.forward_scroll(target, dy)).then_some(dy);
        }
        Some(self.spring_delta(target, dy))
    }

    fn spring_delta(&mut self, target: ScrollTarget, dy: f32) -> f32 {
        if dy == 0.0 || !dy.is_finite() {
            return 0.0;
        }
        let previous = std::mem::take(&mut self.scroll.wheel.driver);
        let Some(metrics) = self.scroll_metrics(target) else {
            return dy;
        };
        let now = Instant::now();
        let owner = Owner::of(self, target);
        let offset = match previous {
            ScrollDriver::Spring(pull) if pull.owner == owner => pull.position(now),
            _ => 0.0,
        };
        if (offset == 0.0 && (0.0..=metrics.max_offset()).contains(&(metrics.offset - dy)))
            || !self.can_stretch()
        {
            return dy;
        }
        let limit = (metrics.viewport * 0.14).min(if target == ScrollTarget::Tree {
            64.0
        } else {
            96.0
        });
        let (delta, next) = pull_delta(metrics.offset, metrics.max_offset(), offset, dy, limit);
        if next.abs() > 0.01 {
            self.scroll.wheel.driver = ScrollDriver::Spring(Pull {
                owner,
                offset: next,
                shown: next.round(),
                release: now + IDLE,
            });
        }
        delta
    }

    pub(in crate::app) fn cancel_elastic(&mut self) -> bool {
        let changed = self.stretched();
        self.scroll.wheel.driver = ScrollDriver::Idle;
        changed
    }

    pub(in crate::app) fn stretched(&self) -> bool {
        self.scroll
            .wheel
            .displacement()
            .is_some_and(|(_, dy)| dy != 0.0)
    }

    pub(in crate::app) fn edge_offset(&self, target: ScrollTarget) -> f32 {
        self.scroll
            .wheel
            .displacement()
            .filter(|(owner, _)| *owner == Owner::of(self, target))
            .map_or(0.0, |(_, dy)| dy)
    }

    pub(in crate::app) fn sample_scroll_driver(&mut self) {
        match &mut self.scroll.wheel.driver {
            ScrollDriver::Idle => {}
            #[cfg(target_os = "macos")]
            ScrollDriver::Native(_) => self.sample_native_scroll(),
            ScrollDriver::Spring(pull) => {
                let before = pull.shown;
                let target = pull.owner.target();
                pull.shown = pull.position(Instant::now()).round();
                let changed = pull.shown != before;
                if pull.shown == 0.0 || !self.animations_on() {
                    self.scroll.wheel.driver = ScrollDriver::Idle;
                }
                if changed {
                    self.refresh_scroll_hover(target);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_scroll_uses_the_remaining_distance_only() {
        let (normal, offset) = pull_delta(6.0, 300.0, 0.0, 86.0, 60.0);
        assert_eq!(normal, 6.0);
        assert!(offset > 0.0 && offset < 60.0);
        let (delta, restored) = pull_delta(0.0, 300.0, offset, -offset - 7.0, 60.0);
        assert!((delta + 7.0).abs() < 0.001 && restored.abs() < 0.001);
        let (_, bottom) = pull_delta(300.0, 300.0, 0.0, -80.0, 60.0);
        assert!((offset + bottom).abs() < 0.001);
    }
}
