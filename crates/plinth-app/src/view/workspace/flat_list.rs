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

    let logical_scroll = drawn_scroll(app.panels.sidebar.flat_notes.scroll);
    let scroll = logical_scroll - app.edge_offset(crate::app::ScrollTarget::Tree);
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
        weight: Some(600),
    };
    let size = app.fonts.ui;
    let small = app.fonts.ui_small;
    let text_x = tree.x + 21.0;
    let text_right = (tree.right() - 16.0).max(text_x);
    let text_w = (text_right - text_x).max(0.0);
    let ink = if p.dark {
        Color::hex(0xFFFFFF)
    } else {
        Color::hex(0x000000)
    };

    let row_active = |idx: usize| -> bool {
        let Some(item) = app.panels.sidebar.flat_notes.items.get(idx) else {
            return false;
        };
        active_path.is_some_and(|path| path == item.path.as_path()) || hovered_index == Some(idx)
    };

    let active_slot = active_path.and_then(|ap| {
        app.panels
            .sidebar
            .flat_notes
            .items
            .iter()
            .position(|item| item.path.as_path() == ap)
            .map(|idx| {
                let row_y = tree.y + idx as f32 * FLAT_ROW - scroll;
                Rect::new(
                    tree.x + 8.0,
                    row_y + 3.0,
                    (tree.w - 16.0).max(0.0),
                    FLAT_ROW - 6.0,
                )
            })
    });
    if let Some(target_card) = active_slot {
        let mut pill = app.motion.sidebar_pill.get();
        let sheet_bit = u64::from(app.layout.sidebar.y > 0.5) << 63;
        let (py, ph) = pill.step(
            (total as u64) | sheet_bit,
            target_card.y,
            target_card.h,
            app.animations_on(),
        );
        app.motion.sidebar_pill.set(pill);
        let moving_card = Rect::new(target_card.x, py, target_card.w, ph);
        frame.rect_clipped(moving_card, p.sidebar_selected(), RADIUS_TAB, tree);
        frame.rect_clipped(
            Rect::new(moving_card.x + 5.0, py + (ph - 14.0) * 0.5, 2.5, 14.0),
            p.accent,
            1.25,
            tree,
        );
    } else {
        let mut pill = app.motion.sidebar_pill.get();
        pill.reset();
        app.motion.sidebar_pill.set(pill);
    }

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
            row.y + 3.0,
            (tree.w - 16.0).max(0.0),
            FLAT_ROW - 6.0,
        );
        if selected {
            if app.focus == crate::app::Focus::Tree {
                let ring = card.inset(0.625, 0.625);
                let outline = icons::rounded_outline(
                    ring.x,
                    ring.y,
                    ring.w,
                    ring.h,
                    (RADIUS_TAB - 0.625).max(1.0),
                );
                let border = if p.dark {
                    Color::hex(0xFFFFFF).alpha(0.15)
                } else {
                    Color::hex(0x000000).alpha(0.12)
                };
                frame.stroke(&outline, 1.25, border, tree);
            }
        } else if hovered {
            frame.rect_clipped(card, p.sidebar.row.hover.background, RADIUS_TAB, tree);
        }

        // 第 1 行：所属子目录与修改时间（置顶笔记在左侧显示图钉徽标）。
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
        let pin_shift = if item.pinned {
            icons::with_emphasized(true, || {
                icons::ui(
                    frame,
                    icons::UiIcon::Pin,
                    (text_x + 5.5, meta_row.y + meta_row.h * 0.5),
                    11.0,
                    p.accent.alpha(0.9),
                    tree,
                );
            });
            15.0
        } else {
            0.0
        };
        if !item.folder_label.is_empty() {
            let folder_room = (text_w - time_w - pin_shift).max(0.0);
            if folder_room > 8.0 {
                let folder = ellipsize(frame, &item.folder_label, small, folder_room);
                ui_text_small(
                    frame,
                    app,
                    text_x + pin_shift,
                    meta_row,
                    &folder,
                    p.text_dim,
                    tree,
                );
            }
        }

        // 第 2 行：加粗标题（文件名主干） + 非 Markdown（或开启显示扩展名时）微芯片扩展名徽章。
        let mut title_row = Rect::new(text_x, row.y + 28.0, text_w, 19.0);
        if app.file_icons().prefers_icons() {
            let name = item
                .path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            draw_tree_icon(
                frame,
                app,
                (text_x, center(title_row).1),
                IconTarget::File(name),
                tree,
            );
            title_row.x += 20.0;
            title_row.w = (text_right - title_row.x).max(0.0);
        }
        let is_md =
            item.ext.eq_ignore_ascii_case(".md") || item.ext.eq_ignore_ascii_case(".markdown");
        let ext_chip = (!item.ext.is_empty() && !(app.hide_markdown_ext() && is_md))
            .then(|| item.ext.trim_start_matches('.').to_ascii_uppercase())
            .filter(|ext| !ext.is_empty());
        let badge_font = 9.0_f32;
        let badge_pad_x = 4.0_f32;
        let chip_metrics = ext_chip.as_ref().map(|ext| {
            let tw = frame.measure(FontKind::Ui, badge_font, ext);
            (ext.as_str(), tw, tw + badge_pad_x * 2.0)
        });
        let reserve = chip_metrics.map_or(0.0, |(_, _, cw)| cw + 8.0);
        let stem_room = (title_row.w - reserve).max(20.0);
        let stem = crate::layout::fit_text(&item.stem, stem_room, false, |t| {
            frame.measure_faux(FontKind::Ui, bold, size, t)
        });
        let baseline = ui_baseline(app, title_row, size);
        frame.text_faux(
            FontKind::Ui,
            bold,
            size,
            title_row.x,
            baseline,
            &stem,
            if hovered && !selected {
                p.sidebar.row.hover.foreground
            } else {
                p.text
            },
            tree,
        );
        if let Some((ext, tw, chip_w)) = chip_metrics {
            let stem_w = frame.measure_faux(FontKind::Ui, bold, size, &stem);
            let chip_x = (title_row.x + stem_w + 6.0).min((text_right - chip_w).max(title_row.x));
            if chip_x + chip_w <= text_right + 1.0 {
                let chip_h = 14.0_f32;
                let chip = Rect::new(
                    chip_x,
                    title_row.y + (title_row.h - chip_h) * 0.5,
                    chip_w,
                    chip_h,
                );
                let chip_bg = ink.alpha(if p.dark { 0.055 } else { 0.045 });
                frame.rect_clipped(chip, chip_bg, 3.0, tree);
                caps_label(
                    frame,
                    app,
                    badge_font,
                    (chip.x + (chip.w - tw) * 0.5, chip),
                    ext,
                    p.text_dim,
                    tree,
                );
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
                tree.x + 16.0,
                row.bottom() - 1.0,
                (tree.w - 32.0).max(0.0),
                1.0,
            );
            frame.rect_clipped(sep, p.chrome_border(), 0.0, tree);
        }
    }

    draw_scrollbar(
        app,
        frame,
        ScrollArea::Tree,
        0,
        tree,
        logical_scroll,
        content,
    );
}
