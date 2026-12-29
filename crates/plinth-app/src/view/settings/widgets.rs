//! 设置页统一基础控件组件库：卡片底面、分组标题、徽标、按钮、开关、分段控件、
//! 下拉选择器、文本/组合输入框、数值步进器与带清除按钮的搜索框。
//!
//! 所有控件均显式接收 `clip: Rect`，并严格共用一致的圆角、描边、内边距与状态视觉规则
//! （正常 / 悬停 / 聚焦或菜单展开 / 禁用 / 出错）。

use std::borrow::Cow;

use plinth_cpui::widgets::{
    Button, ButtonVariant, Disableable, IconButton, Select, Stepper, Switch, paint_badge,
    paint_card_surface, paint_search_chrome, paint_segmented,
};
use plinth_cpui::{ButtonVariants, FrameInput, InputModality, Widget, render_with_input};
use plinth_render::{Color, Faux, FontKind, Frame, Rect};

use super::super::*;
use super::controls::over;
use crate::app::Focus;
use crate::icons::Direction;
use crate::layout::{Setting, SettingsLayout, SettingsPart, SliderParts, StepperParts};
pub(super) use crate::ui::widgets::BadgeTone;
use crate::ui::widgets::SearchChromeState;

/// 桌面端大标题（20px–22px）使用的 `SemiBold` 600 字重，避免合成粗体过重发闷。
pub(super) const SEMIBOLD: Faux = Faux {
    bold: false,
    italic: false,
    weight: Some(600),
};

pub(super) use crate::layout::settings::{BOLD, MEDIUM};

/// 在 `row` 内以 `SemiBold` 600 居中绘制页面大标题，返回末尾 x 坐标。
pub(super) fn label_semibold(
    frame: &mut Frame<'_>,
    app: &App,
    size: f32,
    (x, row): (f32, Rect),
    text: &str,
    color: Color,
    clip: Rect,
) -> f32 {
    let baseline = ui_baseline(app, row, size);
    frame.text_faux(FontKind::Ui, SEMIBOLD, size, x, baseline, text, color, clip)
}

/// 在 `row` 内以指定字号加粗居中绘制一段界面文本，返回末尾 x 坐标。
pub(super) fn label_bold(
    frame: &mut Frame<'_>,
    app: &App,
    size: f32,
    (x, row): (f32, Rect),
    text: &str,
    color: Color,
    clip: Rect,
) -> f32 {
    let baseline = ui_baseline(app, row, size);
    frame.text_faux(FontKind::Ui, BOLD, size, x, baseline, text, color, clip)
}

/// 在 `row` 内以正文字号 Medium 500 居中绘制一段界面文本，返回末尾 x 坐标。
pub(super) fn ui_text_medium(
    frame: &mut Frame<'_>,
    app: &App,
    x: f32,
    row: Rect,
    text: &str,
    color: Color,
    clip: Rect,
) -> f32 {
    let baseline = ui_baseline(app, row, app.fonts.ui);
    frame.text_faux(
        FontKind::Ui,
        MEDIUM,
        app.fonts.ui,
        x,
        baseline,
        text,
        color,
        clip,
    )
}

/// 按 Medium 500 字形测量宽度，在超出 `max`（逻辑像素）时从末尾截断并接上「…」。
pub(super) fn truncate_medium_end<'a>(
    frame: &mut Frame<'_>,
    text: &'a str,
    size: f32,
    max: f32,
) -> Cow<'a, str> {
    crate::layout::fit_text(text, max, false, |s| {
        frame.measure_faux(FontKind::Ui, MEDIUM, size, s)
    })
}

/// 设置分组卡片底色：浅色使用纯白，深色较画布适度提亮。
pub(super) fn card_bg(p: &Palette) -> Color {
    p.cpui_theme().surface
}

/// 设置分组卡片极细轮廓线颜色。
pub(super) fn card_border(p: &Palette) -> Color {
    p.cpui_theme().surface_border
}

/// 卡片内部行分隔线颜色：极克制的发丝细线。
pub(super) fn row_divider(p: &Palette) -> Color {
    p.cpui_theme().divider
}

/// 区域边界线（如侧栏分界、顶栏滚动分隔线）颜色。
pub(super) fn hairline(p: &Palette) -> Color {
    p.cpui_theme().hairline()
}

/// 无边框柔和控件底色（按钮、下拉选择器、步进器、字形胶囊等）。
pub(super) fn pill_bg(p: &Palette, hovered: bool) -> Color {
    p.cpui_theme().pill_bg(hovered)
}

/// 菜单展开或触发器按下态使用的柔和无边框加深底色。
pub(super) fn pill_bg_active(p: &Palette) -> Color {
    p.cpui_theme().pill_bg_active()
}

/// 主标题、页面大标题与设置项标题颜色：温和稳重不过分刺眼。
pub(super) fn title_color(p: &Palette) -> Color {
    p.cpui_theme().title_color()
}

/// 左侧导航栏底色：浅色温和冷灰，深色沿用窗口底色。
pub(super) fn sidebar_bg(p: &Palette) -> Color {
    if p.dark {
        p.frame_bg
    } else {
        over(p.frame_bg, Color::hex(0x000000).alpha(0.010))
    }
}

/// 右栏设置页面画布底色：浅色为通透柔和的纸面灰白，深色保持编辑区底色，使纯白卡片轻盈浮起。
pub(super) fn canvas_bg(p: &Palette) -> Color {
    if p.dark {
        p.editor_bg
    } else {
        over(p.popup_bg, Color::hex(0x000000).alpha(0.022))
    }
}

/// 设置行下方说明文字颜色：保持柔和层次，同时在任意主题下满足至少 4.5:1 的可读对比度。
pub(super) fn desc_color(p: &Palette) -> Color {
    let base = card_bg(p);
    plinth_theme::ColorPair::on(base, Color::hex(0).alpha(0.0), p.text_muted).foreground
}

/// 分组小标题颜色：安静贴合画布上方，同时在任意主题下满足至少 4.5:1 的可读对比度。
pub(super) fn section_heading_color(p: &Palette) -> Color {
    let base = canvas_bg(p);
    plinth_theme::ColorPair::on(base, Color::hex(0).alpha(0.0), p.text_muted).foreground
}

/// 左侧分类栏未选中项文字颜色。
pub(super) fn nav_label_color(p: &Palette) -> Color {
    over(sidebar_bg(p), p.text.alpha(0.86))
}

/// 左侧分类栏图标颜色。
pub(super) fn nav_icon_color(p: &Palette, current: bool) -> Color {
    if current {
        title_color(p)
    } else if p.dark {
        over(sidebar_bg(p), p.text.alpha(0.68))
    } else {
        over(sidebar_bg(p), Color::hex(0x000000).alpha(0.54))
    }
}

/// 绘制统一圆角设置卡片底面与 1 像素发丝轮廓线；浅色模式下在底缘补一条极轻投影线。
pub(super) fn card_surface(frame: &mut Frame<'_>, p: &Palette, rect: Rect, clip: Rect) {
    paint_card_surface(frame, p.cpui_theme(), rect, clip);
}

/// 在 `clip` 内构建设置区输入快照，当指针落在浮层 `occluder`（如悬浮拾色器）内时屏蔽底层交互。
pub(super) fn ui_input_excluding<A>(
    app: &App,
    clip: Rect,
    occluder: Option<Rect>,
) -> FrameInput<'static, A> {
    let mut input = app.settings_ui_input_in(clip);
    if let (Some(occ), Some((px, py))) = (occluder, input.pointer)
        && occ.contains(px, py)
    {
        input.pointer = None;
    }
    input
}

/// 返回在鼠标交互模态下、落在 `clip` 内且未被 `occluder` 遮挡的指针坐标。
pub(super) fn pointer_in(app: &App, clip: Rect, occluder: Option<Rect>) -> Option<(f32, f32)> {
    let input = ui_input_excluding::<()>(app, clip, occluder);
    (input.modality == InputModality::Mouse)
        .then_some(input.pointer)
        .flatten()
}

/// 判断鼠标指针是否在 `clip` 内、未被 `occluder` 遮挡且落在 `rect` 上。
pub(super) fn hovered_rect(app: &App, rect: Rect, clip: Rect, occluder: Option<Rect>) -> bool {
    pointer_in(app, clip, occluder).is_some_and(|(x, y)| rect.contains(x, y))
}

/// 使用 `plinth-cpui` [`IconButton::close`] 绘制设置区关闭 / 重置图标按钮（零 `hovered` 参数）。
/// Filter `Some(SettingsPart)` entries from a `plinth-cpui` [`HitMap`] and clip them to `clip`.
pub(super) fn clip_hits(
    hits: plinth_cpui::HitMap<Option<SettingsPart>>,
    clip: Rect,
) -> plinth_cpui::HitMap<SettingsPart> {
    let mut out = plinth_cpui::HitMap::new();
    for (rect, action) in hits.entries() {
        let Some(part) = *action else {
            continue;
        };
        let clipped = rect.intersect(clip);
        if clipped.w > 0.0 && clipped.h > 0.0 {
            out.push(clipped, part);
        }
    }
    out
}

pub(super) fn close_button(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    icon_size: f32,
    clip: Rect,
    occluder: Option<Rect>,
    action: Option<SettingsPart>,
) -> plinth_cpui::HitMap<SettingsPart> {
    let clipped = rect.intersect(clip);
    if clipped.w <= 0.0 || clipped.h <= 0.0 {
        return plinth_cpui::HitMap::new();
    }
    let theme = app.palette.cpui_theme();
    let ctx = app.ui_ctx(theme);
    let node = IconButton::close(action)
        .button_size(rect.w.min(rect.h))
        .icon_size(icon_size)
        .build(ctx)
        .w(rect.w)
        .h(rect.h);
    let input = ui_input_excluding(app, clip, occluder);
    let hits = frame.within(clip, |frame| {
        render_with_input(frame, ctx.basis, rect, node, input)
    });
    clip_hits(hits, clip)
}

/// 滑块和命中测试共用轨道坐标，读数区宽度固定，避免数字变化带动滑块跳动。
fn paint_recessed_track(
    frame: &mut Frame<'_>,
    groove: Rect,
    fill_span: Option<(f32, f32)>,
    dark: bool,
    accent_fill: Color,
    clip: Rect,
) {
    let r = groove.h / 2.0;
    let base = if dark {
        Color::hex(0xffffff).alpha(0.14)
    } else {
        Color::hex(0).alpha(0.095)
    };
    frame.rect_clipped(groove, base, r, clip);

    if let Some((start_x, end_x)) = fill_span {
        let x0 = start_x.min(end_x).max(groove.x);
        let x1 = start_x.max(end_x).min(groove.right());
        let w = x1 - x0;
        if w > 0.5 {
            frame.rect_clipped(Rect::new(x0, groove.y, w, groove.h), accent_fill, r, clip);
        }
    }

    let rim = if dark {
        Color::hex(0xffffff).alpha(0.06)
    } else {
        Color::hex(0).alpha(0.045)
    };
    let outline = plinth_render::rounded_outline(
        groove.x + 0.5,
        groove.y + 0.5,
        (groove.w - 1.0).max(0.0),
        (groove.h - 1.0).max(0.0),
        (r - 0.5).max(0.0),
    );
    frame.stroke(&outline, 1.0, rim, clip);
}

fn paint_macos_slider_thumb(
    frame: &mut Frame<'_>,
    cx: f32,
    cy: f32,
    dragging: bool,
    palette: &Palette,
    clip: Rect,
) {
    let dark = palette.dark;
    let (w, h) = if dragging {
        (
            crate::layout::TickSliderParts::THUMB_W + 1.5,
            crate::layout::TickSliderParts::THUMB_H + 1.0,
        )
    } else {
        (
            crate::layout::TickSliderParts::THUMB_W,
            crate::layout::TickSliderParts::THUMB_H,
        )
    };
    let r = h / 2.0;
    let knob = Rect::new(cx - w / 2.0, cy - h / 2.0, w, h);
    frame.within(clip, |frame| {
        for layer in palette.knob_shadows() {
            paint_shadow(frame, knob, r, layer, None);
        }
    });
    let rim = Color::hex(0).alpha(if dark { 0.24 } else { 0.065 });
    let fill = if dark {
        Color::hex(0xf5f5f7)
    } else {
        Color::hex(0xffffff)
    };
    frame.rect_clipped(knob, rim, r, clip);
    frame.rect_clipped(knob.inset(0.5, 0.5), fill, (r - 0.5).max(0.0), clip);
}

pub(super) fn transparency_slider(app: &App, frame: &mut Frame<'_>, rect: Rect, clip: Rect) {
    let p = &app.palette;
    let parts = SliderParts::new(rect);
    let step = app.sidebar_transparency_step();
    let fraction = app.sidebar_transparency_fraction();
    let track_cy = rect.y + 11.0;
    let groove = Rect::new(parts.bar.x, track_cy - 3.0, parts.bar.w, 6.0);
    let knob_x = parts.knob_x(fraction);
    let fill = (step > 0).then_some((groove.x, knob_x));
    paint_recessed_track(frame, groove, fill, p.dark, p.accent_fill, clip);

    let ticks = crate::app::settings::SIDEBAR_TRANSPARENCY_STOPS.len();
    let dot_y = track_cy + 10.5;
    let denom = (ticks - 1) as f32;
    let dot_color = p.text.alpha(if p.dark { 0.24 } else { 0.19 });
    for i in 0..ticks {
        let tx = parts.track.x + parts.track.w * (i as f32 / denom);
        frame.rect_clipped(
            Rect::new(tx - 1.0, dot_y - 1.0, 2.0, 2.0),
            dot_color,
            1.0,
            clip,
        );
    }

    let dragging = app.slider_dragging(Setting::SidebarTransparency);
    paint_macos_slider_thumb(frame, knob_x, track_cy, dragging, p, clip);
}

/// 绘制原生 macOS 精致离散刻度滑杆：纤细凹槽轨道、克制的主刻度点、柔光悬停反馈、
/// 高斯阴影胶囊滑块以及右对齐两段式数字+单位读数（可编辑项支持点击内联输入）。
pub(super) fn tick_slider(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    setting: Setting,
    clip: Rect,
    editing: &mut Option<(Setting, TextField)>,
) -> Option<Rect> {
    let clipped = rect.intersect(clip);
    if clipped.w <= 0.0 || clipped.h <= 0.0 {
        return None;
    }
    let spec = setting.slider_spec_for(app.body_supports_light())?;
    let parts = crate::layout::TickSliderParts::new(rect);
    let fraction = spec.fraction(app.slider_value(setting));
    let track_cy = rect.y + rect.h * 0.5 - 2.0;
    let groove = Rect::new(parts.bar.x, track_cy - 2.25, parts.bar.w, 4.5);
    let knob_x = parts.knob_x(fraction);
    let origin_x = parts.knob_x(spec.origin_fraction);
    let p = &app.palette;

    let fill = if spec.origin_fraction == 0.0 {
        (fraction > 0.0).then_some((groove.x, knob_x))
    } else {
        ((knob_x - origin_x).abs() > 0.5).then_some((origin_x, knob_x))
    };
    paint_recessed_track(frame, groove, fill, p.dark, p.accent_fill, clip);

    // 克制显示刻度：少于 6 档全显，多档位只画主刻度与首尾/原点（避免密集圆点干扰视觉）。
    if spec.ticks >= 2 {
        let dot_y = track_cy + 9.0;
        let denom = (spec.ticks - 1) as f32;
        let stride = if spec.ticks <= 6 {
            1
        } else if spec.ticks <= 14 {
            2
        } else {
            4
        };
        for i in 0..spec.ticks {
            let t = i as f32 / denom;
            let is_origin = spec.origin_fraction > 0.0 && (t - spec.origin_fraction).abs() < 0.01;
            let is_end = i == 0 || i + 1 == spec.ticks;
            if !is_end && !is_origin && i % stride != 0 {
                continue;
            }
            let tx = parts.track.x + parts.track.w * t;
            let (r, color) = if is_origin {
                (1.25, p.text.alpha(if p.dark { 0.48 } else { 0.38 }))
            } else {
                (1.0, p.text.alpha(if p.dark { 0.22 } else { 0.16 }))
            };
            frame.rect_clipped(
                Rect::new(tx - r, dot_y - r, r * 2.0, r * 2.0),
                color,
                r,
                clip,
            );
        }
    }

    let dragging = app.slider_dragging(setting);
    let track_hovered = !dragging && hovered_rect(app, parts.bar, clip, None);
    if track_hovered {
        let halo = Rect::new(
            knob_x - crate::layout::TickSliderParts::THUMB_W * 0.5 - 2.0,
            track_cy - crate::layout::TickSliderParts::THUMB_H * 0.5 - 2.0,
            crate::layout::TickSliderParts::THUMB_W + 4.0,
            crate::layout::TickSliderParts::THUMB_H + 4.0,
        );
        frame.rect_clipped(
            halo,
            p.accent.alpha(if p.dark { 0.18 } else { 0.12 }),
            halo.h * 0.5,
            clip,
        );
    }
    paint_macos_slider_thumb(frame, knob_x, track_cy, dragging, p, clip);

    if let Some((editing_setting, mut field)) = editing.take_if(|(s, _)| *s == setting) {
        let box_h = 22.0_f32.min(rect.h);
        let box_y = (track_cy - box_h / 2.0).clamp(rect.y, rect.bottom() - box_h);
        let box_rect = Rect::new(parts.value.x, box_y, parts.value.w, box_h);
        let (accent, editor_bg) = (app.palette.accent, app.palette.editor_bg);
        frame.rect_clipped(box_rect, accent, 6.0, clip);
        frame.rect_clipped(box_rect.inset(1.0, 1.0), editor_bg, 5.0, clip);
        let focused = app.focus == Focus::Setting;
        let caret = frame.within(clip, |frame| {
            draw_bar_field_sized(
                app,
                frame,
                box_rect.inset(4.0, 2.0),
                &mut field,
                "",
                focused,
                app.fonts.ui_small,
            )
        });
        *editing = Some((editing_setting, field));
        return caret;
    }

    let raw_label = app.slider_label(setting);
    let value_hovered = setting.stepper_editable() && hovered_rect(app, parts.value, clip, None);
    let label_rect = Rect::new(parts.value.x, track_cy - 9.0, parts.value.w, 18.0);
    if value_hovered {
        frame.rect_clipped(
            parts.value.inset(1.0, 3.0),
            if p.dark {
                Color::hex(0xffffff).alpha(0.08)
            } else {
                Color::hex(0x000000).alpha(0.045)
            },
            5.0,
            clip,
        );
    }

    let right_x = parts.value.right() - if value_hovered { 4.0 } else { 0.0 };
    let (num_part, unit_part) = if let Some(n) = raw_label.strip_suffix(" px") {
        (n, " px")
    } else if let Some(n) = raw_label.strip_suffix(" em") {
        (n, " em")
    } else {
        (raw_label.as_str(), "")
    };
    let unit_w = if unit_part.is_empty() {
        0.0
    } else {
        frame.measure(FontKind::Ui, app.fonts.ui_small, unit_part)
    };
    let num_shown = truncate_end(
        frame,
        num_part,
        app.fonts.ui_small,
        (parts.value.w - unit_w - 4.0).max(0.0),
    );
    let num_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &num_shown);
    let num_x = (right_x - unit_w - num_w).max(parts.value.x);
    let num_color = if value_hovered {
        p.text
    } else {
        title_color(p)
    };
    ui_text_small(frame, app, num_x, label_rect, &num_shown, num_color, clip);
    if !unit_part.is_empty() {
        ui_text_small(
            frame,
            app,
            num_x + num_w,
            label_rect,
            unit_part,
            p.text_dim,
            clip,
        );
    }
    None
}

/// 绘制右对齐「恢复默认」小文字链接，带柔和强调色悬停胶囊底。
pub(super) fn reset_link(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    enabled: bool,
    clip: Rect,
) {
    let p = &app.palette;
    let hovered = enabled && hovered_rect(app, rect, clip, None);
    let hover_bg = p.tint_accent(TintTier::Soft);
    if hovered {
        frame.rect_clipped(rect.inset(2.0, 2.0), hover_bg, p.control_radius, clip);
    }
    let w = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
    let tx = rect.right() - 8.0 - w;
    let color = if enabled {
        let bg = if hovered {
            hover_bg
        } else {
            Color::hex(0).alpha(0.0)
        };
        plinth_theme::ColorPair::on(card_bg(p), bg, p.accent).foreground
    } else {
        p.text_dim
    };
    ui_text_small(frame, app, tx, rect, label, color, clip);
}

/// 绘制设置分组上方的小标题（Medium 500 轻量锚点，克制弱化色）。
pub(super) fn section_heading(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    title: &str,
    clip: Rect,
) -> f32 {
    let label = truncate_end(frame, title, app.fonts.ui_small, rect.w);
    let baseline = ui_baseline(app, rect, app.fonts.ui_small);
    frame.text_faux(
        FontKind::Ui,
        MEDIUM,
        app.fonts.ui_small,
        rect.x,
        baseline,
        &label,
        section_heading_color(&app.palette),
        clip,
    )
}

/// 绘制统一圆角徽标（Beta、计划中、推荐、已安装、云端同步来源等）。
pub(super) fn badge(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    tone: BadgeTone,
    clip: Rect,
) {
    badge_with_palette(app, &app.palette, frame, rect, label, tone, clip);
}

pub(super) fn badge_with_palette(
    app: &App,
    palette: &Palette,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    tone: BadgeTone,
    clip: Rect,
) {
    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    paint_badge(
        frame,
        palette.cpui_theme(),
        basis,
        rect,
        label,
        app.fonts.ui_small,
        tone,
        clip,
    );
}

/// 设置页按钮的外观与可用状态。
pub(super) struct ButtonStyle<'a> {
    pub label: &'a str,
    pub font_size: f32,
    pub role: ButtonRole,
    pub enabled: bool,
    pub action: Option<SettingsPart>,
}

/// 绘制指定字号的统一操作按钮，按 `clip` 裁剪。
pub(super) fn button_sized(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    style: ButtonStyle<'_>,
    clip: Rect,
) -> plinth_cpui::HitMap<SettingsPart> {
    button_sized_with_focus(app, frame, rect, style, false, clip)
}

fn button_sized_with_focus(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    style: ButtonStyle<'_>,
    focused: bool,
    clip: Rect,
) -> plinth_cpui::HitMap<SettingsPart> {
    let ButtonStyle {
        label,
        font_size,
        role,
        enabled,
        action,
    } = style;
    let clipped = rect.intersect(clip);
    if clipped.w <= 0.0 || clipped.h <= 0.0 {
        return plinth_cpui::HitMap::new();
    }
    let theme = app.palette.cpui_theme();
    let ctx = app.ui_ctx(theme);
    let shown = truncate_end(frame, label, font_size, (rect.w - 12.0).max(0.0)).into_owned();
    let variant = match role {
        ButtonRole::Primary => ButtonVariant::Primary,
        ButtonRole::Normal => ButtonVariant::Secondary,
        ButtonRole::Destructive => ButtonVariant::Danger,
    };
    let node = Button::new(shown, action)
        .variant(variant)
        .fixed_width(rect.w)
        .height(rect.h)
        .radius(theme.control_radius())
        .text_size(font_size)
        .disabled(!enabled)
        .build(ctx);
    let mut input = app.settings_ui_input_in(clip);
    if focused && enabled {
        input = input
            .with_focused(Some(&action))
            .with_modality(plinth_cpui::InputModality::Keyboard);
    }
    let hits = frame.within(clip, |frame| {
        render_with_input(frame, ctx.basis, rect, node, input)
    });
    clip_hits(hits, clip)
}

/// 开关控件的当前状态。
pub(super) struct SwitchState {
    pub setting: Option<Setting>,
    pub part: Option<SettingsPart>,
    pub on: bool,
    pub enabled: bool,
}

/// 绘制开关控件，支持动画进度、悬停微亮与禁用态。
pub(super) fn switch(
    app: &App,
    frame: &mut Frame<'_>,
    track: Rect,
    state: SwitchState,
    clip: Rect,
) -> plinth_cpui::HitMap<SettingsPart> {
    let SwitchState {
        setting,
        part,
        on,
        enabled,
    } = state;
    let clipped = track.intersect(clip);
    if clipped.w <= 0.0 || clipped.h <= 0.0 {
        return plinth_cpui::HitMap::new();
    }
    let target = if on { 1.0 } else { 0.0 };
    let t = match (setting, app.settings.switch_slide) {
        (Some(s), Some((sliding, clock))) if sliding == s => clock.between(1.0 - target, target),
        _ => target,
    };
    let theme = app.palette.cpui_theme();
    let ctx = app.ui_ctx(theme);
    let action = part.or_else(|| setting.map(SettingsPart::Switch));
    let node = Switch::new(on, action)
        .progress(t)
        .width(track.w)
        .height(track.h)
        .disabled(!enabled)
        .build(ctx);
    let input = app.settings_ui_input_in(clip);
    let hits = frame.within(clip, |frame| {
        render_with_input(frame, ctx.basis, track, node, input)
    });
    clip_hits(hits, clip)
}

/// 绘制分段控件（底槽、滑块过渡、各段悬停高亮与文字）。
pub(super) fn segmented(
    app: &App,
    frame: &mut Frame<'_>,
    setting: Setting,
    track: Rect,
    layout: &SettingsLayout,
    clip: Rect,
) {
    let Some(labels) = setting.segmented_labels_for(app.body_supports_light()) else {
        return;
    };
    let Some(segs) = layout.segment_rects(setting) else {
        return;
    };
    if segs.is_empty() {
        return;
    }
    let active = app.segmented_index(setting).min(segs.len() - 1);
    let slot = segs
        .get(active)
        .copied()
        .map(|to| match app.settings.segment_slide {
            Some((s, from_idx, clock)) if s == setting => match segs.get(from_idx).copied() {
                Some(from) => Rect::new(
                    clock.between(from.x, to.x),
                    to.y,
                    clock.between(from.w, to.w),
                    to.h,
                ),
                None => to,
            },
            _ => to,
        });
    if setting == Setting::Theme {
        segmented_pills(
            app,
            frame,
            track,
            SegmentedPills {
                segs,
                labels: &["", "", ""],
                active,
                occluder: None,
                slot_override: slot,
            },
            clip,
        );
        super::themes::mode_icons(app, frame, segs, active, clip);
        return;
    }
    let resolved_labels: Vec<&'static str> = labels.iter().map(|f| f()).collect();
    segmented_pills(
        app,
        frame,
        track,
        SegmentedPills {
            segs,
            labels: &resolved_labels,
            active,
            occluder: None,
            slot_override: slot,
        },
        clip,
    );
}

/// 多段胶囊选择器的几何、文案与遮挡参数。
pub(super) struct SegmentedPills<'a> {
    pub segs: &'a [Rect],
    pub labels: &'a [&'a str],
    pub active: usize,
    pub occluder: Option<Rect>,
    pub slot_override: Option<Rect>,
}

/// 绘制通用的多段胶囊选择器（被 [`segmented`]、字体筛选项与主题工作室分页共用）。
pub(super) fn segmented_pills(
    app: &App,
    frame: &mut Frame<'_>,
    track: Rect,
    pills: SegmentedPills<'_>,
    clip: Rect,
) {
    let SegmentedPills {
        segs,
        labels,
        active,
        occluder,
        slot_override,
    } = pills;
    let hovered_idx = pointer_in(app, clip, occluder)
        .and_then(|(x, y)| segs.iter().position(|r| r.contains(x, y)));
    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    paint_segmented(
        frame,
        app.palette.cpui_theme(),
        basis,
        track,
        segs,
        labels,
        active,
        hovered_idx,
        slot_override,
        app.fonts.ui_small,
        clip,
    );
}

/// 下拉选择器触发器的状态。
pub(super) struct SelectState {
    pub enabled: bool,
    pub open: bool,
    pub part: Option<SettingsPart>,
}

enum TriggerKind {
    Dropdown { open: bool },
    Subpage,
}

struct TriggerSpec<'a> {
    text: &'a str,
    enabled: bool,
    kind: TriggerKind,
    part: Option<SettingsPart>,
}

/// 绘制统一带边框的下拉选择器（Select）触发器。
pub(super) fn select(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    text: &str,
    state: SelectState,
    clip: Rect,
) -> plinth_cpui::HitMap<SettingsPart> {
    picker_trigger(
        app,
        frame,
        rect,
        TriggerSpec {
            text,
            enabled: state.enabled,
            kind: TriggerKind::Dropdown { open: state.open },
            part: state.part,
        },
        clip,
    )
}

/// 绘制打开二级设置页面的触发器（与 [`select`] 共用外观，右侧使用右向箭头）。
pub(super) fn subpage_trigger(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    text: &str,
    enabled: bool,
    part: Option<SettingsPart>,
    clip: Rect,
) -> plinth_cpui::HitMap<SettingsPart> {
    picker_trigger(
        app,
        frame,
        rect,
        TriggerSpec {
            text,
            enabled,
            kind: TriggerKind::Subpage,
            part,
        },
        clip,
    )
}

fn picker_trigger(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    spec: TriggerSpec<'_>,
    clip: Rect,
) -> plinth_cpui::HitMap<SettingsPart> {
    let TriggerSpec {
        text,
        enabled,
        kind,
        part,
    } = spec;
    let (open, chevron_right) = match kind {
        TriggerKind::Dropdown { open } => (open, false),
        TriggerKind::Subpage => (false, true),
    };
    let clipped = rect.intersect(clip);
    if clipped.w <= 0.0 || clipped.h <= 0.0 {
        return plinth_cpui::HitMap::new();
    }
    let theme = app.palette.cpui_theme();
    let ctx = app.ui_ctx(theme);
    let builder = Select::new(text, part)
        .width(rect.w)
        .height(rect.h)
        .open(open)
        .chevron_right(chevron_right)
        .disabled(!enabled);
    let node = builder.build(ctx);
    let input = app.settings_ui_input_in(clip);
    let hits = frame.within(clip, |frame| {
        render_with_input(frame, ctx.basis, rect, node, input)
    });
    clip_hits(hits, clip)
}

/// 输入框（含字体组合框）绘制参数。
pub(super) struct InputState<'a> {
    pub placeholder: &'a str,
    pub configured: Option<String>,
    pub font_combo: bool,
    pub enabled: bool,
    pub editing: bool,
    pub menu_open: bool,
    pub has_error: bool,
}

/// 绘制统一带边框的文本输入框或字体组合框，空闲态与编辑态均左对齐，点击不产生横向跳动。
pub(super) fn text_input(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    state: InputState<'_>,
    clip: Rect,
    editing: &mut Option<(Setting, TextField)>,
) -> Option<Rect> {
    let p = &app.palette;
    let ptr = state.enabled.then(|| pointer_in(app, clip, None)).flatten();
    let menu_hovered = state.enabled
        && state.font_combo
        && ptr.is_some_and(|(x, y)| crate::layout::font_menu_button(rect).contains(x, y));
    let hovered = state.enabled && !menu_hovered && ptr.is_some_and(|(x, y)| rect.contains(x, y));
    let radius = if p.control_radius_explicit {
        p.control_radius
    } else {
        RADIUS_ROW + 1.0
    };

    if state.editing {
        let ring = if state.has_error {
            p.error
        } else {
            p.accent.alpha(0.85)
        };
        frame.rect_clipped(rect.inset(-1.5, -1.5), ring, radius + 1.5, clip);
        frame.rect_clipped(rect, card_bg(p), radius, clip);
    } else if state.menu_open && state.enabled {
        frame.rect_clipped(rect, pill_bg_active(p), radius, clip);
        let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
        frame.stroke(&outline, 1.0, hairline(p), clip);
    } else {
        let bg = if !state.enabled {
            if p.dark {
                Color::hex(0xFFFFFF).alpha(0.04)
            } else {
                Color::hex(0x000000).alpha(0.025)
            }
        } else {
            pill_bg(p, hovered)
        };
        frame.rect_clipped(rect, bg, radius, clip);
        let border = if state.has_error {
            Some(p.error)
        } else if let Some(explicit) = p.control_border_explicit.filter(|_| state.enabled) {
            Some(explicit)
        } else if state.enabled && !p.dark {
            Some(card_border(p))
        } else {
            None
        };
        if let Some(border) = border {
            let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
            frame.stroke(&outline, 1.0, border, clip);
        }
    }

    let area = if state.font_combo {
        let button = crate::layout::font_menu_button(rect);
        Rect::new(
            rect.x + 10.0,
            rect.y,
            (button.x - rect.x - 10.0).max(0.0),
            rect.h,
        )
    } else {
        rect.inset(10.0, 0.0)
    };

    let draw_combo_button = |frame: &mut Frame<'_>| {
        if !state.font_combo {
            return;
        }
        let button = crate::layout::font_menu_button(rect);
        if menu_hovered {
            frame.rect_clipped(button, p.controls().ghost.hover.background, radius, clip);
        }
        frame.rect_clipped(
            Rect::new(button.x, rect.y + 6.0, 1.0, (rect.h - 12.0).max(0.0)),
            row_divider(p),
            0.0,
            clip,
        );
        icons::chevron(
            frame,
            (
                rect.right() - SETTINGS_GLYPH_PAD - 4.0,
                rect.y + rect.h / 2.0,
            ),
            6.0,
            Direction::Down,
            if menu_hovered || hovered || state.menu_open {
                p.controls()
                    .secondary
                    .resolve(
                        state.enabled,
                        menu_hovered || hovered,
                        state.menu_open && !menu_hovered,
                    )
                    .foreground
            } else {
                p.text_muted
            },
            clip,
        );
    };

    if state.editing {
        let focused = app.focus == Focus::Setting;
        let (setting, mut field) = editing.take().expect("刚刚判断过在编辑");
        let caret = draw_bar_field(app, frame, area, &mut field, state.placeholder, focused);
        *editing = Some((setting, field));
        draw_combo_button(frame);
        return caret;
    }

    let is_placeholder = state.configured.is_none();
    let text = state
        .configured
        .map_or(Cow::Borrowed(state.placeholder), Cow::Owned);
    let color = if !state.enabled || (is_placeholder && !state.menu_open) {
        p.text_dim
    } else {
        p.controls()
            .secondary
            .resolve(true, false, state.menu_open)
            .foreground
    };
    let size = app.fonts.ui;
    let list = if state.font_combo {
        plinth_config::font_list(Some(&text))
    } else {
        Vec::new()
    };
    let (main, more) = match list.split_first() {
        Some((first, rest)) if !rest.is_empty() => (*first, format!(" +{}", rest.len())),
        Some((first, _)) => (*first, String::new()),
        None => (text.as_ref(), String::new()),
    };
    let more_w = frame.measure(FontKind::Ui, size, &more);
    let room = (area.w - more_w).max(0.0);
    let path = main.contains(['/', '\\']);
    let main = if state.font_combo && !path {
        truncate_end(frame, main, size, room)
    } else {
        ellipsize(frame, main, size, room)
    };
    let end = ui_text(frame, app, area.x, area, &main, color, area);
    if !more.is_empty() {
        ui_text(frame, app, end, area, &more, p.text_dim, area);
    }
    draw_combo_button(frame);
    None
}

/// 绘制统一带边框、支持直接点击中间值键入编辑的数值步进器 `[ − | 数值 | + ]`。
pub(super) fn stepper(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    setting: Setting,
    clip: Rect,
    editing_state: &mut Option<(Setting, TextField)>,
) -> (Option<Rect>, plinth_cpui::HitMap<SettingsPart>) {
    let clipped = rect.intersect(clip);
    if clipped.w <= 0.0 || clipped.h <= 0.0 {
        return (None, plinth_cpui::HitMap::new());
    }
    let parts = StepperParts::new(rect);
    let (value, at_min, at_max) = app.setting_value(setting);
    let editing = matches!(editing_state, Some((s, _)) if *s == setting);
    let theme = app.palette.cpui_theme();
    let ctx = app.ui_ctx(theme);
    let editable = setting.stepper_editable();
    let node = Stepper::new(
        value.as_str(),
        (
            Some(SettingsPart::Decrease(setting)),
            editable.then_some(SettingsPart::Field(setting)),
            Some(SettingsPart::Increase(setting)),
        ),
    )
    .width(rect.w)
    .height(rect.h)
    .button_width(parts.minus.w)
    .can_decrease(!at_min)
    .can_increase(!at_max)
    .editable(editable)
    .editing(editing)
    .build(ctx);
    let input = app.settings_ui_input_in(clip);
    let hits = clip_hits(
        frame.within(clip, |frame| {
            render_with_input(frame, ctx.basis, rect, node, input)
        }),
        clip,
    );
    if editing {
        let focused = app.focus == Focus::Setting;
        let (editing_setting, mut field) = editing_state.take().expect("刚刚判断过在编辑");
        let caret = frame.within(clip, |frame| {
            draw_bar_field_sized(
                app,
                frame,
                parts.value.inset(5.0, 0.0),
                &mut field,
                "",
                focused,
                app.fonts.ui,
            )
        });
        *editing_state = Some((editing_setting, field));
        return (caret, hits);
    }
    (None, hits)
}

/// 搜索框的底色、图标、输入文字、选区和光标必须使用同一个局部调色板。
pub(super) struct SearchField<'a> {
    pub palette: &'a Palette,
    pub rect: Rect,
    pub placeholder: &'a str,
    pub focused: bool,
    pub clear: Option<Rect>,
    pub trailing_limit: f32,
}

pub(super) fn search_field(
    app: &App,
    frame: &mut Frame<'_>,
    field: &mut TextField,
    search: SearchField<'_>,
) -> Option<Rect> {
    let SearchField {
        palette: p,
        rect: search,
        placeholder,
        focused,
        clear,
        trailing_limit,
    } = search;
    let icon_color = nav_icon_color(p, false);
    let clear_hovered = clear.is_some_and(|r| hovered_rect(app, r, search, None));
    paint_search_chrome(
        frame,
        p.cpui_theme(),
        search,
        SearchChromeState {
            focused,
            fill: None,
            icon_color,
            clear,
            clear_hovered,
        },
        search.inset(-2.0, -2.0),
    );
    let text_x = search.x + 26.0;
    let right_limit = clear.map_or(trailing_limit, |r| r.x - 4.0);
    let area = Rect::new(text_x, search.y, (right_limit - text_x).max(0.0), search.h);
    let style = fields::BarFieldStyle::ui(app, area, app.fonts.ui, p);
    fields::draw_bar_field_styled(app, frame, area, field, placeholder, focused, style)
}
