//! 设置中的「连接 Agent」页：参考 Quiet.md 的卡片式排版，按卡片展示 Skill 安装、
//! Agent 自助配置提示词、`plinth-cli` 示例命令以及 AI 内容归属开关与 Hook 命令。

use web_time::Instant;

use plinth_render::{Faux, FontKind, Frame, Rect};

use super::widgets::{self, BadgeTone};
use super::*;
use crate::layout::settings::agent::{
    AttributionPreviewGeom, BetaBanner, CARD_PAD_X, CARD_PAD_Y, CardGeom, EnvCardGeom,
    HeaderAction, ProbeBadgeTone, SNIPPET_LINE_H, SNIPPET_PAD_X, SNIPPET_PAD_Y, SNIPPET_RADIUS,
    SnippetBox, TOGGLE_ROW_H, compute,
};
use crate::layout::{Setting, SettingsPage, settings_thumb};

const BOLD: Faux = Faux {
    bold: true,
    italic: false,
    weight: None,
};

/// 绘制「连接 Agent」卡片页，并记录当前帧全部可点击区域。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, body: Rect) -> Option<Rect> {
    let layout = compute(app, body, &mut |font, size, text| {
        frame.measure(font, size, text)
    });
    let max_scroll = layout.max_scroll();

    let now = Instant::now();
    let copied_setting = app
        .settings
        .copied
        .and_then(|(s, until)| (now < until).then_some(s));

    draw_beta_banner(app, frame, &layout.banner, body);
    draw_env_card(app, frame, &layout.env_card, body);
    for card in &layout.cards {
        draw_card(app, frame, card, body, copied_setting);
    }

    let page = SettingsPage::Agent as u64;
    let thumb = settings_thumb(body, app.settings.scroll, max_scroll);
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        page,
        app.settings.scroll,
        thumb.map(|_| body),
    );
    if let Some(thumb) = thumb {
        let color = look.color(app.palette.scrollbar, app.palette.scrollbar_active);
        frame.rounded(thumb, color, 2.0);
    }

    app.hits.agent_parts = layout.parts;
    None
}

fn draw_beta_banner(app: &App, frame: &mut Frame<'_>, banner: &BetaBanner, clip: Rect) {
    if banner.rect.bottom() < clip.y || banner.rect.y > clip.bottom() {
        return;
    }
    let p = &app.palette;
    widgets::card_surface(frame, p, banner.rect, clip);

    let title_row = Rect::new(
        banner.rect.x + CARD_PAD_X,
        banner.rect.y + CARD_PAD_Y,
        banner.rect.w,
        20.0,
    );
    let metrics = frame.metrics(FontKind::Ui, app.fonts.ui);
    let title_baseline = baseline_in(title_row, metrics.ascent, metrics.descent);
    frame.text_faux(
        FontKind::Ui,
        BOLD,
        app.fonts.ui,
        title_row.x,
        title_baseline,
        banner.title,
        widgets::title_color(p),
        clip,
    );

    let (badge, rect) = banner.badge;
    widgets::badge(app, frame, rect, badge, BadgeTone::Neutral, clip);

    for (i, line) in banner.desc_lines.iter().enumerate() {
        let row = Rect::new(
            banner.rect.x + CARD_PAD_X,
            banner.desc_top + i as f32 * SETTINGS_DESC_LINE,
            banner.rect.w - CARD_PAD_X * 2.0,
            SETTINGS_DESC_LINE,
        );
        ui_text_small(frame, app, row.x, row, line, widgets::desc_color(p), clip);
    }
}

fn draw_env_card(app: &App, frame: &mut Frame<'_>, card: &EnvCardGeom, clip: Rect) {
    if card.rect.bottom() < clip.y || card.rect.y > clip.bottom() {
        return;
    }
    let p = &app.palette;
    widgets::card_surface(frame, p, card.rect, clip);

    let title_y = card.rect.y + CARD_PAD_Y;
    let title_row = Rect::new(card.rect.x + CARD_PAD_X, title_y, card.rect.w, 22.0);
    let metrics = frame.metrics(FontKind::Ui, app.fonts.ui);
    let title_baseline = baseline_in(title_row, metrics.ascent, metrics.descent);
    frame.text_faux(
        FontKind::Ui,
        BOLD,
        app.fonts.ui,
        title_row.x,
        title_baseline,
        card.title,
        widgets::title_color(p),
        clip,
    );
    draw_header_action(app, frame, &card.action, clip);

    for (i, line) in card.desc_lines.iter().enumerate() {
        let row = Rect::new(
            card.rect.x + CARD_PAD_X,
            card.desc_top + i as f32 * SETTINGS_DESC_LINE,
            card.rect.w - CARD_PAD_X * 2.0,
            SETTINGS_DESC_LINE,
        );
        ui_text_small(frame, app, row.x, row, line, widgets::desc_color(p), clip);
    }

    widgets::inset_surface(frame, p, card.list_rect, SNIPPET_RADIUS, clip);
    for (idx, item) in card.rows.iter().enumerate() {
        if idx > 0 {
            frame.rect_clipped(
                Rect::new(
                    card.list_rect.x + SETTINGS_INSET,
                    item.row.y,
                    (card.list_rect.w - SETTINGS_INSET * 2.0).max(0.0),
                    1.0,
                ),
                widgets::row_divider(p),
                0.0,
                clip,
            );
        }
        widgets::ui_text_medium(
            frame,
            app,
            item.row.x + SETTINGS_INSET,
            item.row,
            item.name,
            widgets::title_color(p),
            clip,
        );
        let tone = match item.tone {
            ProbeBadgeTone::Ready => BadgeTone::Success,
            ProbeBadgeTone::Detected => BadgeTone::Accent,
            ProbeBadgeTone::NotFound => BadgeTone::Neutral,
        };
        widgets::badge(app, frame, item.badge_rect, item.badge_label, tone, clip);
    }
}

fn draw_card(
    app: &App,
    frame: &mut Frame<'_>,
    card: &CardGeom,
    clip: Rect,
    copied_setting: Option<Setting>,
) {
    if card.rect.bottom() < clip.y || card.rect.y > clip.bottom() {
        return;
    }
    let p = &app.palette;
    widgets::card_surface(frame, p, card.rect, clip);

    let title_y = card.rect.y + CARD_PAD_Y;
    let title_row = Rect::new(card.rect.x + CARD_PAD_X, title_y, card.rect.w, 22.0);
    let metrics = frame.metrics(FontKind::Ui, app.fonts.ui);
    let title_baseline = baseline_in(title_row, metrics.ascent, metrics.descent);
    frame.text_faux(
        FontKind::Ui,
        BOLD,
        app.fonts.ui,
        title_row.x,
        title_baseline,
        card.title,
        widgets::title_color(p),
        clip,
    );

    if let Some((badge, rect)) = card.badge {
        widgets::badge(app, frame, rect, badge, BadgeTone::Neutral, clip);
    }

    if let Some(action) = &card.action {
        draw_header_action(app, frame, action, clip);
    }

    for (i, line) in card.desc_lines.iter().enumerate() {
        let row = Rect::new(
            card.rect.x + CARD_PAD_X,
            card.desc_top + i as f32 * SETTINGS_DESC_LINE,
            card.rect.w - CARD_PAD_X * 2.0,
            SETTINGS_DESC_LINE,
        );
        ui_text_small(frame, app, row.x, row, line, widgets::desc_color(p), clip);
    }

    if let Some(preview) = &card.preview {
        draw_attribution_preview(app, frame, preview, clip);
    }

    if let Some(group) = card.toggle_group {
        widgets::inset_surface(frame, p, group, SNIPPET_RADIUS, clip);
        let sep_y = group.y + TOGGLE_ROW_H;
        frame.rect_clipped(
            Rect::new(
                group.x + SETTINGS_INSET,
                sep_y,
                (group.w - SETTINGS_INSET * 2.0).max(0.0),
                1.0,
            ),
            widgets::row_divider(p),
            0.0,
            clip,
        );
        for toggle in &card.toggles {
            widgets::ui_text_medium(
                frame,
                app,
                toggle.row.x + SETTINGS_INSET,
                toggle.row,
                toggle.label,
                widgets::title_color(p),
                clip,
            );
            widgets::switch(
                app,
                frame,
                toggle.track,
                Some(toggle.setting),
                app.switch_on(toggle.setting),
                true,
                clip,
            );
        }
    }

    draw_snippet(
        app,
        frame,
        &card.snippet,
        clip,
        copied_setting == Some(card.snippet.setting),
    );
}

fn draw_attribution_preview(
    app: &App,
    frame: &mut Frame<'_>,
    preview: &AttributionPreviewGeom,
    clip: Rect,
) {
    let p = &app.palette;
    widgets::inset_surface(frame, p, preview.rect, SNIPPET_RADIUS, clip);

    let size = app.fonts.ui_small;
    let mono_metrics = frame.metrics(FontKind::Mono, size);
    frame.text(
        FontKind::Mono,
        size,
        preview.file_rect.x,
        baseline_in(preview.file_rect, mono_metrics.ascent, mono_metrics.descent),
        preview.file_name,
        widgets::desc_color(p),
        clip,
    );

    let tone = match preview.status_tone {
        ProbeBadgeTone::Ready => BadgeTone::Success,
        ProbeBadgeTone::Detected => BadgeTone::Accent,
        ProbeBadgeTone::NotFound => BadgeTone::Neutral,
    };
    widgets::badge(
        app,
        frame,
        preview.status_rect,
        preview.status_label,
        tone,
        clip,
    );

    let div_x = preview.rect.x + SNIPPET_PAD_X;
    let div_w = (preview.rect.w - SNIPPET_PAD_X * 2.0).max(0.0);
    frame.rect_clipped(
        Rect::new(div_x, preview.header_sep_y, div_w, 1.0),
        widgets::row_divider(p),
        0.0,
        clip,
    );

    let ui_metrics = frame.metrics(FontKind::Ui, size);
    draw_preview_sample_lines(
        frame,
        (div_x, preview.human_top, div_w),
        size,
        (ui_metrics.ascent, ui_metrics.descent),
        &preview.human_lines,
        p.text,
        clip,
    );
    widgets::badge(
        app,
        frame,
        preview.human_badge.1,
        preview.human_badge.0,
        BadgeTone::Neutral,
        clip,
    );

    let ai_color = if preview.dim_ai {
        p.text.alpha(p.text.a * 0.42)
    } else {
        p.text
    };
    draw_preview_sample_lines(
        frame,
        (div_x, preview.ai_top, div_w),
        size,
        (ui_metrics.ascent, ui_metrics.descent),
        &preview.ai_lines,
        ai_color,
        clip,
    );
    widgets::badge(
        app,
        frame,
        preview.ai_badge.1,
        preview.ai_badge.0,
        BadgeTone::Accent,
        clip,
    );

    frame.rect_clipped(
        Rect::new(div_x, preview.foot_sep_y, div_w, 1.0),
        widgets::row_divider(p),
        0.0,
        clip,
    );
    for (i, line) in preview.foot_lines.iter().enumerate() {
        let row = Rect::new(
            div_x,
            preview.foot_top + i as f32 * SETTINGS_DESC_LINE,
            div_w,
            SETTINGS_DESC_LINE,
        );
        ui_text_small(frame, app, row.x, row, line, widgets::desc_color(p), clip);
    }
}

fn draw_preview_sample_lines(
    frame: &mut Frame<'_>,
    (x, top, w): (f32, f32, f32),
    size: f32,
    (ascent, descent): (f32, f32),
    lines: &[String],
    color: plinth_render::Color,
    clip: Rect,
) {
    for (i, line) in lines.iter().enumerate() {
        let row = Rect::new(x, top + i as f32 * SNIPPET_LINE_H, w, SNIPPET_LINE_H);
        frame.text(
            FontKind::Ui,
            size,
            row.x,
            baseline_in(row, ascent, descent),
            line,
            color,
            clip,
        );
    }
}

fn draw_header_action(app: &App, frame: &mut Frame<'_>, action: &HeaderAction, clip: Rect) {
    let p = &app.palette;
    let hovered = action.part.is_some() && widgets::hovered_rect(app, action.rect, clip, None);

    if action.is_link {
        if hovered {
            frame.rect_clipped(action.rect, p.hover_fill(), RADIUS_ROW, clip);
        }
        let icon_center = (
            action.rect.right() - 10.0,
            action.rect.y + action.rect.h / 2.0,
        );
        let color = if hovered { p.accent } else { p.text_muted };
        icons::external(frame, icon_center, color, clip);
        let text_w = frame.measure(FontKind::Ui, app.fonts.ui_small, action.label);
        ui_text_small(
            frame,
            app,
            icon_center.0 - 8.0 - text_w,
            action.rect,
            action.label,
            color,
            clip,
        );
        return;
    }

    if action.installed_badge {
        widgets::badge(
            app,
            frame,
            action.rect,
            action.label,
            BadgeTone::Success,
            clip,
        );
        return;
    }

    widgets::button_sized(
        app,
        frame,
        action.rect,
        action.label,
        app.fonts.ui_small,
        ButtonRole::Normal,
        true,
        clip,
    );
}

fn draw_snippet(app: &App, frame: &mut Frame<'_>, snippet: &SnippetBox, clip: Rect, copied: bool) {
    let p = &app.palette;
    let hovered = widgets::hovered_rect(app, snippet.rect, clip, None);
    widgets::inset_surface(frame, p, snippet.rect, SNIPPET_RADIUS, clip);
    if hovered {
        frame.rect_clipped(
            snippet.rect,
            p.hover_fill().alpha(p.hover_fill().a * 0.45),
            SNIPPET_RADIUS,
            clip,
        );
    }

    let size = app.fonts.ui_small;
    let metrics = frame.metrics(snippet.font, size);
    let text_x = snippet.rect.x + SNIPPET_PAD_X;
    for (i, line) in snippet.lines.iter().enumerate() {
        let row = Rect::new(
            text_x,
            snippet.rect.y + SNIPPET_PAD_Y + i as f32 * SNIPPET_LINE_H,
            (snippet.copy_btn.x - 8.0 - text_x).max(0.0),
            SNIPPET_LINE_H,
        );
        let baseline = baseline_in(row, metrics.ascent, metrics.descent);
        frame.text(snippet.font, size, text_x, baseline, line, p.text, clip);
    }

    if hovered {
        frame.rect_clipped(snippet.copy_btn, p.hover_fill(), RADIUS_ROW, clip);
    }
    let icon_center = center(snippet.copy_btn);
    if copied {
        icons::done(frame, icon_center, p.git_added, clip);
    } else {
        let color = if hovered { p.text } else { p.text_muted };
        icons::copy(frame, icon_center, color, clip);
    }
}
