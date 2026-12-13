//! 设置卡片顶部的脚本化实时交互演示横幅（参考 Typora 2 写作页微可视化）。
//!
//! 演示完全由无副作用的纯采样函数 [`sample`] 驱动，直接联动下方开关状态与当前界面语言及主题色；
//! 配合 [`next_tick_delay_ms`] 仅在按键按下/光标滑动/循环淡出窗口安排刷新，静态停留期零重绘。

use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::super::*;
use crate::icons::LucideIcon;
use crate::layout::{
    DEMO_CYCLE_MS, DEMO_FADE_IN_MS, DEMO_FADE_OUT_START_MS, Setting, SettingDemo, SettingsLayout,
};

/// 关闭系统动效（`animations_on() == false`）时展示的静止关键帧时间点（毫秒）。
pub(crate) const STATIC_HERO_MS: u64 = 2400;

const KEY_PULSE_MS: u64 = 180;
const TAB_GLIDE_MS: u64 = 240;

/// 演示输入框内文本片段的语义色调。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DemoTone {
    /// 用户直接输入或编辑的正文字符。
    Normal,
    /// 自动配对补全或 `Tab` 刚刚越过的闭合语法标记，用强调色提示机制生效。
    Auto,
    /// 静默的已有 Markdown 语法分隔符（如 `**`）。
    Muted,
}

/// 演示输入框中的一段文本。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DemoSpan {
    pub text: &'static str,
    pub tone: DemoTone,
}

/// 某一毫秒采样得到的纯数据演示帧。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DemoFrame {
    pub spans: Vec<DemoSpan>,
    /// 光标所在字符下标（支持小数，用于平滑跃迁插值）。
    pub cursor_chars: f32,
    /// 右侧虚拟按键帽文案；为空时不显示按键帽。
    pub keycap: &'static str,
    /// 按键按压回弹进度：`1.0` 刚按下，`0.0` 静止。
    pub key_press: f32,
    /// 内容区循环淡入淡出不透明度（`0.0..=1.0`）。
    pub opacity: f32,
}

fn span(text: &'static str, tone: DemoTone) -> DemoSpan {
    DemoSpan { text, tone }
}

fn key_press_pulse(local_ms: u64) -> f32 {
    if local_ms >= KEY_PULSE_MS {
        return 0.0;
    }
    let u = local_ms as f32 / KEY_PULSE_MS as f32;
    (1.0 - u).powi(3)
}

fn cycle_opacity(t: u64) -> f32 {
    if t < DEMO_FADE_IN_MS {
        t as f32 / DEMO_FADE_IN_MS as f32
    } else if t >= DEMO_FADE_OUT_START_MS {
        let span = (DEMO_CYCLE_MS - DEMO_FADE_OUT_START_MS) as f32;
        (1.0 - (t - DEMO_FADE_OUT_START_MS) as f32 / span).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// 按时间 `t_ms` 与开关状态 `enabled` 对 `kind` 采样一帧演示状态（无副作用）。
pub(crate) fn sample(kind: SettingDemo, t_ms: u64, enabled: bool) -> DemoFrame {
    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);

    match kind {
        SettingDemo::AutoPair => sample_auto_pair(t, opacity, enabled),
        SettingDemo::TabEscape => sample_tab_escape(t, opacity, enabled),
        SettingDemo::StatusBar => DemoFrame {
            spans: Vec::new(),
            cursor_chars: 0.0,
            keycap: "",
            key_press: 0.0,
            opacity: 1.0,
        },
    }
}

fn sample_auto_pair(t: u64, opacity: f32, enabled: bool) -> DemoFrame {
    const STAGES: [(u64, &str, f32, &str); 5] = [
        (350, "*", 1.0, "*"),
        (850, "*f", 2.0, "f"),
        (1120, "*fa", 3.0, "a"),
        (1390, "*fas", 4.0, "s"),
        (1660, "*fast", 5.0, "t"),
    ];

    let active = STAGES.iter().rfind(|(at, _, _, _)| t >= *at).copied();
    let Some((at, typed, cursor_chars, keycap)) = active else {
        return DemoFrame {
            spans: Vec::new(),
            cursor_chars: 0.0,
            keycap: "",
            key_press: 0.0,
            opacity,
        };
    };

    let mut spans = vec![span(typed, DemoTone::Normal)];
    if enabled {
        spans.push(span("*", DemoTone::Auto));
    }

    DemoFrame {
        spans,
        cursor_chars,
        keycap,
        key_press: key_press_pulse(t - at),
        opacity,
    }
}

fn sample_tab_escape(t: u64, opacity: f32, enabled: bool) -> DemoFrame {
    if t < 650 {
        return DemoFrame {
            spans: vec![
                span("**", DemoTone::Muted),
                span("bold", DemoTone::Normal),
                span("**", DemoTone::Muted),
            ],
            cursor_chars: 6.0,
            keycap: "",
            key_press: 0.0,
            opacity,
        };
    }

    if !enabled {
        return DemoFrame {
            spans: vec![
                span("**", DemoTone::Muted),
                span("bold  ", DemoTone::Normal),
                span("**", DemoTone::Muted),
            ],
            cursor_chars: 8.0,
            keycap: "Tab",
            key_press: key_press_pulse(t - 650),
            opacity,
        };
    }

    if t < 1300 {
        let u = ((t - 650) as f32 / TAB_GLIDE_MS as f32).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - u).powi(3);
        let closing_tone = if t < 1150 {
            DemoTone::Auto
        } else {
            DemoTone::Muted
        };
        return DemoFrame {
            spans: vec![
                span("**", DemoTone::Muted),
                span("bold", DemoTone::Normal),
                span("**", closing_tone),
            ],
            cursor_chars: 6.0 + 2.0 * ease,
            keycap: "Tab",
            key_press: key_press_pulse(t - 650),
            opacity,
        };
    }

    let (at, suffix, cursor_chars, keycap) = if t < 1750 {
        (1300, " ", 9.0, t!("settings-demo-key-space"))
    } else if t < 2050 {
        (1750, " o", 10.0, "o")
    } else {
        (2050, " ok", 11.0, "k")
    };

    DemoFrame {
        spans: vec![
            span("**", DemoTone::Muted),
            span("bold", DemoTone::Normal),
            span("**", DemoTone::Muted),
            span(suffix, DemoTone::Normal),
        ],
        cursor_chars,
        keycap,
        key_press: key_press_pulse(t - at),
        opacity,
    }
}

/// 绘制设置页中所有可见的演示横幅卡片区。
pub(super) fn draw(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let clip = layout.body;
    for slot in &layout.demos {
        if slot.rect.bottom() < clip.y || slot.rect.y > clip.bottom() {
            continue;
        }
        draw_slot(app, frame, slot.kind, slot.rect, clip);
    }
}

fn draw_slot(app: &App, frame: &mut Frame<'_>, kind: SettingDemo, rect: Rect, clip: Rect) {
    if kind == SettingDemo::StatusBar {
        draw_status_bar_slot(app, frame, rect, clip);
        return;
    }
    let t_ms = if app.animations_on() {
        app.settings_demo_elapsed_ms()
    } else {
        STATIC_HERO_MS
    };
    let enabled = match kind {
        SettingDemo::AutoPair => app.switch_on(Setting::MarkdownAutoPair),
        SettingDemo::TabEscape => app.switch_on(Setting::MarkdownTabEscape),
        SettingDemo::StatusBar => true,
    };
    draw_text_slot(app, frame, kind, t_ms, enabled, rect, clip);
}

fn draw_status_bar_slot(app: &App, frame: &mut Frame<'_>, rect: Rect, clip: Rect) {
    let p = &app.palette;
    let card = rect.inset(SETTINGS_INSET, 10.0);
    let card_clip = card.intersect(clip);
    if card_clip.w <= 0.0 || card_clip.h <= 0.0 {
        return;
    }

    frame.rect_clipped(card, p.editor_bg, 8.0, clip);

    // 左侧窄边栏缩影（26 px）+ 1 px 分割线，模拟真实编辑窗角落环境。
    let sidebar = Rect::new(card.x, card.y, 26.0_f32.min(card.w * 0.2), card.h);
    let side_clip = sidebar.intersect(card_clip);
    frame.rect_clipped(
        Rect::new(sidebar.x, sidebar.y, sidebar.w + 8.0, sidebar.h),
        p.secondary_bg(),
        8.0,
        side_clip,
    );
    frame.rect_clipped(
        Rect::new(sidebar.right(), card.y, 1.0, card.h),
        p.chrome_border(),
        0.0,
        card_clip,
    );
    for (i, w) in [14.0_f32, 12.0, 15.0].into_iter().enumerate() {
        let bar_y = card.y + 14.0 + i as f32 * 10.0;
        frame.rect_clipped(
            Rect::new(card.x + 6.0, bar_y, w, 3.0),
            p.text.alpha(0.09),
            1.5,
            side_clip,
        );
    }

    // 编辑区正文占位排印线条（标题 + 两行轻淡正文条）。
    let body_x = sidebar.right() + 22.0;
    let max_body = (card.right() - body_x - 20.0).max(0.0);
    if max_body > 40.0 {
        frame.rect_clipped(
            Rect::new(body_x, card.y + 16.0, 108.0_f32.min(max_body), 8.0),
            p.text.alpha(0.14),
            4.0,
            card_clip,
        );
        frame.rect_clipped(
            Rect::new(body_x, card.y + 34.0, 192.0_f32.min(max_body), 5.0),
            p.text.alpha(0.075),
            2.5,
            card_clip,
        );
        frame.rect_clipped(
            Rect::new(body_x, card.y + 45.0, 146.0_f32.min(max_body), 5.0),
            p.text.alpha(0.065),
            2.5,
            card_clip,
        );
    }

    // 实时模拟状态栏模式（隐藏 / 底部通栏 / 悬浮胶囊）与芯片条目。
    let mode = app.status_bar_mode();
    let size = super::status::writing_status_font_size(app);
    if mode == plinth_config::StatusBarMode::Hidden {
        let hidden = t!("settings-status-bar-mode-hidden");
        let hw = frame.measure(FontKind::Ui, size, hidden);
        let row = Rect::new(
            (sidebar.right() + (card.right() - sidebar.right() - hw) / 2.0)
                .max(sidebar.right() + 8.0),
            card.bottom() - 24.0,
            hw + 8.0,
            20.0,
        );
        label(
            frame,
            app,
            size,
            (row.x, row),
            hidden,
            p.text_dim,
            card_clip,
        );
        if card.y >= clip.y && card.bottom() <= clip.bottom() {
            frame.round_corners(card, 8.0, super::widgets::card_bg(p));
        }
        let outline = icons::rounded_outline(card.x, card.y, card.w, card.h, 8.0);
        frame.stroke(&outline, 1.0, super::widgets::card_border(p), clip);
        return;
    }

    #[derive(Clone, Copy)]
    enum DemoIcon {
        Lucide(LucideIcon),
        Check,
    }

    struct DemoItem {
        icon: Option<DemoIcon>,
        text: String,
        priority: u8,
        width: f32,
    }

    let push_demo = |list: &mut Vec<DemoItem>,
                     frame: &mut Frame<'_>,
                     icon: Option<DemoIcon>,
                     text: String,
                     priority: u8| {
        let icon_w = if icon.is_some() {
            if text.is_empty() {
                11.0
            } else {
                super::status::DATE_ICON_W
            }
        } else {
            0.0
        };
        let text_w = if text.is_empty() {
            0.0
        } else {
            frame.measure(FontKind::Ui, size, &text)
        };
        list.push(DemoItem {
            icon,
            text,
            priority,
            width: (icon_w + text_w).max(12.0),
        });
    };

    let fmt = app.status_bar_date_format();
    let sample_created = crate::app::status::format_status_date_parts(
        (2026, 12, 11, 9, 30),
        (2026, 12, 12),
        (2026, 12, 11),
        86_400 + 5 * 3600,
        fmt,
    );
    let sample_modified = crate::app::status::format_status_date_parts(
        (2026, 12, 12, 14, 18),
        (2026, 12, 12),
        (2026, 12, 11),
        12 * 60,
        fmt,
    );
    let mut left_items: Vec<DemoItem> = Vec::new();
    if app.status_bar_show_position() {
        push_demo(
            &mut left_items,
            frame,
            Some(DemoIcon::Lucide(LucideIcon::Hash)),
            t!("settings-status-bar-demo-heading").to_owned(),
            11,
        );
    }
    if app.status_bar_show_save_state() {
        push_demo(
            &mut left_items,
            frame,
            Some(DemoIcon::Check),
            t!("settings-status-bar-demo-saved").to_owned(),
            99,
        );
    }
    if app.status_bar_show_spell_check() {
        push_demo(
            &mut left_items,
            frame,
            None,
            t!("workspace-status-spell-clean").to_owned(),
            10,
        );
    }
    if app.status_bar_show_encoding() {
        push_demo(&mut left_items, frame, None, "UTF-8 · LF".to_owned(), 3);
    }

    let mut right_items: Vec<DemoItem> = Vec::new();
    if app.status_bar_show_created() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Lucide(LucideIcon::Calendar)),
            sample_created,
            1,
        );
    }
    if app.status_bar_show_modified() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Lucide(LucideIcon::Pencil)),
            sample_modified,
            2,
        );
    }
    if app.status_bar_show_backlinks() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Lucide(LucideIcon::Link)),
            "2".to_owned(),
            6,
        );
    }
    if app.status_bar_show_lines() {
        push_demo(
            &mut right_items,
            frame,
            None,
            t!("workspace-status-lines", count = 68),
            4,
        );
    }
    if app.status_bar_show_read_time() {
        push_demo(
            &mut right_items,
            frame,
            None,
            t!("workspace-status-read-time", minutes = 4),
            5,
        );
    }
    if app.status_bar_show_words() {
        let words_text = match app.word_count_unit() {
            plinth_config::WordCountUnit::Words => t!("workspace-status-words", count = 1280),
            plinth_config::WordCountUnit::Characters
            | plinth_config::WordCountUnit::CharactersWithSpaces => {
                t!("workspace-status-chars", count = 3420)
            }
        };
        push_demo(&mut right_items, frame, None, words_text, 99);
    }
    if app.status_bar_show_focus() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Lucide(LucideIcon::Eye)),
            String::new(),
            9,
        );
    }
    if app.status_bar_show_typewriter() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Lucide(LucideIcon::Rows2)),
            String::new(),
            8,
        );
    }
    if app.status_bar_show_text_direction() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Lucide(LucideIcon::ArrowLeftRight)),
            app.markdown_text_direction().name().to_uppercase(),
            7,
        );
    }

    let gap = 9.0;
    let demo_width = |items: &[DemoItem]| -> f32 {
        if items.is_empty() {
            0.0
        } else {
            items.iter().map(|i| i.width).sum::<f32>() + gap * items.len().saturating_sub(1) as f32
        }
    };
    let degrade_demo = |left: &mut Vec<DemoItem>, right: &mut Vec<DemoItem>, max_w: f32| loop {
        let lw = demo_width(left);
        let rw = demo_width(right);
        let sep = if lw > 0.0 && rw > 0.0 { 10.0 } else { 0.0 };
        if lw + rw + sep <= max_w {
            break;
        }
        let min_left = left
            .iter()
            .enumerate()
            .filter(|(_, item)| item.priority < 99)
            .min_by_key(|(_, item)| item.priority);
        let min_right = right
            .iter()
            .enumerate()
            .filter(|(_, item)| item.priority < 99)
            .min_by_key(|(_, item)| item.priority);
        match (min_left, min_right) {
            (Some((li, l)), Some((ri, r))) => {
                if r.priority <= l.priority {
                    right.remove(ri);
                } else {
                    left.remove(li);
                }
            }
            (Some((li, _)), None) => {
                left.remove(li);
            }
            (None, Some((ri, _))) => {
                right.remove(ri);
            }
            (None, None) => break,
        }
    };

    let fade_alpha = if mode == plinth_config::StatusBarMode::Floating && app.status_bar_auto_fade()
    {
        0.42
    } else {
        1.0
    };
    let draw_items = |frame: &mut Frame<'_>,
                      container: Rect,
                      items: &[DemoItem],
                      start_x: f32,
                      clip: Rect|
     -> f32 {
        let icon_w = super::status::DATE_ICON_W;
        let mut x = start_x;
        let fg = p.text_muted.alpha(fade_alpha);
        let dim = p.text_dim.alpha(fade_alpha);
        for item in items {
            let mut tx = x;
            if let Some(icon) = item.icon {
                let cy = if item.text.is_empty() {
                    container.y + container.h / 2.0
                } else {
                    super::text::text_icon_center_y(app, container, size, &item.text)
                };
                let cx = if item.text.is_empty() {
                    tx + item.width / 2.0
                } else {
                    tx + 5.0
                };
                match icon {
                    DemoIcon::Lucide(lucide) => {
                        icons::lucide(frame, lucide, (cx, cy), 10.0, dim, clip);
                    }
                    DemoIcon::Check => {
                        icons::check(frame, (cx, cy), 3.8, dim, clip);
                    }
                }
                tx += icon_w;
            }
            if !item.text.is_empty() {
                let room = (container.right() - tx - 4.0).max(0.0);
                if room > 4.0 {
                    let text = truncate_end(frame, &item.text, size, room);
                    label(frame, app, size, (tx, container), &text, fg, clip);
                }
            }
            x += item.width + gap;
        }
        x
    };

    if left_items.is_empty() && right_items.is_empty() {
        let empty = t!("settings-status-bar-demo-empty");
        let ew = frame.measure(FontKind::Ui, size, empty);
        let row = Rect::new(
            card.right() - ew - 14.0,
            card.bottom() - 22.0,
            ew + 8.0,
            20.0,
        );
        label(frame, app, size, (row.x, row), empty, p.text_dim, card_clip);
    } else if mode == plinth_config::StatusBarMode::Bar {
        let bar_h = 22.0_f32.min(card.h);
        let margin_x = 6.0;
        let margin_b = 5.0;
        let bar = Rect::new(
            sidebar.right() + margin_x,
            card.bottom() - margin_b - bar_h,
            (card.right() - sidebar.right() - margin_x * 2.0).max(40.0),
            bar_h,
        );
        let bar_clip = bar.intersect(card_clip);
        let covered = frame.covered(bar, 5.0);
        frame.shadow(bar, 5.0, 5.0, 1.0, p.shadow, Some(covered));
        frame.rounded(bar, p.status_bar_bg, 5.0);
        let outline = icons::rounded_outline(bar.x, bar.y, bar.w, bar.h, 5.0);
        frame.stroke(&outline, 1.0, super::widgets::card_border(p), card_clip);
        degrade_demo(&mut left_items, &mut right_items, (bar.w - 20.0).max(40.0));
        let left_end = if left_items.is_empty() {
            bar.x + 10.0
        } else {
            draw_items(frame, bar, &left_items, bar.x + 10.0, bar_clip)
        };
        let right_w = demo_width(&right_items);
        let rx = (bar.right() - 10.0 - right_w).max(left_end + 8.0);
        draw_items(frame, bar, &right_items, rx, bar_clip);
    } else {
        let pad_x = 10.0;
        let margin_b = 10.0;
        let pill_h = 22.0_f32.min(card.h);
        let pill_y = card.bottom() - margin_b - pill_h;
        let editor_left = sidebar.right() + 10.0;
        let editor_right = card.right() - 10.0;
        let max_combined = (editor_right - editor_left - pad_x * 4.0 - 12.0).max(40.0);
        degrade_demo(&mut left_items, &mut right_items, max_combined);

        let left_w = if left_items.is_empty() {
            0.0
        } else {
            (demo_width(&left_items) + pad_x * 2.0)
                .min((editor_right - editor_left - 8.0).max(40.0))
        };
        let right_max =
            (editor_right - editor_left - if left_w > 0.0 { left_w + 8.0 } else { 0.0 }).max(40.0);
        if !left_items.is_empty() {
            let left_pill = Rect::new(editor_left, pill_y, left_w, pill_h);
            super::status::draw_status_pill_alpha(frame, p, left_pill, fade_alpha, card_clip);
            let lclip = left_pill.intersect(card_clip);
            draw_items(frame, left_pill, &left_items, left_pill.x + pad_x, lclip);
        }
        if !right_items.is_empty() {
            let right_w = (demo_width(&right_items) + pad_x * 2.0).min(right_max);
            let right_pill = Rect::new(editor_right - right_w, pill_y, right_w, pill_h);
            super::status::draw_status_pill_alpha(frame, p, right_pill, fade_alpha, card_clip);
            let rclip = right_pill.intersect(card_clip);
            draw_items(frame, right_pill, &right_items, right_pill.x + pad_x, rclip);
        }
    }

    if card.y >= clip.y && card.bottom() <= clip.bottom() {
        frame.round_corners(card, 8.0, super::widgets::card_bg(p));
    }
    let outline = icons::rounded_outline(card.x, card.y, card.w, card.h, 8.0);
    frame.stroke(&outline, 1.0, super::widgets::card_border(p), clip);
}

fn draw_text_slot(
    app: &App,
    frame: &mut Frame<'_>,
    kind: SettingDemo,
    t_ms: u64,
    enabled: bool,
    rect: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let sample = sample(kind, t_ms, enabled);

    let input_w = 176.0_f32.min((rect.w - 84.0).max(96.0));
    let input_h = 32.0;
    let gap = 10.0;
    let key_slot_w = 48.0;
    let total_w = input_w + gap + key_slot_w;
    let start_x = rect.x + ((rect.w - total_w) / 2.0).max(SETTINGS_INSET);
    let input_box = Rect::new(
        start_x.round(),
        (rect.y + (rect.h - input_h) / 2.0).round(),
        input_w,
        input_h,
    );

    // 模拟输入框外壳保持满不透明度，避免循环衔接时边框闪烁。
    let well_bg = if p.dark {
        super::widgets::canvas_bg(p)
    } else {
        super::widgets::card_bg(p)
    };
    frame.rect_clipped(input_box, well_bg, 7.0, clip);
    let outline = icons::rounded_outline(input_box.x, input_box.y, input_box.w, input_box.h, 7.0);
    frame.stroke(&outline, 1.0, super::widgets::card_border(p), clip);

    let text_x = input_box.x + 14.0;
    let text_clip = input_box.inset(4.0, 0.0).intersect(clip);
    let size = app.fonts.ui;
    let metrics = frame.metrics(FontKind::Mono, size);
    let baseline = baseline_in(input_box, metrics.ascent, metrics.descent);

    frame.with_opacity(sample.opacity, |frame| {
        let mut cursor_text_x = text_x;
        for span in &sample.spans {
            let color = match span.tone {
                DemoTone::Normal => super::widgets::title_color(p),
                DemoTone::Auto => p.accent,
                DemoTone::Muted => p.text_muted,
            };
            cursor_text_x = frame.text(
                FontKind::Mono,
                size,
                cursor_text_x,
                baseline,
                span.text,
                color,
                text_clip,
            );
        }

        let caret_offset = measure_cursor_offset(
            frame,
            FontKind::Mono,
            size,
            &sample.spans,
            sample.cursor_chars,
        );
        let caret_h = 16.0;
        let caret = Rect::new(
            (text_x + caret_offset).round(),
            (input_box.y + (input_box.h - caret_h) / 2.0).round(),
            1.5,
            caret_h,
        );
        frame.rect_clipped(caret, p.accent, 0.75, text_clip);

        if !sample.keycap.is_empty() {
            draw_keycap(
                app,
                frame,
                sample.keycap,
                sample.key_press,
                input_box.right() + gap,
                rect,
                clip,
            );
        }
    });
}

pub(super) fn measure_cursor_offset(
    frame: &mut Frame<'_>,
    kind: FontKind,
    size: f32,
    spans: &[DemoSpan],
    cursor_chars: f32,
) -> f32 {
    if spans.is_empty() || cursor_chars <= 0.0 {
        return 0.0;
    }
    let whole: String = spans.iter().map(|s| s.text).collect();
    let idx = cursor_chars.floor().max(0.0) as usize;
    let frac = cursor_chars.fract().clamp(0.0, 1.0);
    let byte_at = |target_chars: usize| -> usize {
        whole
            .char_indices()
            .nth(target_chars)
            .map_or(whole.len(), |(byte, _)| byte)
    };
    let w0 = frame.measure(kind, size, &whole[..byte_at(idx)]);
    if frac <= f32::EPSILON {
        return w0;
    }
    let w1 = frame.measure(kind, size, &whole[..byte_at(idx + 1)]);
    w0 + (w1 - w0) * frac
}

fn draw_keycap(
    app: &App,
    frame: &mut Frame<'_>,
    label: &str,
    press: f32,
    x: f32,
    slot: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let small = app.fonts.ui_small;
    let key_h = 26.0;
    let key_w = (frame.measure(FontKind::Ui, small, label) + 14.0).max(28.0);
    let key_y = (slot.y + (slot.h - key_h) / 2.0 + 1.5 * press).round();
    let key_rect = Rect::new(x.round(), key_y, key_w.round(), key_h);

    let key_bg = if p.dark {
        super::widgets::canvas_bg(p)
    } else {
        super::widgets::card_bg(p)
    };
    frame.rect_clipped(key_rect, key_bg, 6.0, clip);
    if press > 0.0 {
        frame.rect_clipped(key_rect, p.accent.alpha(0.14 * press), 6.0, clip);
    }
    // 未按下时底部留一道浅凸起线，增强实体按键帽质感；按下时贴平。
    if press < 0.25 {
        let bevel = Rect::new(
            key_rect.x + 2.0,
            key_rect.bottom() - 1.5,
            key_rect.w - 4.0,
            1.0,
        );
        frame.rect_clipped(bevel, super::widgets::card_border(p), 0.5, clip);
    }
    let (border_color, text_color) = if press > 0.35 {
        (p.accent, p.accent)
    } else {
        (super::widgets::card_border(p), p.text_muted)
    };
    let outline = icons::rounded_outline(key_rect.x, key_rect.y, key_rect.w, key_rect.h, 6.0);
    frame.stroke(&outline, 1.0, border_color, clip);

    let text_w = frame.measure(FontKind::Ui, small, label);
    let tx = key_rect.x + ((key_rect.w - text_w) / 2.0).max(0.0);
    caps_label(frame, app, small, (tx, key_rect), label, text_color, clip);
}
