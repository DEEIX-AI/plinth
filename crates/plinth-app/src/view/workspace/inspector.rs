//! 右侧检查器面板绘制：顶部标题、6 标签切换条、实时大纲/文档信息与规划中占位卡片。

use std::borrow::Cow;

use plinth_i18n::t;
use plinth_render::FontKind;

use super::*;
use crate::app::workspace::inspector::{INSPECTOR_TAB_BAR_H, InspectorTab};
use crate::app::workspace::outline::{OutlineEmpty, OutlineTarget};
use crate::layout::scrollbar_thumb;

/// 文本自动换行辅助，按字符宽度在可用列宽内断行。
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

/// 将字节大小格式化为人类可读文本。
fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// 在卡片外框内绘制填充与圆角描边。
fn draw_card_box(frame: &mut Frame<'_>, p: &Palette, rect: Rect, clip: Rect) {
    const RADIUS: f32 = 8.0;
    frame.rect_clipped(rect, p.group_bg, RADIUS, clip);
    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, RADIUS);
    frame.stroke(&outline, 1.0, p.border, clip);
}

/// 在「信息」卡片内绘制一行左右对齐的键值对。
fn draw_kv_row(app: &App, frame: &mut Frame<'_>, row: Rect, key: &str, value: &str, clip: Rect) {
    let p = &app.palette;
    let size = app.fonts.ui_small;
    let pad = 10.0;
    let key_w = frame.measure(FontKind::Ui, size, key).min(row.w * 0.45);
    let key_label = ellipsize(frame, key, size, key_w);
    ui_text_small(frame, app, row.x + pad, row, &key_label, p.text_muted, clip);

    let val_room = (row.w - pad * 2.0 - key_w - 8.0).max(20.0);
    let val_label = ellipsize(frame, value, size, val_room);
    let val_w = frame.measure(FontKind::Ui, size, &val_label);
    let val_x = (row.right() - pad - val_w).max(row.x + pad + key_w + 8.0);
    ui_text_small(frame, app, val_x, row, &val_label, p.text, clip);
}

/// 绘制「计划中」圆角胶囊徽章。
fn draw_planned_pill(app: &App, frame: &mut Frame<'_>, rect: Rect, clip: Rect) {
    let p = &app.palette;
    let label = t!("settings-badge-planned");
    let text_w = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
    frame.rect_clipped(rect, p.sidebar_bg, rect.h / 2.0, clip);
    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, rect.h / 2.0);
    frame.stroke(&outline, 1.0, p.border, clip);
    let x = rect.x + ((rect.w - text_w) / 2.0).max(0.0);
    ui_text_small(frame, app, x, rect, label, p.text_dim, clip);
}

/// 绘制右侧检查器面板。
pub(in crate::view) fn draw_inspector(app: &mut App, frame: &mut Frame<'_>) {
    let panel = app.layout.inspector;
    if panel.w <= 0.0 || panel.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let dim = if app.focus_chrome_dimmed() { 0.18 } else { 1.0 };

    frame.rect(panel, p.sidebar_bg);
    let border_color = if app.inspector_splitter_active() {
        p.accent
    } else {
        p.border
    };
    frame.rect(Rect::new(panel.x, panel.y, 1.0, panel.h), border_color);

    frame.with_opacity(dim, |frame| {
        draw_header(app, frame, panel);
        draw_tab_bar(app, frame, panel);
    });

    let body = app.inspector_body_rect();
    if body.w <= 0.0 || body.h <= 0.0 {
        return;
    }

    match app.panels.inspector.tab {
        InspectorTab::Outline => draw_outline_tab(app, frame, body),
        InspectorTab::Info => draw_info_tab(app, frame, body),
        tab => draw_planned_tab(app, frame, body, tab),
    }
}

/// 绘制检查器顶部标题区（高度与主顶栏对齐）。
fn draw_header(app: &App, frame: &mut Frame<'_>, panel: Rect) {
    let p = &app.palette;
    let header_h = TOP_BAR_END.min(panel.h);
    let header = Rect::new(panel.x, panel.y, panel.w, header_h);
    let title_right = if app.layout.controls.w > 0.0 {
        (app.layout.controls.x - 8.0).min(header.right() - 10.0)
    } else {
        header.right() - 10.0
    };
    let text_x = header.x + 12.0;
    if title_right > text_x {
        let clip = Rect::new(text_x, header.y, title_right - text_x, header.h);
        let title = ellipsize(
            frame,
            app.panels.inspector.tab.title(),
            app.fonts.ui,
            clip.w,
        );
        ui_text(frame, app, text_x, header, &title, p.text, clip);
    }
    frame.rect(
        Rect::new(
            panel.x + 1.0,
            header.bottom() - 1.0,
            (panel.w - 1.0).max(0.0),
            1.0,
        ),
        p.border,
    );
}

/// 绘制 6 标签水平切换条，并把每个槽位记入 `app.hits.inspector_tabs`。
fn draw_tab_bar(app: &mut App, frame: &mut Frame<'_>, panel: Rect) {
    let p = &app.palette;
    let bar = Rect::new(panel.x, TOP_BAR_END, panel.w, INSPECTOR_TAB_BAR_H);
    if bar.bottom() > panel.bottom() {
        return;
    }
    let count = InspectorTab::ALL.len() as f32;
    let pad_x = 6.0;
    let inner_w = (bar.w - pad_x * 2.0).max(0.0);
    let slot_w = inner_w / count;
    let pill_h = (bar.h - 8.0).max(16.0);
    let pill_y = bar.y + (bar.h - pill_h) / 2.0;
    let (raised, edge) = segment_colors(p, p.sidebar_bg);

    for (idx, &tab) in InspectorTab::ALL.iter().enumerate() {
        let slot = Rect::new(bar.x + pad_x + idx as f32 * slot_w, pill_y, slot_w, pill_h);
        if slot.w <= 2.0 {
            continue;
        }
        let active = app.panels.inspector.tab == tab;
        let hovered = app.pointer.hover == Hover::InspectorTab(tab);
        if active {
            frame.rect_clipped(slot, edge, RADIUS_ROW, bar);
            frame.rect_clipped(slot.inset(0.5, 0.5), raised, RADIUS_ROW - 0.5, bar);
        } else if hovered {
            frame.rect_clipped(slot, p.hover, RADIUS_ROW, bar);
        }

        let label = ellipsize(
            frame,
            tab.short_label(),
            app.fonts.ui_small,
            (slot.w - 4.0).max(6.0),
        );
        let label_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &label);
        let label_x = slot.x + ((slot.w - label_w) / 2.0).max(0.0);
        let color = if active || hovered {
            p.text
        } else {
            p.text_muted
        };
        ui_text_small(frame, app, label_x, slot, &label, color, slot);
        app.hits.inspector_tabs.push((slot, tab));
    }

    frame.rect(
        Rect::new(bar.x + 1.0, bar.bottom() - 1.0, (bar.w - 1.0).max(0.0), 1.0),
        p.border,
    );
}

/// 绘制检查器「大纲」标签页（复用工作区符号提取状态，可点击跳转与滚轮滚动）。
fn draw_outline_tab(app: &mut App, frame: &mut Frame<'_>, body: Rect) {
    app.sync_outline(web_time::Instant::now());

    if app.panels.outline.items.is_empty() {
        app.panels.inspector.outline_content_h = 0.0;
        app.panels.inspector.outline_scroll = 0.0;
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
    app.panels.inspector.outline_content_h = content_h;
    let max_scroll = (content_h - body.h).max(0.0);
    app.panels.inspector.outline_scroll =
        app.panels.inspector.outline_scroll.clamp(0.0, max_scroll);
    let scroll = app.panels.inspector.outline_scroll;

    let rows: Vec<usize> = (0..total).collect();
    let current = app.outline_current(&rows);

    for i in 0..total {
        let row_y = body.y + pad_y + i as f32 * TREE_ROW - scroll;
        if row_y + TREE_ROW <= body.y || row_y >= body.bottom() {
            continue;
        }
        let row = Rect::new(body.x, row_y, body.w, TREE_ROW);
        let pill = row.inset(6.0, 1.0);
        let selected = current == Some(i);
        let hovered = app.pointer.hover == Hover::InspectorOutline(OutlineTarget::Row(i));
        if let Some(bg) = row_color(p, selected, false, hovered) {
            frame.rect_clipped(pill, bg, RADIUS_ROW, body);
        }

        let symbol = &app.panels.outline.items[i];
        let indent = 12.0 + (symbol.depth.min(5) as f32) * 12.0;
        let text_x = row.x + indent;
        let max_w = (row.right() - 12.0 - text_x).max(16.0);
        let display: Cow<'_, str> = if symbol.heading == 0 {
            Cow::Borrowed(symbol.name.as_str())
        } else {
            let marks = "#".repeat(usize::from(symbol.heading));
            Cow::Owned(format!("{marks} {}", symbol.name))
        };
        let label = ellipsize(frame, &display, app.fonts.ui_small, max_w);
        let color = if selected || hovered {
            p.text
        } else {
            p.text_muted
        };
        ui_text_small(frame, app, text_x, row, &label, color, body);

        let hit_rect = pill.intersect(body);
        if hit_rect.w > 0.0 && hit_rect.h > 0.0 {
            app.hits
                .inspector_outline
                .push((hit_rect, OutlineTarget::Row(i)));
        }
    }

    if let Some(thumb) = scrollbar_thumb(body, scroll, content_h) {
        frame.rect_clipped(thumb, p.scrollbar, thumb.w / 2.0, body);
    }
}

/// 绘制检查器「信息」标签页：文档元数据与字数统计卡片。
fn draw_info_tab(app: &App, frame: &mut Frame<'_>, body: Rect) {
    let Some(info) = app.inspector_document_info() else {
        draw_empty_state(app, frame, (body, body), t!("inspector-info-empty"), None);
        return;
    };

    let p = &app.palette;
    let pad = 10.0;
    let card_w = (body.w - pad * 2.0).max(40.0);
    let row_h = 24.0;
    let card_pad_y = 6.0;

    // 卡片 1：文档路径与状态
    let doc_rows = 3.0;
    let doc_card = Rect::new(
        body.x + pad,
        body.y + pad,
        card_w,
        card_pad_y * 2.0 + doc_rows * row_h,
    );
    if doc_card.bottom() <= body.bottom() + row_h {
        draw_card_box(frame, p, doc_card, body);
        let y0 = doc_card.y + card_pad_y;
        draw_kv_row(
            app,
            frame,
            Rect::new(doc_card.x, y0, doc_card.w, row_h),
            t!("inspector-info-file"),
            &info.title,
            body,
        );
        draw_kv_row(
            app,
            frame,
            Rect::new(doc_card.x, y0 + row_h, doc_card.w, row_h),
            t!("inspector-info-path"),
            &info.path,
            body,
        );
        draw_kv_row(
            app,
            frame,
            Rect::new(doc_card.x, y0 + row_h * 2.0, doc_card.w, row_h),
            t!("inspector-info-status"),
            info.status,
            body,
        );
    }

    // 卡片 2：字数与篇幅统计
    let stats_y = doc_card.bottom() + 10.0;
    let stats_header_h = 22.0;
    let stats_rows = 6.0;
    let stats_card = Rect::new(
        body.x + pad,
        stats_y,
        card_w,
        card_pad_y * 2.0 + stats_header_h + stats_rows * row_h,
    );
    if stats_card.y >= body.bottom() {
        return;
    }
    draw_card_box(frame, p, stats_card, body);
    let header_rect = Rect::new(
        stats_card.x + 10.0,
        stats_card.y + card_pad_y,
        (stats_card.w - 20.0).max(0.0),
        stats_header_h,
    );
    ui_text_small(
        frame,
        app,
        header_rect.x,
        header_rect,
        t!("inspector-info-stats"),
        p.text_dim,
        body,
    );

    let words = info.words.to_string();
    let chars = info.chars.to_string();
    let lines = info.lines.to_string();
    let headings = info.headings.to_string();
    let read_time = t!("inspector-info-read-minutes", minutes = info.read_minutes);
    let size = format_bytes(info.bytes);

    let items = [
        (t!("inspector-info-words"), words.as_str()),
        (t!("inspector-info-chars"), chars.as_str()),
        (t!("inspector-info-lines"), lines.as_str()),
        (t!("inspector-info-headings"), headings.as_str()),
        (t!("inspector-info-read-time"), read_time.as_str()),
        (t!("inspector-info-size"), size.as_str()),
    ];
    let list_y = header_rect.bottom();
    for (idx, (label, val)) in items.iter().enumerate() {
        let row = Rect::new(
            stats_card.x,
            list_y + idx as f32 * row_h,
            stats_card.w,
            row_h,
        );
        if row.y >= body.bottom() {
            break;
        }
        draw_kv_row(app, frame, row, label, val, body);
    }
}

/// 绘制「计划中」功能占位标签页卡片。
fn draw_planned_tab(app: &App, frame: &mut Frame<'_>, body: Rect, tab: InspectorTab) {
    let p = &app.palette;
    let pad = 10.0;
    let inner_pad = 12.0;
    let card_w = (body.w - pad * 2.0).max(40.0);
    let text_w = (card_w - inner_pad * 2.0).max(24.0);
    let desc = tab.planned_description().unwrap_or("");
    let wrapped = wrap_text(frame, desc, app.fonts.ui_small, text_w);
    let header_h = 26.0;
    let line_h = 18.0;
    let card_h = (inner_pad * 2.0 + header_h + 6.0 + wrapped.len() as f32 * line_h)
        .min((body.h - pad * 2.0).max(60.0));
    let card = Rect::new(body.x + pad, body.y + pad, card_w, card_h);
    draw_card_box(frame, p, card, body);

    let header = Rect::new(card.x + inner_pad, card.y + inner_pad, text_w, header_h);
    let pill_label = t!("settings-badge-planned");
    let pill_w = frame.measure(FontKind::Ui, app.fonts.ui_small, pill_label) + 12.0;
    let pill_h = 18.0;
    let pill = Rect::new(
        (header.right() - pill_w).max(header.x),
        header.y + (header.h - pill_h) / 2.0,
        pill_w.min(header.w),
        pill_h,
    );
    draw_planned_pill(app, frame, pill, body);

    let title_room = (pill.x - header.x - 8.0).max(16.0);
    let title = ellipsize(frame, tab.title(), app.fonts.ui, title_room);
    ui_text(frame, app, header.x, header, &title, p.text, body);

    let mut y = header.bottom() + 6.0;
    for line in wrapped {
        if y >= card.bottom() - 6.0 {
            break;
        }
        let row = Rect::new(card.x + inner_pad, y, text_w, line_h);
        ui_text_small(frame, app, row.x, row, line, p.text_muted, body);
        y += line_h;
    }
}
