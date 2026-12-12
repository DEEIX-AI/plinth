//! 侧栏平铺笔记列表绘制（参考 Typora 风格：目录/时间、加粗标题+后缀、两行正文摘要）。

use plinth_i18n::t;
use plinth_render::Faux;

use super::*;
use crate::app::ScrollArea;
use crate::app::workspace::flat_list::{FLAT_ROW, format_relative_time};
use crate::app::workspace::notebook::SidebarTarget;

pub(super) fn draw_flat_list(app: &mut App, frame: &mut Frame<'_>) {
    app.sync_flat_notes();
    let tree = app.layout.tree;
    if tree.h <= 0.0 || tree.w <= 0.0 {
        return;
    }
    let p = &app.palette;
    let total = app.panels.sidebar.flat_notes.items.len();
    if total == 0 {
        draw_empty_state(
            app,
            frame,
            (tree, tree),
            t!("workspace-notebook-flat-empty"),
            None,
        );
        return;
    }

    let scroll = drawn_scroll(app.panels.sidebar.flat_notes.scroll);
    let content = app.panels.sidebar.flat_notes.content_height();
    let first = (scroll / FLAT_ROW).floor().max(0.0) as usize;
    let visible = (tree.h / FLAT_ROW).ceil() as usize + 1;
    let active_path = app
        .editor
        .active()
        .filter(|_| !app.library_shown())
        .and_then(|d| d.path.as_deref());
    let hovered_index = match app.pointer.hover {
        Hover::NotebookNav(SidebarTarget::FlatRow(i)) => Some(i),
        _ => None,
    };

    let bold = Faux {
        bold: true,
        italic: false,
        weight: None,
    };
    let size = app.fonts.ui;
    let small = app.fonts.ui_small;
    let text_x = tree.x + 14.0;
    let text_right = (tree.right() - 14.0).max(text_x);
    let text_w = (text_right - text_x).max(0.0);

    let row_active = |idx: usize| -> bool {
        let Some(item) = app.panels.sidebar.flat_notes.items.get(idx) else {
            return false;
        };
        active_path.is_some_and(|path| path == item.path.as_path()) || hovered_index == Some(idx)
    };

    for i in first..(first + visible).min(total) {
        let item = &app.panels.sidebar.flat_notes.items[i];
        let row = Rect::new(
            tree.x,
            tree.y + i as f32 * FLAT_ROW - scroll,
            tree.w,
            FLAT_ROW,
        );
        if row.bottom() <= tree.y || row.y >= tree.bottom() {
            continue;
        }
        let selected = active_path.is_some_and(|path| path == item.path.as_path());
        let hovered = hovered_index == Some(i);
        let card = Rect::new(
            tree.x + 8.0,
            row.y + 4.0,
            (tree.w - 16.0).max(0.0),
            FLAT_ROW - 8.0,
        );
        if selected {
            frame.rect_clipped(card, p.sidebar_selected(), RADIUS_ROW, tree);
            if app.focus == crate::app::Focus::Tree {
                let ring = card.inset(0.75, 0.75);
                let outline = icons::rounded_outline(
                    ring.x,
                    ring.y,
                    ring.w,
                    ring.h,
                    (RADIUS_ROW - 0.75).max(1.0),
                );
                let border = if p.dark {
                    Color::hex(0xFFFFFF).alpha(0.18)
                } else {
                    Color::hex(0x000000).alpha(0.15)
                };
                frame.stroke(&outline, 1.5, border, tree);
            }
        } else if hovered {
            frame.rect_clipped(card, p.hover, RADIUS_ROW, tree);
        }

        // 第 1 行：所属子目录与修改时间。
        let meta_row = Rect::new(text_x, row.y + 10.0, text_w, 14.0);
        let time_text = format_relative_time(item.modified_secs);
        let time_w = if time_text.is_empty() {
            0.0
        } else {
            let w = frame.measure(FontKind::Ui, small, &time_text);
            ui_text_small(
                frame,
                app,
                text_right - w,
                meta_row,
                &time_text,
                p.text_dim,
                tree,
            );
            w + 8.0
        };
        if !item.folder_label.is_empty() {
            let folder_room = (text_w - time_w).max(0.0);
            if folder_room > 8.0 {
                let folder = ellipsize(frame, &item.folder_label, small, folder_room);
                ui_text_small(frame, app, text_x, meta_row, &folder, p.text_dim, tree);
            }
        }

        // 第 2 行：加粗标题（文件名主干） + 非 Markdown（或开启显示扩展名时）的淡色扩展名。
        let title_row = Rect::new(text_x, row.y + 28.0, text_w, 19.0);
        let is_md =
            item.ext.eq_ignore_ascii_case(".md") || item.ext.eq_ignore_ascii_case(".markdown");
        let show_ext = !item.ext.is_empty() && !(app.hide_markdown_ext() && is_md);
        let ext_w = if show_ext {
            frame.measure(FontKind::Ui, size, &item.ext)
        } else {
            0.0
        };
        let stem_room = if ext_w > 0.0 && text_w > ext_w + 24.0 {
            text_w - ext_w
        } else {
            text_w
        };
        let stem = crate::layout::fit_text(&item.stem, stem_room, false, |t| {
            frame.measure_faux(FontKind::Ui, bold, size, t)
        });
        let baseline = ui_baseline(app, title_row, size);
        frame.text_faux(
            FontKind::Ui,
            bold,
            size,
            text_x,
            baseline,
            &stem,
            p.text,
            tree,
        );
        if show_ext {
            let stem_w = frame.measure_faux(FontKind::Ui, bold, size, &stem);
            let ext_x = text_x + stem_w;
            let ext_room = (text_right - ext_x).max(0.0);
            if ext_room > 4.0 {
                let ext = ellipsize(frame, &item.ext, size, ext_room);
                ui_text(frame, app, ext_x, title_row, &ext, p.text_dim, tree);
            }
        }

        // 第 3~4 行：两行正文摘要。
        for (line_idx, line) in item.excerpt.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let excerpt_row =
                Rect::new(text_x, row.y + 50.0 + line_idx as f32 * 17.0, text_w, 15.0);
            let text = ellipsize(frame, line, small, text_w);
            ui_text_small(frame, app, text_x, excerpt_row, &text, p.text_muted, tree);
        }

        if i + 1 < total && !(selected || hovered || row_active(i + 1)) {
            let sep = Rect::new(
                tree.x + 14.0,
                row.bottom() - 1.0,
                (tree.w - 28.0).max(0.0),
                1.0,
            );
            frame.rect_clipped(sep, p.separator.alpha(p.separator.a * 0.55), 0.0, tree);
        }
    }

    draw_scrollbar(app, frame, ScrollArea::Tree, 0, tree, scroll, content);
}
