//! 触控板触边时只移动内容的绘制原点。文档、会话、滑块仍使用合法的滚动位置。

use super::*;
use plinth_editor::panes::PaneId;

/// 有些输入源只发 Moved。短暂停顿后也应归位，不能一直维持动画。
const IDLE: Duration = Duration::from_millis(90);
const RELEASE: Duration = Duration::from_millis(300);

#[derive(Clone, Copy)]
pub(in crate::app) struct Pull {
    target: ScrollTarget,
    pane: PaneId,
    doc: Option<DocumentId>,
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

    pub(in crate::app) fn release(&mut self) {
        self.release = self.release.min(Instant::now());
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
    pub(super) fn elastic_delta(&mut self, target: ScrollTarget, dy: f32) -> f32 {
        if dy == 0.0 || !dy.is_finite() {
            return 0.0;
        }
        let (scroll, max, height) = match target {
            ScrollTarget::Editor(id) => {
                let Some(doc) = self.editor.active().filter(|d| d.id == id) else {
                    return dy;
                };
                let lh = self.fonts.line_height;
                (
                    (doc.scroll_line as f32) * lh,
                    self.max_scroll_line() as f32 * lh,
                    self.layout.text.h,
                )
            }
            ScrollTarget::Markdown | ScrollTarget::Tree | ScrollTarget::Outline => {
                let Some(pos) = self.pane_scroll(target) else {
                    return dy;
                };
                let height = match target {
                    ScrollTarget::Tree => self.layout.tree.h,
                    ScrollTarget::Markdown => self.preview.markdown.area.h,
                    _ => self.layout.editor.h,
                };
                (pos, self.pane_max(target), height)
            }
            _ => return dy,
        };
        // 正常滚动无需读取系统的动画偏好，也不应在补全浮层下拉动正文。
        if max <= 0.0
            || height < 24.0
            || (self.scroll.wheel.pull.is_none() && (0.0..=max).contains(&(scroll - dy)))
            || self
                .hits
                .suggest_card
                .is_some_and(|r| r.contains(self.pointer.mouse.0, self.pointer.mouse.1))
            || self.dragging()
            || !self.animations_on()
        {
            self.scroll.wheel.pull = None;
            return dy;
        }
        let now = Instant::now();
        let offset = self.current_pull(target).map_or(0.0, |p| p.position(now));
        let limit = (height * 0.14).min(if target == ScrollTarget::Tree {
            64.0
        } else {
            96.0
        });
        let (delta, next) = pull_delta(scroll.clamp(0.0, max), max, offset, dy, limit);
        self.scroll.wheel.pull = (next.abs() > 0.01).then_some(Pull {
            target,
            pane: self.editor.panes.focused,
            doc: self.editor.active().map(|doc| doc.id),
            offset: next,
            shown: next.round(),
            release: now + IDLE,
        });
        delta
    }

    fn current_pull(&self, target: ScrollTarget) -> Option<Pull> {
        self.scroll.wheel.pull.filter(|p| {
            p.target == target
                && (target == ScrollTarget::Tree
                    || (p.pane == self.editor.panes.focused
                        && p.doc == self.editor.active().map(|doc| doc.id)))
        })
    }

    pub(crate) fn edge_offset(&self, target: ScrollTarget) -> f32 {
        self.current_pull(target).map_or(0.0, |p| p.shown)
    }

    pub(in crate::app) fn settle_pull(&mut self) {
        if let Some(pull) = &mut self.scroll.wheel.pull {
            pull.shown = pull.position(Instant::now()).round();
            if pull.shown == 0.0 || !self.animations_on() {
                self.scroll.wheel.pull = None;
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
