//! 「编辑与写作」页新增的中文排版与专注/打字机联动交互演示组件。

use plinth_config::FocusMode;
use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::super::*;
use super::{
    DemoFrame, DemoSpan, DemoTone, cycle_opacity, draw_keycap, key_press_pulse,
    measure_cursor_offset, span,
};
use crate::layout::{DEMO_CYCLE_MS, Setting};

const GLIDE_MS: u64 = 250;

/// 中文排版演示卡片开关快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CjkDemoState {
    pub auto_space: bool,
    pub auto_pair: bool,
    pub corner_quotes: bool,
}

/// 专注与打字机演示中的单个句子片段。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FocusSegment {
    pub para: usize,
    pub line: usize,
    /// 横向起点（0.0..=1.0 相对正文宽）。
    pub x_start: f32,
    /// 横向长度（0.0..=1.0 相对正文宽）。
    pub width: f32,
    /// 该片段生效不透明度。
    pub opacity: f32,
    /// 是否处于当前焦点句子/段落。
    pub highlighted: bool,
}

/// 某一毫秒采样得到的「专注与打字机联动」演示帧。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FocusDemoFrame {
    pub segments: Vec<FocusSegment>,
    /// 光标所在行下标（支持平滑过渡插值）。
    pub caret_line: f32,
    /// 光标在该行的横向比例（0.0..=1.0）。
    pub caret_x: f32,
    /// 纸面相对基准位置的垂直滚动偏移（打字机开启时随当前行居中）。
    pub paper_offset_lines: f32,
    /// 是否展示居中参考线（打字机开启时为 `true`）。
    pub center_guide: bool,
    /// 整卡循环淡入淡出不透明度。
    pub opacity: f32,
}

fn ease_cubic_out(u: f32) -> f32 {
    let clamped = u.clamp(0.0, 1.0);
    1.0 - (1.0 - clamped).powi(3)
}

/// 按时间 `t_ms` 与中文排版开关状态采样一帧「中文排版与引号优化」演示。
pub(crate) fn sample_cjk_typography(t_ms: u64, state: CjkDemoState) -> DemoFrame {
    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);

    let (open_q, close_q) = if state.corner_quotes {
        ("「", "」")
    } else {
        ("“", "”")
    };

    let (stage, at, keycap) = if t < 350 {
        (0usize, 0u64, "")
    } else if t < 850 {
        (1, 350, "在")
    } else if t < 1300 {
        (2, 850, "P")
    } else if t < 1750 {
        (3, 1300, "R")
    } else if t < 2050 {
        (4, 1750, open_q)
    } else {
        (5, 2050, "记")
    };

    let mut spans: Vec<DemoSpan> = Vec::new();
    let space = |out: &mut Vec<DemoSpan>| {
        if state.auto_space {
            out.push(span(" ", DemoTone::Auto));
        }
    };

    if stage >= 1 {
        spans.push(span("在", DemoTone::Normal));
    }
    if stage >= 2 {
        space(&mut spans);
        spans.push(span("Plinth", DemoTone::Normal));
        space(&mut spans);
        spans.push(span("写", DemoTone::Normal));
    }
    if stage >= 3 {
        space(&mut spans);
        spans.push(span("Rust", DemoTone::Normal));
    }
    if stage >= 4 {
        spans.push(span(open_q, DemoTone::Auto));
    }
    if stage >= 5 {
        spans.push(span("笔记", DemoTone::Normal));
    }
    let before_close_chars: f32 = spans.iter().map(|s| s.text.chars().count() as f32).sum();
    if stage >= 4 && state.auto_pair {
        spans.push(span(close_q, DemoTone::Auto));
    }

    DemoFrame {
        spans,
        cursor_chars: before_close_chars,
        keycap,
        key_press: key_press_pulse(t.saturating_sub(at)),
        opacity,
    }
}

/// 按时间 `t_ms`、专注粒度 `focus` 与打字机开关 `typewriter` 采样一帧「专注与打字机」演示。
pub(crate) fn sample_focus_typewriter(
    t_ms: u64,
    focus: FocusMode,
    typewriter: bool,
) -> FocusDemoFrame {
    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);

    // 4 行 3 段式微缩页面骨架：（para, line, x_start, width）
    const RAW: [(usize, usize, f32, f32); 5] = [
        (0, 0, 0.0, 0.64),
        (1, 1, 0.0, 0.44),
        (1, 1, 0.49, 0.43),
        (1, 2, 0.0, 0.56),
        (2, 3, 0.0, 0.72),
    ];

    // 与 pages::DEMO_ACTIVE_WINDOWS_MS 对齐的活动推进点：650, 1300, 1660, 2050
    let (active_seg, caret_line, caret_x) = if t < 650 {
        (0usize, 0.0_f32, 0.64_f32)
    } else if t < 1300 {
        let u = ease_cubic_out((t - 650) as f32 / GLIDE_MS as f32);
        (1, u, 0.64 + (0.44 - 0.64) * u)
    } else if t < 1660 {
        let u = ease_cubic_out((t - 1300) as f32 / GLIDE_MS as f32);
        (2, 1.0, 0.49 + (0.92 - 0.49) * u)
    } else if t < 2050 {
        let u = ease_cubic_out((t - 1660) as f32 / GLIDE_MS as f32);
        (3, 1.0 + u, 0.56)
    } else {
        let u = ease_cubic_out((t - 2050) as f32 / 180.0);
        (4, 2.0 + u, 0.72)
    };

    let active_para = RAW[active_seg].0;
    let segments = RAW
        .iter()
        .enumerate()
        .map(|(idx, &(para, line, x_start, width))| {
            let (seg_opacity, highlighted) = match focus {
                FocusMode::Off => (1.0, idx == active_seg),
                FocusMode::Paragraph => {
                    if para == active_para {
                        (1.0, true)
                    } else {
                        (0.24, false)
                    }
                }
                FocusMode::Sentence => {
                    if idx == active_seg {
                        (1.0, true)
                    } else if para == active_para {
                        (0.32, false)
                    } else {
                        (0.18, false)
                    }
                }
            };
            FocusSegment {
                para,
                line,
                x_start,
                width,
                opacity: seg_opacity,
                highlighted,
            }
        })
        .collect();

    // 未开打字机时基准为第 1.5 行（居中展示 4 行）；开启后始终把当前行拉回中心线。
    let paper_offset_lines = if typewriter { 1.5 - caret_line } else { 0.0 };

    FocusDemoFrame {
        segments,
        caret_line,
        caret_x,
        paper_offset_lines,
        center_guide: typewriter,
        opacity,
    }
}

/// 绘制「中文排版与引号优化」演示卡片横幅。
pub(super) fn draw_cjk_typography(
    app: &App,
    frame: &mut Frame<'_>,
    t_ms: u64,
    rect: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let state = CjkDemoState {
        auto_space: app.switch_on(Setting::AutoSpaceCjk),
        auto_pair: app.switch_on(Setting::AutoPairCjk),
        corner_quotes: app.switch_on(Setting::CornerQuotes),
    };
    let sample = sample_cjk_typography(t_ms, state);

    let input_w = 248.0_f32.min((rect.w - 86.0).max(120.0));
    let input_h = 34.0;
    let gap = 10.0;
    let key_slot_w = 42.0;
    let total_w = input_w + gap + key_slot_w;
    let start_x = rect.x + ((rect.w - total_w) / 2.0).max(SETTINGS_INSET);
    let input_box = Rect::new(start_x.round(), (rect.y + 12.0).round(), input_w, input_h);

    frame.rect_clipped(input_box, super::super::widgets::canvas_bg(p), 7.0, clip);
    let outline = icons::rounded_outline(input_box.x, input_box.y, input_box.w, input_box.h, 7.0);
    frame.stroke(&outline, 1.0, super::super::widgets::card_border(p), clip);

    let text_x = input_box.x + 12.0;
    let text_clip = input_box.inset(4.0, 0.0).intersect(clip);
    let size = app.fonts.ui;
    let metrics = frame.metrics(FontKind::Ui, size);
    let baseline = baseline_in(input_box, metrics.ascent, metrics.descent);

    frame.with_opacity(sample.opacity, |frame| {
        let mut cx = text_x;
        for seg in &sample.spans {
            let color = match seg.tone {
                DemoTone::Normal => p.text,
                DemoTone::Auto => p.accent,
                DemoTone::Muted => p.text_muted,
            };
            cx = frame.text(FontKind::Ui, size, cx, baseline, seg.text, color, text_clip);
        }

        let caret_offset = measure_cursor_offset(
            frame,
            FontKind::Ui,
            size,
            &sample.spans,
            sample.cursor_chars,
        );
        let caret = Rect::new(
            (text_x + caret_offset).round(),
            (input_box.y + (input_box.h - 16.0) / 2.0).round(),
            1.5,
            16.0,
        );
        frame.rect_clipped(caret, p.accent, 0.75, text_clip);

        if !sample.keycap.is_empty() {
            draw_keycap(
                app,
                frame,
                sample.keycap,
                sample.key_press,
                input_box.right() + gap,
                Rect::new(rect.x, input_box.y - 2.0, rect.w, input_box.h + 4.0),
                clip,
            );
        }
    });

    // 下方状态胶囊条：直观反映 3 个实时排版开关当前启用情况。
    let pills = [
        (t!("settings-demo-cjk-space"), state.auto_space),
        (t!("settings-demo-cjk-pair"), state.auto_pair),
        (t!("settings-demo-cjk-quotes"), state.corner_quotes),
    ];
    let small = app.fonts.ui_small;
    let pill_h = 20.0;
    let pill_gap = 8.0;
    let widths: Vec<f32> = pills
        .iter()
        .map(|(label, _)| (frame.measure(FontKind::Ui, small, label) + 16.0).round())
        .collect();
    let row_w: f32 = widths.iter().sum::<f32>() + pill_gap * (pills.len() - 1) as f32;
    let mut px = (rect.x + ((rect.w - row_w) / 2.0).max(SETTINGS_INSET)).round();
    let py = (input_box.bottom() + 12.0).round();

    for ((label, active), pw) in pills.iter().zip(widths) {
        let pill = Rect::new(px, py, pw, pill_h);
        let bg = if *active {
            p.accent.alpha(0.14)
        } else {
            super::super::widgets::canvas_bg(p)
        };
        let border = if *active {
            p.accent.alpha(0.45)
        } else {
            super::super::widgets::card_border(p)
        };
        let fg = if *active { p.accent } else { p.text_muted };
        frame.rect_clipped(pill, bg, pill_h / 2.0, clip);
        let outline = icons::rounded_outline(pill.x, pill.y, pill.w, pill.h, pill_h / 2.0);
        frame.stroke(&outline, 1.0, border, clip);
        caps_label(frame, app, small, (pill.x + 8.0, pill), label, fg, clip);
        px += pw + pill_gap;
    }
}

/// 绘制「专注与打字机联动」演示卡片横幅。
pub(super) fn draw_focus_typewriter(
    app: &App,
    frame: &mut Frame<'_>,
    t_ms: u64,
    rect: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let focus = app.config.markdown_focus_mode();
    let typewriter = app.switch_on(Setting::MarkdownTypewriter);
    let sample = sample_focus_typewriter(t_ms, focus, typewriter);

    let paper_w = 276.0_f32.min((rect.w - 40.0).max(160.0));
    let paper_h = 80.0;
    let paper = Rect::new(
        (rect.x + (rect.w - paper_w) / 2.0).round(),
        (rect.y + (rect.h - paper_h) / 2.0).round(),
        paper_w,
        paper_h,
    );

    frame.rect_clipped(paper, super::super::widgets::canvas_bg(p), 8.0, clip);
    let outline = icons::rounded_outline(paper.x, paper.y, paper.w, paper.h, 8.0);
    frame.stroke(&outline, 1.0, super::super::widgets::card_border(p), clip);

    let paper_clip = paper.inset(2.0, 2.0).intersect(clip);
    let text_left = paper.x + 16.0;
    let text_w = (paper.w - 32.0).max(60.0);
    let line_step = 15.0;
    let center_y = paper.y + paper.h / 2.0;

    if sample.center_guide {
        let guide = Rect::new(paper.x + 8.0, (center_y - 0.5).round(), paper.w - 16.0, 1.0);
        frame.rect_clipped(guide, p.accent.alpha(0.28), 0.5, paper_clip);
    }

    frame.with_opacity(sample.opacity, |frame| {
        let base_top = center_y - 1.5 * line_step + sample.paper_offset_lines * line_step;
        for seg in &sample.segments {
            let y = base_top + seg.line as f32 * line_step;
            let sx = text_left + seg.x_start * text_w;
            let sw = (seg.width * text_w).max(10.0);
            let bar = Rect::new(sx.round(), (y - 3.5).round(), sw.round(), 7.0);
            if focus == FocusMode::Sentence && seg.highlighted {
                let hi = Rect::new(bar.x - 3.0, bar.y - 2.0, bar.w + 6.0, bar.h + 4.0);
                frame.rect_clipped(hi, p.accent.alpha(0.14), 3.5, paper_clip);
            }
            let color = if focus != FocusMode::Off && seg.highlighted {
                p.text.alpha(seg.opacity)
            } else {
                p.text_muted.alpha((0.55 * seg.opacity).max(0.14))
            };
            frame.rect_clipped(bar, color, 3.5, paper_clip);
        }

        let cy = base_top + sample.caret_line * line_step;
        let cx = text_left + sample.caret_x * text_w + 2.0;
        let caret = Rect::new(cx.round(), (cy - 6.0).round(), 1.5, 12.0);
        frame.rect_clipped(caret, p.accent, 0.75, paper_clip);
    });

    // 右上角模式标签，直观标示当前生效范围与居中态。
    let focus_label = match focus {
        FocusMode::Off => t!("settings-markdown-focus-off"),
        FocusMode::Sentence => t!("settings-markdown-focus-sentence"),
        FocusMode::Paragraph => t!("settings-markdown-focus-paragraph"),
    };
    let badge = if typewriter {
        format!("{focus_label} · {}", t!("settings-demo-focus-typewriter"))
    } else {
        focus_label.to_owned()
    };
    let small = app.fonts.ui_small;
    let bw = frame.measure(FontKind::Ui, small, &badge) + 12.0;
    let badge_rect = Rect::new(paper.right() - bw - 6.0, paper.y + 5.0, bw, 16.0);
    frame.rect_clipped(badge_rect, p.editor_bg.alpha(0.9), 4.0, paper_clip);
    caps_label(
        frame,
        app,
        small,
        (badge_rect.x + 6.0, badge_rect),
        &badge,
        p.text_muted,
        paper_clip,
    );
}
