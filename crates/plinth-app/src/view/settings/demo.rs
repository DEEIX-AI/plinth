//! 设置卡片顶部的脚本化实时交互演示横幅（参考 Typora 2 写作页微可视化）。
//!
//! 演示完全由无副作用的纯采样函数 [`sample`] 驱动，直接联动下方开关状态与当前界面语言及主题色；
//! 配合 [`next_tick_delay_ms`] 仅在按键按下/光标滑动/循环淡出窗口安排刷新，静态停留期零重绘。

use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::super::*;
use crate::layout::{
    DEMO_CYCLE_MS, DEMO_FADE_IN_MS, DEMO_FADE_OUT_START_MS, Setting, SettingDemo, SettingsLayout,
};

pub(crate) mod editor;
pub(crate) mod export;
pub(crate) mod images;
pub(crate) mod markdown;
pub(crate) mod sync;
pub(crate) mod workspace;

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
        SettingDemo::CjkTypography => editor::sample_cjk_typography(
            t,
            editor::CjkDemoState {
                auto_space: enabled,
                auto_pair: true,
                corner_quotes: false,
            },
        ),
        SettingDemo::FocusTypewriter => DemoFrame {
            spans: Vec::new(),
            cursor_chars: 0.0,
            keycap: "",
            key_press: 0.0,
            opacity,
        },
        SettingDemo::FrontMatterView
        | SettingDemo::CodeBlockPreview
        | SettingDemo::MathDiagramPreview
        | SettingDemo::TrashAndLink
        | SettingDemo::FileTreeSort
        | SettingDemo::ImageInsertPath
        | SettingDemo::SyncConflictFlow
        | SettingDemo::ExportPreview => DemoFrame {
            spans: Vec::new(),
            cursor_chars: 0.0,
            keycap: "",
            key_press: 0.0,
            opacity,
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
    let t_ms = if app.animations_on() {
        app.settings_demo_elapsed_ms()
    } else {
        STATIC_HERO_MS
    };
    let enabled = match kind {
        SettingDemo::AutoPair => app.switch_on(Setting::MarkdownAutoPair),
        SettingDemo::TabEscape => app.switch_on(Setting::MarkdownTabEscape),
        SettingDemo::CjkTypography => {
            editor::draw_cjk_typography(app, frame, t_ms, rect, clip);
            return;
        }
        SettingDemo::FocusTypewriter => {
            editor::draw_focus_typewriter(app, frame, t_ms, rect, clip);
            return;
        }
        SettingDemo::FrontMatterView => {
            markdown::draw_front_matter(app, frame, t_ms, rect, clip);
            return;
        }
        SettingDemo::CodeBlockPreview => {
            markdown::draw_code_block(app, frame, t_ms, rect, clip);
            return;
        }
        SettingDemo::MathDiagramPreview => {
            markdown::draw_math_diagram(app, frame, t_ms, rect, clip);
            return;
        }
        SettingDemo::TrashAndLink => {
            workspace::draw_trash_link(app, frame, t_ms, rect, clip);
            return;
        }
        SettingDemo::FileTreeSort => {
            workspace::draw_file_tree(app, frame, t_ms, rect, clip);
            return;
        }
        SettingDemo::ImageInsertPath => {
            images::draw_image_insert(app, frame, t_ms, rect, clip);
            return;
        }
        SettingDemo::SyncConflictFlow => {
            sync::draw_sync_conflict(app, frame, t_ms, rect, clip);
            return;
        }
        SettingDemo::ExportPreview => {
            export::draw_export_preview(app, frame, t_ms, rect, clip);
            return;
        }
    };
    draw_text_slot(app, frame, kind, t_ms, enabled, rect, clip);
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
    frame.rect_clipped(input_box, super::widgets::canvas_bg(p), 7.0, clip);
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
                DemoTone::Normal => p.text,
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

    frame.rect_clipped(key_rect, super::widgets::canvas_bg(p), 6.0, clip);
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
