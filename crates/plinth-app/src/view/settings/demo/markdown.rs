//! 「Markdown」设置页中的两个脚本化交互演示微组件：YAML 属性头视图与代码块折行/行号预览。

use plinth_config::{FrontMatterView, MathAlign};
use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect, Stroke};

use super::super::*;
use super::cycle_opacity;
use crate::layout::{DEMO_CYCLE_MS, Setting};

/// YAML 属性头演示的纯采样状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FrontMatterDemoState {
    pub view: FrontMatterView,
    pub hide_empty: bool,
    pub pulse: f32,
    pub opacity: f32,
}

/// 代码块预览演示的纯采样状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CodeBlockDemoState {
    pub line_numbers: bool,
    pub word_wrap: bool,
    /// 横向滚动进度（`0.0..=1.0`，仅 `word_wrap == false` 时平滑往返滑动）。
    pub scroll_x: f32,
    /// 底部微缩滚动条滑块占轨道宽度比例（`0.0..=1.0`，折行开启时为 `0.0`）。
    pub thumb_frac: f32,
    pub opacity: f32,
}

fn ease_in_out_cubic(u: f32) -> f32 {
    let t = u.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// 按时间 `t_ms` 与属性头设置采样一帧「YAML 属性头展示」演示状态。
pub(crate) fn sample_front_matter_demo(
    t_ms: u64,
    view: FrontMatterView,
    hide_empty: bool,
) -> FrontMatterDemoState {
    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);
    let pulse = if (650..=1800).contains(&t) {
        let u = (t - 650) as f32 / (1800 - 650) as f32;
        (u * std::f32::consts::PI).sin().max(0.0)
    } else {
        0.0
    };
    FrontMatterDemoState {
        view,
        hide_empty,
        pulse,
        opacity,
    }
}

/// 按时间 `t_ms` 与代码块设置采样一帧「代码块行号与折行」演示状态。
pub(crate) fn sample_code_block_demo(
    t_ms: u64,
    line_numbers: bool,
    word_wrap: bool,
) -> CodeBlockDemoState {
    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);
    let scroll_x = if word_wrap {
        0.0
    } else if t < 650 {
        0.0
    } else if t < 1800 {
        ease_in_out_cubic((t - 650) as f32 / (1800 - 650) as f32)
    } else if t < 2050 {
        1.0
    } else if t < 2950 {
        1.0 - ease_in_out_cubic((t - 2050) as f32 / (2950 - 2050) as f32)
    } else {
        0.0
    };
    CodeBlockDemoState {
        line_numbers,
        word_wrap,
        scroll_x,
        thumb_frac: if word_wrap { 0.0 } else { 0.56 },
        opacity,
    }
}

/// 绘制「YAML 属性头展示方式」实时演示微组件。
pub(super) fn draw_front_matter(
    app: &App,
    frame: &mut Frame<'_>,
    t_ms: u64,
    rect: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let view = app.markdown_front_matter_view();
    let hide_empty = app.markdown_hide_empty_front_matter_on();
    let sample = sample_front_matter_demo(t_ms, view, hide_empty);

    let card_w = 304.0_f32.min((rect.w - 32.0).max(180.0));
    let card_h = 84.0;
    let card = Rect::new(
        (rect.x + (rect.w - card_w) / 2.0).round(),
        (rect.y + (rect.h - card_h) / 2.0).round(),
        card_w,
        card_h,
    );

    frame.rect_clipped(card, super::super::widgets::canvas_bg(p), 8.0, clip);
    let outline = icons::rounded_outline(card.x, card.y, card.w, card.h, 8.0);
    frame.stroke(&outline, 1.0, super::super::widgets::card_border(p), clip);

    let card_clip = card.inset(2.0, 2.0).intersect(clip);
    let small = app.fonts.ui_small;
    let inner_x = card.x + 14.0;

    frame.with_opacity(sample.opacity, |frame| match sample.view {
        FrontMatterView::Properties => {
            let panel = Rect::new(inner_x, card.y + 9.0, card.w - 28.0, 46.0);
            frame.rect_clipped(panel, p.editor_bg.alpha(0.75), 6.0, card_clip);
            let p_outline = icons::rounded_outline(panel.x, panel.y, panel.w, panel.h, 6.0);
            frame.stroke(&p_outline, 1.0, p.border, card_clip);

            let row1 = Rect::new(panel.x + 8.0, panel.y + 4.0, panel.w - 16.0, 18.0);
            let row2 = Rect::new(panel.x + 8.0, panel.y + 24.0, panel.w - 16.0, 18.0);
            ui_text_small(frame, app, row1.x, row1, "title", p.text_muted, card_clip);
            ui_text_small(
                frame,
                app,
                row1.x + 42.0,
                row1,
                "Pour-Over Notes",
                p.text,
                card_clip,
            );

            ui_text_small(frame, app, row2.x, row2, "tags", p.text_muted, card_clip);
            let mut tx = row2.x + 42.0;
            for (tag, pulsed) in [("coffee", true), ("recipe", false)] {
                let tw = frame.measure(FontKind::Ui, small, tag) + 12.0;
                let pill = Rect::new(tx, row2.y + 2.0, tw, 14.0);
                let fill_alpha = if pulsed {
                    0.14 + 0.14 * sample.pulse
                } else {
                    0.12
                };
                frame.rect_clipped(pill, p.accent.alpha(fill_alpha), 7.0, card_clip);
                ui_text_small(frame, app, pill.x + 6.0, pill, tag, p.accent, card_clip);
                tx += tw + 5.0;
            }

            let h1 = Rect::new(inner_x, card.bottom() - 18.0, 128.0, 7.0);
            frame.rect_clipped(h1, p.text.alpha(0.22), 3.5, card_clip);
        }
        FrontMatterView::Source => {
            let box_rect = Rect::new(inner_x, card.y + 8.0, card.w - 28.0, 48.0);
            frame.rect_clipped(box_rect, p.editor_bg.alpha(0.85), 6.0, card_clip);
            let b_outline =
                icons::rounded_outline(box_rect.x, box_rect.y, box_rect.w, box_rect.h, 6.0);
            frame.stroke(&b_outline, 1.0, p.border, card_clip);

            let line_size = (small - 0.5).max(9.5);
            let lx = box_rect.x + 8.0;
            let base0 = box_rect.y + 12.0;
            frame.text(
                FontKind::Mono,
                line_size,
                lx,
                base0,
                "---",
                p.text_muted,
                card_clip,
            );
            let key_end = frame.text(
                FontKind::Mono,
                line_size,
                lx,
                base0 + 13.0,
                "title:",
                p.accent,
                card_clip,
            );
            frame.text(
                FontKind::Mono,
                line_size,
                key_end + 4.0,
                base0 + 13.0,
                "Pour-Over Notes",
                p.text,
                card_clip,
            );
            let key2 = frame.text(
                FontKind::Mono,
                line_size,
                lx,
                base0 + 26.0,
                "tags:",
                p.accent,
                card_clip,
            );
            frame.text(
                FontKind::Mono,
                line_size,
                key2 + 4.0,
                base0 + 26.0,
                "[coffee, recipe]",
                p.text_muted,
                card_clip,
            );
            frame.text(
                FontKind::Mono,
                line_size,
                lx,
                base0 + 39.0,
                "---",
                p.text_muted,
                card_clip,
            );
            let h1 = Rect::new(inner_x, card.bottom() - 16.0, 128.0, 6.0);
            frame.rect_clipped(h1, p.text.alpha(0.22), 3.0, card_clip);
        }
        FrontMatterView::Hidden => {
            let title_row = Rect::new(inner_x, card.y + 14.0, card.w - 110.0, 18.0);
            ui_text_small(
                frame,
                app,
                title_row.x,
                title_row,
                "# Pour-Over Notes",
                p.text,
                card_clip,
            );
            frame.rect_clipped(
                Rect::new(inner_x, card.y + 40.0, card.w - 52.0, 7.0),
                p.text_muted.alpha(0.32),
                3.5,
                card_clip,
            );
            frame.rect_clipped(
                Rect::new(inner_x, card.y + 54.0, card.w - 92.0, 7.0),
                p.text_muted.alpha(0.22),
                3.5,
                card_clip,
            );
        }
    });

    let badge = match sample.view {
        FrontMatterView::Hidden => t!("settings-demo-fm-hidden").to_owned(),
        FrontMatterView::Properties if sample.hide_empty => format!(
            "{} · {}",
            t!("settings-demo-fm-properties"),
            t!("settings-demo-fm-hide-empty")
        ),
        FrontMatterView::Source if sample.hide_empty => format!(
            "{} · {}",
            t!("settings-demo-fm-source"),
            t!("settings-demo-fm-hide-empty")
        ),
        FrontMatterView::Properties => t!("settings-demo-fm-properties").to_owned(),
        FrontMatterView::Source => t!("settings-demo-fm-source").to_owned(),
    };
    let bw = frame.measure(FontKind::Ui, small, &badge) + 12.0;
    let badge_rect = Rect::new(card.right() - bw - 6.0, card.bottom() - 22.0, bw, 16.0);
    frame.rect_clipped(badge_rect, p.editor_bg.alpha(0.92), 4.0, card_clip);
    ui_text_small(
        frame,
        app,
        badge_rect.x + 6.0,
        badge_rect,
        &badge,
        p.text_muted,
        card_clip,
    );
}

/// 绘制「代码块行号与折行」实时演示微组件。
pub(super) fn draw_code_block(app: &App, frame: &mut Frame<'_>, t_ms: u64, rect: Rect, clip: Rect) {
    let p = &app.palette;
    let line_numbers = app.switch_on(Setting::MarkdownCodeLineNumbers);
    let word_wrap = app.switch_on(Setting::MarkdownCodeWordWrap);
    let sample = sample_code_block_demo(t_ms, line_numbers, word_wrap);

    let card_w = 304.0_f32.min((rect.w - 32.0).max(180.0));
    let card_h = 76.0;
    let card = Rect::new(
        (rect.x + (rect.w - card_w) / 2.0).round(),
        (rect.y + (rect.h - card_h) / 2.0).round(),
        card_w,
        card_h,
    );

    frame.rect_clipped(card, super::super::widgets::canvas_bg(p), 8.0, clip);
    let outline = icons::rounded_outline(card.x, card.y, card.w, card.h, 8.0);
    frame.stroke(&outline, 1.0, super::super::widgets::card_border(p), clip);

    let card_clip = card.inset(2.0, 2.0).intersect(clip);
    let mono = (app.fonts.ui_small - 0.5).max(9.5);
    let gutter_w = if sample.line_numbers { 24.0 } else { 0.0 };
    if sample.line_numbers {
        let div_x = card.x + 8.0 + gutter_w;
        frame.stroke(
            &[Stroke::Line(
                div_x,
                card.y + 8.0,
                div_x,
                card.bottom() - 10.0,
            )],
            1.0,
            p.border,
            card_clip,
        );
        let nums = if sample.word_wrap {
            [(1, 20.0), (2, 34.0), (3, 62.0)]
        } else {
            [(1, 20.0), (2, 35.0), (3, 50.0)]
        };
        let num_color = p.text_muted.alpha(p.text_muted.a * 0.7);
        for (n, dy) in nums {
            let label = n.to_string();
            frame.text(
                FontKind::Mono,
                mono,
                card.x + 12.0,
                card.y + dy,
                &label,
                num_color,
                card_clip,
            );
        }
    }

    let code_left = card.x + 12.0 + gutter_w + if sample.line_numbers { 6.0 } else { 0.0 };
    let code_room = (card.right() - 10.0 - code_left).max(60.0);
    let code_clip =
        Rect::new(code_left, card.y + 4.0, code_room, card.h - 8.0).intersect(card_clip);

    frame.with_opacity(sample.opacity, |frame| {
        let long_line = "let opts = ParseOptions { strict: false, callouts: true, comments: true, math: true };";
        let full_w = frame.measure(FontKind::Mono, mono, long_line);
        let overflow = (full_w - code_room).max(0.0);
        let dx = if sample.word_wrap {
            0.0
        } else {
            sample.scroll_x * overflow
        };

        let row1_end = frame.text(
            FontKind::Mono,
            mono,
            code_left,
            card.y + 20.0,
            "fn ",
            p.accent,
            code_clip,
        );
        frame.text(
            FontKind::Mono,
            mono,
            row1_end,
            card.y + 20.0,
            "render_note() {",
            p.text,
            code_clip,
        );

        if sample.word_wrap {
            frame.text(
                FontKind::Mono,
                mono,
                code_left,
                card.y + 34.0,
                "  let opts = ParseOptions { strict: false,",
                p.text,
                code_clip,
            );
            frame.text(
                FontKind::Mono,
                mono,
                code_left,
                card.y + 47.0,
                "    callouts: true, math: true };",
                p.text_muted,
                code_clip,
            );
            frame.text(
                FontKind::Mono,
                mono,
                code_left,
                card.y + 62.0,
                "}",
                p.text,
                code_clip,
            );
        } else {
            frame.text(
                FontKind::Mono,
                mono,
                code_left - dx,
                card.y + 35.0,
                long_line,
                p.text,
                code_clip,
            );
            frame.text(
                FontKind::Mono,
                mono,
                code_left,
                card.y + 50.0,
                "}",
                p.text,
                code_clip,
            );

            let track = Rect::new(code_left, card.bottom() - 9.0, code_room, 3.0);
            frame.rect_clipped(track, p.border.alpha(0.55), 1.5, code_clip);
            let thumb_w = (track.w * sample.thumb_frac).max(24.0).min(track.w);
            let thumb_x = track.x + (track.w - thumb_w) * sample.scroll_x;
            frame.rect_clipped(
                Rect::new(thumb_x, track.y, thumb_w, track.h),
                p.accent.alpha(0.75),
                1.5,
                code_clip,
            );
        }
    });

    let badge = if sample.word_wrap {
        t!("settings-demo-code-wrap")
    } else {
        t!("settings-demo-code-scroll")
    };
    let small = app.fonts.ui_small;
    let bw = frame.measure(FontKind::Ui, small, badge) + 12.0;
    let badge_rect = Rect::new(card.right() - bw - 6.0, card.y + 5.0, bw, 16.0);
    frame.rect_clipped(badge_rect, p.editor_bg.alpha(0.92), 4.0, card_clip);
    ui_text_small(
        frame,
        app,
        badge_rect.x + 6.0,
        badge_rect,
        badge,
        p.text_muted,
        card_clip,
    );
}

/// 数学公式与 Mermaid 图表预览的纯采样状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MathDiagramDemoState {
    pub math_enabled: bool,
    pub math_left: bool,
    pub mermaid_enabled: bool,
    pub collapse_tall: bool,
    /// 连线脉冲高光进度（`0.0..=1.0`）。
    pub flow_pulse: f32,
    pub opacity: f32,
}

/// 按时间 `t_ms` 与公式/图表设置采样一帧「数学公式与 Mermaid 图表」演示状态。
pub(crate) fn sample_math_diagram_demo(
    t_ms: u64,
    math_enabled: bool,
    math_left: bool,
    mermaid_enabled: bool,
    collapse_tall: bool,
) -> MathDiagramDemoState {
    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);
    let flow_pulse = if !mermaid_enabled {
        0.0
    } else if (500..=2400).contains(&t) {
        let u = (t - 500) as f32 / (2400 - 500) as f32;
        (u * std::f32::consts::PI).sin().max(0.0)
    } else {
        0.0
    };
    MathDiagramDemoState {
        math_enabled,
        math_left,
        mermaid_enabled,
        collapse_tall,
        flow_pulse,
        opacity,
    }
}

/// 绘制「数学公式与 Mermaid 图表」双半卡实时演示微组件。
pub(super) fn draw_math_diagram(
    app: &App,
    frame: &mut Frame<'_>,
    t_ms: u64,
    rect: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let math_enabled = app.switch_on(Setting::MarkdownMathEnabled);
    let math_left = app.markdown_math_align() == MathAlign::Left;
    let mermaid_enabled = app.switch_on(Setting::MarkdownMermaidEnabled);
    let collapse_tall = app.switch_on(Setting::MarkdownDiagramCollapseTall);
    let sample = sample_math_diagram_demo(
        t_ms,
        math_enabled,
        math_left,
        mermaid_enabled,
        collapse_tall,
    );

    let total_w = 324.0_f32.min((rect.w - 32.0).max(200.0));
    let gap = 10.0;
    let half_w = ((total_w - gap) / 2.0).floor();
    let card_h = 76.0;
    let start_x = (rect.x + (rect.w - (half_w * 2.0 + gap)) / 2.0).round();
    let top_y = (rect.y + (rect.h - card_h) / 2.0).round();
    let left_card = Rect::new(start_x, top_y, half_w, card_h);
    let right_card = Rect::new(start_x + half_w + gap, top_y, half_w, card_h);

    for card in [left_card, right_card] {
        frame.rect_clipped(card, super::super::widgets::canvas_bg(p), 8.0, clip);
        let outline = icons::rounded_outline(card.x, card.y, card.w, card.h, 8.0);
        frame.stroke(&outline, 1.0, super::super::widgets::card_border(p), clip);
    }

    let small = app.fonts.ui_small;
    let mono = (small - 0.5).max(9.5);
    let left_clip = left_card.inset(2.0, 2.0).intersect(clip);
    let right_clip = right_card.inset(2.0, 2.0).intersect(clip);

    frame.with_opacity(sample.opacity, |frame| {
        if sample.math_enabled {
            let eq = "E = mc²";
            let eq_w = frame.measure(FontKind::Body, small + 1.0, eq);
            let ex = if sample.math_left {
                left_card.x + 12.0
            } else {
                left_card.x + ((left_card.w - eq_w) / 2.0).max(8.0)
            };
            let eq_box = Rect::new(
                left_card.x + 8.0,
                left_card.y + 18.0,
                left_card.w - 16.0,
                24.0,
            );
            frame.rect_clipped(eq_box, p.editor_bg.alpha(0.7), 5.0, left_clip);
            frame.text(
                FontKind::Body,
                small + 1.0,
                ex,
                left_card.y + 34.0,
                eq,
                p.text,
                left_clip,
            );
            let align_badge = if sample.math_left {
                t!("settings-markdown-math-align-left")
            } else {
                t!("settings-markdown-math-align-center")
            };
            let bw = frame.measure(FontKind::Ui, small, align_badge) + 10.0;
            let br = Rect::new(
                left_card.right() - bw - 6.0,
                left_card.bottom() - 20.0,
                bw,
                15.0,
            );
            frame.rect_clipped(br, p.editor_bg.alpha(0.9), 4.0, left_clip);
            ui_text_small(
                frame,
                app,
                br.x + 5.0,
                br,
                align_badge,
                p.text_muted,
                left_clip,
            );
        } else {
            frame.text(
                FontKind::Mono,
                mono,
                left_card.x + 10.0,
                left_card.y + 28.0,
                "$$E = mc^2$$",
                p.text_muted,
                left_clip,
            );
            let badge = t!("settings-demo-math-off");
            let bw = frame.measure(FontKind::Ui, small, badge) + 10.0;
            let br = Rect::new(
                left_card.right() - bw - 6.0,
                left_card.bottom() - 20.0,
                bw,
                15.0,
            );
            frame.rect_clipped(br, p.editor_bg.alpha(0.9), 4.0, left_clip);
            ui_text_small(frame, app, br.x + 5.0, br, badge, p.text_muted, left_clip);
        }

        if sample.mermaid_enabled {
            let n1 = Rect::new(right_card.x + 12.0, right_card.y + 22.0, 34.0, 20.0);
            let n2 = Rect::new(n1.right() + 20.0, right_card.y + 22.0, 34.0, 20.0);
            for (node, label) in [(n1, "MD"), (n2, "SVG")] {
                frame.rect_clipped(node, p.accent.alpha(0.14), 5.0, right_clip);
                let out = icons::rounded_outline(node.x, node.y, node.w, node.h, 5.0);
                frame.stroke(&out, 1.0, p.accent.alpha(0.6), right_clip);
                let lw = frame.measure(FontKind::Ui, small, label);
                ui_text_small(
                    frame,
                    app,
                    node.x + (node.w - lw) / 2.0,
                    node,
                    label,
                    p.text,
                    right_clip,
                );
            }
            let ay = n1.y + n1.h / 2.0;
            let arrow_color = p.accent.alpha(0.45 + 0.45 * sample.flow_pulse);
            frame.stroke(
                &[
                    Stroke::Line(n1.right() + 2.0, ay, n2.x - 2.0, ay),
                    Stroke::Line(n2.x - 6.0, ay - 3.0, n2.x - 2.0, ay),
                    Stroke::Line(n2.x - 6.0, ay + 3.0, n2.x - 2.0, ay),
                ],
                1.2,
                arrow_color,
                right_clip,
            );
            if sample.collapse_tall {
                let fold = Rect::new(
                    right_card.x + 8.0,
                    right_card.bottom() - 21.0,
                    right_card.w - 16.0,
                    4.0,
                );
                frame.rect_clipped(fold, p.text_muted.alpha(0.18), 2.0, right_clip);
            }
            let badge = if sample.collapse_tall {
                t!("settings-demo-diagram-collapse")
            } else {
                t!("settings-demo-diagram-full")
            };
            let bw = frame.measure(FontKind::Ui, small, badge) + 10.0;
            let br = Rect::new(
                right_card.right() - bw - 6.0,
                right_card.bottom() - 20.0,
                bw,
                15.0,
            );
            frame.rect_clipped(br, p.editor_bg.alpha(0.9), 4.0, right_clip);
            ui_text_small(frame, app, br.x + 5.0, br, badge, p.text_muted, right_clip);
        } else {
            frame.text(
                FontKind::Mono,
                mono,
                right_card.x + 10.0,
                right_card.y + 24.0,
                "```mermaid",
                p.text_muted,
                right_clip,
            );
            frame.text(
                FontKind::Mono,
                mono,
                right_card.x + 10.0,
                right_card.y + 38.0,
                "A --> B",
                p.text,
                right_clip,
            );
            let badge = t!("settings-demo-diagram-off");
            let bw = frame.measure(FontKind::Ui, small, badge) + 10.0;
            let br = Rect::new(
                right_card.right() - bw - 6.0,
                right_card.bottom() - 20.0,
                bw,
                15.0,
            );
            frame.rect_clipped(br, p.editor_bg.alpha(0.9), 4.0, right_clip);
            ui_text_small(frame, app, br.x + 5.0, br, badge, p.text_muted, right_clip);
        }
    });
}
