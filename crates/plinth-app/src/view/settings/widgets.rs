//! 设置页统一基础控件组件库：卡片底面、分组标题、徽标、按钮、开关、分段控件、
//! 下拉选择器、文本/组合输入框、数值步进器与带清除按钮的搜索框。
//!
//! 所有控件均显式接收 `clip: Rect`，并严格共用一致的圆角、描边、内边距与状态视觉规则
//! （正常 / 悬停 / 聚焦或菜单展开 / 禁用 / 出错）。

use std::borrow::Cow;

use plinth_render::{Color, Faux, FontKind, Frame, Rect};

use super::super::*;
use super::controls::{over, segment_colors};
use crate::app::Focus;
use crate::icons::Direction;
use crate::layout::{Setting, SettingsLayout, SettingsPart, StepperParts};

/// 页面大标题与卡片标题使用的半粗/粗体字形参数。
pub(super) const BOLD: Faux = Faux {
    bold: true,
    italic: false,
    weight: None,
};

/// 设置项标题与当前导航项使用的中等字重（Medium 500）字形参数，兼顾清晰度与克制感。
pub(super) const MEDIUM: Faux = Faux {
    bold: false,
    italic: false,
    weight: Some(500),
};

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

/// 徽标（Pill）色调分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BadgeTone {
    Neutral,
    Accent,
    Success,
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

/// 设置分组卡片底色：浅色使用纯白，深色较画布适度提亮。
pub(super) fn card_bg(p: &Palette) -> Color {
    if p.dark {
        over(p.editor_bg, Color::hex(0xFFFFFF).alpha(0.036))
    } else {
        p.popup_bg
    }
}

/// 设置分组卡片极细轮廓线颜色。
pub(super) fn card_border(p: &Palette) -> Color {
    if p.dark {
        Color::hex(0xFFFFFF).alpha(0.085)
    } else {
        Color::hex(0x000000).alpha(0.068)
    }
}

/// 卡片内部行分隔线颜色：极克制的发丝细线。
pub(super) fn row_divider(p: &Palette) -> Color {
    if p.dark {
        Color::hex(0xFFFFFF).alpha(0.06)
    } else {
        Color::hex(0x000000).alpha(0.055)
    }
}

/// 区域边界线（如侧栏分界、顶栏滚动分隔线）颜色。
pub(super) fn hairline(p: &Palette) -> Color {
    if p.dark {
        Color::hex(0xFFFFFF).alpha(0.08)
    } else {
        Color::hex(0x000000).alpha(0.075)
    }
}

/// 无边框柔和控件底色（按钮、下拉选择器、步进器、字形胶囊等）。
pub(super) fn pill_bg(p: &Palette, hovered: bool) -> Color {
    if p.dark {
        Color::hex(0xFFFFFF).alpha(if hovered { 0.115 } else { 0.072 })
    } else {
        Color::hex(0x000000).alpha(if hovered { 0.082 } else { 0.048 })
    }
}

/// 菜单展开或触发器按下态使用的柔和无边框加深底色。
pub(super) fn pill_bg_active(p: &Palette) -> Color {
    if p.dark {
        Color::hex(0xFFFFFF).alpha(0.145)
    } else {
        Color::hex(0x000000).alpha(0.105)
    }
}

/// 主标题、页面大标题与设置项标题颜色：温和稳重不过分刺眼。
pub(super) fn title_color(p: &Palette) -> Color {
    if p.dark {
        over(p.text, Color::hex(0xFFFFFF).alpha(0.16))
    } else {
        over(p.text, Color::hex(0x000000).alpha(0.25))
    }
}

/// 设置行下方说明文字颜色：轻盈柔和，不抢标题重心。
pub(super) fn desc_color(p: &Palette) -> Color {
    let base = card_bg(p);
    if p.dark {
        over(base, Color::hex(0xFFFFFF).alpha(0.48))
    } else {
        over(base, Color::hex(0x000000).alpha(0.44))
    }
}

/// 分组小标题颜色：安静贴合画布上方。
pub(super) fn section_heading_color(p: &Palette) -> Color {
    let base = canvas_bg(p);
    if p.dark {
        over(base, Color::hex(0xFFFFFF).alpha(0.48))
    } else {
        over(base, Color::hex(0x000000).alpha(0.44))
    }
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
    if !p.dark {
        let lift = Rect::new(rect.x + 2.0, rect.bottom(), (rect.w - 4.0).max(0.0), 1.0);
        frame.rect_clipped(lift, Color::hex(0x000000).alpha(0.025), 0.5, clip);
    }
    frame.rect_clipped(rect, card_bg(p), SETTINGS_CARD_RADIUS, clip);
    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, SETTINGS_CARD_RADIUS);
    frame.stroke(&outline, 1.0, card_border(p), clip);
}

/// 绘制卡片内部嵌入底面（如开关组与命令块），呈现柔和紧凑的内嵌层次。
pub(super) fn inset_surface(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    radius: f32,
    clip: Rect,
) {
    frame.rect_clipped(rect, pill_bg(p, false), radius, clip);
    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
    frame.stroke(&outline, 1.0, card_border(p), clip);
}

/// 绘制设置分组上方的小标题（常规轻字重，克制弱化）。
pub(super) fn section_heading(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    title: &str,
    clip: Rect,
) {
    let label = truncate_end(frame, title, app.fonts.ui_small, rect.w);
    ui_text_small(
        frame,
        app,
        rect.x,
        rect,
        &label,
        section_heading_color(&app.palette),
        clip,
    );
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
    let p = &app.palette;
    let (bg, border, text_color) = match tone {
        BadgeTone::Neutral => (pill_bg(p, false), None, p.text_muted),
        BadgeTone::Accent => (
            p.accent.alpha(if p.dark { 0.18 } else { 0.11 }),
            Some(p.accent.alpha(0.32)),
            p.accent,
        ),
        BadgeTone::Success => (p.git_added.alpha(0.12), None, p.git_added),
    };
    let radius = rect.h / 2.0;
    frame.rect_clipped(rect, bg, radius, clip);
    if let Some(border) = border {
        let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
        frame.stroke(&outline, 1.0, border, clip);
    }
    let w = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
    let x = rect.x + ((rect.w - w) / 2.0).max(0.0);
    ui_text_small(frame, app, x, rect, label, text_color, clip);
}

/// 绘制统一操作按钮，按 `clip` 裁剪。
#[allow(clippy::too_many_arguments)]
pub(super) fn button(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    role: ButtonRole,
    enabled: bool,
    hovered: bool,
    clip: Rect,
) {
    button_sized(
        app,
        frame,
        rect,
        label,
        app.fonts.ui,
        role,
        enabled,
        hovered,
        clip,
    );
}

/// 绘制指定字号的统一操作按钮，按 `clip` 裁剪。
#[allow(clippy::too_many_arguments)]
pub(super) fn button_sized(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    font_size: f32,
    role: ButtonRole,
    enabled: bool,
    hovered: bool,
    clip: Rect,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let hovered = enabled && hovered;
    let radius = RADIUS_ROW + 1.0;
    let (fill, border, color) = match (role, enabled, hovered) {
        (ButtonRole::Primary, false, _) => (p.hover, None, p.text_dim),
        (ButtonRole::Primary, true, false) => (p.accent_fill, None, p.text_on_accent),
        (ButtonRole::Primary, true, true) => (p.accent_fill.alpha(0.88), None, p.text_on_accent),
        (ButtonRole::Destructive, false, _) => (
            pill_bg(p, false),
            Some(p.error.alpha(p.error.a * 0.25)),
            p.text_dim,
        ),
        (ButtonRole::Destructive, true, false) => (
            p.error.alpha(if p.dark { 0.12 } else { 0.08 }),
            Some(p.error.alpha(p.error.a * 0.35)),
            p.error,
        ),
        (ButtonRole::Destructive, true, true) => (
            p.error.alpha(if p.dark { 0.20 } else { 0.14 }),
            Some(p.error.alpha(p.error.a * 0.50)),
            p.error,
        ),
        (ButtonRole::Normal, false, _) => (
            if p.dark {
                Color::hex(0xFFFFFF).alpha(0.04)
            } else {
                Color::hex(0x000000).alpha(0.03)
            },
            None,
            p.text_dim,
        ),
        (ButtonRole::Normal, true, false) => (pill_bg(p, false), None, title_color(p)),
        (ButtonRole::Normal, true, true) => (pill_bg(p, true), None, title_color(p)),
    };
    frame.rect_clipped(rect, fill, radius, clip);
    if let Some(border) = border {
        let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
        frame.stroke(&outline, 1.0, border, clip);
    }
    let text_room = (rect.w - 12.0).max(0.0);
    let shown = truncate_end(frame, label, font_size, text_room);
    let w = frame.measure(FontKind::Ui, font_size, &shown);
    let x = rect.x + ((rect.w - w) / 2.0).max(0.0);
    super::super::label(frame, app, font_size, (x, rect), &shown, color, clip);
}

/// 绘制开关控件，支持动画进度、悬停微亮与禁用态。
#[allow(clippy::too_many_arguments)]
pub(super) fn switch(
    app: &App,
    frame: &mut Frame<'_>,
    track: Rect,
    setting: Option<Setting>,
    on: bool,
    hovered: bool,
    enabled: bool,
    clip: Rect,
) {
    let p = &app.palette;
    let target = if on { 1.0 } else { 0.0 };
    let t = match (setting, app.settings.switch_slide) {
        (Some(s), Some((sliding, clock))) if sliding == s => clock.between(1.0 - target, target),
        _ => target,
    };
    let radius = track.h / 2.0;
    frame.rect_clipped(track, p.switch_off, radius, clip);
    if t < 1.0 {
        let outline = icons::rounded_outline(
            track.x + 0.5,
            track.y + 0.5,
            (track.w - 1.0).max(0.0),
            (track.h - 1.0).max(0.0),
            (radius - 0.5).max(0.0),
        );
        frame.stroke(&outline, 1.0, card_border(p), clip);
    }
    if t > 0.0 {
        let fill = if enabled {
            p.accent_fill.alpha(p.accent_fill.a * t)
        } else {
            p.accent_fill.alpha(p.accent_fill.a * t * 0.45)
        };
        frame.rect_clipped(track, fill, radius, clip);
    }
    if hovered && enabled {
        let tint = if p.dark {
            Color::hex(0xFFFFFF).alpha(0.08)
        } else {
            Color::hex(0x000000).alpha(0.05)
        };
        frame.rect_clipped(track, tint, radius, clip);
    }
    let knob = track.h - 4.0;
    let left = track.x + 2.0;
    let x = left + (track.right() - 2.0 - knob - left) * t;
    let knob_rect = Rect::new(x, track.y + 2.0, knob, knob);
    if !p.dark && enabled {
        let shadow = Rect::new(knob_rect.x, knob_rect.y + 0.5, knob_rect.w, knob_rect.h);
        frame.rect_clipped(shadow, Color::hex(0x000000).alpha(0.08), knob / 2.0, clip);
    }
    let knob_color = if enabled {
        p.switch_knob
    } else {
        p.switch_knob.alpha(0.6)
    };
    frame.rect_clipped(knob_rect, knob_color, knob_rect.h / 2.0, clip);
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
    let Some(labels) = setting.segmented_labels() else {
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
    let hovered = segs
        .iter()
        .enumerate()
        .position(|(i, _)| app.settings.hover == Some(SettingsPart::Segment(setting, i)));
    let resolved_labels: Vec<&'static str> = labels.iter().map(|f| f()).collect();
    segmented_pills(
        app,
        frame,
        track,
        segs,
        &resolved_labels,
        active,
        hovered,
        slot,
        clip,
    );
}

/// 绘制通用的多段胶囊选择器（被 [`segmented`] 与字体二级页筛选条共用）。
#[allow(clippy::too_many_arguments)]
pub(super) fn segmented_pills(
    app: &App,
    frame: &mut Frame<'_>,
    track: Rect,
    segs: &[Rect],
    labels: &[&str],
    active: usize,
    hovered_idx: Option<usize>,
    slot_override: Option<Rect>,
    clip: Rect,
) {
    if segs.is_empty() {
        return;
    }
    let p = &app.palette;
    let slot = slot_override.or_else(|| segs.get(active).copied());

    let track_tint = if p.dark {
        Color::hex(0x000000).alpha(0.28)
    } else {
        Color::hex(0x000000).alpha(0.055)
    };
    frame.rect_clipped(track, track_tint, RADIUS_ROW + 2.0, clip);
    let track_bg = over(card_bg(p), track_tint);
    let (raised, edge) = segment_colors(p, track_bg);
    if let Some(slot) = slot {
        frame.rect_clipped(slot, edge, RADIUS_ROW, clip);
        frame.rect_clipped(slot.inset(0.5, 0.5), raised, RADIUS_ROW - 0.5, clip);
        let accent_edge = p.accent.alpha(if p.dark { 0.34 } else { 0.24 });
        let outline = icons::rounded_outline(slot.x, slot.y, slot.w, slot.h, RADIUS_ROW);
        frame.stroke(&outline, 1.0, accent_edge, clip);
    }

    for (i, (&label_text, &segment)) in labels.iter().zip(segs.iter()).enumerate() {
        let selected = i == active;
        let hovered = hovered_idx == Some(i);
        if hovered && !selected {
            frame.rect_clipped(segment, p.hover, RADIUS_ROW, clip);
        }
        let color = if selected {
            p.accent
        } else if hovered {
            p.text
        } else {
            p.text_muted
        };
        let label = truncate_end(
            frame,
            label_text,
            app.fonts.ui_small,
            (segment.w - 8.0).max(0.0),
        );
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &label);
        let x = (segment.x + (segment.w - w) / 2.0).round();
        ui_text_small(frame, app, x, segment, &label, color, clip);
    }
}

/// 绘制统一带边框的下拉选择器（Select）触发器。
#[allow(clippy::too_many_arguments)]
pub(super) fn select(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    text: &str,
    enabled: bool,
    hovered: bool,
    open: bool,
    clip: Rect,
) {
    picker_trigger(
        app, frame, rect, text, None, enabled, hovered, open, false, clip,
    );
}

/// 绘制内嵌颜色圆点的下拉选择器触发器（例如强调色选择器）。
#[allow(clippy::too_many_arguments)]
pub(super) fn select_with_swatch(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    text: &str,
    swatch: Color,
    enabled: bool,
    hovered: bool,
    open: bool,
    clip: Rect,
) {
    picker_trigger(
        app,
        frame,
        rect,
        text,
        Some(swatch),
        enabled,
        hovered,
        open,
        false,
        clip,
    );
}

/// 绘制打开二级设置页面的触发器（与 [`select`] 共用外观，右侧使用右向箭头）。
#[allow(clippy::too_many_arguments)]
pub(super) fn subpage_trigger(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    text: &str,
    enabled: bool,
    hovered: bool,
    clip: Rect,
) {
    picker_trigger(
        app, frame, rect, text, None, enabled, hovered, false, true, clip,
    );
}

#[allow(clippy::too_many_arguments)]
fn picker_trigger(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    text: &str,
    swatch: Option<Color>,
    enabled: bool,
    hovered: bool,
    open: bool,
    chevron_right: bool,
    clip: Rect,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let hovered = enabled && hovered;
    let radius = RADIUS_ROW + 1.0;
    let bg = if !enabled {
        if p.dark {
            Color::hex(0xFFFFFF).alpha(0.04)
        } else {
            Color::hex(0x000000).alpha(0.025)
        }
    } else if open {
        pill_bg_active(p)
    } else {
        pill_bg(p, hovered)
    };
    frame.rect_clipped(rect, bg, radius, clip);

    let right = rect.right() - SETTINGS_GLYPH_PAD;
    let arrow_color = if enabled {
        section_heading_color(p)
    } else {
        p.text_dim.alpha(p.text_dim.a * 0.5)
    };
    let dir = if chevron_right {
        Direction::Right
    } else {
        Direction::Down
    };
    icons::chevron(
        frame,
        (right - 4.0, rect.y + rect.h / 2.0),
        6.0,
        dir,
        arrow_color,
        clip,
    );

    let mut x = rect.x + SETTINGS_POPUP_INSET;
    if let Some(col) = swatch {
        let dot = Rect::new(x, rect.y + (rect.h - 10.0) / 2.0, 10.0, 10.0);
        frame.rect_clipped(dot, col, 5.0, clip);
        let ring = icons::rounded_outline(dot.x, dot.y, dot.w, dot.h, 5.0);
        frame.stroke(&ring, 0.8, card_border(p), clip);
        x = dot.right() + 7.0;
    }
    let room = Rect::new(
        x,
        rect.y,
        (right - SETTINGS_POPUP_ARROW_W - x).max(0.0),
        rect.h,
    );
    let text = ellipsize(frame, text, app.fonts.ui, room.w);
    let color = if !enabled { p.text_dim } else { title_color(p) };
    ui_text(frame, app, room.x, room, &text, color, room);
}

/// 输入框（含字体组合框）绘制参数。
pub(super) struct InputState<'a> {
    pub placeholder: &'a str,
    pub configured: Option<String>,
    pub font_combo: bool,
    pub enabled: bool,
    pub editing: bool,
    pub hovered: bool,
    pub menu_hovered: bool,
    pub menu_open: bool,
    pub has_error: bool,
}

/// 绘制统一带边框的文本输入框或字体组合框，空闲态与编辑态均左对齐，点击不产生横向跳动。
pub(super) fn text_input(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    state: InputState<'_>,
    clip: Rect,
) -> Option<Rect> {
    let p = &app.palette;
    let hovered = state.enabled && state.hovered;
    let menu_hovered = state.enabled && state.menu_hovered;
    let radius = RADIUS_ROW + 1.0;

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
            pill_bg(p, hovered && !menu_hovered)
        };
        frame.rect_clipped(rect, bg, radius, clip);
        if state.has_error || !state.enabled || !p.dark {
            let border = if state.has_error {
                p.error
            } else if !state.enabled {
                card_border(p).alpha(0.5)
            } else {
                card_border(p)
            };
            let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
            frame.stroke(&outline, 1.0, border, clip);
        } else if hovered || menu_hovered {
            let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
            frame.stroke(&outline, 1.0, card_border(p), clip);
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
            frame.rect_clipped(button, p.hover, radius, clip);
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
            p.text_muted,
            clip,
        );
    };

    if state.editing {
        let focused = app.focus == Focus::Setting;
        let (setting, mut field) = app.settings.editing.take().expect("刚刚判断过在编辑");
        let caret = draw_bar_field(app, frame, area, &mut field, state.placeholder, focused);
        app.settings.editing = Some((setting, field));
        draw_combo_button(frame);
        return caret;
    }

    let is_placeholder = state.configured.is_none();
    let text = state
        .configured
        .map_or(Cow::Borrowed(state.placeholder), Cow::Owned);
    let color = if !state.enabled || is_placeholder {
        p.text_dim
    } else {
        p.text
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
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    setting: Setting,
    clip: Rect,
) -> Option<Rect> {
    let p = &{ app.palette };
    let parts = StepperParts::new(rect);
    let (value, at_min, at_max) = app.setting_value(setting);
    let editing = matches!(&app.settings.editing, Some((s, _)) if *s == setting);
    let radius = RADIUS_ROW + 1.0;

    frame.rect_clipped(rect, pill_bg(p, false), radius, clip);

    for (button_rect, part, enabled, is_left) in [
        (parts.minus, SettingsPart::Decrease(setting), !at_min, true),
        (parts.plus, SettingsPart::Increase(setting), !at_max, false),
    ] {
        let hovered = enabled && app.settings.hover == Some(part);
        if hovered {
            let corners = if is_left {
                [radius, 0.0, 0.0, radius]
            } else {
                [0.0, radius, radius, 0.0]
            };
            frame.rect_corners(button_rect, p.hover, corners, clip);
        }

        let color = if enabled {
            if hovered { p.text } else { p.text_muted }
        } else {
            p.text_dim.alpha(p.text_dim.a * 0.45)
        };
        let c = center(button_rect);
        match part {
            SettingsPart::Decrease(_) => icons::minus(frame, c, 8.0, color, clip),
            _ => icons::plus(frame, c, 8.0, color, clip),
        }
    }

    frame.rect_clipped(
        Rect::new(
            parts.minus.right(),
            rect.y + 6.0,
            1.0,
            (rect.h - 12.0).max(0.0),
        ),
        row_divider(p),
        0.0,
        clip,
    );
    frame.rect_clipped(
        Rect::new(parts.plus.x, rect.y + 6.0, 1.0, (rect.h - 12.0).max(0.0)),
        row_divider(p),
        0.0,
        clip,
    );

    if editing {
        let focused = app.focus == Focus::Setting;
        frame.rect_clipped(
            parts.value.inset(-1.0, -1.0),
            p.accent.alpha(0.85),
            RADIUS_ROW,
            clip,
        );
        frame.rect_clipped(parts.value, card_bg(p), RADIUS_ROW - 1.0, clip);
        let (editing_setting, mut field) = app.settings.editing.take().expect("刚刚判断过在编辑");
        let caret = draw_bar_field_sized(
            app,
            frame,
            parts.value.inset(5.0, 0.0),
            &mut field,
            "",
            focused,
            app.fonts.ui,
        );
        app.settings.editing = Some((editing_setting, field));
        return caret;
    }

    if setting.stepper_editable() && app.settings.hover == Some(SettingsPart::Field(setting)) {
        frame.rect_clipped(parts.value, p.hover, 0.0, clip);
    }
    let w = frame.measure(FontKind::Ui, app.fonts.ui, &value);
    let x = (parts.value.x + (parts.value.w - w) / 2.0).round();
    caps_label(
        frame,
        app,
        app.fonts.ui,
        (x, parts.value),
        &value,
        p.text,
        clip,
    );
    None
}

/// 绘制统一搜索框（带左侧放大镜、聚焦强调环、嵌入式输入框及右侧可选清除钮），返回光标矩形。
#[allow(clippy::too_many_arguments)]
pub(super) fn search_field(
    app: &App,
    frame: &mut Frame<'_>,
    search: Rect,
    field: &mut TextField,
    placeholder: &str,
    focused: bool,
    clear: Option<Rect>,
    clear_hovered: bool,
    trailing_limit: f32,
) -> Option<Rect> {
    let p = &app.palette;
    let radius = RADIUS_ROW + 1.0;
    if focused {
        frame.rounded(search.inset(-1.5, -1.5), p.accent.alpha(0.85), radius + 1.5);
    }
    let fill = if p.dark {
        Color::hex(0xFFFFFF).alpha(0.06)
    } else {
        p.popup_bg
    };
    frame.rounded(search, fill, radius);
    if !focused {
        let shapes = icons::rounded_outline(search.x, search.y, search.w, search.h, radius);
        frame.stroke(&shapes, 1.0, hairline(p), search.inset(-1.0, -1.0));
    }
    let cy = search.y + search.h / 2.0;
    icons::magnifier(
        frame,
        (search.x + 14.0, cy),
        nav_icon_color(p, false),
        search,
    );

    if let Some(clear_rect) = clear {
        if clear_hovered {
            frame.rect_clipped(clear_rect, p.hover, RADIUS_ROW, search);
        }
        let icon_color = if clear_hovered { p.text } else { p.text_muted };
        icons::close(frame, center(clear_rect), 6.0, icon_color, search);
    }

    let text_x = search.x + 26.0;
    let right_limit = clear.map_or(trailing_limit, |r| r.x - 4.0);
    let area = Rect::new(text_x, search.y, (right_limit - text_x).max(0.0), search.h);
    draw_bar_field(app, frame, area, field, placeholder, focused)
}
