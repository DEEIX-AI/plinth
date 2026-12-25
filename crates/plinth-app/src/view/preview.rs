//! 预览的绘制：Markdown 预览的排版和绘制、表格预览、PDF 预览。
//!
//! `markdown` 排版并绘制 Markdown、图片和公式，`table` 绘制 xlsx、csv 工作簿的表格，`pdf` 逐页
//! 绘制渲染好的 PDF 页面；表格的
//! 读取（xlsx 包、数字格式、单元格文字）在 `plinth_preview::table`，这一层只管排版、绘制和
//! 命中测试。
//!
//! 图片预览画在编辑区里，见 `editor/picture.rs`。

pub(in crate::view) mod base;
pub(in crate::view) mod json;
#[cfg(test)]
pub(crate) use markdown::selection_rects_for_test;
pub(in crate::view) mod markdown;
pub(in crate::view) mod pdf;
pub(crate) mod table;

use crate::app::App;
use crate::icons;
use crate::theme::{BUTTON, Palette, RADIUS_ROW, ShadowLevel};
use crate::view::{ButtonState, center, draw_shadow, draw_toolbar_button, ui_baseline};
use plinth_render::{FontKind, Frame, Rect};

/// 预览开始绘制前保证纸面有底色，返回是否需要实际填充。
/// 分栏由 `draw_split` 铺底，完整预览复用窗口的最后一层不透明纸面。
pub(crate) fn background(app: &App, frame: &mut Frame<'_>, area: Rect) -> bool {
    let color = app.palette.editor_bg;
    if color.a == 1.0 {
        if area == app.layout.split {
            return false;
        }
        if area == app.layout.editor
            && app.theme_variant().backdrop.is_none()
            && !app.sidebar_vibrancy_active()
            && let Some((sheet, paper)) = super::base(app)
                .into_iter()
                .rev()
                .find(|(rect, _)| rect.w > 0.0 && rect.h > 0.0)
            && paper == color
            && sheet.intersect(area) == area
        {
            return false;
        }
    }
    frame.rect(area, color);
    true
}

/// 按最大百分比留出固定宽度，缩放时三个按钮都不移位。
fn zoom_group_rect(frame: &mut Frame<'_>, size: f32, right: f32, y: f32) -> Rect {
    let percent_w = (frame.measure(FontKind::Ui, size, "800%") + 12.0)
        .ceil()
        .max(44.0);
    let w = BUTTON * 2.0 + percent_w;
    Rect::new(right.round() - w, y.round(), w, BUTTON)
}

/// 图片、图表和 PDF 共用缩放条。返回缩小、还原、放大的实际点击区域。
fn draw_zoom_group(
    app: &App,
    frame: &mut Frame<'_>,
    group: Rect,
    clip: Rect,
    scale: f32,
    (min, max): (f32, f32),
    hovered: [bool; 3],
) -> [Rect; 3] {
    let p = &app.palette;
    let out = Rect::new(group.x, group.y, BUTTON, BUTTON);
    let reset = group.inset(BUTTON, 0.0);
    let zoom_in = Rect::new(group.right() - BUTTON, group.y, BUTTON, BUTTON);
    let buttons = [out, reset, zoom_in];
    frame.rect_clipped(group, p.toolbar_bg(false), RADIUS_ROW, clip);
    for (rect, hot) in buttons.into_iter().zip(hovered) {
        draw_toolbar_button(frame, p, rect, clip, ButtonState::hover(hot));
    }
    let ink = |limit| {
        if scale == limit {
            p.text_muted.alpha(0.4)
        } else {
            p.text_muted
        }
    };
    icons::minus(frame, center(out), 10.0, ink(min), clip);
    icons::plus(frame, center(zoom_in), 10.0, ink(max), clip);

    let size = app.fonts.ui_small;
    let percent = scale * 100.0;
    let label = if percent < 0.5 {
        "<1%".to_owned()
    } else {
        format!("{percent:.0}%")
    };
    let tw = frame.measure(FontKind::Ui, size, &label);
    let x = (center(reset).0 - tw / 2.0).round();
    frame.text(
        FontKind::Ui,
        size,
        x,
        ui_baseline(app, reset, size),
        &label,
        p.text,
        clip,
    );
    buttons
}

/// 绘制浮在预览内容上的菜单或卡片 `rect`（含细边框）：阴影、细边框和底色，裁剪到 `clip`；
/// 细边框画在卡片底色上，不透出下方的内容。
pub(in crate::view::preview) fn draw_floating_bar(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    clip: Rect,
) {
    let radius = p.nested_radius(p.control_radius, 2.0).min(p.popup_radius);
    frame.within(clip, |frame| {
        let covered = frame.covered(rect, radius);
        draw_shadow(frame, p, rect, radius, ShadowLevel::Popover, Some(covered));
        frame.rect_clipped(rect, p.popup_bg, radius, clip);
        frame.rect_clipped(rect, p.popup_border, radius, clip);
        let inner = rect.inset(1.0, 1.0);
        frame.rect_clipped(inner, p.popup_bg, p.inner_radius(radius, 1.0), clip);
    });
}
