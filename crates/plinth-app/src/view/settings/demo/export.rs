//! 「导入与导出」设置页的脚本化交互演示微组件：PDF 纸张/大纲/页脚与 PNG 长图倍率联动预览。

use plinth_config::{ExportAfterAction, ExportImageScale, PdfPageSize};
use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::super::*;
use super::cycle_opacity;
use crate::layout::DEMO_CYCLE_MS;

/// 「PDF 与长图排版」演示横幅的纯采样状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ExportDemoState {
    pub page_size: PdfPageSize,
    pub outline: bool,
    pub header_footer: bool,
    pub scale: ExportImageScale,
    pub progress: f32,
    pub opacity: f32,
}

/// 按时间 `t_ms` 与导出选项采样一帧演示状态。
pub(crate) fn sample_export_demo(
    t_ms: u64,
    page_size: PdfPageSize,
    outline: bool,
    header_footer: bool,
    scale: ExportImageScale,
) -> ExportDemoState {
    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);
    let progress = if t < 550 {
        0.0
    } else if t < 1750 {
        ((t - 550) as f32 / 1200.0).clamp(0.0, 1.0)
    } else {
        1.0
    };
    ExportDemoState {
        page_size,
        outline,
        header_footer,
        scale,
        progress,
        opacity,
    }
}

/// 绘制「PDF 与长图排版」双半卡实时演示微组件。
pub(super) fn draw_export_preview(
    app: &App,
    frame: &mut Frame<'_>,
    t_ms: u64,
    rect: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let page_size = app.config.export_pdf_page_size.unwrap_or_default();
    let outline = app.export_pdf_outline_on();
    let header_footer = app.export_pdf_header_footer_on();
    let scale = app.export_image_scale();
    let after = app.export_after_action();
    let state = sample_export_demo(t_ms, page_size, outline, header_footer, scale);

    let total_w = 324.0_f32.min((rect.w - 32.0).max(200.0));
    let gap = 10.0;
    let half_w = ((total_w - gap) / 2.0).floor();
    let card_h = 84.0;
    let start_x = (rect.x + (rect.w - (half_w * 2.0 + gap)) / 2.0).round();
    let top_y = (rect.y + (rect.h - card_h) / 2.0).round();
    let left_card = Rect::new(start_x, top_y, half_w, card_h);
    let right_card = Rect::new(start_x + half_w + gap, top_y, half_w, card_h);

    for card in [left_card, right_card] {
        frame.rect_clipped(card, super::super::widgets::canvas_bg(p), 8.0, clip);
        let card_outline = icons::rounded_outline(card.x, card.y, card.w, card.h, 8.0);
        frame.stroke(
            &card_outline,
            1.0,
            super::super::widgets::card_border(p),
            clip,
        );
    }

    let small = (app.fonts.ui_small - 0.5).max(9.5);
    let left_clip = left_card.inset(2.0, 2.0).intersect(clip);
    let right_clip = right_card.inset(2.0, 2.0).intersect(clip);

    frame.with_opacity(state.opacity, |frame| {
        // 左半卡：PDF 纸张比例 + 书签目录栏 + 页眉页脚
        let (sheet_w, sheet_h, size_label) = match state.page_size {
            PdfPageSize::A4 => (46.0, 64.0, "A4"),
            PdfPageSize::Letter => (50.0, 62.0, "Letter"),
            PdfPageSize::A5 => (38.0, 54.0, "A5"),
        };

        let mut content_x = left_card.x + 12.0;
        if state.outline {
            let tree = Rect::new(content_x, left_card.y + 12.0, 26.0, 60.0);
            frame.rect_clipped(tree, p.editor_bg, 4.0, left_clip);
            for (idx, w) in [18.0, 14.0, 16.0, 12.0].iter().enumerate() {
                let y = tree.y + 8.0 + idx as f32 * 11.0;
                let col = if idx == 0 {
                    p.accent.alpha(0.7)
                } else {
                    p.text_muted.alpha(0.45)
                };
                frame.rect_clipped(Rect::new(tree.x + 4.0, y, *w, 3.0), col, 1.5, left_clip);
            }
            content_x = tree.right() + 6.0;
        }

        let sheet = Rect::new(
            content_x,
            left_card.y + ((card_h - sheet_h) / 2.0).round(),
            sheet_w,
            sheet_h,
        );
        frame.rect_clipped(sheet, p.editor_bg, 4.0, left_clip);
        let sheet_outline = icons::rounded_outline(sheet.x, sheet.y, sheet.w, sheet.h, 4.0);
        frame.stroke(
            &sheet_outline,
            1.0,
            p.accent.alpha(0.28 + 0.14 * state.progress),
            left_clip,
        );

        let body_top = if state.header_footer {
            frame.rect_clipped(
                Rect::new(sheet.x + 5.0, sheet.y + 5.0, sheet.w - 10.0, 2.0),
                p.accent.alpha(0.55),
                1.0,
                left_clip,
            );
            sheet.y + 12.0
        } else {
            sheet.y + 8.0
        };
        for (idx, frac) in [0.76, 0.88, 0.64, 0.82].iter().enumerate() {
            let y = body_top + idx as f32 * 8.0;
            if y + 4.0 < sheet.bottom() - if state.header_footer { 11.0 } else { 5.0 } {
                frame.rect_clipped(
                    Rect::new(sheet.x + 5.0, y, (sheet.w - 10.0) * *frac, 3.0),
                    p.text_muted.alpha(0.38),
                    1.5,
                    left_clip,
                );
            }
        }
        if state.header_footer {
            frame.text(
                FontKind::Mono,
                (small - 1.0).max(8.5),
                sheet.x + sheet.w / 2.0 - 9.0,
                sheet.bottom() - 4.5,
                "1 / 3",
                p.accent,
                left_clip,
            );
        }

        let badge_w = (frame.measure(FontKind::Ui, small, size_label) + 12.0).clamp(30.0, 52.0);
        let badge = Rect::new(
            left_card.right() - badge_w - 10.0,
            left_card.y + 12.0,
            badge_w,
            19.0,
        );
        frame.rect_clipped(badge, p.accent.alpha(0.14), 4.5, left_clip);
        frame.text(
            FontKind::Ui,
            small,
            badge.x + 6.0,
            badge.y + 13.0,
            size_label,
            p.accent,
            left_clip,
        );

        // 右半卡：PNG 长图分辨率倍率 + 导出后置动作
        let scale_tag = match state.scale {
            ExportImageScale::OneX => "PNG 1x",
            ExportImageScale::TwoX => "PNG 2x",
            ExportImageScale::ThreeX => "PNG 3x",
        };
        let scale_w =
            (frame.measure(FontKind::Mono, small, scale_tag) + 14.0).min(right_card.w - 20.0);
        let scale_pill = Rect::new(right_card.x + 10.0, right_card.y + 12.0, scale_w, 20.0);
        frame.rect_clipped(
            scale_pill,
            p.accent.alpha(0.14 + 0.06 * state.progress),
            5.0,
            right_clip,
        );
        frame.text(
            FontKind::Mono,
            small,
            scale_pill.x + 7.0,
            scale_pill.y + 13.5,
            scale_tag,
            p.accent,
            right_clip,
        );

        let bar_count = match state.scale {
            ExportImageScale::OneX => 1,
            ExportImageScale::TwoX => 2,
            ExportImageScale::ThreeX => 3,
        };
        for i in 0..3 {
            let active = i < bar_count;
            let bar = Rect::new(
                right_card.x + 10.0 + i as f32 * 44.0,
                right_card.y + 39.0,
                38.0,
                6.0,
            );
            frame.rect_clipped(
                bar,
                if active {
                    p.accent.alpha(0.55)
                } else {
                    p.editor_bg
                },
                3.0,
                right_clip,
            );
        }

        let after_label = match after {
            ExportAfterAction::None => t!("settings-export-after-none"),
            ExportAfterAction::RevealInFolder => t!("settings-export-after-reveal"),
            ExportAfterAction::OpenFile => t!("settings-export-after-open"),
        };
        let after_box = Rect::new(
            right_card.x + 10.0,
            right_card.bottom() - 28.0,
            right_card.w - 20.0,
            19.0,
        );
        frame.rect_clipped(after_box, p.editor_bg, 4.5, right_clip);
        frame.text(
            FontKind::Ui,
            small,
            after_box.x + 7.0,
            after_box.y + 13.0,
            after_label,
            if after == ExportAfterAction::None {
                p.text_muted
            } else {
                p.accent
            },
            after_box.inset(2.0, 0.0).intersect(right_clip),
        );
    });
}
