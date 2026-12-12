//! 「外观」设置页的三枚程序化脚本时间轴微组件（主题亮暗分屏、壳层与多标签演进、状态栏字数与动效）。

use plinth_config::{LayoutPreset, TabBarMode, ThemeChoice, WordCountUnit};
use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::super::*;
use super::cycle_opacity;
use super::general::{TRAFFIC_GREEN, TRAFFIC_RED, TRAFFIC_YELLOW, lerp, progress_window};
use crate::layout::{DEMO_CYCLE_MS, Setting, SettingDemo};

/// 「主题」演示横幅某一毫秒的采样帧。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AppearanceThemeFrame {
    /// 亮暗分屏比例（`1.0` 全亮，`0.0` 全暗，`0.0..1.0` 为自动分屏对比）。
    pub split_ratio: f32,
    /// 工作区焦点高亮推进进度（`0.0..=1.0`）。
    pub spot_progress: f32,
    pub opacity: f32,
}

/// 「窗口与界面 · 预设与标签栏」演示横幅某一毫秒的采样帧。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AppearanceLayoutFrame {
    /// 打开第二个标签页的过渡进度（`0.0..=1.0`）。
    pub open_two_tabs_t: f32,
    /// 顶部标签栏展开比例（`0.0..=1.0`）。
    pub tab_strip_frac: f32,
    /// 左侧功能活动条可见比例（`0.0` / `1.0`）。
    pub rail_frac: f32,
    /// 左侧文件树侧栏可见比例（`0.0` / `1.0`）。
    pub sidebar_frac: f32,
    /// 右侧大纲检视器可见比例（`0.0` / `1.0`）。
    pub inspector_frac: f32,
    pub hide_ext: bool,
    pub opacity: f32,
}

/// 「窗口与界面 · 状态栏与动效」演示横幅某一毫秒的采样帧。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AppearanceStatusFrame {
    pub status_bar: bool,
    pub unit: WordCountUnit,
    pub animations: bool,
    pub word_delta: u32,
    pub popover_t: f32,
    pub opacity: f32,
}

/// 采样「主题」亮暗对比演示帧（纯函数，无副作用）。
pub(crate) fn sample_appearance_theme(t_ms: u64, choice: ThemeChoice) -> AppearanceThemeFrame {
    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);
    let split_ratio = match choice {
        ThemeChoice::Light => 1.0,
        ThemeChoice::Dark => 0.0,
        ThemeChoice::Auto => {
            if t < 450 {
                0.38
            } else if t < 1450 {
                lerp(0.38, 0.66, progress_window(t, 450, 820))
            } else if t < 1650 {
                0.66
            } else {
                lerp(0.66, 0.50, progress_window(t, 1650, 520))
            }
        }
    };
    let spot_progress = progress_window(t, 450, 1200);
    AppearanceThemeFrame {
        split_ratio,
        spot_progress,
        opacity,
    }
}

/// 采样「布局预设、标签栏模式与隐藏扩展名」演示帧（纯函数，无副作用）。
pub(crate) fn sample_appearance_layout(
    t_ms: u64,
    preset: LayoutPreset,
    tab_mode: TabBarMode,
    hide_ext: bool,
) -> AppearanceLayoutFrame {
    let t = t_ms % DEMO_CYCLE_MS;
    let open_two_tabs_t = progress_window(t, 480, 620);
    let tab_strip_frac = match tab_mode {
        TabBarMode::Always => 1.0,
        TabBarMode::MultiOnly => open_two_tabs_t,
    };
    let (rail_frac, sidebar_frac, inspector_frac) = match preset {
        LayoutPreset::Minimal => (0.0, 0.0, 0.0),
        LayoutPreset::Document => (0.0, 1.0, 0.0),
        LayoutPreset::Workbench => (1.0, 1.0, 1.0),
    };
    AppearanceLayoutFrame {
        open_two_tabs_t,
        tab_strip_frac,
        rail_frac,
        sidebar_frac,
        inspector_frac,
        hide_ext,
        opacity: cycle_opacity(t),
    }
}

/// 采样「状态栏、字数单位与动效」演示帧（纯函数，无副作用）。
pub(crate) fn sample_appearance_status(
    t_ms: u64,
    status_bar: bool,
    unit: WordCountUnit,
    animations: bool,
) -> AppearanceStatusFrame {
    let t = t_ms % DEMO_CYCLE_MS;
    let motion_t = if animations {
        progress_window(t, 450, 850)
    } else {
        1.0
    };
    let popover_t = if animations {
        progress_window(t, 1650, 480)
    } else {
        1.0
    };
    AppearanceStatusFrame {
        status_bar,
        unit,
        animations,
        word_delta: (motion_t * 36.0).round() as u32,
        popover_t,
        opacity: if animations { cycle_opacity(t) } else { 1.0 },
    }
}

/// 绘制「外观」设置页中的一枚脚本化时间轴卡片内容。
pub(super) fn draw_slot(
    app: &App,
    frame: &mut Frame<'_>,
    kind: SettingDemo,
    t_ms: u64,
    rect: Rect,
    clip: Rect,
) {
    let stage = appearance_stage(rect);
    let p = &app.palette;
    frame.rect_clipped(stage, p.frame_bg, 8.0, clip);
    let outline = icons::rounded_outline(stage.x, stage.y, stage.w, stage.h, 8.0);
    frame.stroke(&outline, 1.0, p.chrome_border(), clip);

    match kind {
        SettingDemo::AppearanceTheme => {
            let s = sample_appearance_theme(t_ms, app.theme_choice);
            frame.with_opacity(s.opacity, |frame| {
                draw_appearance_theme(app, frame, stage, s, clip);
            });
        }
        SettingDemo::AppearanceLayout => {
            let s = sample_appearance_layout(
                t_ms,
                app.effective_layout_preset(),
                app.effective_tab_bar_mode(),
                app.switch_on(Setting::HideMarkdownExt),
            );
            frame.with_opacity(s.opacity, |frame| {
                draw_appearance_layout(app, frame, stage, s, clip);
            });
        }
        SettingDemo::AppearanceStatus => {
            let s = sample_appearance_status(
                t_ms,
                app.switch_on(Setting::StatusBar),
                app.word_count_unit(),
                app.animations_on(),
            );
            frame.with_opacity(s.opacity, |frame| {
                draw_appearance_status(app, frame, stage, s, clip);
            });
        }
        _ => {}
    }
}

fn appearance_stage(rect: Rect) -> Rect {
    let w = 316.0_f32.min((rect.w - 32.0).max(180.0));
    let h = (rect.h - 14.0).max(52.0);
    let x = rect.x + ((rect.w - w) / 2.0).max(SETTINGS_INSET);
    let y = rect.y + (rect.h - h) / 2.0;
    Rect::new(x.round(), y.round(), w.round(), h.round())
}

fn preview_palette_for(app: &App, dark: bool) -> Palette {
    if dark == app.palette.dark {
        return app.palette;
    }
    let id = app.configured_theme(dark);
    let theme = app.themes.select(id, dark);
    if let Some(variant) = theme.variant(dark) {
        let palette = match app.configured_accent_color() {
            Some(accent) => variant.palette.with_accent(accent),
            None => variant.palette,
        };
        Palette(palette)
    } else {
        app.palette
    }
}

fn draw_traffic_dots(frame: &mut Frame<'_>, header: Rect, clip: Rect) {
    let cy = (header.y + header.h / 2.0).round();
    for (idx, color) in [TRAFFIC_RED, TRAFFIC_YELLOW, TRAFFIC_GREEN]
        .into_iter()
        .enumerate()
    {
        let dot = Rect::new(header.x + 6.0 + idx as f32 * 6.0, cy - 1.5, 3.0, 3.0);
        frame.rect_clipped(dot, color.alpha(0.9), 1.5, clip);
    }
}

fn draw_theme_window_half(frame: &mut Frame<'_>, pal: &Palette, win: Rect, spot: f32, clip: Rect) {
    if clip.w <= 0.5 || clip.h <= 0.5 {
        return;
    }
    frame.rect_clipped(win, pal.editor_bg, 6.0, clip);
    let title_h = 15.0;
    let header = Rect::new(win.x, win.y, win.w, title_h);
    frame.rect_corners(header, pal.tab_strip_bg(), [6.0, 6.0, 0.0, 0.0], clip);
    draw_traffic_dots(frame, header, clip);

    // 迷你标题栏激活标签。
    let tab = Rect::new(header.x + 28.0, header.y + 3.0, 56.0, title_h - 5.0);
    frame.rect_clipped(tab, pal.tab_fill, 3.0, clip);
    frame.rect_clipped(
        Rect::new(tab.x + 5.0, tab.y + 4.0, 28.0, 2.0),
        pal.accent.alpha(0.85),
        1.0,
        clip,
    );

    let body = Rect::new(win.x, header.bottom(), win.w, (win.h - title_h).max(0.0));
    let side_w = (win.w * 0.28).round();
    let side = Rect::new(body.x, body.y, side_w, body.h);
    frame.rect_corners(side, pal.sidebar_bg, [0.0, 0.0, 0.0, 6.0], clip);
    frame.rect_clipped(
        Rect::new(side.right(), body.y, 1.0, body.h),
        pal.separator,
        0.0,
        clip,
    );

    // 侧栏高亮文件条目 + 左侧强调指示线。
    let active_row = Rect::new(side.x + 5.0, side.y + 10.0, (side_w - 10.0).max(8.0), 11.0);
    frame.rect_clipped(active_row, pal.selected, 3.0, clip);
    frame.rect_clipped(
        Rect::new(active_row.x, active_row.y + 2.0, 2.0, active_row.h - 4.0),
        pal.accent,
        1.0,
        clip,
    );
    frame.rect_clipped(
        Rect::new(
            active_row.x + 6.0,
            active_row.y + 4.5,
            (active_row.w - 12.0).max(4.0),
            2.0,
        ),
        pal.text.alpha(0.82),
        1.0,
        clip,
    );
    for r in 0..2 {
        let ry = active_row.bottom() + 6.0 + r as f32 * 9.0;
        if ry + 2.5 > side.bottom() - 4.0 {
            break;
        }
        frame.rect_clipped(
            Rect::new(side.x + 11.0, ry, (side_w - 22.0).max(6.0), 2.0),
            pal.text_muted.alpha(0.5),
            1.0,
            clip,
        );
    }

    // 右侧正文卡片样板（标题 + 段落 + 链接强调 + 引用竖条）。
    let ex = side.right() + 14.0;
    let ew = (win.right() - 14.0 - ex).max(20.0);
    let h1_w = ew * (0.42 + 0.16 * spot);
    frame.rect_clipped(Rect::new(ex, body.y + 10.0, h1_w, 4.0), pal.text, 2.0, clip);
    frame.rect_clipped(
        Rect::new(ex, body.y + 20.0, ew * 0.88, 2.5),
        pal.text_muted.alpha(0.55),
        1.25,
        clip,
    );
    frame.rect_clipped(
        Rect::new(ex, body.y + 27.0, ew * 0.56, 2.5),
        pal.text_muted.alpha(0.55),
        1.25,
        clip,
    );
    let link_x = ex + ew * 0.56 + 4.0;
    if link_x + 14.0 < win.right() - 10.0 {
        frame.rect_clipped(
            Rect::new(link_x, body.y + 27.0, 22.0, 2.5),
            pal.accent,
            1.25,
            clip,
        );
    }
    frame.rect_clipped(
        Rect::new(ex, body.y + 36.0, 2.0, 8.0),
        pal.accent,
        1.0,
        clip,
    );
    frame.rect_clipped(
        Rect::new(ex + 6.0, body.y + 38.5, ew * 0.62, 2.5),
        pal.text_muted.alpha(0.65),
        1.25,
        clip,
    );
}

fn draw_appearance_theme(
    app: &App,
    frame: &mut Frame<'_>,
    stage: Rect,
    s: AppearanceThemeFrame,
    clip: Rect,
) {
    let p = &app.palette;
    let footer_h = 22.0;
    let win = Rect::new(
        stage.x + 8.0,
        stage.y + 8.0,
        (stage.w - 16.0).max(80.0),
        (stage.h - footer_h - 10.0).max(40.0),
    );
    let light = preview_palette_for(app, false);
    let dark = preview_palette_for(app, true);
    let split_x = (win.x + win.w * s.split_ratio).round();

    if s.split_ratio > 0.02 {
        let left_clip = Rect::new(win.x, win.y, (split_x - win.x).max(0.0), win.h).intersect(clip);
        draw_theme_window_half(frame, &light, win, s.spot_progress, left_clip);
    }
    if s.split_ratio < 0.98 {
        let right_clip =
            Rect::new(split_x, win.y, (win.right() - split_x).max(0.0), win.h).intersect(clip);
        draw_theme_window_half(frame, &dark, win, s.spot_progress, right_clip);
    }
    if s.split_ratio > 0.02 && s.split_ratio < 0.98 {
        frame.rect_clipped(
            Rect::new(split_x - 1.0, win.y, 2.0, win.h),
            p.accent,
            0.0,
            clip,
        );
    }
    let outline = icons::rounded_outline(win.x, win.y, win.w, win.h, 6.0);
    frame.stroke(&outline, 1.0, p.control_border, clip);

    // 底部模式与当前生效主题名称。
    let footer = Rect::new(
        win.x + 2.0,
        win.bottom() + 2.0,
        (win.w - 4.0).max(0.0),
        footer_h - 2.0,
    );
    let mode_label = match app.theme_choice {
        ThemeChoice::Auto => t!("settings-demo-theme-auto"),
        ThemeChoice::Light => t!("settings-demo-theme-light"),
        ThemeChoice::Dark => t!("settings-demo-theme-dark"),
    };
    let active_name = app.theme_dropdown_label(p.dark);
    let name_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &active_name);
    let right_x = (footer.right() - name_w).max(footer.x + 60.0);
    let dot = Rect::new(right_x - 11.0, footer.y + (footer.h - 7.0) / 2.0, 7.0, 7.0);
    frame.rect_clipped(dot, p.accent, 3.5, clip);
    ui_text_small(frame, app, right_x, footer, &active_name, p.text, clip);

    let mode_room = (dot.x - 8.0 - footer.x).max(0.0);
    let mode_shown = truncate_end(frame, mode_label, app.fonts.ui_small, mode_room);
    ui_text_small(
        frame,
        app,
        footer.x,
        footer,
        &mode_shown,
        p.text_muted,
        clip,
    );
}

fn draw_appearance_layout(
    app: &App,
    frame: &mut Frame<'_>,
    stage: Rect,
    s: AppearanceLayoutFrame,
    clip: Rect,
) {
    let p = &app.palette;
    let win = stage.inset(8.0, 8.0);
    frame.rect_clipped(win, p.editor_bg, 6.0, clip);

    let tab_extra = (8.0 * s.tab_strip_frac).round();
    let title_h = 14.0 + tab_extra;
    let header = Rect::new(win.x, win.y, win.w, title_h);
    frame.rect_corners(header, p.tab_strip_bg(), [6.0, 6.0, 0.0, 0.0], clip);
    draw_traffic_dots(frame, Rect::new(header.x, header.y, header.w, 16.0), clip);

    // 缩放徽标（右上角实时反映 UiZoom）。
    let zoom = app.setting_value(Setting::UiZoom).0;
    let small = (app.fonts.ui_small * 0.9).max(9.5);
    let zoom_w = frame.measure(FontKind::Ui, small, &zoom) + 10.0;
    let zoom_rect = Rect::new(
        header.right() - zoom_w - 5.0,
        header.y + 3.0,
        zoom_w,
        (header.h - 6.0).clamp(11.0, 16.0),
    );
    frame.rect_clipped(zoom_rect, p.control_bg, 3.5, clip);
    let zx = zoom_rect.x + 5.0;
    caps_label(frame, app, small, (zx, zoom_rect), &zoom, p.accent, clip);

    // 动态标签栏：单一标签随周期开出第二个标签，直观看见 MultiOnly vs Always。
    if s.tab_strip_frac > 0.06 {
        let tab_area_x = header.x + 28.0;
        let tab_h = (13.0 * s.tab_strip_frac).max(4.0);
        let tab_y = header.bottom() - tab_h - 2.0;
        let max_tabs_w = (zoom_rect.x - 6.0 - tab_area_x).max(0.0);
        let tab_w = (max_tabs_w * 0.44).clamp(24.0, 74.0);
        let tab1_name = if s.hide_ext { "README" } else { "README.md" };
        let tab1 = Rect::new(tab_area_x, tab_y, tab_w, tab_h);
        frame.rect_clipped(tab1, p.tab_fill, 3.0, clip);
        if tab_h >= 10.0 {
            let shown = truncate_end(frame, tab1_name, small, (tab1.w - 8.0).max(0.0));
            let ty = tab1.y + (tab1.h - 10.0) / 2.0;
            ui_text_small(
                frame,
                app,
                tab1.x + 5.0,
                Rect::new(tab1.x, ty, tab1.w, 10.0),
                &shown,
                p.text,
                tab1.intersect(clip),
            );
        }
        if s.open_two_tabs_t > 0.08 {
            let tab2_w = (tab_w * s.open_two_tabs_t).round();
            if tab2_w > 6.0 {
                let tab2_name = if s.hide_ext { "笔记" } else { "笔记.md" };
                let tab2 = Rect::new(tab1.right() + 4.0, tab_y, tab2_w, tab_h);
                frame.rect_clipped(tab2, p.editor_bg, 3.0, clip);
                if tab_h >= 10.0 && tab2_w > 24.0 {
                    let shown = truncate_end(frame, tab2_name, small, (tab2.w - 8.0).max(0.0));
                    let ty = tab2.y + (tab2.h - 10.0) / 2.0;
                    ui_text_small(
                        frame,
                        app,
                        tab2.x + 5.0,
                        Rect::new(tab2.x, ty, tab2.w, 10.0),
                        &shown,
                        p.text_muted,
                        tab2.intersect(clip),
                    );
                }
            }
        }
    }

    let body = Rect::new(win.x, header.bottom(), win.w, (win.h - title_h).max(0.0));
    let mut left_x = body.x;
    if s.rail_frac > 0.5 {
        let rail = Rect::new(left_x, body.y, 16.0, body.h);
        frame.rect_corners(rail, p.frame_bg, [0.0, 0.0, 0.0, 6.0], clip);
        frame.rect_clipped(
            Rect::new(rail.right(), body.y, 1.0, body.h),
            p.separator,
            0.0,
            clip,
        );
        for i in 0..3 {
            let dot = Rect::new(rail.x + 5.5, rail.y + 8.0 + i as f32 * 11.0, 5.0, 5.0);
            let color = if i == 0 { p.accent } else { p.text_dim };
            frame.rect_clipped(dot, color, 1.5, clip);
        }
        left_x = rail.right() + 1.0;
    }

    if s.sidebar_frac > 0.5 {
        let side_w = 72.0;
        let side = Rect::new(left_x, body.y, side_w, body.h);
        let bl = if s.rail_frac > 0.5 { 0.0 } else { 6.0 };
        frame.rect_corners(side, p.sidebar_bg, [0.0, 0.0, 0.0, bl], clip);
        frame.rect_clipped(
            Rect::new(side.right(), body.y, 1.0, body.h),
            p.separator,
            0.0,
            clip,
        );
        let active_name = if s.hide_ext { "笔记" } else { "笔记.md" };
        let other_name = if s.hide_ext { "随想" } else { "随想.md" };
        let r1 = Rect::new(side.x + 4.0, side.y + 7.0, side.w - 8.0, 15.0);
        frame.rect_clipped(r1, p.selected, 3.0, clip);
        let s1 = truncate_end(frame, active_name, small, r1.w - 8.0);
        ui_text_small(frame, app, r1.x + 5.0, r1, &s1, p.text, clip);

        let r2 = Rect::new(side.x + 4.0, r1.bottom() + 3.0, side.w - 8.0, 15.0);
        let s2 = truncate_end(frame, other_name, small, r2.w - 8.0);
        ui_text_small(frame, app, r2.x + 5.0, r2, &s2, p.text_muted, clip);
        left_x = side.right() + 1.0;
    }

    let mut right_x = win.right();
    if s.inspector_frac > 0.5 {
        let ins_w = 50.0;
        let ins = Rect::new(win.right() - ins_w, body.y, ins_w, body.h);
        frame.rect_corners(ins, p.sidebar_bg, [0.0, 0.0, 0.0, 6.0], clip);
        frame.rect_clipped(
            Rect::new(ins.x, body.y, 1.0, body.h),
            p.separator,
            0.0,
            clip,
        );
        for (i, factor) in [0.68_f32, 0.52, 0.62].into_iter().enumerate() {
            let iy = ins.y + 10.0 + i as f32 * 9.0;
            if iy + 2.0 > ins.bottom() - 4.0 {
                break;
            }
            frame.rect_clipped(
                Rect::new(ins.x + 7.0, iy, (ins_w - 14.0) * factor, 2.0),
                if i == 0 {
                    p.accent.alpha(0.75)
                } else {
                    p.text_muted.alpha(0.5)
                },
                1.0,
                clip,
            );
        }
        right_x = ins.x;
    }

    let editor_pad = 12.0;
    let ex = left_x + editor_pad;
    let ew = (right_x - editor_pad - ex).max(16.0);
    let h_y = body.y + 10.0;
    if h_y + 4.0 < body.bottom() - 4.0 {
        frame.rect_clipped(
            Rect::new(ex, h_y, (ew * 0.45).max(14.0), 4.0),
            p.text,
            2.0,
            clip,
        );
    }
    for (row, f) in [0.9_f32, 0.72, 0.8].into_iter().enumerate() {
        let ly = h_y + 11.0 + row as f32 * 8.0;
        if ly + 2.5 > body.bottom() - 5.0 {
            break;
        }
        frame.rect_clipped(
            Rect::new(ex, ly, (ew * f).max(10.0), 2.5),
            p.text_muted.alpha(0.5),
            1.25,
            clip,
        );
    }

    let outline = icons::rounded_outline(win.x, win.y, win.w, win.h, 6.0);
    frame.stroke(&outline, 1.0, p.control_border, clip);
}

fn draw_appearance_status(
    app: &App,
    frame: &mut Frame<'_>,
    stage: Rect,
    s: AppearanceStatusFrame,
    clip: Rect,
) {
    let p = &app.palette;
    let win = stage.inset(8.0, 8.0);
    frame.rect_clipped(win, p.editor_bg, 6.0, clip);

    let bar_h = 20.0;
    let doc = Rect::new(win.x, win.y, win.w, (win.h - bar_h).max(0.0));
    let small = (app.fonts.ui_small * 0.92).max(9.5);

    // 上半部分文本骨架与动态光效浮条（演示 UiAnimations 动效开启/冻结对比）。
    let line_x = doc.x + 14.0;
    let line_w = (doc.w - 28.0).max(20.0);
    frame.rect_clipped(
        Rect::new(line_x, doc.y + 10.0, line_w * 0.52, 3.0),
        p.text,
        1.5,
        clip,
    );
    frame.rect_clipped(
        Rect::new(line_x, doc.y + 19.0, line_w * 0.72, 2.5),
        p.text_muted.alpha(0.55),
        1.25,
        clip,
    );
    frame.rect_clipped(
        Rect::new(line_x + line_w * 0.72 + 2.0, doc.y + 15.0, 1.5, 10.0),
        p.accent,
        0.75,
        clip,
    );

    // 弹性微浮窗演示界面动效。
    let pop_w = 54.0;
    let pop_h = 18.0;
    let pop_y = lerp(doc.y + 18.0, doc.y + 8.0, s.popover_t);
    let pop = Rect::new(doc.right() - pop_w - 12.0, pop_y.round(), pop_w, pop_h);
    let pop_alpha = 0.45 + 0.55 * s.popover_t;
    frame.with_opacity(pop_alpha, |frame| {
        frame.rect_clipped(pop, p.popup_bg, 5.0, clip);
        let po = icons::rounded_outline(pop.x, pop.y, pop.w, pop.h, 5.0);
        frame.stroke(&po, 1.0, p.control_border, clip);
        for i in 0..3 {
            let dot = Rect::new(pop.x + 8.0 + i as f32 * 14.0, pop.y + 7.5, 8.0, 3.0);
            frame.rect_clipped(dot, if i == 1 { p.accent } else { p.text_muted }, 1.5, clip);
        }
    });

    // 下半部分状态栏：开启展示 UTF-8 + 实时字数；关闭则以淡边展示隐藏态。
    let bar = Rect::new(win.x, doc.bottom(), win.w, bar_h);
    if s.status_bar {
        frame.rect_corners(bar, p.status_bar_bg, [0.0, 0.0, 6.0, 6.0], clip);
        frame.rect_clipped(Rect::new(bar.x, bar.y, bar.w, 1.0), p.separator, 0.0, clip);
        frame.rect_clipped(
            Rect::new(bar.x + 10.0, bar.y + (bar.h - 6.0) / 2.0, 6.0, 6.0),
            p.git_added,
            3.0,
            clip,
        );
        ui_text_small(
            frame,
            app,
            bar.x + 20.0,
            bar,
            "UTF-8 · LF",
            p.text_muted,
            clip,
        );

        let count_text = match s.unit {
            WordCountUnit::Words => t!(
                "settings-demo-words-count",
                count = (1212 + s.word_delta).to_string()
            ),
            WordCountUnit::Characters => t!(
                "settings-demo-chars-count",
                count = (3384 + s.word_delta * 2).to_string()
            ),
            WordCountUnit::CharactersWithSpaces => t!(
                "settings-demo-total-chars-count",
                count = (3854 + s.word_delta * 2).to_string()
            ),
        };
        let cw = frame.measure(FontKind::Ui, small, &count_text);
        let pill = Rect::new(bar.right() - cw - 18.0, bar.y + 3.0, cw + 12.0, bar.h - 6.0);
        frame.rect_clipped(
            pill,
            p.accent.alpha(if p.dark { 0.18 } else { 0.11 }),
            3.5,
            clip,
        );
        caps_label(
            frame,
            app,
            small,
            (pill.x + 6.0, pill),
            &count_text,
            p.accent,
            clip,
        );
    } else {
        let hidden_bar = bar.inset(8.0, 3.0);
        let ho =
            icons::rounded_outline(hidden_bar.x, hidden_bar.y, hidden_bar.w, hidden_bar.h, 4.0);
        frame.stroke(&ho, 1.0, p.separator, clip);
        let msg = t!("settings-demo-status-hidden");
        let mw = frame.measure(FontKind::Ui, small, msg);
        let mx = hidden_bar.x + ((hidden_bar.w - mw) / 2.0).max(0.0);
        caps_label(frame, app, small, (mx, hidden_bar), msg, p.text_dim, clip);
    }

    let outline = icons::rounded_outline(win.x, win.y, win.w, win.h, 6.0);
    frame.stroke(&outline, 1.0, p.control_border, clip);
}
