//! 「通用」设置页的脚本化场景时间轴微组件（窗口行为、外部打开、Dock 退出与终端抽屉）。

use plinth_config::ExternalFileOpen;
use plinth_i18n::t;
use plinth_render::{Color, FontKind, Frame, Rect};

use super::super::*;
use super::{cycle_opacity, ease_out_cubic};
use crate::layout::{DEMO_CYCLE_MS, Setting, SettingDemo};

pub(super) const TRAFFIC_RED: Color = Color::hex(0xFF_5F_57);
pub(super) const TRAFFIC_YELLOW: Color = Color::hex(0xFE_BC_2E);
pub(super) const TRAFFIC_GREEN: Color = Color::hex(0x28_C8_40);

/// 「外部文件打开方式」某一毫秒的采样帧。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ExternalFileOpenFrame {
    pub click_pulse: f32,
    pub open_t: f32,
    pub mode: ExternalFileOpen,
    pub opacity: f32,
}

/// 「记住窗口大小和位置」某一毫秒的采样帧。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RestoreWindowFrame {
    pub rect: (f32, f32, f32, f32),
    pub window_opacity: f32,
    pub ghost_opacity: f32,
    pub is_custom_pose: bool,
    pub resizing: bool,
    pub opacity: f32,
}

/// 「关闭最后一个窗口时退出」某一毫秒的采样帧。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct QuitOnLastWindowFrame {
    pub click_pulse: f32,
    pub window_opacity: f32,
    pub dock_dot_alpha: f32,
    pub status_alpha: f32,
    pub quit_on_close: bool,
    pub opacity: f32,
}

/// 「启用内置终端」某一毫秒的采样帧。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TerminalModuleFrame {
    pub trigger_pulse: f32,
    pub drawer_t: f32,
    pub enabled: bool,
    pub opacity: f32,
}

pub(super) fn pulse_window(t: u64, start: u64, duration: u64) -> f32 {
    if t < start || t >= start + duration {
        return 0.0;
    }
    let u = (t - start) as f32 / duration as f32;
    (1.0 - u).powi(2)
}

pub(super) fn progress_window(t: u64, start: u64, duration: u64) -> f32 {
    if t <= start {
        return 0.0;
    }
    if t >= start + duration {
        return 1.0;
    }
    ease_out_cubic((t - start) as f32 / duration as f32)
}

pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rect(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32), t: f32) -> (f32, f32, f32, f32) {
    (
        lerp(a.0, b.0, t),
        lerp(a.1, b.1, t),
        lerp(a.2, b.2, t),
        lerp(a.3, b.3, t),
    )
}

/// 采样「外部文件打开方式」演示帧（纯函数，无副作用）。
pub(crate) fn sample_external_file_open(
    t_ms: u64,
    mode: ExternalFileOpen,
) -> ExternalFileOpenFrame {
    let t = t_ms % DEMO_CYCLE_MS;
    let click_pulse = pulse_window(t, 450, 170).max(pulse_window(t, 640, 200));
    let open_t = progress_window(t, 850, 600);
    ExternalFileOpenFrame {
        click_pulse,
        open_t,
        mode,
        opacity: cycle_opacity(t),
    }
}

/// 采样「记住窗口大小和位置」演示帧（纯函数，无副作用）。
pub(crate) fn sample_restore_window(t_ms: u64, enabled: bool) -> RestoreWindowFrame {
    const DEFAULT_POSE: (f32, f32, f32, f32) = (0.28, 0.24, 0.44, 0.56);
    const CUSTOM_POSE: (f32, f32, f32, f32) = (0.37, 0.14, 0.54, 0.70);

    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);

    if t < 450 {
        return RestoreWindowFrame {
            rect: DEFAULT_POSE,
            window_opacity: 1.0,
            ghost_opacity: 0.0,
            is_custom_pose: false,
            resizing: false,
            opacity,
        };
    }
    if t < 1050 {
        let u = progress_window(t, 450, 600);
        return RestoreWindowFrame {
            rect: lerp_rect(DEFAULT_POSE, CUSTOM_POSE, u),
            window_opacity: 1.0,
            ghost_opacity: 0.25 * u,
            is_custom_pose: true,
            resizing: true,
            opacity,
        };
    }
    if t < 1650 {
        let close_u = progress_window(t, 1050, 400);
        return RestoreWindowFrame {
            rect: CUSTOM_POSE,
            window_opacity: 1.0 - close_u,
            ghost_opacity: 0.55,
            is_custom_pose: true,
            resizing: false,
            opacity,
        };
    }

    let reopen_u = progress_window(t, 1650, 500);
    let target = if enabled { CUSTOM_POSE } else { DEFAULT_POSE };
    let ghost_opacity = if enabled {
        0.55 * (1.0 - reopen_u)
    } else {
        0.55
    };
    RestoreWindowFrame {
        rect: target,
        window_opacity: reopen_u,
        ghost_opacity,
        is_custom_pose: enabled,
        resizing: false,
        opacity,
    }
}

/// 采样「关闭最后一个窗口时退出」演示帧（纯函数，无副作用）。
pub(crate) fn sample_quit_on_last_window(t_ms: u64, quit_on_close: bool) -> QuitOnLastWindowFrame {
    let t = t_ms % DEMO_CYCLE_MS;
    let click_pulse = pulse_window(t, 450, 380);
    let close_u = progress_window(t, 850, 550);
    let settle_u = progress_window(t, 1650, 480);
    let dock_dot_alpha = if quit_on_close { 1.0 - settle_u } else { 1.0 };
    QuitOnLastWindowFrame {
        click_pulse,
        window_opacity: 1.0 - close_u,
        dock_dot_alpha,
        status_alpha: settle_u,
        quit_on_close,
        opacity: cycle_opacity(t),
    }
}

/// 采样「启用内置终端」演示帧（纯函数，无副作用）。
pub(crate) fn sample_terminal_module(t_ms: u64, enabled: bool) -> TerminalModuleFrame {
    let t = t_ms % DEMO_CYCLE_MS;
    let trigger_pulse = pulse_window(t, 450, 380);
    let drawer_t = if enabled {
        progress_window(t, 850, 550)
    } else {
        0.0
    };
    TerminalModuleFrame {
        trigger_pulse,
        drawer_t,
        enabled,
        opacity: cycle_opacity(t),
    }
}

/// 绘制「通用」设置页的一张场景演示卡片内容。
pub(super) fn draw_slot(
    app: &App,
    frame: &mut Frame<'_>,
    kind: SettingDemo,
    t_ms: u64,
    rect: Rect,
    clip: Rect,
) {
    let stage = demo_stage(rect);
    let p = &app.palette;
    frame.rect_clipped(stage, p.frame_bg, 8.0, clip);
    let outline = icons::rounded_outline(stage.x, stage.y, stage.w, stage.h, 8.0);
    frame.stroke(&outline, 1.0, p.chrome_border(), clip);

    match kind {
        SettingDemo::ExternalFileOpen => {
            let mode = app.config.external_file_open.unwrap_or_default();
            let s = sample_external_file_open(t_ms, mode);
            frame.with_opacity(s.opacity, |frame| {
                draw_external_file_open(app, frame, stage, s, clip);
            });
        }
        SettingDemo::RestoreWindow => {
            let enabled = app.switch_on(Setting::RestoreWindow);
            let s = sample_restore_window(t_ms, enabled);
            frame.with_opacity(s.opacity, |frame| {
                draw_restore_window(app, frame, stage, s, clip);
            });
        }
        SettingDemo::QuitOnLastWindowClose => {
            let enabled = app.switch_on(Setting::QuitOnLastWindowClose);
            let s = sample_quit_on_last_window(t_ms, enabled);
            frame.with_opacity(s.opacity, |frame| {
                draw_quit_on_last_window(app, frame, stage, s, clip);
            });
        }
        SettingDemo::TerminalModule => {
            let enabled = app.switch_on(Setting::TerminalModule);
            let s = sample_terminal_module(t_ms, enabled);
            frame.with_opacity(s.opacity, |frame| {
                draw_terminal_module(app, frame, stage, s, clip);
            });
        }
        SettingDemo::AutoPair
        | SettingDemo::TabEscape
        | SettingDemo::AppearanceTheme
        | SettingDemo::AppearanceLayout
        | SettingDemo::AppearanceStatus => {}
    }
}

fn demo_stage(rect: Rect) -> Rect {
    let w = 280.0_f32.min((rect.w - 32.0).max(160.0));
    let h = (rect.h - 16.0).max(48.0);
    let x = rect.x + ((rect.w - w) / 2.0).max(SETTINGS_INSET);
    let y = rect.y + (rect.h - h) / 2.0;
    Rect::new(x.round(), y.round(), w.round(), h.round())
}

#[allow(clippy::too_many_arguments)]
fn draw_mini_window_shell(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    border: Color,
    sidebar: bool,
    tabs: usize,
    accent_tab: Option<usize>,
    clip: Rect,
) {
    frame.rect_clipped(rect, p.editor_bg, 5.0, clip);
    let title_h = 11.0_f32.min(rect.h * 0.3);
    let header = Rect::new(rect.x, rect.y, rect.w, title_h);
    frame.rect_corners(header, p.tab_strip_bg(), [5.0, 5.0, 0.0, 0.0], clip);

    // 迷你红黄绿窗口点。
    let dot_y = (header.y + header.h / 2.0).round();
    for (idx, color) in [TRAFFIC_RED, TRAFFIC_YELLOW, TRAFFIC_GREEN]
        .into_iter()
        .enumerate()
    {
        let dot = Rect::new(header.x + 4.5 + idx as f32 * 5.0, dot_y - 1.25, 2.5, 2.5);
        frame.rect_clipped(dot, color.alpha(0.85), 1.25, clip);
    }

    // 迷你标签栏。
    if tabs > 0 && rect.w > 46.0 {
        let start_x = header.x + 22.0;
        let slot_w = ((header.right() - start_x - 4.0) / 2.2).clamp(12.0, 26.0);
        for i in 0..tabs {
            let tab = Rect::new(
                (start_x + i as f32 * (slot_w + 2.0)).round(),
                header.y + 2.5,
                slot_w.round(),
                (title_h - 4.0).max(4.0),
            );
            let fill = if accent_tab == Some(i) {
                p.accent
            } else {
                p.editor_bg.alpha(0.85)
            };
            frame.rect_clipped(tab, fill, 2.0, clip);
        }
    }

    let body = Rect::new(rect.x, header.bottom(), rect.w, (rect.h - title_h).max(0.0));
    let mut editor_x = body.x + 7.0;
    if sidebar && body.w > 40.0 && body.h > 10.0 {
        let side_w = (body.w * 0.24).clamp(14.0, 32.0);
        let side = Rect::new(body.x, body.y, side_w, body.h);
        frame.rect_corners(side, p.tab_strip_bg(), [0.0, 0.0, 0.0, 5.0], clip);
        for row in 0..3 {
            let line_y = side.y + 5.0 + row as f32 * 6.0;
            if line_y + 2.0 > side.bottom() - 3.0 {
                break;
            }
            let bar = Rect::new(side.x + 3.5, line_y, (side_w - 7.0).max(4.0), 2.0);
            frame.rect_clipped(bar, p.text_dim.alpha(0.45), 1.0, clip);
        }
        frame.rect_clipped(
            Rect::new(side.right(), body.y, 1.0, body.h),
            p.separator,
            0.0,
            clip,
        );
        editor_x = side.right() + 6.0;
    }

    // 迷你正文行骨架。
    let avail_w = (rect.right() - 7.0 - editor_x).max(0.0);
    if avail_w > 8.0 && body.h > 12.0 {
        for (row, factor) in [0.58_f32, 0.85, 0.68].into_iter().enumerate() {
            let ly = body.y + 6.0 + row as f32 * 7.0;
            if ly + 2.5 > body.bottom() - 4.0 {
                break;
            }
            let color = if row == 0 && accent_tab.is_some() {
                p.accent.alpha(0.75)
            } else {
                p.text_muted.alpha(0.42)
            };
            frame.rect_clipped(
                Rect::new(editor_x, ly, (avail_w * factor).max(6.0), 2.5),
                color,
                1.25,
                clip,
            );
        }
    }

    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, 5.0);
    frame.stroke(&outline, 1.0, border, clip);
}

fn draw_external_file_open(
    app: &App,
    frame: &mut Frame<'_>,
    stage: Rect,
    s: ExternalFileOpenFrame,
    clip: Rect,
) {
    let p = &app.palette;
    let file_rect = Rect::new(stage.x + 14.0, stage.y + (stage.h - 38.0) / 2.0, 34.0, 38.0);
    frame.rect_clipped(file_rect, p.editor_bg, 5.0, clip);
    let fold = 8.0;
    let corner = [
        (file_rect.right() - fold, file_rect.y),
        (file_rect.right(), file_rect.y + fold),
        (file_rect.right() - fold, file_rect.y + fold),
    ];
    frame.polygon(&corner, p.border.alpha(0.7), clip);
    let file_outline =
        icons::rounded_outline(file_rect.x, file_rect.y, file_rect.w, file_rect.h, 5.0);
    let file_border = if s.click_pulse > 0.05 {
        p.accent
    } else {
        p.border
    };
    frame.stroke(&file_outline, 1.0, file_border, clip);

    let ext_size = (app.fonts.ui_small * 0.85).max(9.0);
    let ext = ".md";
    let ext_w = frame.measure(FontKind::Ui, ext_size, ext);
    let ext_x = file_rect.x + ((file_rect.w - ext_w) / 2.0).max(0.0);
    caps_label(
        frame,
        app,
        ext_size,
        (ext_x, file_rect),
        ext,
        p.accent,
        clip,
    );

    if s.click_pulse > 0.0 {
        let expand = 6.0 * (1.0 - s.click_pulse);
        let ring = Rect::new(
            file_rect.x - expand,
            file_rect.y - expand,
            file_rect.w + expand * 2.0,
            file_rect.h + expand * 2.0,
        );
        let ring_outline = icons::rounded_outline(ring.x, ring.y, ring.w, ring.h, 6.0 + expand);
        frame.stroke(
            &ring_outline,
            1.5,
            p.accent.alpha(s.click_pulse * 0.85),
            clip,
        );
    }

    // 箭头指示。
    let ay = (stage.y + stage.h / 2.0).round();
    let ax0 = file_rect.right() + 7.0;
    let ax1 = ax0 + 16.0;
    let arrow_color = if s.open_t > 0.05 {
        p.accent.alpha(0.8)
    } else {
        p.text_dim
    };
    frame.line((ax0, ay), (ax1 - 3.0, ay), 1.4, arrow_color, clip);
    frame.polygon(
        &[(ax1 - 4.0, ay - 3.0), (ax1, ay), (ax1 - 4.0, ay + 3.0)],
        arrow_color,
        clip,
    );

    let scene = Rect::new(
        ax1 + 8.0,
        stage.y + 8.0,
        (stage.right() - 12.0 - (ax1 + 8.0)).max(80.0),
        stage.h - 16.0,
    );

    match s.mode {
        ExternalFileOpen::NewTab => {
            let win_w = (scene.w - 28.0).max(96.0);
            let win = Rect::new(
                (scene.x + (scene.w - win_w) / 2.0).round(),
                scene.y + 2.0,
                win_w.round(),
                scene.h - 4.0,
            );
            let tabs = if s.open_t > 0.25 { 2 } else { 1 };
            let active = if s.open_t > 0.25 { Some(1) } else { None };
            let border = if s.open_t > 0.25 { p.accent } else { p.border };
            draw_mini_window_shell(frame, p, win, border, true, tabs, active, clip);
        }
        ExternalFileOpen::Standalone | ExternalFileOpen::NewWindow => {
            let full_w = (scene.w - 28.0).max(96.0);
            let split_gap = 8.0;
            let left_w = lerp(full_w, (scene.w - split_gap) * 0.48, s.open_t);
            let left_x = lerp(scene.x + (scene.w - full_w) / 2.0, scene.x, s.open_t);
            let base_win = Rect::new(
                left_x.round(),
                (scene.y + 3.0).round(),
                left_w.round(),
                (scene.h - 6.0).round(),
            );
            let base_alpha = lerp(1.0, 0.55, s.open_t);
            frame.with_opacity(base_alpha, |frame| {
                draw_mini_window_shell(frame, p, base_win, p.border, true, 1, None, clip);
            });

            if s.open_t > 0.02 {
                let target_w = (scene.w - split_gap) * 0.52;
                let slide = 10.0 * (1.0 - s.open_t);
                let new_win = Rect::new(
                    (scene.right() - target_w + slide).round(),
                    (scene.y + 2.0).round(),
                    target_w.round(),
                    (scene.h - 4.0).round(),
                );
                let is_new_ws = s.mode == ExternalFileOpen::NewWindow;
                frame.with_opacity(s.open_t, |frame| {
                    draw_mini_window_shell(
                        frame,
                        p,
                        new_win,
                        p.accent,
                        is_new_ws,
                        usize::from(is_new_ws),
                        Some(0),
                        clip,
                    );
                });
            }
        }
    }
}

fn draw_restore_window(
    app: &App,
    frame: &mut Frame<'_>,
    stage: Rect,
    s: RestoreWindowFrame,
    clip: Rect,
) {
    let p = &app.palette;
    let desktop = stage.inset(10.0, 6.0);
    // 顶部迷你系统菜单条。
    let bar = Rect::new(desktop.x, desktop.y, desktop.w, 4.0);
    frame.rect_clipped(bar, p.border.alpha(0.45), 2.0, clip);

    let area = Rect::new(
        desktop.x,
        bar.bottom() + 4.0,
        desktop.w,
        (desktop.bottom() - bar.bottom() - 4.0).max(20.0),
    );
    let to_rect = |(nx, ny, nw, nh): (f32, f32, f32, f32)| {
        Rect::new(
            (area.x + area.w * nx).round(),
            (area.y + area.h * ny).round(),
            (area.w * nw).round(),
            (area.h * nh).round(),
        )
    };

    if s.ghost_opacity > 0.02 {
        let ghost = to_rect((0.37, 0.14, 0.54, 0.70));
        frame.with_opacity(s.ghost_opacity, |frame| {
            let arm = 7.0;
            let color = p.accent.alpha(0.75);
            for (cx, cy, sx, sy) in [
                (ghost.x, ghost.y, 1.0, 1.0),
                (ghost.right(), ghost.y, -1.0, 1.0),
                (ghost.x, ghost.bottom(), 1.0, -1.0),
                (ghost.right(), ghost.bottom(), -1.0, -1.0),
            ] {
                frame.line((cx, cy), (cx + arm * sx, cy), 1.25, color, clip);
                frame.line((cx, cy), (cx, cy + arm * sy), 1.25, color, clip);
            }
        });
    }

    if s.window_opacity > 0.02 {
        let win = to_rect(s.rect);
        let scale = 0.88 + 0.12 * s.window_opacity;
        let sw = (win.w * scale).round();
        let sh = (win.h * scale).round();
        let scaled = Rect::new(
            (win.x + (win.w - sw) / 2.0).round(),
            (win.y + (win.h - sh) / 2.0).round(),
            sw,
            sh,
        );
        let border = if s.is_custom_pose { p.accent } else { p.border };
        frame.with_opacity(s.window_opacity, |frame| {
            draw_mini_window_shell(frame, p, scaled, border, true, 1, None, clip);
            if s.resizing {
                let handle = Rect::new(scaled.right() - 4.0, scaled.bottom() - 4.0, 5.0, 5.0);
                frame.rect_clipped(handle, p.accent, 2.5, clip);
            }
        });
    }
}

fn draw_quit_on_last_window(
    app: &App,
    frame: &mut Frame<'_>,
    stage: Rect,
    s: QuitOnLastWindowFrame,
    clip: Rect,
) {
    let p = &app.palette;
    let win_w = 104.0;
    let win_h = 36.0;
    let base_win = Rect::new(
        (stage.x + (stage.w - win_w) / 2.0).round(),
        stage.y + 7.0,
        win_w,
        win_h,
    );

    if s.window_opacity > 0.02 {
        let scale = 0.72 + 0.28 * s.window_opacity;
        let sw = (base_win.w * scale).round();
        let sh = (base_win.h * scale).round();
        let sy = lerp(base_win.y + 18.0, base_win.y, s.window_opacity).round();
        let win = Rect::new((base_win.x + (base_win.w - sw) / 2.0).round(), sy, sw, sh);
        frame.with_opacity(s.window_opacity, |frame| {
            draw_mini_window_shell(frame, p, win, p.border, false, 0, None, clip);
        });
        if s.click_pulse > 0.0 {
            let red_cx = win.x + 5.75;
            let red_cy = win.y + 5.5;
            let r = 2.5 + 4.5 * (1.0 - s.click_pulse);
            let ring = Rect::new(red_cx - r, red_cy - r, r * 2.0, r * 2.0);
            let ring_outline = icons::rounded_outline(ring.x, ring.y, ring.w, ring.h, r);
            frame.stroke(&ring_outline, 1.4, TRAFFIC_RED.alpha(s.click_pulse), clip);
        }
    }

    // 底部居中 Dock 栏。
    let dock_w = 88.0;
    let dock_h = 21.0;
    let dock = Rect::new(
        (stage.x + (stage.w - dock_w) / 2.0).round(),
        stage.bottom() - dock_h - 6.0,
        dock_w,
        dock_h,
    );
    frame.rect_clipped(dock, p.editor_bg, 6.0, clip);
    let dock_outline = icons::rounded_outline(dock.x, dock.y, dock.w, dock.h, 6.0);
    frame.stroke(&dock_outline, 1.0, p.chrome_border(), clip);

    let tile_size = 11.0;
    let tile_gap = 7.0;
    let first_x = dock.x + (dock.w - (tile_size * 4.0 + tile_gap * 3.0)) / 2.0;
    let tile_y = dock.y + 3.5;
    for idx in 0..4 {
        let tx = (first_x + idx as f32 * (tile_size + tile_gap)).round();
        let tile = Rect::new(tx, tile_y, tile_size, tile_size);
        if idx == 2 {
            let active_fill = if s.dock_dot_alpha > 0.1 {
                p.accent.alpha(0.24)
            } else {
                p.border.alpha(0.45)
            };
            let active_border = if s.dock_dot_alpha > 0.1 {
                p.accent
            } else {
                p.text_dim.alpha(0.55)
            };
            frame.rect_clipped(tile, active_fill, 3.0, clip);
            let outline = icons::rounded_outline(tile.x, tile.y, tile.w, tile.h, 3.0);
            frame.stroke(&outline, 1.0, active_border, clip);
            if s.dock_dot_alpha > 0.02 {
                let dot = Rect::new(
                    (tx + tile_size / 2.0 - 1.5).round(),
                    tile.bottom() + 2.0,
                    3.0,
                    3.0,
                );
                frame.rect_clipped(dot, p.accent.alpha(s.dock_dot_alpha), 1.5, clip);
            }
        } else {
            frame.rect_clipped(tile, p.text_dim.alpha(0.22), 3.0, clip);
        }
    }

    if s.status_alpha > 0.02 {
        let label = if s.quit_on_close {
            t!("settings-demo-quit-exited")
        } else {
            t!("settings-demo-quit-running")
        };
        let size = (app.fonts.ui_small * 0.92).max(9.5);
        let text_w = frame.measure(FontKind::Ui, size, label);
        let pill_w = (text_w + 12.0).min((stage.right() - dock.right() - 14.0).max(32.0));
        let pill = Rect::new(
            dock.right() + 8.0,
            dock.y + (dock.h - 18.0) / 2.0,
            pill_w.round(),
            18.0,
        );
        let (fill, border, fg) = if s.quit_on_close {
            (p.group_bg, p.border, p.text_muted)
        } else {
            (p.accent.alpha(0.14), p.accent.alpha(0.65), p.accent)
        };
        frame.with_opacity(s.status_alpha, |frame| {
            frame.rect_clipped(pill, fill, 9.0, clip);
            let pill_outline = icons::rounded_outline(pill.x, pill.y, pill.w, pill.h, 9.0);
            frame.stroke(&pill_outline, 1.0, border, clip);
            let tx = pill.x + ((pill.w - text_w) / 2.0).max(3.0);
            caps_label(
                frame,
                app,
                size,
                (tx, pill),
                label,
                fg,
                pill.intersect(clip),
            );
        });
    }
}

fn draw_terminal_module(
    app: &App,
    frame: &mut Frame<'_>,
    stage: Rect,
    s: TerminalModuleFrame,
    clip: Rect,
) {
    let p = &app.palette;
    let win_w = 196.0_f32.min((stage.w - 28.0).max(120.0));
    let win_h = (stage.h - 14.0).max(46.0);
    let win = Rect::new(
        (stage.x + (stage.w - win_w) / 2.0).round(),
        (stage.y + (stage.h - win_h) / 2.0).round(),
        win_w.round(),
        win_h.round(),
    );
    let border = if s.drawer_t > 0.05 {
        p.accent
    } else {
        p.border
    };
    draw_mini_window_shell(frame, p, win, border, true, 1, None, clip);

    let status_h = 10.0;
    let status = Rect::new(win.x, win.bottom() - status_h, win.w, status_h);
    let drawer_h = (win_h * 0.36 * s.drawer_t).round();

    if drawer_h >= 2.0 {
        let drawer = Rect::new(
            win.x + 1.0,
            status.y - drawer_h,
            (win.w - 2.0).max(0.0),
            drawer_h,
        );
        frame.rect_clipped(drawer, p.tab_strip_bg(), 0.0, win.intersect(clip));
        frame.rect_clipped(
            Rect::new(drawer.x, drawer.y, drawer.w, 1.0),
            p.accent.alpha(0.7),
            0.0,
            clip,
        );
        if drawer_h >= 12.0 {
            let cy = drawer.y + drawer_h / 2.0;
            let px = drawer.x + 9.0;
            frame.line((px, cy - 2.5), (px + 3.0, cy), 1.2, p.accent, clip);
            frame.line((px + 3.0, cy), (px, cy + 2.5), 1.2, p.accent, clip);
            frame.rect_clipped(Rect::new(px + 6.0, cy + 1.5, 4.0, 1.2), p.accent, 0.5, clip);
            frame.rect_clipped(
                Rect::new(px + 13.0, cy - 1.2, 42.0, 2.4),
                p.text_muted.alpha(0.6),
                1.2,
                clip,
            );
            frame.rect_clipped(
                Rect::new(px + 58.0, cy - 3.5, 2.0, 7.0),
                p.accent,
                0.5,
                clip,
            );
        }
    }

    frame.rect_corners(
        Rect::new(
            status.x + 1.0,
            status.y,
            (status.w - 2.0).max(0.0),
            (status.h - 1.0).max(0.0),
        ),
        p.tab_strip_bg(),
        [0.0, 0.0, 4.0, 4.0],
        clip,
    );
    frame.rect_clipped(
        Rect::new(status.x + 1.0, status.y, (status.w - 2.0).max(0.0), 1.0),
        p.separator,
        0.0,
        clip,
    );
    let win_outline = icons::rounded_outline(win.x, win.y, win.w, win.h, 5.0);
    frame.stroke(&win_outline, 1.0, border, clip);

    // 状态栏右侧终端入口徽章 `>_`。
    let badge = Rect::new(status.right() - 18.0, status.y + 1.5, 13.0, status_h - 3.0);
    let badge_color = if s.enabled {
        p.accent.alpha(0.85)
    } else {
        p.text_dim.alpha(0.45)
    };
    let bx = badge.x + 2.5;
    let by = badge.y + badge.h / 2.0;
    frame.line((bx, by - 2.0), (bx + 2.5, by), 1.0, badge_color, clip);
    frame.line((bx + 2.5, by), (bx, by + 2.0), 1.0, badge_color, clip);
    frame.rect_clipped(
        Rect::new(bx + 4.0, by + 1.2, 3.5, 1.0),
        badge_color,
        0.5,
        clip,
    );
    if !s.enabled {
        frame.line(
            (badge.x + 1.0, badge.bottom() - 0.5),
            (badge.right() - 1.0, badge.y + 0.5),
            1.0,
            p.text_dim.alpha(0.75),
            clip,
        );
    }

    if s.trigger_pulse > 0.0 {
        let expand = 4.0 * (1.0 - s.trigger_pulse);
        let ring = Rect::new(
            badge.x - expand,
            badge.y - expand,
            badge.w + expand * 2.0,
            badge.h + expand * 2.0,
        );
        let ring_outline = icons::rounded_outline(ring.x, ring.y, ring.w, ring.h, 3.0 + expand);
        frame.stroke(&ring_outline, 1.3, p.accent.alpha(s.trigger_pulse), clip);
    }
}
