//! macOS 的垂直触控板滚动。`AppKit` 决定逐帧位置；这里负责把合法位置交给原来的
//! 文档或面板，越界部分只用于绘制和命中测试。

use super::*;
use crate::macos::scroll::{Gesture, ScrollView};
use plinth_editor::panes::PaneId;

pub(super) struct NativeSession {
    view: ScrollView,
    pub(super) track: Track,
}

pub(super) struct Track {
    pub(super) target: ScrollTarget,
    pane: PaneId,
    doc: Option<DocumentId>,
    position: f32,
    max: f32,
    height: f32,
    pub(super) offset: f32,
}

impl Track {
    fn new(app: &App, target: ScrollTarget) -> Option<Self> {
        let (position, max, height) = app.scroll_range(target)?;
        // 超出 f32 的逐像素精度时，保留编辑器原有的 f64 行坐标滚动。
        if max >= (1u32 << f32::MANTISSA_DIGITS) as f32 {
            return None;
        }
        Some(Self {
            target,
            pane: app.editor.panes.focused,
            doc: app.editor.active().map(|d| d.id),
            position,
            max,
            height,
            offset: 0.0,
        })
    }

    pub(super) fn matches(&self, app: &App) -> bool {
        self.target == ScrollTarget::Tree
            || (self.pane == app.editor.panes.focused
                && self.doc == app.editor.active().map(|d| d.id))
    }

    // 异步回调到达时可能已跳转、重排、切换文档。旧视图不能把当前位置改回去。
    fn valid(&self, app: &App) -> bool {
        self.matches(app)
            && app
                .scroll_range(self.target)
                .is_some_and(|(pos, max, height)| {
                    (pos - self.position).abs() < 0.5 && max == self.max && height == self.height
                })
    }

    fn sample(&mut self, app: &mut App, y: f32) -> bool {
        if !y.is_finite() || !self.valid(app) {
            return false;
        }
        let pos = y.clamp(0.0, self.max);
        let offset = (pos - y).round();
        if pos != self.position || offset != self.offset {
            if pos != self.position {
                if let ScrollTarget::Editor(id) = self.target {
                    app.scroll_editor_by_pixels(id, 0.0, self.position - pos);
                } else {
                    app.set_pane_scroll(self.target, pos);
                }
            }
            self.position = pos;
            self.offset = offset;
            app.request_redraw();
        }
        true
    }
}

impl App {
    /// 惯性保持在原来的区域。窗口不匹配或没有手势阶段时按普通滚动处理。
    pub(super) fn forward_scroll(&mut self, target: ScrollTarget, dy: f32) -> bool {
        let Some(window) = self.window.handle.as_ref() else {
            return false;
        };
        let Some(event) = Gesture::current(window, dy) else {
            self.scroll.wheel.native = None;
            return false;
        };
        let previous = self.scroll.wheel.native.take();
        if !self.can_stretch() {
            return false;
        }
        let session = if let Some(s) =
            previous.filter(|s| s.track.valid(self) && (s.track.target == target || event.momentum))
        {
            s
        } else {
            if (dy == 0.0 && !event.starts) || event.momentum {
                return false;
            }
            let Some(track) = Track::new(self, target) else {
                return false;
            };
            let Some(view) = ScrollView::new(window, track.height, track.max, track.position)
            else {
                return false;
            };
            NativeSession { view, track }
        };
        session.view.forward(&event);
        self.scroll.wheel.native = Some(session);
        true
    }

    pub(in crate::app) fn sample_native_scroll(&mut self) {
        let Some(mut session) = self.scroll.wheel.native.take() else {
            return;
        };
        let Some(y) = session.view.take_position() else {
            self.scroll.wheel.native = Some(session);
            return;
        };
        if !self.animations_on() {
            return;
        }
        let track = &mut session.track;
        let valid = if track.pane != self.editor.panes.focused && track.target != ScrollTarget::Tree
        {
            self.with_pane(track.pane, |app| track.sample(app, y))
        } else {
            track.sample(self, y)
        };
        if valid {
            self.scroll.wheel.native = Some(session);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_bounds_never_save_overscroll_or_override_a_jump() {
        let mut app = crate::app::snapshot::blank_app(false);
        app.editor.new_untitled_note();
        app.preview.markdown.doc = app.editor.active().map(|d| d.id);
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
