//! 设置浮层的帧快照缓存、进出场动画与滚动背景复用绘制。

use plinth_render::{FontKind, Frame};

use super::super::*;
use super::{RADIUS_CARD, draw_dialog};
use crate::app::DialogCache;
use crate::layout::SettingsLayout;

/// 返回设置浮层的布局：绘制期间渲染器不在 `App` 中，文字改用 `frame` 量宽度。
fn layout(app: &App, frame: &mut Frame<'_>) -> SettingsLayout {
    app.settings_layout_with(&mut |style, size, text| {
        frame.measure_faux(FontKind::Ui, style, size, text)
    })
}

/// 绘制设置浮层：遮罩、卡片、分类栏、标题和当前页的内容。
pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    icons::set_style(app.effective_icon_style());
    let layout = layout(app, frame);
    if app.settings.motion.is_some() {
        // 动画开头：底下的窗口已绘制完成，保存为快照；再绘制一张原大、不透明的卡片并保存，
        // 之后恢复底下的窗口。后续每帧直接用这两张快照（`draw_cached`），不必每帧重绘整个窗口
        // 和整张卡片（在 2× 缩放的屏幕上每帧需要二三十毫秒，动画只有几帧，会明显掉帧）。
        let base = frame.snapshot(frame.bounds());
        draw_dialog(app, frame, &layout);
        let card = frame.snapshot(layout.card);
        app.settings
            .snapshots
            .set_motion(DialogCache { base, card });
        draw_motion(app, frame, &layout);
        return;
    }

    // 遮罩颜色很淡，只略微压暗下层内容，卡片自身靠阴影浮起。遮罩铺满整个窗口（与动画途中相同），
    // 卡片移到哪里，下方都已压暗。
    let p = &app.palette;
    frame.rect(app.layout.window, p.scrim);
    // 开始滚动或拖动时保存已绘制的窗口和遮罩，期间不再重绘（`draw_scrolling`）。
    if app.settings.scrolled_at.is_some() && !app.settings.snapshots.has_scroll_base() {
        app.settings
            .snapshots
            .set_scroll_base(frame.snapshot(frame.bounds()));
    }
    crate::view::draw_card_frame(frame, p, layout.card, RADIUS_CARD);
    draw_dialog(app, frame, &layout);
}

/// 绘制设置页滚动或拖动期间的一帧：恢复保存的窗口画面（含遮罩），只重绘卡片，返回 `true`。
///
/// 没有快照，或窗口尺寸、缩放比例已变化时返回 `false`，由调用方完整绘制并重新保存快照。
pub(crate) fn draw_scrolling(app: &mut App, frame: &mut Frame<'_>) -> bool {
    icons::set_style(app.effective_icon_style());
    if !app.settings_reuses_base(frame.bounds(), frame.scale()) {
        return false;
    }
    let Some(base) = app.settings.snapshots.scroll_base() else {
        return false;
    };
    // `tint` 全透明时 `restore_tinted` 原样恢复快照。
    frame.restore_tinted(base, app.palette.scrim.alpha(0.0));
    let layout = layout(app, frame);
    crate::view::draw_card_frame(frame, &app.palette, layout.card, RADIUS_CARD);
    draw_dialog(app, frame, &layout);
    true
}

/// 设置浮层出现、消失的动画途中：有开头存下的快照时，直接拿来绘制这一帧，返回 `true`；没有
/// 快照或窗口尺寸、缩放倍数变化时返回 `false`，照常绘制（绘制时重新保存快照）。
pub(crate) fn draw_cached(app: &mut App, frame: &mut Frame<'_>) -> bool {
    if app.settings.motion.is_none() {
        return false;
    }
    let layout = layout(app, frame);
    if !app
        .settings
        .snapshots
        .motion_covers(frame.bounds(), layout.card, frame.scale())
    {
        return false;
    }
    draw_motion(app, frame, &layout);
    true
}

/// 绘制动画途中的一帧：恢复底下的窗口、压上淡入淡出的遮罩（一次绘制完成）；卡片当作一个图层叠
/// 上去，与 `⌘P` 面板、输入条用同一套方式（`blend_card`、`dialog_curve`）。
fn draw_motion(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let p = &app.palette;
    let curve = match app.settings.motion {
        Some((opening, clock)) => crate::app::animation::dialog_curve(opening, clock),
        None => (1.0, 1.0),
    };
    let Some(cache) = app.settings.snapshots.motion() else {
        return;
    };
    // 卡片半透明时，透过卡片看到的下层也该压暗：遮罩铺满整个窗口。
    frame.with_opacity(curve.0, |frame| frame.restore_tinted(&cache.base, p.scrim));
    crate::view::blend_card(
        frame,
        p,
        (layout.card, &cache.card),
        crate::view::Card::Dialog,
        curve,
    );
}

/// Draw the same settings controls directly into their native window.
pub(in crate::view) fn draw_window(app: &mut App, frame: &mut Frame<'_>) {
    icons::set_style(app.effective_icon_style());
    let layout = layout(app, frame);
    draw_dialog(app, frame, &layout);
}
