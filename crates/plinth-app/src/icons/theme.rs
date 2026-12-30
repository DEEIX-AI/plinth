//! 图标绘制入口只接收 Frame。将当前窗口的映射限制在本次绘制内，嵌套绘制结束后恢复。
use std::cell::RefCell;

use plinth_plugin::UiIcons;
use plinth_render::{Color, Frame, Rect};

thread_local! {
    static CURRENT: RefCell<Option<UiIcons>> = const { RefCell::new(None) };
}

struct Scope(Option<UiIcons>);

impl Drop for Scope {
    fn drop(&mut self) {
        CURRENT.set(self.0.take());
    }
}

pub(crate) fn enter(icons: Option<UiIcons>) -> impl Drop {
    Scope(CURRENT.replace(icons))
}

pub(super) fn draw(
    frame: &mut Frame<'_>,
    slug: &str,
    (cx, cy): (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) -> bool {
    let image = CURRENT.with_borrow(|icons| {
        let icons = icons.as_ref()?;
        let rgb = [color.r, color.g, color.b].map(|v| (v * 255.0).round() as u8);
        icons.get(slug, rgb)
    });
    let Some(image) = image else {
        return false;
    };
    let scale = frame.scale();
    let side = (size * scale).round() / scale;
    let start = |c: f32| ((c - side * 0.5) * scale).round() / scale;
    let rect = Rect::new(start(cx), start(cy), side, side);
    frame.with_opacity(color.a, |frame| {
        frame.pixels_scaled(rect, image.width, image.height, &image.rgba, clip);
    });
    true
}
