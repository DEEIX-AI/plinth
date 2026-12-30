//! 侧栏平铺笔记列表绘制：三行紧凑卡片（标题与时间、摘要、目录）。

use plinth_i18n::t;
use plinth_render::Faux;

use super::*;
use crate::app::ScrollArea;
use crate::app::SidebarHover;
use crate::app::workspace::flat_list::{FLAT_ROW, FlatNoteItem, format_relative_time};
use crate::app::workspace::notebook::SidebarTarget;

const TITLE: Faux = Faux {
    bold: true,
    italic: false,
    weight: Some(600),
};
const BADGE_SIZE: f32 = 9.;
const TEXT_INSET: f32 = 18.;

pub(in crate::view) struct CardTitle<'a> {
    pub(in crate::view) stem: std::borrow::Cow<'a, str>,
    x: f32,
    time: Option<(String, f32)>,
    badge: Option<(String, f32)>,
}

/// 标题绘制与悬停提示共用截断结果。窄栏优先保留标题和扩展名。
pub(in crate::view) fn card_title<'a>(
    app: &App,
    frame: &mut Frame<'_>,
    item: &'a FlatNoteItem,
) -> CardTitle<'a> {
    let tree = app.layout.tree;
    let x = tree.x + TEXT_INSET + if item.pinned { 15. } else { 0. };
    let mut room = (tree.right() - TEXT_INSET - x).max(0.);
    let badge = (!item.ext.is_empty()
        && !(app.hide_markdown_ext() && plinth_preview::markdown::is_markdown(&item.path)))
    .then(|| {
        let ext = item.ext.trim_start_matches('.').to_ascii_uppercase();
        let width = frame.measure(FontKind::Ui, BADGE_SIZE, &ext) + 8.;
        (ext, width)
    })
    .filter(|(_, width)| room >= width + 26.);
    if let Some((_, width)) = badge {
        room -= width + 6.;
    }
    let text = format_relative_time(item.modified_secs);
    let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &text);
    let time = if !text.is_empty() && room >= w + 84. {
        room -= w + 8.;
        Some((text, tree.right() - TEXT_INSET - w))
    } else {
        None
    };
    let stem = crate::layout::fit_text(&item.stem, room, false, |t| {
        frame.measure_faux(FontKind::Ui, TITLE, app.fonts.ui, t)
    });
    CardTitle {
        stem,
        x,
        time,
        badge,
    }
}

pub(super) fn draw_flat_list(app: &mut App, frame: &mut Frame<'_>) {
    app.sync_flat_notes();
    let tree = app.layout.tree;
    if tree.h <= 0.0 || tree.w <= 0.0 {
        return;
    }
    let total = app.panels.sidebar.flat_notes.items.len();
    if total == 0 {
        let msg = if app.panels.sidebar.flat_notes.loading() {
            t!("sidebar-tools-loading")
        } else {
            t!("workspace-notebook-flat-empty")
        };
        draw_empty_state(app, frame, (tree, tree), msg, None);
        return;
    }

    let view = app.flat_viewport();
    let visible = view.visible_rows(FLAT_ROW, total);
    app.request_flat_excerpts(visible.clone());

    let p = &app.palette;
    let side_bg = crate::view::workspace_sidebar_bg(app);
    let sel_style = TreeSelectionStyle::resolve(
        &app.theme.active.layout,
        app.theme_variant(),
        p,
        side_bg,
        crate::view::sidebar_backdrop_translucent(app),
    );
    let active_fill = if app.window_active() {
        sel_style.fill
    } else {
        sel_style.fill.mix(side_bg, 0.38)
    };
    let card_at = |i| view.row(i, FLAT_ROW).inset(8.0, 2.0);
    let active_path = app.editor.active().and_then(|d| d.path.as_deref());
    let hovered_index = match app.pointer.hover {
        Hover::Sidebar(SidebarHover::NotebookNav(SidebarTarget::FlatRow(i))) => Some(i),
        _ => None,
    };

    let size = app.fonts.ui;
    let small = app.fonts.ui_small;
    let text_x = tree.x + TEXT_INSET;
    let text_right = (tree.right() - TEXT_INSET).max(text_x);
    let text_w = (text_right - text_x).max(0.0);

    let selected_colors = plinth_theme::ColorPair::on(
        side_bg.over(p.frame_bg),
        active_fill,
        p.sidebar.row.selected.foreground,
    );
    let detail =
        plinth_theme::ColorPair::on(side_bg.over(p.frame_bg), active_fill, p.text_muted).foreground;
    let active_slot = active_path.and_then(|path| {
        visible
            .clone()
            .find(|&i| app.panels.sidebar.flat_notes.items[i].path == path)
    });
    if let Some(idx) = active_slot {
        let content_y = idx as f32 * FLAT_ROW;
        let mut pill = app.motion.sidebar_pill.get();
        let sheet_bit = u64::from(app.layout.sidebar.y > 0.5) << 63;
        // 与树形视图共享动画状态，切换模式时直接就位。
        let key = (total as u64) | sheet_bit | (1 << 62);
        let moving_card = pill.step_row(
            key,
            content_y,
            card_at(idx),
            app.motion_on(plinth_config::Motion::Highlight),
        );
        app.motion.sidebar_pill.set(pill);
        frame.rect_clipped(moving_card, active_fill, RADIUS_ROW, tree);
    } else {
        let mut pill = app.motion.sidebar_pill.get();
        pill.reset();
        app.motion.sidebar_pill.set(pill);
    }

    for i in visible {
        let item = &app.panels.sidebar.flat_notes.items[i];
        let row = view.row(i, FLAT_ROW);
        let selected = active_path.is_some_and(|path| path == item.path.as_path());
        let hovered = hovered_index == Some(i);
        let card = card_at(i);
        if selected {
            sidebar_focus_ring(app, frame, crate::app::Focus::Tree, card, tree);
        } else if hovered {
            frame.rect_clipped(card, p.sidebar.row.hover.background, RADIUS_ROW, tree);
        }

        let secondary = if selected {
            detail
        } else if hovered {
            p.sidebar.row.hover.foreground
        } else {
            p.text_muted
        };
        // 第 1 行：置顶标记 + 加粗标题（及非 Markdown 扩展名徽章）+ 右对齐相对时间。
        let title_row = Rect::new(text_x, row.y + 8.0, text_w, 18.0);
        let title = card_title(app, frame, item);
        if let Some((text, x)) = title.time {
            ui_text_small(frame, app, x, title_row, &text, secondary, tree);
        }
        if item.pinned {
            icons::with_emphasized(true, || {
                icons::ui(
                    frame,
                    icons::UiIcon::Pin,
                    (text_x + 5.5, title_row.y + title_row.h * 0.5),
                    11.0,
                    if selected {
                        selected_colors.foreground
                    } else {
                        p.accent
                    },
                    tree,
                );
            });
        }
        let baseline = ui_baseline(app, title_row, size);
        frame.text_faux(
            FontKind::Ui,
            TITLE,
            size,
            title.x,
            baseline,
            &title.stem,
            if selected {
                selected_colors.foreground
            } else if hovered {
                p.sidebar.row.hover.foreground
            } else {
                p.text
            },
            tree,
        );
        if let Some((ext, width)) = title.badge {
            let x = title.x + frame.measure_faux(FontKind::Ui, TITLE, size, &title.stem) + 6.;
            let chip = Rect::new(x, title_row.y + 2., width, 14.);
            frame.rect_clipped(chip, p.tint_neutral(TintTier::Subtle), 3., tree);
            caps_label(
                frame,
                app,
                BADGE_SIZE,
                (x + 4., chip),
                &ext,
                secondary,
                tree,
            );
        }

        // 第 2~3 行：子目录笔记显示「1 行摘要 + 目录」，根目录笔记显示「最多 2 行摘要」。
        let (ex0, ex1) = item
            .excerpt
            .as_ref()
            .map_or(("", ""), |ex| (ex[0].as_str(), ex[1].as_str()));
        let line2_rect = Rect::new(text_x, row.y + 29.0, text_w, 16.0);
        let line3_rect = Rect::new(text_x, row.y + 46.0, text_w, 16.0);
        let first = if ex0.is_empty() && item.excerpt.is_some() {
            t!("workspace-flat-empty-body")
        } else {
            ex0
        };
        let second = if item.folder_label.is_empty() {
            ex1
        } else {
            &item.folder_label
        };
        for (line, bounds, path, muted_dim) in [
            (first, line2_rect, false, false),
            (
                second,
                line3_rect,
                !item.folder_label.is_empty(),
                !item.folder_label.is_empty(),
            ),
        ] {
            if !line.is_empty() {
                let text = crate::view::text::fit(frame, line, small, text_w, path);
                let color = if muted_dim && !selected && !hovered {
                    p.text_dim
                } else {
                    secondary
                };
                ui_text_small(frame, app, text_x, bounds, &text, color, tree);
            }
        }
        if !selected
            && !hovered
            && active_slot != Some(i + 1)
            && hovered_index != Some(i + 1)
            && i + 1 < total
        {
            frame.rect_clipped(
                Rect::new(text_x, row.bottom() - 0.5, text_w, 1.0),
                p.chrome_border(),
                0.0,
                tree,
            );
        }
    }

    if app.panels.sidebar.flat_notes.truncated {
        let foot = Rect::new(tree.x, view.row(total, FLAT_ROW).y + 4.0, tree.w, 24.0);
        let note = t!(
            "workspace-flat-truncated",
            count = crate::app::workspace::flat_list::MAX_ITEMS
        );
        let note = ellipsize(frame, &note, small, text_w);
        let w = frame.measure(FontKind::Ui, small, &note);
        ui_text_small(
            frame,
            app,
            tree.x + (tree.w - w).max(0.0) * 0.5,
            foot,
            &note,
            p.text_dim,
            tree,
        );
    }

    draw_sidebar_scroll_edges(app, frame, view);
    draw_viewport_scrollbar(app, frame, ScrollArea::Tree, 0, view);
}
