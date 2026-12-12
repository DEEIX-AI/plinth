//! 文档右上角浮动操作胶囊（`ⓘ` · `⋮`）与浮动信息弹出卡绘制。

use std::borrow::Cow;

use plinth_i18n::t;
use plinth_render::{Faux, FontKind};

use super::*;
use crate::app::ScrollArea;
use crate::app::workspace::doc_chrome::{
    DocActionButton, DocPopoverTab, POPOVER_OUTLINE_PAD_BOTTOM, POPOVER_OUTLINE_PAD_TOP,
    POPOVER_OUTLINE_ROW, POPOVER_TOP_H,
};
use crate::app::workspace::outline::{OutlineEmpty, OutlineTarget};
use crate::layout::scrollbar_thumb;

fn weighted_faux(weight: u16) -> Faux {
    Faux {
        bold: weight >= 600,
        italic: false,
        weight: Some(weight),
    }
}

fn text_weighted(
    frame: &mut Frame<'_>,
    app: &App,
    (size, weight): (f32, u16),
    (x, row): (f32, Rect),
    text: &str,
    color: Color,
    clip: Rect,
) -> f32 {
    frame.text_faux(
        FontKind::Ui,
        weighted_faux(weight),
        size,
        x,
        ui_baseline(app, row, size),
        text,
        color,
        clip,
    )
}

fn ellipsize_weighted<'a>(
    frame: &mut Frame<'_>,
    text: &'a str,
    size: f32,
    weight: u16,
    max_w: f32,
) -> Cow<'a, str> {
    let faux = weighted_faux(weight);
    crate::layout::fit_text(text, max_w, false, |s| {
        frame.measure_faux(FontKind::Ui, faux, size, s)
    })
}

fn wrap_text<'a>(frame: &mut Frame<'_>, text: &'a str, size: f32, max_w: f32) -> Vec<&'a str> {
    let limit = max_w.max(24.0);
    let mut lines = Vec::new();
    let (mut start, mut width, mut last_space) = (0, 0.0, None);
    let mut i = 0;
    while i < text.len() {
        let ch = text[i..].chars().next().unwrap_or(' ');
        let next = i + ch.len_utf8();
        let w = frame.measure(FontKind::Ui, size, &text[i..next]);
        if ch.is_ascii_whitespace() {
            last_space = Some((i, next));
        }
        if width + w > limit && i > start {
            if let Some((sp_start, sp_end)) = last_space.filter(|&(s, _)| s > start) {
                lines.push(&text[start..sp_start]);
                start = sp_end;
                i = sp_end;
                width = 0.0;
                last_space = None;
                continue;
            }
            lines.push(&text[start..i]);
            start = i;
            width = 0.0;
            last_space = None;
        }
        width += w;
        i = next;
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    if lines.is_empty() {
        lines.push("");
    }
    lines
}

fn format_number(n: usize) -> String {
    let digits = n.to_string();
    let bytes = digits.as_bytes();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, &b) in bytes.iter().enumerate() {
        if idx > 0 && (bytes.len() - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

/// 绘制右上角平坦式文档操作按钮（`ⓘ` · `⋮`）。
pub(in crate::view) fn draw_doc_actions(app: &App, frame: &mut Frame<'_>) {
    draw_doc_actions_for_pane(app, frame, true);
}

fn draw_doc_actions_for_pane(app: &App, frame: &mut Frame<'_>, front: bool) {
    let capsule = app.layout.doc_actions;
    if capsule.w <= 0.0 || capsule.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let rects = app.doc_action_rects();
    let any_hovered = rects
        .iter()
        .any(|&(_, button)| app.pointer.hover == Hover::DocAction(button));
    let base_dim = if app.focus_chrome_dimmed() { 0.18 } else { 1.0 };
    let pane_dim = if front || any_hovered { 1.0 } else { 0.72 };
    let clip = capsule.intersect(app.layout.window);

    frame.with_opacity(base_dim * pane_dim, |frame| {
        for (rect, button) in rects {
            let hovered = app.pointer.hover == Hover::DocAction(button);
            let active = front
                && match button {
                    DocActionButton::Info => app.panels.doc_chrome.info_open,
                    DocActionButton::More => app.overlays.menu_button == Some(MenuButton::DocMore),
                };
            draw_button(frame, p, rect, clip, hovered, active);
            let color = if active || hovered {
                p.text
            } else {
                p.chrome_icon()
            };
            let icon = match button {
                DocActionButton::Info => icons::LucideIcon::Info,
                DocActionButton::More => icons::LucideIcon::Ellipsis,
            };
            icons::lucide(frame, icon, center(rect), 14.5, color, clip);
        }
    });
}

/// 绘制右上角「ⓘ」点击后展开的编辑排版风浮动信息卡（统计 / 大纲 / 反向链接）。
pub(in crate::view) fn draw_doc_popover(app: &mut App, frame: &mut Frame<'_>) {
    if !app.panels.doc_chrome.info_open {
        return;
    }
    let card = app.doc_popover_rect();
    if card.w <= 0.0 || card.h <= 0.0 {
        return;
    }
    let p = &{ app.palette };
    draw_card(frame, p, card, 16.0, p.popup_bg);

    // 顶部极简下划线标签栏（统计 · 大纲 · 反向链接）。
    frame.rect_clipped(
        Rect::new(
            card.x + 1.0,
            card.y + POPOVER_TOP_H - 1.0,
            (card.w - 2.0).max(0.0),
            1.0,
        ),
        p.chrome_border(),
        0.0,
        card,
    );

    let strip = Rect::new(
        card.x + 12.0,
        card.y + 4.0,
        (card.w - 24.0).max(40.0),
        POPOVER_TOP_H - 5.0,
    );
    let slot_w = strip.w / DocPopoverTab::ALL.len() as f32;
    for (idx, &tab) in DocPopoverTab::ALL.iter().enumerate() {
        let slot = Rect::new(strip.x + idx as f32 * slot_w, strip.y, slot_w, strip.h);
        let active = app.panels.doc_chrome.info_tab == tab;
        let hovered = app.pointer.hover == Hover::DocPopoverTab(tab);
        if !active && hovered {
            frame.rect_clipped(slot.inset(4.0, 4.0), p.hover, 6.0, card);
        }
        let color = if active || hovered {
            p.text
        } else {
            p.text_muted
        };
        let weight = if active { 600 } else { 400 };
        let title = ellipsize_weighted(
            frame,
            tab.title(),
            app.fonts.ui,
            weight,
            (slot.w - 12.0).max(16.0),
        );
        let tw = if active {
            frame.measure_faux(FontKind::Ui, weighted_faux(weight), app.fonts.ui, &title)
        } else {
            frame.measure(FontKind::Ui, app.fonts.ui, &title)
        };
        let tx = slot.x + ((slot.w - tw) * 0.5).max(0.0);
        if active {
            text_weighted(
                frame,
                app,
                (app.fonts.ui, weight),
                (tx, slot),
                &title,
                color,
                slot,
            );
            let bar_w = (tw + 12.0).min((slot.w - 12.0).max(12.0));
            let bar_x = slot.x + ((slot.w - bar_w) * 0.5).max(0.0);
            frame.rect_clipped(
                Rect::new(bar_x, card.y + POPOVER_TOP_H - 2.0, bar_w, 2.0),
                p.text,
                1.0,
                card,
            );
        } else {
            ui_text(frame, app, tx, slot, &title, color, slot);
        }
        app.hits.doc_popover_tabs.push((slot, tab));
    }

    let body = app.doc_popover_body_rect();
    if body.w <= 0.0 || body.h <= 0.0 {
        return;
    }
    match app.panels.doc_chrome.info_tab {
        DocPopoverTab::Stats => draw_stats_body(app, frame, body),
        DocPopoverTab::Outline => draw_outline_body(app, frame, body),
        DocPopoverTab::Backlinks => draw_backlinks_body(app, frame, body),
    }
}

fn draw_stats_body(app: &App, frame: &mut Frame<'_>, body: Rect) {
    let Some(stats) = app.document_stats() else {
        draw_empty_state(app, frame, (body, body), t!("doc-stats-empty"), None);
        return;
    };
    let p = &app.palette;
    let ink = if p.dark {
        Color::hex(0xFFFFFF)
    } else {
        Color::hex(0x000000)
    };
    let surface = ink.alpha(if p.dark { 0.055 } else { 0.036 });
    let pad = 16.0;
    let inner_w = (body.w - pad * 2.0).max(80.0);

    // 1. Hero 字数主视觉卡 + 状态胶囊。
    let hero = Rect::new(body.x + pad, body.y + 14.0, inner_w, 78.0);
    frame.rect_clipped(hero, surface, 12.0, body);

    let pill_font = 11.0_f32;
    let pill_tw = frame.measure(FontKind::Ui, pill_font, stats.status);
    let pill_w = (pill_tw + 24.0).min(hero.w * 0.48);
    let pill_rect = Rect::new(hero.right() - 12.0 - pill_w, hero.y + 12.0, pill_w, 22.0);
    let pill_fill = ink.alpha(if p.dark { 0.075 } else { 0.05 });
    frame.rect_clipped(pill_rect, pill_fill, 11.0, body);

    let dot_color = if stats.readonly {
        p.text_dim
    } else if stats.dirty {
        p.warning
    } else {
        Color::hex(0x34C759)
    };
    frame.rect_clipped(
        Rect::new(pill_rect.x + 8.0, pill_rect.y + 8.5, 5.0, 5.0),
        dot_color,
        2.5,
        body,
    );
    let status_x = pill_rect.x + 17.0;
    let status_room = (pill_rect.right() - 7.0 - status_x).max(8.0);
    let status_text = ellipsize(frame, stats.status, pill_font, status_room);
    label(
        frame,
        app,
        pill_font,
        (status_x, pill_rect),
        &status_text,
        p.text_muted,
        pill_rect,
    );

    let hero_num_x = hero.x + 14.0;
    let hero_num_room = (pill_rect.x - 10.0 - hero_num_x).max(24.0);
    let words_raw = format_number(stats.words);
    let words_shown = ellipsize_weighted(frame, &words_raw, 28.0, 700, hero_num_room);
    let hero_num_row = Rect::new(hero_num_x, hero.y + 8.0, hero_num_room, 38.0);
    text_weighted(
        frame,
        app,
        (28.0, 700),
        (hero_num_row.x, hero_num_row),
        &words_shown,
        p.text,
        body,
    );

    let hero_sub_row = Rect::new(hero_num_x, hero.y + 49.0, (hero.w - 28.0).max(20.0), 18.0);
    ui_text_small(
        frame,
        app,
        hero_sub_row.x,
        hero_sub_row,
        t!("doc-stats-words"),
        p.text_muted,
        body,
    );

    // 2. 三列次级指标 Bento 行（字符 · 段落 · 阅读时间）。
    let trio_top = hero.bottom() + 8.0;
    let gap = 8.0;
    let col_w = ((inner_w - gap * 2.0) / 3.0).max(40.0);
    let trio_h = 62.0;

    let chars_val = format_number(stats.chars);
    let para_val = format_number(stats.paragraphs);
    let read_val = t!("doc-stats-read-minutes", minutes = stats.read_minutes);

    let trio = [
        (0, chars_val.as_str(), t!("doc-stats-chars")),
        (1, para_val.as_str(), t!("doc-stats-paragraphs")),
        (2, read_val.as_str(), t!("doc-stats-read-time")),
    ];
    for (idx, val, cap) in trio {
        let tile = Rect::new(
            body.x + pad + idx as f32 * (col_w + gap),
            trio_top,
            col_w,
            trio_h,
        );
        frame.rect_clipped(tile, surface, 10.0, body);
        let tx = tile.x + 10.0;
        let tw = (tile.w - 20.0).max(12.0);
        let val_row = Rect::new(tx, tile.y + 10.0, tw, 22.0);
        let cap_row = Rect::new(tx, tile.y + 35.0, tw, 16.0);
        let val_shown = ellipsize_weighted(frame, val, 15.5, 600, tw);
        text_weighted(
            frame,
            app,
            (15.5, 600),
            (val_row.x, val_row),
            &val_shown,
            p.text,
            body,
        );
        let cap_shown = ellipsize(frame, cap, 11.0, tw);
        label(
            frame,
            app,
            11.0,
            (cap_row.x, cap_row),
            &cap_shown,
            p.text_dim,
            body,
        );
    }

    // 3. 底部文件时间元信息（轻量日历图标 + 右对齐粗体时间）。
    let meta_div_y = trio_top + trio_h + 14.0;
    frame.rect_clipped(
        Rect::new(body.x + pad, meta_div_y, inner_w, 1.0),
        p.chrome_border(),
        0.0,
        body,
    );

    let modified_value = stats.modified.as_deref().unwrap_or(stats.status);
    let created_value = stats.created.as_deref().unwrap_or("—");
    let rows = [
        (t!("doc-stats-modified"), modified_value),
        (t!("doc-stats-created"), created_value),
    ];
    for (idx, (key, val)) in rows.into_iter().enumerate() {
        let row_rect = Rect::new(
            body.x + pad,
            meta_div_y + 8.0 + idx as f32 * 28.0,
            inner_w,
            26.0,
        );
        if row_rect.bottom() > body.bottom() - 4.0 {
            break;
        }
        let cy = row_rect.y + row_rect.h * 0.5;
        icons::lucide(
            frame,
            icons::LucideIcon::Calendar,
            (row_rect.x + 6.5, cy),
            12.5,
            p.chrome_icon(),
            body,
        );
        let key_x = row_rect.x + 20.0;
        let key_w = frame.measure(FontKind::Ui, app.fonts.ui_small, key);
        ui_text_small(frame, app, key_x, row_rect, key, p.text_muted, body);

        let val_room = (row_rect.right() - key_x - key_w - 10.0).max(24.0);
        let val_shown = ellipsize_weighted(frame, val, app.fonts.ui_small, 500, val_room);
        let val_w = frame.measure_faux(
            FontKind::Ui,
            weighted_faux(500),
            app.fonts.ui_small,
            &val_shown,
        );
        let val_x = (row_rect.right() - val_w).max(key_x + key_w + 10.0);
        text_weighted(
            frame,
            app,
            (app.fonts.ui_small, 500),
            (val_x, row_rect),
            &val_shown,
            p.text,
            body,
        );
    }
}

fn draw_outline_body(app: &mut App, frame: &mut Frame<'_>, body: Rect) {
    app.sync_outline(web_time::Instant::now());

    if app.panels.outline.items.is_empty() {
        app.panels.doc_chrome.outline_content_h = 0.0;
        app.panels.doc_chrome.outline_scroll = 0.0;
        app.panels.doc_chrome.outline_needs_reveal = false;
        let _ = app.scrollbar_look(ScrollArea::DocPopover, 0, 0.0, None);
        let empty = match app.panels.outline.empty {
            Some(OutlineEmpty::NoFile) | None => t!("workspace-outline-no-file"),
            Some(OutlineEmpty::NotText) => t!("workspace-outline-unsupported"),
            Some(OutlineEmpty::TooLarge) => t!("workspace-outline-too-large"),
            Some(OutlineEmpty::Reading) => t!("workspace-outline-reading"),
            Some(OutlineEmpty::NoBookmarks) => t!("workspace-outline-no-bookmarks"),
            Some(OutlineEmpty::NoContents) => t!("workspace-outline-no-contents"),
            Some(OutlineEmpty::NoSymbols) => t!("workspace-outline-no-symbols"),
        };
        draw_empty_state(app, frame, (body, body), empty, None);
        return;
    }

    let p = &{ app.palette };
    let total = app.panels.outline.items.len();
    let content_h =
        POPOVER_OUTLINE_PAD_TOP + POPOVER_OUTLINE_PAD_BOTTOM + total as f32 * POPOVER_OUTLINE_ROW;
    app.panels.doc_chrome.outline_content_h = content_h;
    let max_scroll = (content_h - body.h).max(0.0);

    let rows: Vec<usize> = (0..total).collect();
    let current = app.outline_current(&rows);
    if app.panels.doc_chrome.outline_needs_reveal {
        app.panels.doc_chrome.outline_needs_reveal = false;
        if let Some(idx) = current {
            let item_top = POPOVER_OUTLINE_PAD_TOP + idx as f32 * POPOVER_OUTLINE_ROW;
            let item_bottom = item_top + POPOVER_OUTLINE_ROW;
            app.panels.doc_chrome.outline_scroll = crate::layout::scroll_to_show(
                app.panels.doc_chrome.outline_scroll,
                (item_top - POPOVER_OUTLINE_PAD_TOP).max(0.0),
                (item_bottom + POPOVER_OUTLINE_PAD_BOTTOM).min(content_h),
                body.h,
            );
        }
    }
    app.panels.doc_chrome.outline_scroll =
        app.panels.doc_chrome.outline_scroll.clamp(0.0, max_scroll);
    let scroll = drawn_scroll(app.panels.doc_chrome.outline_scroll);
    let right_pad = if max_scroll > 0.0 { 18.0 } else { 16.0 };
    let list_clip = Rect::new(body.x, body.y + 2.0, body.w, (body.h - 8.0).max(0.0));

    for i in 0..total {
        let row_y = body.y + POPOVER_OUTLINE_PAD_TOP + i as f32 * POPOVER_OUTLINE_ROW - scroll;
        if row_y + POPOVER_OUTLINE_ROW <= list_clip.y || row_y >= list_clip.bottom() {
            continue;
        }
        let row = Rect::new(body.x, row_y, body.w, POPOVER_OUTLINE_ROW);
        let pill = Rect::new(
            row.x + 10.0,
            row.y + 1.0,
            (row.w - 20.0).max(0.0),
            (row.h - 2.0).max(0.0),
        );
        let selected = current == Some(i);
        let hovered = app.pointer.hover == Hover::DocPopoverOutline(OutlineTarget::Row(i));
        if selected {
            frame.rect_clipped(pill, p.sidebar_selected(), 6.0, list_clip);
            frame.rect_clipped(
                Rect::new(pill.x + 4.0, pill.y + (pill.h - 14.0) * 0.5, 2.5, 14.0),
                p.accent,
                1.25,
                list_clip,
            );
        } else if hovered {
            frame.rect_clipped(pill, p.tab_strip_hover(), 6.0, list_clip);
        }

        let symbol = &app.panels.outline.items[i];
        let indent = 18.0 + (symbol.depth.min(5) as f32) * 12.0;
        let text_x = row.x + indent;
        let max_w = (row.right() - right_pad - text_x).max(16.0);
        if selected || symbol.heading == 1 {
            let shown = ellipsize_weighted(frame, symbol.name.as_str(), app.fonts.ui, 600, max_w);
            text_weighted(
                frame,
                app,
                (app.fonts.ui, 600),
                (text_x, row),
                &shown,
                p.text,
                list_clip,
            );
        } else if symbol.heading == 2 {
            let size = (app.fonts.ui - 0.5).max(11.0);
            let shown = ellipsize(frame, symbol.name.as_str(), size, max_w);
            let color = if hovered { p.text } else { p.text.alpha(0.86) };
            label(frame, app, size, (text_x, row), &shown, color, list_clip);
        } else {
            let shown = ellipsize(frame, symbol.name.as_str(), app.fonts.ui_small, max_w);
            let color = if hovered { p.text } else { p.text_muted };
            ui_text_small(frame, app, text_x, row, &shown, color, list_clip);
        }

        let hit_rect = pill.intersect(list_clip);
        if hit_rect.w > 0.0 && hit_rect.h > 0.0 {
            app.hits
                .doc_popover_outline
                .push((hit_rect, OutlineTarget::Row(i)));
        }
    }

    if let Some(thumb) = scrollbar_thumb(body, scroll, content_h) {
        let mut look = app.scrollbar_look(ScrollArea::DocPopover, 0, scroll, Some(body));
        look.opacity = look.opacity.max(0.42);
        crate::view::primitives::draw_thumb(frame, p, thumb, look);
    } else {
        let _ = app.scrollbar_look(ScrollArea::DocPopover, 0, scroll, None);
    }
}

fn draw_backlinks_body(app: &App, frame: &mut Frame<'_>, body: Rect) {
    let p = &app.palette;
    let ink = if p.dark {
        Color::hex(0xFFFFFF)
    } else {
        Color::hex(0x000000)
    };
    let empty_title = t!("doc-backlinks-empty");
    let badge = t!("settings-badge-planned");
    let desc = t!("doc-backlinks-planned-desc");

    let badge_w = frame.measure(FontKind::Ui, app.fonts.ui_small, badge) + 12.0;
    let badge_h = 18.0;
    let wrapped = wrap_text(frame, desc, app.fonts.ui_small, (body.w - 36.0).max(40.0));
    let total_h = 44.0 + 22.0 + 6.0 + badge_h + 8.0 + wrapped.len() as f32 * 18.0;
    let top = (body.y + (body.h - total_h) / 2.0).max(body.y + 12.0);

    let circle = Rect::new(body.x + (body.w - 36.0) * 0.5, top, 36.0, 36.0);
    frame.rect_clipped(
        circle,
        ink.alpha(if p.dark { 0.07 } else { 0.045 }),
        18.0,
        body,
    );
    icons::lucide(
        frame,
        icons::LucideIcon::Link,
        center(circle),
        16.0,
        p.chrome_icon(),
        body,
    );

    let title_w = frame.measure_faux(FontKind::Ui, weighted_faux(600), app.fonts.ui, empty_title);
    let title_row = Rect::new(body.x, top + 44.0, body.w, 22.0);
    let title_x = body.x + ((body.w - title_w) / 2.0).max(12.0);
    text_weighted(
        frame,
        app,
        (app.fonts.ui, 600),
        (title_x, title_row),
        empty_title,
        p.text,
        body,
    );

    let pill = Rect::new(
        body.x + ((body.w - badge_w) / 2.0).max(12.0),
        title_row.bottom() + 6.0,
        badge_w.min(body.w - 16.0),
        badge_h,
    );
    frame.rect_clipped(
        pill,
        ink.alpha(if p.dark { 0.06 } else { 0.036 }),
        badge_h / 2.0,
        body,
    );
    let outline = icons::rounded_outline(pill.x, pill.y, pill.w, pill.h, badge_h / 2.0);
    frame.stroke(&outline, 1.0, p.chrome_border(), body);
    let bw = frame.measure(FontKind::Ui, app.fonts.ui_small, badge);
    ui_text_small(
        frame,
        app,
        pill.x + ((pill.w - bw) / 2.0).max(0.0),
        pill,
        badge,
        p.text_dim,
        body,
    );

    let mut y = pill.bottom() + 8.0;
    for line in wrapped {
        if y >= body.bottom() - 8.0 {
            break;
        }
        let lw = frame.measure(FontKind::Ui, app.fonts.ui_small, line);
        let row = Rect::new(body.x, y, body.w, 18.0);
        ui_text_small(
            frame,
            app,
            body.x + ((body.w - lw) / 2.0).max(12.0),
            row,
            line,
            p.text_dim,
            body,
        );
        y += 18.0;
    }
}

/// 绘制编辑区上方的 Obsidian 风格二级导航条（`←` `→` · 相对路径面包屑 · `ⓘ · ⋯`）。
pub(in crate::view) fn draw_view_header(app: &mut App, frame: &mut Frame<'_>, front: bool) {
    let vh = app.layout.view_header;
    if vh.w <= 0.0 || vh.h <= 0.0 {
        return;
    }
    let p = &{ app.palette };
    let dim = if app.focus_chrome_dimmed() { 0.18 } else { 1.0 };
    let btn_y = vh.y + (vh.h - BUTTON_SMALL) * 0.5;
    let back_rect = Rect::new(vh.x + 12.0, btn_y, BUTTON_SMALL, BUTTON_SMALL).intersect(vh);
    let fwd_rect = Rect::new(vh.x + 38.0, btn_y, BUTTON_SMALL, BUTTON_SMALL).intersect(vh);
    if front {
        app.hits.workspace_history = [back_rect, fwd_rect];
    }

    frame.with_opacity(dim, |frame| {
        for (forward, rect) in [(false, back_rect), (true, fwd_rect)] {
            if rect.w <= 0.0 {
                continue;
            }
            let enabled = app.can_step_workspace_path(forward);
            let hovered = front && enabled && app.pointer.hover == Hover::WorkspaceHistory(forward);
            draw_button(frame, p, rect, vh, hovered, false);
            let color = if !enabled {
                p.chrome_icon().alpha(0.32)
            } else if hovered {
                p.text
            } else {
                p.chrome_icon()
            };
            icons::nav_arrow(frame, center(rect), forward, color, rect);
        }

        let actions_left = if app.layout.doc_actions.w > 0.0 {
            app.layout.doc_actions.x - 10.0
        } else {
            vh.right() - 12.0
        };
        let crumb_x = vh.x + 70.0;
        let row = Rect::new(crumb_x, vh.y, (actions_left - crumb_x).max(0.0), vh.h);
        if row.w > 24.0 {
            let segments = super::top_bar::writing_breadcrumb_segments(app);
            let sep_w: f32 = 16.0;
            let mut x = row.x;
            let last_idx = segments.len().saturating_sub(1);
            for (idx, seg) in segments.iter().enumerate() {
                if x >= row.right() {
                    break;
                }
                let is_last = idx == last_idx;
                let remaining = (row.right() - x).max(0.0);
                let reserve = if is_last {
                    0.0
                } else {
                    (sep_w + 48.0).min(remaining * 0.6)
                };
                let room = (remaining - reserve).max(24.0).min(remaining);
                let text = ellipsize(frame, seg, app.fonts.ui, room);
                let seg_color = if is_last && front {
                    p.text_muted
                } else {
                    p.text_dim
                };
                x = ui_text(frame, app, x, row, &text, seg_color, row);
                if !is_last && x + sep_w < row.right() {
                    icons::chevron(
                        frame,
                        (x + sep_w * 0.5, row.y + row.h * 0.5 + 0.5),
                        4.5,
                        icons::Direction::Right,
                        p.text_dim,
                        row,
                    );
                    x += sep_w;
                }
            }
            if front && app.editor.active().is_some_and(|d| d.is_dirty()) && x + 12.0 < row.right()
            {
                let dot_color = if app.effective_auto_save() == plinth_config::AutoSave::Off {
                    p.modified_dot
                } else {
                    p.text_dim.alpha(0.6)
                };
                let cy = row.y + row.h * 0.5;
                frame.rect_clipped(Rect::new(x + 6.0, cy - 3.0, 6.0, 6.0), dot_color, 3.0, row);
            }
        }
    });

    if app.layout.view_header.h > 0.0 && app.layout.doc_actions.y >= app.layout.view_header.y {
        draw_doc_actions_for_pane(app, frame, front);
    }
}
