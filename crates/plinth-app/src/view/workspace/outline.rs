//! 文件视图底部的大纲：标题行（上沿一条分隔线、箭头、「大纲」、「全部展开」「全部折叠」）和展开时
//! 当前文档的符号树。
//!
//! 标题行与提交视图的储藏一组相同：小一号的次要色字，箭头随展开的比例旋转。行的样式与文件树
//! 相同：每深一层缩进 `TREE_INDENT` 并画一条参考线，有下级的符号行首是箭头，后面是表示种类的
//! 线条图标和符号名；下级展开、收起的动画也与文件树相同。光标所在（或键盘选中）的符号铺选中的
//! 底色。可点击的位置在绘制时记入 `OutlineState::hits`。

use std::borrow::Cow;
use std::f32::consts::FRAC_PI_2;

use plinth_editor::symbols::SymbolKind;
use plinth_i18n::t;

use super::*;
use crate::app::{
    BACKLINK_ROW_H, Focus, OUTLINE_GAP, OUTLINE_TOP, OutlineEmpty, OutlineMode, OutlineTarget,
    outline_has_children,
};
use crate::icons::SymbolGlyph;
use crate::layout::tree_row_slot;
use crate::theme::{BUTTON_SMALL, TREE_INDENT};

/// 第一级箭头的中心离标题行底色左边的距离（逻辑像素），与文件树第一级目录的箭头同一列。
const ARROW: f32 = 10.0;
/// 标题文字离底色左边的距离（逻辑像素）：箭头右边再隔 10，与储藏一组的标题相同。
const TITLE: f32 = ARROW + 10.0;
/// 第一级缩进起点离列表左边的距离（逻辑像素），与文件树相同：箭头在其右 4，图标在其右 14。
const INDENT: f32 = 14.0;
/// 第一级符号名离列表左边的距离（逻辑像素），与文件树的名字同一列。
const LABEL: f32 = 48.0;

/// 绘制文件视图底部的大纲；不在文件视图时不绘制。
pub(in crate::view) fn draw_outline(app: &mut App, frame: &mut Frame<'_>) {
    let section = app.layout.outline;
    if section.h <= 0.0 {
        return;
    }
    app.sync_outline(web_time::Instant::now());
    let p = &{ app.palette };
    let clip = section.intersect(app.layout.window);
    if app.panels.sidebar.view == crate::layout::SidebarView::Outline || app.in_document_outline() {
        let in_doc = app.in_document_outline();
        let header = app.outline_header();
        let mut hits = Vec::new();
        if in_doc {
            let full_w = app.layout.outline_full_w.max(section.w);
            let progress = if full_w > 0.5 {
                (section.w / full_w).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let alpha = ((progress - 0.08) / 0.92).clamp(0.0, 1.0);
            let outline_right =
                app.config.ui_outline_side == Some(plinth_config::OutlineSide::Right);
            let content_x = if outline_right {
                section.x
            } else {
                section.right() - full_w
            };
            let content_header = Rect::new(content_x, header.y, full_w, header.h);
            let raw_list = app.outline_list();
            let content_list = Rect::new(content_x, raw_list.y, full_w, raw_list.h);
            frame.within(clip, |frame| {
                frame.with_opacity(alpha, |frame| {
                    draw_in_doc_outline_header(app, frame, content_header, clip, &mut hits);
                    if app.outline_shows_backlinks_tabs()
                        && app.panels.outline.mode == OutlineMode::Backlinks
                    {
                        draw_note_backlinks(app, frame, content_list, &mut hits);
                    } else if let Some(empty) = app.panels.outline.empty {
                        let message = match empty {
                            OutlineEmpty::NoFile => t!("workspace-notebook-outline-open"),
                            OutlineEmpty::NotText => t!("workspace-outline-unsupported"),
                            OutlineEmpty::TooLarge => t!("workspace-outline-too-large"),
                            _ => t!("workspace-notebook-outline-empty"),
                        };
                        draw_empty_state(app, frame, (content_list, content_list), message, None);
                    } else {
                        draw_note_headings(app, frame, content_list, &mut hits);
                    }
                });
            });
            hits.retain_mut(|(r, _)| {
                *r = r.intersect(clip);
                r.w > 0.0 && r.h > 0.0
            });
            app.hits.outline = hits;
            return;
        } else if app.outline_shows_backlinks_tabs() {
            let side_bg = crate::view::workspace_sidebar_bg(app);
            let track = Rect::new(
                header.x + 8.0,
                header.y + 3.0,
                (header.w - 16.0).max(0.0),
                (header.h - 6.0).max(0.0),
            );
            let gap = 2.0;
            let inner_w = (track.w - 4.0 - gap).max(0.0);
            let left_w = (inner_w * 0.5).floor();
            let right_w = (inner_w - left_w).max(0.0);
            let seg_h = (track.h - 4.0).max(0.0);
            let outline_rect = Rect::new(track.x + 2.0, track.y + 2.0, left_w, seg_h);
            let backlinks_rect =
                Rect::new(outline_rect.right() + gap, track.y + 2.0, right_w, seg_h);
            let active_rect = match app.panels.outline.mode {
                OutlineMode::Outline => outline_rect,
                OutlineMode::Backlinks => backlinks_rect,
            };
            crate::view::controls::segment_track(frame, p, track, side_bg, Some(active_rect), clip);
            let backlink_label = match app.active_backlink_count().filter(|&n| n > 0) {
                Some(n) => format!("{} ({n})", t!("workspace-backlinks-title")),
                None => t!("workspace-backlinks-title").to_owned(),
            };
            for (mode, rect, text) in [
                (
                    OutlineMode::Outline,
                    outline_rect,
                    t!("workspace-outline-title"),
                ),
                (
                    OutlineMode::Backlinks,
                    backlinks_rect,
                    backlink_label.as_str(),
                ),
            ] {
                let selected = app.panels.outline.mode == mode;
                let hovered = !selected && app.shell_hovered(rect, clip);
                let color = if selected || hovered {
                    p.text
                } else {
                    p.text_muted
                };
                let size = app.fonts.ui_small;
                let label_text = ellipsize(frame, text, size, (rect.w - 8.0).max(0.0));
                let tw = frame.measure(FontKind::Ui, size, &label_text);
                let tx = rect.x + ((rect.w - tw) * 0.5).max(4.0);
                label(
                    frame,
                    app,
                    size,
                    (tx, rect),
                    &label_text,
                    color,
                    rect.intersect(clip),
                );
                hits.push((rect.intersect(clip), OutlineTarget::Tab(mode)));
            }
        } else {
            let text = t!("workspace-outline-title");
            let semibold = plinth_render::Faux {
                bold: true,
                italic: false,
                weight: Some(600),
            };
            let tw = frame.measure_faux(FontKind::Ui, semibold, app.fonts.ui_small, text);
            let tx = (header.x + (header.w - tw) * 0.5).round();
            let baseline = ui_baseline(app, header, app.fonts.ui_small);
            frame.text_faux(
                FontKind::Ui,
                semibold,
                app.fonts.ui_small,
                tx,
                baseline,
                text,
                p.text_muted,
                clip,
            );
        }
        let list = app.outline_list();
        if app.outline_shows_backlinks_tabs() && app.panels.outline.mode == OutlineMode::Backlinks {
            draw_note_backlinks(app, frame, list, &mut hits);
        } else if let Some(empty) = app.panels.outline.empty {
            let message = match empty {
                OutlineEmpty::NoFile => t!("workspace-notebook-outline-open"),
                OutlineEmpty::NotText => t!("workspace-outline-unsupported"),
                OutlineEmpty::TooLarge => t!("workspace-outline-too-large"),
                _ => t!("workspace-notebook-outline-empty"),
            };
            draw_empty_state(app, frame, (list, list), message, None);
        } else {
            draw_note_headings(app, frame, list, &mut hits);
        }
        app.hits.outline = hits;
        return;
    }
    app.reveal_outline_current();
    // 文件树滚到底时最后几行延伸到大纲下方：先铺侧栏底色遮住它们，再画分隔线。
    if crate::view::sidebar_backdrop_translucent(app) {
        frame.clear_rect_clipped(section, crate::view::sidebar_vibrancy_tint(app), clip);
    } else {
        frame.rect_clipped(section, crate::view::workspace_sidebar_bg(app), 0.0, clip);
    }
    frame.rect_clipped(
        Rect::new(section.x, section.y, section.w, 1.0),
        p.separator,
        0.0,
        clip,
    );
    let mut hits = Vec::new();

    let header = app.outline_header();
    let band = Rect::new(
        header.x + 8.0,
        header.y + OUTLINE_TOP,
        (header.w - 16.0).max(0.0),
        (header.h - OUTLINE_TOP - OUTLINE_GAP).max(0.0),
    );
    let fold = (app.panels.outline.open && !app.panels.outline.items.is_empty()).then(|| {
        let y = band.y + (band.h - BUTTON_SMALL) / 2.0;
        Rect::new(band.right() - BUTTON_SMALL, y, BUTTON_SMALL, BUTTON_SMALL)
    });
    if let Some(button) = fold {
        draw_fold_all(app, frame, button, clip);
        hits.push((button, OutlineTarget::FoldAll));
    }
    let hovered = app
        .shell_pointer_in(clip)
        .is_some_and(|(px, py)| band.contains(px, py) && fold.is_none_or(|f| !f.contains(px, py)));
    if hovered {
        let shade = Rect::new(band.x, band.y + 1.0, band.w, band.h - 2.0);
        frame.rect_clipped(shade, p.hover, RADIUS_ROW, clip);
    }
    let cy = band.y + band.h / 2.0;
    // 箭头随展开的进度从朝右转到朝下。
    let open = f32::from(u8::from(app.panels.outline.open));
    let share = app.panels.outline.motion.map_or(open, |(_, clock)| {
        let progress = clock.progress();
        if app.panels.outline.open {
            progress
        } else {
            1.0 - progress
        }
    });
    let turned = share * FRAC_PI_2;
    icons::chevron_turned(frame, (band.x + ARROW, cy), 6.0, turned, p.text_dim, clip);
    let title = t!("workspace-outline-title");
    let size = app.fonts.ui_small;
    label(
        frame,
        app,
        size,
        (band.x + TITLE, band),
        title,
        p.text_muted,
        clip,
    );
    hits.push((band, OutlineTarget::Header));

    let list = app.outline_list();
    if list.h > 0.0 {
        if let Some(empty) = app.panels.outline.empty {
            let title = match empty {
                OutlineEmpty::NoFile => t!("workspace-outline-no-file"),
                OutlineEmpty::NotText => t!("workspace-outline-unsupported"),
                OutlineEmpty::TooLarge => t!("workspace-outline-too-large"),
                OutlineEmpty::NoSymbols => t!("workspace-outline-no-symbols"),
                OutlineEmpty::Reading => t!("workspace-outline-reading"),
                OutlineEmpty::NoBookmarks => t!("workspace-outline-no-bookmarks"),
                OutlineEmpty::NoContents => t!("workspace-outline-no-contents"),
            };
            // 说明在列表里上下、左右居中：大纲高度可以拖动，居中参照列表本身。
            draw_empty_state(app, frame, (list, list), title, None);
        } else {
            draw_rows(app, frame, list, &mut hits);
        }
    }
    app.hits.outline = hits;
}

fn draw_note_headings(
    app: &mut App,
    frame: &mut Frame<'_>,
    list: Rect,
    hits: &mut Vec<(Rect, OutlineTarget)>,
) {
    use crate::app::workspace::outline::{HeadingLayout, HeadingRow};
    let size = app.fonts.ui;
    let small = app.fonts.ui_small;
    let line_height = (size * 1.5).ceil();
    let semibold = plinth_render::Faux {
        bold: true,
        italic: false,
        weight: Some(600),
    };
    let heading_style = |heading: u8, depth: usize| -> (f32, Option<plinth_render::Faux>) {
        if heading == 1 || (heading == 0 && depth == 0) {
            (size, Some(semibold))
        } else if heading == 2 || (heading == 0 && depth == 1) {
            ((size - 0.5).max(11.0), None)
        } else {
            (small, None)
        }
    };
    let in_doc = app.in_document_outline();
    let outline = &mut app.panels.outline;
    if outline
        .heading_layout
        .as_ref()
        .is_none_or(|l| l.width != list.w || l.size != size)
    {
        let mut top = if in_doc { 8.0 } else { 4.0 };
        let rows = outline
            .items
            .iter()
            .map(|item| {
                let depth = item.depth.min(5);
                let inset = 16.0 + depth as f32 * 13.0;
                let width = (list.w - inset - 16.0).max(1.0);
                let (font_size, faux) = heading_style(item.heading, item.depth);
                let lines: Vec<_> = crate::layout::wrap_text(&item.name, width, |s| match faux {
                    Some(f) => frame.measure_faux(FontKind::Ui, f, font_size, s),
                    None => frame.measure(FontKind::Ui, font_size, s),
                })
                .into_iter()
                .map(str::to_owned)
                .collect();
                let height = lines.len().max(1) as f32 * line_height + 7.0;
                let row = HeadingRow {
                    inset,
                    top,
                    height,
                    lines,
                };
                top += height;
                row
            })
            .collect();
        outline.heading_layout = Some(HeadingLayout {
            width: list.w,
            size,
            height: top + 12.0,
            rows,
        });
    }
    app.reveal_outline_current();
    let max = app.outline_max_scroll();
    app.panels.outline.scroll = app.panels.outline.scroll.clamp(0.0, max);
    let scroll = drawn_scroll(app.panels.outline.scroll);
    let layout = app.panels.outline.heading_layout.as_ref().unwrap();
    let active = app.outline_highlight(&app.outline_rows());
    let first = layout
        .rows
        .partition_point(|row| row.top + row.height <= scroll);
    let p = &app.palette;
    let items = &app.panels.outline.items;
    let guide_color = p.outline_guide(false);
    let focused = app.focus == Focus::Outline;
    let side_bg = if app.in_document_outline() {
        p.editor_bg
    } else {
        crate::view::workspace_sidebar_bg(app)
    };
    for (i, row) in layout.rows.iter().enumerate().skip(first) {
        let y = list.y + row.top - scroll;
        if y >= list.bottom() {
            break;
        }
        let item = &items[i];
        let band = Rect::new(list.x + 8.0, y, (list.w - 16.0).max(0.0), row.height);
        let pill = band.inset(0.0, 1.0);
        let selected = active == Some(i);
        let hovered = app.shell_hovered(pill, list);

        // 侧栏模式下保留轻量竖向缩进引导线；页内目录更清爽，避免引导线穿过蓝色高亮条。
        if !in_doc {
            for level in 0..item.depth.min(5) {
                let gx = (list.x + 17.0 + level as f32 * 13.0).round();
                if gx >= list.x && gx < list.right() {
                    let is_first = i == 0 || items[i - 1].depth <= level;
                    let is_last = i + 1 >= items.len() || items[i + 1].depth <= level;
                    let g_top = y + if is_first { 4.0 } else { 0.0 };
                    let g_bottom = y + row.height - if is_last { 4.0 } else { 0.0 };
                    if g_bottom > g_top {
                        frame.rect_clipped(
                            Rect::new(gx, g_top, 1.0, g_bottom - g_top),
                            guide_color,
                            0.0,
                            list,
                        );
                    }
                }
            }
        }

        if selected {
            if app.in_document_outline() {
                frame.rect_clipped(
                    pill,
                    over(side_bg, p.accent.alpha(if p.dark { 0.14 } else { 0.08 })),
                    5.0,
                    list,
                );
                let bar_h = (pill.h - 10.0).max(0.0);
                frame.rect_clipped(
                    Rect::new(pill.x + 2.0, pill.y + 5.0, 2.5, bar_h),
                    p.accent,
                    1.25,
                    list,
                );
            } else {
                let fill = if crate::view::sidebar_backdrop_translucent(app) {
                    p.sidebar_selected()
                } else {
                    over(side_bg, p.sidebar_selected())
                };
                frame.rect_clipped(pill, fill, 5.0, list);
                if focused {
                    let ring = pill.inset(0.625, 0.625);
                    let outline_path =
                        icons::rounded_outline(ring.x, ring.y, ring.w, ring.h, 4.375);
                    let border = p.outline_guide(true);
                    frame.stroke(&outline_path, 1.25, border, list);
                }
            }
        } else if hovered {
            let fill =
                if !app.in_document_outline() && crate::view::sidebar_backdrop_translucent(app) {
                    p.tab_strip_hover()
                } else {
                    over(side_bg, p.tab_strip_hover())
                };
            frame.rect_clipped(pill, fill, 5.0, list);
        }

        let x = list.x + row.inset;
        let (font_size, base_faux) = heading_style(item.heading, item.depth);
        let faux = if selected { Some(semibold) } else { base_faux };
        let color = if selected && app.in_document_outline() {
            p.accent
        } else if selected || hovered || item.heading == 1 || item.depth == 0 {
            p.text
        } else if item.heading == 2 || item.depth == 1 {
            p.text.alpha(0.86)
        } else {
            p.text_muted
        };
        for (line_no, line) in row.lines.iter().enumerate() {
            let line_y = y + 3.5 + line_no as f32 * line_height;
            let r = Rect::new(x, line_y, (list.right() - x - 12.0).max(0.0), line_height);
            match faux {
                Some(f) => {
                    frame.text_faux(
                        FontKind::Ui,
                        f,
                        font_size,
                        x,
                        ui_baseline(app, r, font_size),
                        line,
                        color,
                        list,
                    );
                }
                None => {
                    label(frame, app, font_size, (x, r), line, color, list);
                }
            }
        }
        hits.push((pill.intersect(list), OutlineTarget::Row(i)));
    }
    draw_scrollbar(
        app,
        frame,
        ScrollArea::Outline,
        0,
        list,
        app.panels.outline.scroll,
        layout.height,
    );
}

/// 绘制 `ArcMD` 风格的页内目录顶栏：与收起态浮动按钮完全对齐的 `«` 收起键 + 无边框轻量切换标签。
fn draw_in_doc_outline_header(
    app: &App,
    frame: &mut Frame<'_>,
    header: Rect,
    clip: Rect,
    hits: &mut Vec<(Rect, OutlineTarget)>,
) {
    let p = &app.palette;
    let outline_right = app.config.ui_outline_side == Some(plinth_config::OutlineSide::Right);
    let btn_x = if outline_right {
        (header.right() - 40.0).max(header.x)
    } else {
        header.x + 12.0
    };
    let btn = Rect::new(btn_x, header.y + 10.0, 28.0, 28.0);
    let close_hovered = app.shell_hovered(btn, clip);
    draw_button(frame, p, btn, clip, close_hovered, false);
    let close_color = if close_hovered {
        p.text
    } else {
        p.chrome_icon()
    };
    let c = center(btn);
    let dir = if outline_right {
        icons::Direction::Right
    } else {
        icons::Direction::Left
    };
    icons::chevron(frame, (c.0 - 2.75, c.1), 6.0, dir, close_color, clip);
    icons::chevron(frame, (c.0 + 2.75, c.1), 6.0, dir, close_color, clip);
    hits.push((btn.intersect(clip), OutlineTarget::Close));

    if !app.outline_shows_backlinks_tabs() {
        return;
    }

    let size = app.fonts.ui_small;
    let semibold = plinth_render::Faux {
        bold: true,
        italic: false,
        weight: Some(600),
    };
    let backlink_label = match app.active_backlink_count().filter(|&n| n > 0) {
        Some(n) => format!("{} ({n})", t!("workspace-backlinks-title")),
        None => t!("workspace-backlinks-title").to_owned(),
    };
    let tabs = [
        (OutlineMode::Outline, t!("workspace-outline-title")),
        (OutlineMode::Backlinks, backlink_label.as_str()),
    ];
    let avail_x = if outline_right {
        header.x + 10.0
    } else {
        btn.right() + 6.0
    };
    let avail_right = if outline_right {
        (btn.x - 6.0).max(avail_x)
    } else {
        (header.right() - 8.0).max(avail_x)
    };
    let avail_w = (avail_right - avail_x).max(0.0);
    if avail_w < 20.0 {
        return;
    }
    let gap = 4.0;
    let max_pill_w = ((avail_w - gap) * 0.62).max(16.0);
    let w0 = (frame.measure_faux(FontKind::Ui, semibold, size, tabs[0].1) + 14.0).min(max_pill_w);
    let rem_w = (avail_w - w0 - gap).max(0.0);
    let w1 = (frame.measure_faux(FontKind::Ui, semibold, size, tabs[1].1) + 14.0).min(rem_w);
    let pill_y = btn.y + 2.0;
    let pill_h = 24.0;
    let rects = [
        Rect::new(avail_x, pill_y, w0, pill_h),
        Rect::new(avail_x + w0 + gap, pill_y, w1, pill_h),
    ];

    for ((mode, text), rect) in tabs.into_iter().zip(rects) {
        if rect.w < 12.0 {
            continue;
        }
        let selected = app.panels.outline.mode == mode;
        let hovered = !selected && app.shell_hovered(rect, clip);
        if selected {
            frame.rect_clipped(
                rect,
                over(
                    p.editor_bg,
                    p.accent.alpha(if p.dark { 0.14 } else { 0.09 }),
                ),
                5.0,
                clip,
            );
        } else if hovered {
            frame.rect_clipped(rect, over(p.editor_bg, p.tab_strip_hover()), 5.0, clip);
        }
        let color = if selected {
            p.accent
        } else if hovered {
            p.text_muted
        } else {
            p.text_dim
        };
        let label_text = ellipsize(frame, text, size, (rect.w - 10.0).max(0.0));
        let tw = if selected {
            frame.measure_faux(FontKind::Ui, semibold, size, &label_text)
        } else {
            frame.measure(FontKind::Ui, size, &label_text)
        };
        let tx = rect.x + ((rect.w - tw) * 0.5).max(5.0);
        if selected {
            let baseline = ui_baseline(app, rect, size);
            frame.text_faux(
                FontKind::Ui,
                semibold,
                size,
                tx,
                baseline,
                &label_text,
                color,
                rect.intersect(clip),
            );
        } else {
            label(
                frame,
                app,
                size,
                (tx, rect),
                &label_text,
                color,
                rect.intersect(clip),
            );
        }
        hits.push((rect.intersect(clip), OutlineTarget::Tab(mode)));
    }
}

/// 绘制侧栏反向链接标签页里的来链列表，记录每行点击区域并同步滚动条。
fn draw_note_backlinks(
    app: &mut App,
    frame: &mut Frame<'_>,
    list: Rect,
    hits: &mut Vec<(Rect, OutlineTarget)>,
) {
    if list.w <= 0.0 || list.h <= 0.0 {
        return;
    }
    if app.panels.outline.empty == Some(OutlineEmpty::NoFile) {
        draw_empty_state(
            app,
            frame,
            (list, list),
            t!("workspace-notebook-outline-open"),
            None,
        );
        return;
    }
    if app.note_links.index.is_none() {
        draw_empty_state(
            app,
            frame,
            (list, list),
            t!("workspace-note-links-loading"),
            None,
        );
        return;
    }
    if app.panels.outline.backlinks.is_empty() {
        draw_empty_state(
            app,
            frame,
            (list, list),
            t!("workspace-backlinks-empty"),
            None,
        );
        return;
    }

    let p = &app.palette;
    let side_bg = if app.in_document_outline() {
        p.editor_bg
    } else {
        crate::view::workspace_sidebar_bg(app)
    };
    let total_height = app.panels.outline.backlinks.len() as f32 * BACKLINK_ROW_H;
    let scroll = app.panels.outline.scroll;
    for i in 0..app.panels.outline.backlinks.len() {
        let y = list.y + i as f32 * BACKLINK_ROW_H - scroll;
        if y + BACKLINK_ROW_H <= list.y {
            continue;
        }
        if y >= list.bottom() {
            break;
        }
        let pill = Rect::new(
            list.x + 6.0,
            y + 1.0,
            (list.w - 12.0).max(0.0),
            BACKLINK_ROW_H - 2.0,
        );
        let hovered = app.shell_hovered(pill, list);
        if hovered {
            frame.rect_clipped(pill, over(side_bg, p.tab_strip_hover()), 5.0, list);
        }
        let entry = &app.panels.outline.backlinks[i];
        let mut title_right = pill.right() - 8.0;
        if entry.count > 1 {
            let count_text = entry.count.to_string();
            let cw = frame.measure(FontKind::Ui, app.fonts.ui_small, &count_text);
            let badge_w = cw + 10.0;
            let badge_h = 16.0;
            let badge_rect = Rect::new(title_right - badge_w, pill.y + 5.0, badge_w, badge_h);
            frame.rect_clipped(badge_rect, p.hover, 4.0, list);
            label(
                frame,
                app,
                app.fonts.ui_small,
                (badge_rect.x + 5.0, badge_rect),
                &count_text,
                p.text_dim,
                list,
            );
            title_right = badge_rect.x - 6.0;
        }
        let text_x = pill.x + 8.0;
        let title_room = (title_right - text_x).max(0.0);
        let title = ellipsize(frame, &entry.title, app.fonts.ui, title_room);
        let sub_text = if entry.folder.is_empty() {
            "/"
        } else {
            entry.folder.as_str()
        };
        let title_rect = Rect::new(text_x, pill.y + 4.0, title_room, 18.0);
        label(
            frame,
            app,
            app.fonts.ui,
            (text_x, title_rect),
            &title,
            p.text,
            list,
        );
        let sub_room = (pill.right() - 8.0 - text_x).max(0.0);
        let folder = ellipsize(frame, sub_text, app.fonts.ui_small, sub_room);
        let sub_rect = Rect::new(text_x, pill.y + 21.0, sub_room, 14.0);
        label(
            frame,
            app,
            app.fonts.ui_small,
            (text_x, sub_rect),
            &folder,
            p.text_dim,
            list,
        );
        hits.push((pill.intersect(list), OutlineTarget::Backlink(i)));
    }
    draw_scrollbar(
        app,
        frame,
        ScrollArea::Outline,
        0,
        list,
        scroll,
        total_height,
    );
}

/// 绘制标题行右端的「全部折叠」（有展开着的符号时）或「全部展开」按钮。
fn draw_fold_all(app: &App, frame: &mut Frame<'_>, button: Rect, clip: Rect) {
    let p = &app.palette;
    let hovered = app.shell_hovered(button, clip);
    draw_button(frame, p, button, clip, hovered, false);
    let color = if hovered { p.text } else { p.text_muted };
    if app.outline_any_expanded() {
        icons::collapse_all(frame, center(button), color, clip);
    } else {
        icons::expand_all(frame, center(button), color, clip);
    }
}

/// 绘制列表中露出的各行，并记下每行和行首箭头的位置。
///
/// 每行的几何与文件树相同（缩进、参考线、箭头、图标和名字各列对齐，见 `draw_tree_entry`）；
/// 下级正在展开或收起时按 [`tree_row_slot`] 排布：那一段只露出一部分，下面的行随之移动。
fn draw_rows(
    app: &mut App,
    frame: &mut Frame<'_>,
    list: Rect,
    hits: &mut Vec<(Rect, OutlineTarget)>,
) {
    let p = &app.palette;
    let layout = app.outline_layout();
    let rows = &layout.rows;
    let content = (rows.len() + 1) as f32 * TREE_ROW - layout.hidden;
    let scroll = app
        .panels
        .outline
        .scroll
        .clamp(0.0, (content - list.h).max(0.0));
    app.panels.outline.scroll = scroll;
    let scroll = drawn_scroll(scroll);
    let highlight = app.outline_highlight(&app.outline_rows());
    let focused = app.focus == Focus::Outline;
    let items = &app.panels.outline.items;
    let pages = matches!(app.panels.outline.kind, crate::app::OutlineKind::Pages(_));
    let first = (scroll / TREE_ROW).floor().max(0.0) as usize;
    let shown =
        (list.h / TREE_ROW).ceil() as usize + 1 + (layout.hidden / TREE_ROW).ceil() as usize;
    for (v, &i) in rows.iter().enumerate().skip(first).take(shown) {
        let (row, clip) = tree_row_slot(list, scroll, v, layout.block, layout.hidden);
        if row.bottom() <= clip.y || row.y >= clip.bottom() {
            continue;
        }
        let symbol = &items[i];
        let pill = Rect::new(
            row.x + 8.0,
            row.y + 1.0,
            (row.w - 16.0).max(0.0),
            row.h - 2.0,
        );
        let hovered = app.shell_hovered(pill, clip);
        if let Some(color) = row_color(p, highlight == Some(i), focused, hovered) {
            frame.rect_clipped(pill, color, RADIUS_ROW, clip);
        }

        let indent = row.x + INDENT;
        let cy = icon_center_y(app, row, app.fonts.ui);
        // 缩进参考线：每级一条，位于上级箭头的正下方，相邻行的参考线连成竖线。
        for level in 0..symbol.depth {
            let x = (indent + level as f32 * TREE_INDENT + 4.0).round();
            frame.rect_clipped(Rect::new(x, row.y, 1.0, row.h), p.indent_guide, 0.0, clip);
        }
        let x = indent + symbol.depth as f32 * TREE_INDENT;
        // 箭头在行内，先于整行记下：命中时按记下的先后取第一个。
        let band = pill.intersect(clip);
        if outline_has_children(items, i) {
            let open = match layout.turning {
                Some((turning, share)) if turning == i => share,
                _ if app.outline_collapsed(i) => 0.0,
                _ => 1.0,
            };
            let arrow = Rect::new(x - 4.0, band.y, 16.0, band.h).intersect(band);
            let arrow_hovered = app.shell_hovered(arrow, clip);
            let color = if arrow_hovered { p.text } else { p.text_dim };
            icons::chevron_turned(frame, (x + 4.0, cy), 6.0, open * FRAC_PI_2, color, clip);
            hits.push((arrow, OutlineTarget::Arrow(i)));
        }
        let (glyph, color) = symbol_look(p, symbol.kind);
        icons::with_emphasized(highlight == Some(i), || {
            icons::symbol(frame, (x + 14.0 + 1.5, cy - 7.5), glyph, color, clip);
        });

        let label_x = row.x + LABEL + symbol.depth as f32 * TREE_INDENT;
        let mut right = row.right() - 12.0;
        // PDF 的书签在行尾用小一号的次要色写出页码（从 1 起），名字让出这一段。
        if pages && symbol.line != usize::MAX {
            let number = (symbol.line + 1).to_string();
            let size = app.fonts.ui_small;
            let x = right - frame.measure(FontKind::Ui, size, &number);
            label(frame, app, size, (x, row), &number, p.text_muted, clip);
            right = x - 8.0;
        }
        let room = (right - label_x).max(0.0);
        // Markdown 标题照原文写出 `#`，一眼看出级别。
        let marks = "#".repeat(usize::from(symbol.heading));
        let label = if marks.is_empty() {
            Cow::Borrowed(symbol.name.as_str())
        } else {
            Cow::Owned(format!("{marks} {}", symbol.name))
        };
        let name = ellipsize(frame, &label, app.fonts.ui, room);
        ui_text(frame, app, label_x, row, &name, p.text, clip);
        hits.push((band, OutlineTarget::Row(i)));
    }
    let scroll = app.panels.outline.scroll;
    draw_scrollbar(app, frame, ScrollArea::Outline, 0, list, scroll, content);
}

/// 返回符号种类的图标和颜色。
///
/// 颜色取语法高亮的颜色（函数用函数色、类型用内建类型色……），与编辑区里同类名字的颜色一致；
/// 标题和小节不是代码里的名字，用次要色。
fn symbol_look(p: &Palette, kind: SymbolKind) -> (SymbolGlyph, Color) {
    match kind {
        SymbolKind::Function | SymbolKind::Method => (SymbolGlyph::Cube, p.syntax_function),
        SymbolKind::Type => (SymbolGlyph::Card, p.syntax_builtin),
        SymbolKind::Module => (SymbolGlyph::Braces, p.syntax_keyword),
        SymbolKind::Variable => (SymbolGlyph::Field, p.syntax_property),
        SymbolKind::Heading => (SymbolGlyph::Text, p.text_muted),
        SymbolKind::Section => (SymbolGlyph::Brackets, p.text_muted),
    }
}
