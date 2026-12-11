//! 文档右上角浮动操作胶囊（`ⓘ` · `⋮`）与浮动信息弹出卡绘制。

use std::borrow::Cow;

use plinth_i18n::t;
use plinth_render::{FontKind, Stroke};

use super::*;
use crate::app::workspace::doc_chrome::{
    DocActionButton, DocPopoverTab, POPOVER_HEADER_H, POPOVER_TAB_H,
};
use crate::app::workspace::outline::{OutlineEmpty, OutlineTarget};
use crate::layout::scrollbar_thumb;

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

/// 绘制右上角平坦式文档操作按钮（`BIU` · `ⓘ` · `⋮`）。
pub(in crate::view) fn draw_doc_actions(app: &App, frame: &mut Frame<'_>) {
    let capsule = app.layout.doc_actions;
    if capsule.w <= 0.0 || capsule.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let dim = if app.focus_chrome_dimmed() { 0.18 } else { 1.0 };
    let clip = capsule.intersect(app.layout.window);

    frame.with_opacity(dim, |frame| {
        for (rect, button) in app.doc_action_rects() {
            let hovered = app.pointer.hover == Hover::DocAction(button);
            let active = match button {
                DocActionButton::Info => app.panels.doc_chrome.info_open,
                DocActionButton::More => app.overlays.menu_button == Some(MenuButton::DocMore),
            };
            draw_button(frame, p, rect, clip, hovered, active);
            let color = if active || hovered {
                p.text
            } else {
                p.text_muted
            };
            let icon = match button {
                DocActionButton::Info => icons::LucideIcon::Info,
                DocActionButton::More => icons::LucideIcon::Ellipsis,
            };
            icons::lucide(frame, icon, center(rect), 15.0, color, clip);
        }
    });
}

/// 绘制右上角「ⓘ」点击后展开的 Bear 风格浮动信息卡（统计 / 大纲 / 反向链接）。
pub(in crate::view) fn draw_doc_popover(app: &mut App, frame: &mut Frame<'_>) {
    if !app.panels.doc_chrome.info_open {
        return;
    }
    let card = app.doc_popover_rect();
    if card.w <= 0.0 || card.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    draw_card(frame, p, card, 12.0, p.popup_bg);

    // 1. 顶部居中标题。
    let header = Rect::new(
        card.x + 12.0,
        card.y,
        (card.w - 24.0).max(0.0),
        POPOVER_HEADER_H,
    );
    let title = app.panels.doc_chrome.info_tab.title();
    let title_w = frame.measure(FontKind::Ui, app.fonts.ui, title);
    let title_x = header.x + ((header.w - title_w) / 2.0).max(0.0);
    ui_text(frame, app, title_x, header, title, p.text, card);

    // 2. 三段图标切换条（统计 | 大纲 | 反向链接）。
    let track = Rect::new(
        card.x + 12.0,
        card.y + POPOVER_HEADER_H + 2.0,
        (card.w - 24.0).max(40.0),
        POPOVER_TAB_H - 6.0,
    );
    frame.rect_clipped(track, p.group_bg, 8.0, card);
    let slot_w = track.w / DocPopoverTab::ALL.len() as f32;
    let (raised, edge) = segment_colors(p, p.group_bg);
    for (idx, &tab) in DocPopoverTab::ALL.iter().enumerate() {
        let slot = Rect::new(
            track.x + idx as f32 * slot_w,
            track.y + 2.0,
            slot_w,
            track.h - 4.0,
        )
        .inset(2.0, 0.0);
        let active = app.panels.doc_chrome.info_tab == tab;
        let hovered = app.pointer.hover == Hover::DocPopoverTab(tab);
        if active {
            frame.rect_clipped(slot, edge, 6.0, card);
            frame.rect_clipped(slot.inset(0.5, 0.5), raised, 5.5, card);
        } else if hovered {
            frame.rect_clipped(slot, p.hover, 6.0, card);
        }
        let color = if active || hovered {
            p.text
        } else {
            p.text_muted
        };
        draw_popover_tab_icon(frame, tab, center(slot), color, slot);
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

fn draw_popover_tab_icon(
    frame: &mut Frame<'_>,
    tab: DocPopoverTab,
    (cx, cy): (f32, f32),
    color: Color,
    clip: Rect,
) {
    match tab {
        DocPopoverTab::Stats => {
            let y_base = cy + 4.5;
            for (x, h) in [(cx - 5.1, 5.5), (cx - 1.1, 9.0), (cx + 2.9, 7.0)] {
                frame.rect_clipped(Rect::new(x, y_base - h, 2.2, h), color, 0.9, clip);
            }
        }
        DocPopoverTab::Outline => {
            let rows = [
                (cy - 3.6, cx - 2.1, cx + 5.2),
                (cy, cx - 0.9, cx + 5.2),
                (cy + 3.6, cx - 0.9, cx + 4.0),
            ];
            for (y, _, _) in rows {
                frame.rect_clipped(Rect::new(cx - 5.65, y - 0.85, 1.7, 1.7), color, 0.85, clip);
            }
            let strokes = [
                Stroke::Line(rows[0].1, rows[0].0, rows[0].2, rows[0].0),
                Stroke::Line(rows[1].1, rows[1].0, rows[1].2, rows[1].0),
                Stroke::Line(rows[2].1, rows[2].0, rows[2].2, rows[2].0),
            ];
            frame.stroke(&strokes, 1.3, color, clip);
        }
        DocPopoverTab::Backlinks => {
            let strokes = [
                Stroke::Line(cx - 0.5, cy + 4.0, cx + 1.8, cy + 4.0),
                Stroke::Arc(
                    cx + 1.8,
                    cy + 1.0,
                    3.0,
                    -std::f32::consts::FRAC_PI_2,
                    std::f32::consts::FRAC_PI_2,
                ),
                Stroke::Line(cx + 1.8, cy - 2.0, cx - 4.6, cy - 2.0),
                Stroke::Line(cx - 2.1, cy - 4.4, cx - 4.6, cy - 2.0),
                Stroke::Line(cx - 2.1, cy + 0.4, cx - 4.6, cy - 2.0),
            ];
            frame.stroke(&strokes, 1.3, color, clip);
        }
    }
}

fn draw_stats_body(app: &App, frame: &mut Frame<'_>, body: Rect) {
    let Some(stats) = app.document_stats() else {
        draw_empty_state(app, frame, (body, body), t!("doc-stats-empty"), None);
        return;
    };
    let p = &app.palette;
    let pad = 12.0;
    let gap = 8.0;
    let tile_w = ((body.w - pad * 2.0 - gap) / 2.0).max(40.0);
    let tile_h = 56.0;

    let words_val = format_number(stats.words);
    let chars_val = format_number(stats.chars);
    let para_val = format_number(stats.paragraphs);
    let read_val = t!("doc-stats-read-minutes", minutes = stats.read_minutes);

    let tiles = [
        (0, 0, words_val.as_str(), t!("doc-stats-words")),
        (1, 0, chars_val.as_str(), t!("doc-stats-chars")),
        (0, 1, para_val.as_str(), t!("doc-stats-paragraphs")),
        (1, 1, read_val.as_str(), t!("doc-stats-read-time")),
    ];

    for (col, row, val, title) in tiles {
        let tile = Rect::new(
            body.x + pad + col as f32 * (tile_w + gap),
            body.y + 6.0 + row as f32 * (tile_h + gap),
            tile_w,
            tile_h,
        );
        frame.rect_clipped(tile, p.group_bg, 8.0, body);
        let num_rect = Rect::new(tile.x + 10.0, tile.y + 8.0, (tile.w - 20.0).max(0.0), 22.0);
        let label_rect = Rect::new(tile.x + 10.0, tile.y + 30.0, (tile.w - 20.0).max(0.0), 18.0);
        let num_text = ellipsize(frame, val, app.fonts.ui + 3.0, num_rect.w);
        label(
            frame,
            app,
            app.fonts.ui + 3.0,
            (num_rect.x, num_rect),
            &num_text,
            p.text,
            body,
        );
        ui_text_small(
            frame,
            app,
            label_rect.x,
            label_rect,
            title,
            p.text_muted,
            body,
        );
    }

    let meta_top = body.y + 6.0 + tile_h * 2.0 + gap + 10.0;
    let meta_h = (body.bottom() - meta_top - 10.0).clamp(0.0, 96.0);
    if meta_h < 42.0 {
        return;
    }
    let meta = Rect::new(
        body.x + pad,
        meta_top,
        (body.w - pad * 2.0).max(40.0),
        meta_h,
    );
    frame.rect_clipped(meta, p.group_bg, 8.0, body);

    let modified_value = stats.modified.as_deref().unwrap_or(stats.status);
    let created_value = stats.created.as_deref().unwrap_or("—");
    let rows = [
        (modified_value, t!("doc-stats-modified")),
        (created_value, t!("doc-stats-created")),
    ];
    let row_h = (meta.h - 12.0) / 2.0;
    for (idx, (primary, secondary)) in rows.into_iter().enumerate() {
        let y = meta.y + 6.0 + idx as f32 * row_h;
        if idx == 1 {
            frame.rect_clipped(
                Rect::new(meta.x + 10.0, y - 0.5, (meta.w - 20.0).max(0.0), 1.0),
                p.chrome_border(),
                0.0,
                body,
            );
        }
        let top_row = Rect::new(meta.x + 10.0, y, (meta.w - 20.0).max(0.0), row_h * 0.52);
        let bot_row = Rect::new(
            meta.x + 10.0,
            top_row.bottom(),
            (meta.w - 20.0).max(0.0),
            row_h * 0.48,
        );
        let p_text = ellipsize(frame, primary, app.fonts.ui_small, top_row.w);
        ui_text_small(frame, app, top_row.x, top_row, &p_text, p.text, body);
        ui_text_small(frame, app, bot_row.x, bot_row, secondary, p.text_dim, body);
    }
}

fn draw_outline_body(app: &mut App, frame: &mut Frame<'_>, body: Rect) {
    app.sync_outline(web_time::Instant::now());

    if app.panels.outline.items.is_empty() {
        app.panels.doc_chrome.outline_content_h = 0.0;
        app.panels.doc_chrome.outline_scroll = 0.0;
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

    let p = &app.palette;
    let pad_y = 6.0;
    let total = app.panels.outline.items.len();
    let content_h = pad_y * 2.0 + total as f32 * TREE_ROW;
    app.panels.doc_chrome.outline_content_h = content_h;
    let max_scroll = (content_h - body.h).max(0.0);
    app.panels.doc_chrome.outline_scroll =
        app.panels.doc_chrome.outline_scroll.clamp(0.0, max_scroll);
    let scroll = app.panels.doc_chrome.outline_scroll;

    let rows: Vec<usize> = (0..total).collect();
    let current = app.outline_current(&rows);

    for i in 0..total {
        let row_y = body.y + pad_y + i as f32 * TREE_ROW - scroll;
        if row_y + TREE_ROW <= body.y || row_y >= body.bottom() {
            continue;
        }
        let row = Rect::new(body.x, row_y, body.w, TREE_ROW);
        let pill = row.inset(8.0, 1.0);
        let selected = current == Some(i);
        let hovered = app.pointer.hover == Hover::DocPopoverOutline(OutlineTarget::Row(i));
        if let Some(bg) = row_color(p, selected, false, hovered) {
            frame.rect_clipped(pill, bg, RADIUS_ROW, body);
        }

        let symbol = &app.panels.outline.items[i];
        let indent = 14.0 + (symbol.depth.min(5) as f32) * 12.0;
        let text_x = row.x + indent;
        let max_w = (row.right() - 14.0 - text_x).max(16.0);
        let display: Cow<'_, str> = if symbol.heading == 0 {
            Cow::Borrowed(symbol.name.as_str())
        } else {
            let marks = "#".repeat(usize::from(symbol.heading));
            Cow::Owned(format!("{marks} {}", symbol.name))
        };
        let shown = ellipsize(frame, &display, app.fonts.ui_small, max_w);
        let color = if selected || hovered {
            p.text
        } else {
            p.text_muted
        };
        ui_text_small(frame, app, text_x, row, &shown, color, body);

        let hit_rect = pill.intersect(body);
        if hit_rect.w > 0.0 && hit_rect.h > 0.0 {
            app.hits
                .doc_popover_outline
                .push((hit_rect, OutlineTarget::Row(i)));
        }
    }

    if let Some(thumb) = scrollbar_thumb(body, scroll, content_h) {
        frame.rect_clipped(thumb, p.scrollbar, thumb.w / 2.0, body);
    }
}

fn draw_backlinks_body(app: &App, frame: &mut Frame<'_>, body: Rect) {
    let p = &app.palette;
    let empty_title = t!("doc-backlinks-empty");
    let badge = t!("settings-badge-planned");
    let desc = t!("doc-backlinks-planned-desc");

    let badge_w = frame.measure(FontKind::Ui, app.fonts.ui_small, badge) + 12.0;
    let badge_h = 18.0;
    let wrapped = wrap_text(frame, desc, app.fonts.ui_small, (body.w - 32.0).max(40.0));
    let total_h = 22.0 + 6.0 + badge_h + 8.0 + wrapped.len() as f32 * 18.0;
    let top = (body.y + (body.h - total_h) / 2.0).max(body.y + 12.0);

    let title_w = frame.measure(FontKind::Ui, app.fonts.ui, empty_title);
    let title_row = Rect::new(body.x, top, body.w, 22.0);
    let title_x = body.x + ((body.w - title_w) / 2.0).max(12.0);
    ui_text(
        frame,
        app,
        title_x,
        title_row,
        empty_title,
        p.text_muted,
        body,
    );

    let pill = Rect::new(
        body.x + ((body.w - badge_w) / 2.0).max(12.0),
        title_row.bottom() + 6.0,
        badge_w.min(body.w - 16.0),
        badge_h,
    );
    frame.rect_clipped(pill, p.group_bg, badge_h / 2.0, body);
    let outline = icons::rounded_outline(pill.x, pill.y, pill.w, pill.h, badge_h / 2.0);
    frame.stroke(&outline, 1.0, p.border, body);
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
                p.text_dim.alpha(0.45)
            } else if hovered {
                p.text
            } else {
                p.text_muted
            };
            icons::nav_arrow(frame, center(rect), forward, color, rect);
        }

        let actions_left = if front && app.layout.doc_actions.w > 0.0 {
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
                    p.text
                } else {
                    p.text_muted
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
        let rule_w = (vh.w - 36.0).max(0.0);
        if rule_w > 0.0 {
            frame.rect_clipped(
                Rect::new(vh.x + 18.0, (vh.bottom() - 1.0).max(vh.y), rule_w, 1.0),
                p.text.alpha(if p.dark { 0.06 } else { 0.055 }),
                0.0,
                vh,
            );
        }
    });

    if front
        && app.layout.view_header.h > 0.0
        && app.layout.doc_actions.y >= app.layout.view_header.y
    {
        draw_doc_actions(app, frame);
    }
}
