//! 设置页统一基础控件组件库：卡片底面、分组标题、徽标、按钮、开关、分段控件、
//! 下拉选择器、文本/组合输入框、数值步进器与带清除按钮的搜索框。
//!
//! 所有控件均显式接收 `clip: Rect`，并严格共用一致的圆角、描边、内边距与状态视觉规则
//! （正常 / 悬停 / 聚焦或菜单展开 / 禁用 / 出错）。

use std::borrow::Cow;

use plinth_render::{Color, FontKind, Frame, Rect};

use super::super::*;
use super::controls::{over, segment_colors};
use crate::app::Focus;
use crate::icons::Direction;
use crate::layout::{Setting, SettingsLayout, SettingsPart, StepperParts};

/// 徽标（Pill）色调分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BadgeTone {
    Neutral,
    Accent,
    Planned,
    Success,
}

/// 绘制统一圆角设置卡片底面与 1 像素轮廓线。
pub(super) fn card_surface(frame: &mut Frame<'_>, p: &Palette, rect: Rect, clip: Rect) {
    frame.rect_clipped(rect, p.group_bg, SETTINGS_CARD_RADIUS, clip);
    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, SETTINGS_CARD_RADIUS);
    frame.stroke(&outline, 1.0, p.chrome_border(), clip);
}

/// 绘制卡片内部嵌入底面（如开关组与命令块），在 `p.group_bg` 卡片之上呈现清晰的层级对比。
pub(super) fn inset_surface(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    radius: f32,
    clip: Rect,
) {
    frame.rect_clipped(rect, p.control_bg, radius, clip);
    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
    frame.stroke(&outline, 1.0, p.control_border, clip);
}

/// 绘制设置分组上方的小标题。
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
        app.palette.text_muted,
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
        BadgeTone::Neutral => (p.control_bg, Some(p.control_border), p.text_muted),
        BadgeTone::Accent => (
            p.accent.alpha(if p.dark { 0.18 } else { 0.11 }),
            Some(p.accent.alpha(0.32)),
            p.accent,
        ),
        BadgeTone::Planned => (p.group_bg, Some(p.border), p.text_dim),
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
    let (fill, border, color) = match (role, enabled, hovered) {
        (ButtonRole::Primary, false, _) => (p.hover, None, p.text_dim),
        (ButtonRole::Primary, true, false) => (p.accent_fill, None, p.text_on_accent),
        (ButtonRole::Primary, true, true) => (p.accent_fill.alpha(0.88), None, p.text_on_accent),
        (ButtonRole::Destructive, false, _) => (
            p.group_bg,
            Some(p.border.alpha(p.border.a * 0.5)),
            p.text_dim,
        ),
        (ButtonRole::Destructive, true, false) => {
            (p.editor_bg, Some(p.error.alpha(p.error.a * 0.45)), p.error)
        }
        (ButtonRole::Destructive, true, true) => {
            (p.hover, Some(p.error.alpha(p.error.a * 0.65)), p.error)
        }
        (ButtonRole::Normal, false, _) => (
            p.group_bg,
            Some(p.control_border.alpha(p.control_border.a * 0.5)),
            p.text_dim,
        ),
        (ButtonRole::Normal, true, false) => (p.control_bg, Some(p.control_border), p.text),
        (ButtonRole::Normal, true, true) => (p.hover, Some(p.text_dim), p.text),
    };
    frame.rect_clipped(rect, fill, RADIUS_ROW, clip);
    if let Some(border) = border {
        let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, RADIUS_ROW);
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
        frame.stroke(&outline, 1.0, p.chrome_border(), clip);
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
        Color::hex(0x000000).alpha(0.24)
    } else {
        Color::hex(0x000000).alpha(0.055)
    };
    frame.rect_clipped(track, track_tint, RADIUS_ROW + 2.0, clip);
    let track_outline =
        icons::rounded_outline(track.x, track.y, track.w, track.h, RADIUS_ROW + 2.0);
    frame.stroke(&track_outline, 1.0, p.chrome_border(), clip);
    let track_bg = over(p.group_bg, track_tint);
    let (raised, edge) = segment_colors(p, track_bg);
    if let Some(slot) = slot {
        frame.rect_clipped(slot, edge, RADIUS_ROW, clip);
        frame.rect_clipped(slot.inset(0.5, 0.5), raised, RADIUS_ROW - 0.5, clip);
    }

    for (i, (&label_text, &segment)) in labels.iter().zip(segs.iter()).enumerate() {
        let selected = i == active;
        let hovered = hovered_idx == Some(i);
        if hovered && !selected {
            frame.rect_clipped(segment, p.hover, RADIUS_ROW, clip);
        }
        let color = if selected || hovered {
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
    picker_trigger(app, frame, rect, text, enabled, hovered, open, false, clip);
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
    picker_trigger(app, frame, rect, text, enabled, hovered, false, true, clip);
}

#[allow(clippy::too_many_arguments)]
fn picker_trigger(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    text: &str,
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
    if open && enabled {
        frame.rect_clipped(rect.inset(-1.5, -1.5), p.accent, RADIUS_ROW + 1.5, clip);
        frame.rect_clipped(rect, p.control_bg, RADIUS_ROW, clip);
    } else {
        let bg = if !enabled {
            p.group_bg
        } else if hovered {
            over(p.control_bg, p.hover)
        } else {
            p.control_bg
        };
        let border = if !enabled {
            p.control_border.alpha(p.control_border.a * 0.5)
        } else if hovered {
            p.text_dim
        } else {
            p.control_border
        };
        frame.rect_clipped(rect, bg, RADIUS_ROW, clip);
        let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, RADIUS_ROW);
        frame.stroke(&outline, 1.0, border, clip);
    }

    let right = rect.right() - SETTINGS_GLYPH_PAD;
    let arrow_color = if enabled {
        p.text_muted
    } else {
        p.text_dim.alpha(p.text_dim.a * 0.5)
    };
    if chevron_right {
        icons::chevron(
            frame,
            (right - 4.0, rect.y + rect.h / 2.0),
            6.5,
            Direction::Right,
            arrow_color,
            clip,
        );
    } else {
        let arrows = (right - 3.0, rect.y + rect.h / 2.0);
        icons::up_down(frame, arrows, arrow_color, clip);
    }

    let x = rect.x + SETTINGS_POPUP_INSET;
    let room = Rect::new(
        x,
        rect.y,
        (right - SETTINGS_POPUP_ARROW_W - x).max(0.0),
        rect.h,
    );
    let text = ellipsize(frame, text, app.fonts.ui, room.w);
    let color = if !enabled { p.text_dim } else { p.text };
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

    if state.editing {
        let ring = if state.has_error { p.error } else { p.accent };
        frame.rect_clipped(rect.inset(-1.5, -1.5), ring, RADIUS_ROW + 1.5, clip);
        frame.rect_clipped(rect, p.control_bg, RADIUS_ROW, clip);
    } else if state.menu_open && state.enabled {
        frame.rect_clipped(rect.inset(-1.5, -1.5), p.accent, RADIUS_ROW + 1.5, clip);
        frame.rect_clipped(rect, p.control_bg, RADIUS_ROW, clip);
    } else {
        let bg = if !state.enabled {
            p.group_bg
        } else if hovered && !menu_hovered {
            over(p.control_bg, p.hover)
        } else {
            p.control_bg
        };
        let border = if state.has_error {
            p.error
        } else if !state.enabled {
            p.control_border.alpha(p.control_border.a * 0.5)
        } else if hovered || menu_hovered {
            p.text_dim
        } else {
            p.control_border
        };
        frame.rect_clipped(rect, bg, RADIUS_ROW, clip);
        let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, RADIUS_ROW);
        frame.stroke(&outline, 1.0, border, clip);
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
            frame.rect_clipped(button, p.hover, RADIUS_ROW, clip);
        }
        frame.rect_clipped(
            Rect::new(button.x, rect.y + 5.0, 1.0, (rect.h - 10.0).max(0.0)),
            p.separator,
            0.0,
            clip,
        );
        let arrows = (
            rect.right() - SETTINGS_GLYPH_PAD - 3.0,
            rect.y + rect.h / 2.0,
        );
        icons::up_down(frame, arrows, p.text_dim, clip);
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

/// 绘制统一带边框与内部分隔线的数值步进器 `[ − | 数值 | + ]`。
pub(super) fn stepper(app: &App, frame: &mut Frame<'_>, rect: Rect, setting: Setting, clip: Rect) {
    let p = &app.palette;
    let parts = StepperParts::new(rect);
    let (value, at_min, at_max) = app.setting_value(setting);

    frame.rect_clipped(rect, p.control_bg, RADIUS_ROW, clip);
    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, RADIUS_ROW);
    frame.stroke(&outline, 1.0, p.control_border, clip);

    for (button_rect, part, enabled, is_left) in [
        (parts.minus, SettingsPart::Decrease(setting), !at_min, true),
        (parts.plus, SettingsPart::Increase(setting), !at_max, false),
    ] {
        let hovered = enabled && app.settings.hover == Some(part);
        if hovered {
            let corners = if is_left {
                [RADIUS_ROW, 0.0, 0.0, RADIUS_ROW]
            } else {
                [0.0, RADIUS_ROW, RADIUS_ROW, 0.0]
            };
            frame.rect_corners(button_rect.inset(0.5, 0.5), p.hover, corners, clip);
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
            rect.y + 4.0,
            1.0,
            (rect.h - 8.0).max(0.0),
        ),
        p.separator,
        0.0,
        clip,
    );
    frame.rect_clipped(
        Rect::new(parts.plus.x, rect.y + 4.0, 1.0, (rect.h - 8.0).max(0.0)),
        p.separator,
        0.0,
        clip,
    );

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
    if focused {
        frame.rounded(search.inset(-1.5, -1.5), p.accent, RADIUS_ROW + 1.5);
    }
    frame.rounded(search, p.control_bg, RADIUS_ROW);
    if !focused {
        let shapes = icons::rounded_outline(search.x, search.y, search.w, search.h, RADIUS_ROW);
        frame.stroke(&shapes, 1.0, p.control_border, search.inset(-1.0, -1.0));
    }
    let cy = search.y + search.h / 2.0;
    icons::magnifier(frame, (search.x + 14.0, cy), p.text_muted, search);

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
