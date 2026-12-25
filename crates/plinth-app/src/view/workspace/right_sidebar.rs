//! 右侧边栏与内置「文档信息」面板（基于 `plinth-cpui` 声明式布局与命中测试）。

use plinth_core::Lines;
use plinth_cpui::{
    HitMap, Node, box_, custom_tinted, divider, hstack, render_with_input, spacer, text, vstack,
};
use plinth_i18n::t;
use plinth_render::{Frame, Rect};

use super::*;
use crate::app::workspace::right_sidebar::{RightPanelId, RightSidebarHit};
use crate::icons::UiIcon;

const HEADER_PAD_X: f32 = 10.0;
const BODY_PAD_X: f32 = 12.0;
const BODY_PAD_Y: f32 = 10.0;
const SECTION_GAP: f32 = 14.0;
const ROW_H: f32 = 24.0;

/// 绘制顶栏右上角的右侧边栏开关按钮（与左侧栏按钮对称）。
pub(in crate::view) fn draw_right_sidebar_button(app: &App, frame: &mut Frame<'_>) {
    if !app.right_sidebar_button_shown() {
        return;
    }
    let button = app.layout.right_sidebar_button;
    if button.w <= 0.0 || button.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let open = app.right_sidebar_open();
    let sheet_open = !open && app.panels.right_sidebar.peek;
    let hovered = app.shell_hovered(button, app.layout.window);
    draw_button(
        frame,
        p,
        button,
        app.layout.window,
        ButtonState {
            hovered,
            active: sheet_open,
        },
    );
    let color = if hovered || sheet_open {
        p.text
    } else if app.writing_workspace() {
        p.chrome_icon()
    } else {
        p.text_muted
    };
    icons::right_sidebar(frame, center(button), open || sheet_open, color, button);
}

/// 绘制右侧边栏外壳（顶栏面板切换 + 关闭按钮）及当前激活的面板内容。
pub(in crate::view) fn draw_right_sidebar(app: &mut App, frame: &mut Frame<'_>) {
    let sidebar = app.layout.right_sidebar;
    let header = app.layout.right_sidebar_header;
    let body = app.layout.right_sidebar_body;
    if sidebar.w <= 0.0 || sidebar.h <= 0.0 {
        return;
    }
    let p = app.palette.clone();
    let translucent = sidebar_backdrop_translucent(app);
    let floating = app.panels.right_sidebar.peek && !app.right_sidebar_open();
    if !floating && !translucent && app.layout.card.w <= 0.0 {
        frame.rect(sidebar, workspace_sidebar_bg(app));
    }
    if !floating && (app.layout.card.w <= 0.0 || app.layout.card_radius <= 0.25) {
        frame.rect(
            Rect::new(sidebar.x, sidebar.y, 1.0, sidebar.h),
            p.chrome_border(),
        );
    }

    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    let mut all_hits = HitMap::new();

    // 顶栏（面板标签 + 关闭按钮）
    if header.w > 0.0 && header.h > 0.0 {
        let header_input = app.shell_ui_input_in(header);
        let header_node = build_header_node(app, &p);
        let header_hits = frame.within(sidebar, |frame| {
            render_with_input(frame, basis, header, header_node, header_input)
        });
        for (rect, hit) in header_hits.into_entries() {
            all_hits.push(rect, hit);
        }
        if !floating {
            frame.rect_clipped(
                Rect::new(
                    header.x + HEADER_PAD_X,
                    header.bottom() - 1.0,
                    (header.w - HEADER_PAD_X * 2.0).max(0.0),
                    1.0,
                ),
                p.chrome_border().alpha(0.6),
                0.0,
                sidebar,
            );
        }
    }

    // 内容区（交由当前面板自由排版，预留完整 `body` 矩形以适配未来的消息流+输入框）
    if body.w > 0.0 && body.h > 0.0 {
        match app.panels.right_sidebar.active {
            RightPanelId::Info => {
                draw_info_panel(app, frame, body, &p, basis, &mut all_hits);
            }
        }
    }

    app.hits.right_sidebar = all_hits;
}

fn build_header_node<'a>(app: &'a App, p: &'a Palette) -> Node<'a, RightSidebarHit> {
    let active = app.panels.right_sidebar.active;
    let size = app.fonts.ui;
    let hover = p.controls().ghost.hover;
    let selected_bg = p.sidebar.search.normal.background;

    let mut left = hstack().gap(4.0).items_center().flex_1().min_w(0.0);
    if RightPanelId::ALL.len() == 1 {
        let icon = active.icon();
        left = left
            .child(
                custom_tinted((15.0, 15.0), p.text_muted, move |f, r, c, color| {
                    icons::ui(f, icon, center(r), 14.0, color, c);
                })
                .flex_shrink(0.0),
            )
            .child(
                text(active.label())
                    .text_size(size)
                    .color(p.text)
                    .flex_1()
                    .min_w(0.0),
            );
    } else {
        for &panel in RightPanelId::ALL {
            let is_active = panel == active;
            let icon = panel.icon();
            let fg = if is_active { p.text } else { p.text_muted };
            let mut tab = hstack()
                .h(BUTTON_SMALL)
                .px(8.0)
                .gap(4.0)
                .items_center()
                .rounded(p.control_radius)
                .hit(RightSidebarHit::Tab(panel))
                .hover(move |s| s.colors(hover))
                .child(
                    custom_tinted((13.0, 13.0), fg, move |f, r, c, color| {
                        icons::ui_variant(f, icon, center(r), 13.0, is_active, color, c);
                    })
                    .flex_shrink(0.0),
                )
                .child(text(panel.label()).text_size(app.fonts.ui_small).color(fg));
            if is_active {
                tab = tab.bg(selected_bg);
            }
            left = left.child(tab);
        }
    }

    let close_btn = custom_tinted(
        (BUTTON_SMALL, BUTTON_SMALL),
        p.text_muted,
        |f, r, c, color| {
            icons::close(f, center(r), 8.5, color, c);
        },
    )
    .rounded(p.control_radius)
    .flex_shrink(0.0)
    .hit(RightSidebarHit::Close)
    .hover(move |s| s.colors(hover));

    hstack()
        .w_full()
        .h_full()
        .px(HEADER_PAD_X)
        .gap(6.0)
        .items_center()
        .child(left)
        .child(close_btn)
}

fn draw_info_panel(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    p: &Palette,
    basis: plinth_cpui::TextBasis,
    all_hits: &mut HitMap<RightSidebarHit>,
) {
    let has_doc = app.editor.active().is_some();
    if !has_doc {
        let empty: Node<'_, RightSidebarHit> =
            vstack().w_full().px(BODY_PAD_X).py(BODY_PAD_Y + 8.0).child(
                text(t!("workspace-right-info-empty"))
                    .text_size(app.fonts.ui_small)
                    .color(p.text_dim),
            );
        let layout = plinth_cpui::layout(frame, basis, (Some(body.w), None), empty);
        app.panels.right_sidebar.content_h = layout.root_size().1;
        drop(layout.paint_with_input(frame, (body.x, body.y), body, app.shell_ui_input_in(body)));
        return;
    }

    // 触发 Markdown 后台字数统计（若尚未就绪）。
    let is_markdown = app
        .editor
        .active()
        .is_some_and(|d| d.preview_kind() == Some(plinth_editor::PreviewKind::Markdown));
    if is_markdown {
        app.track_words();
    }

    let doc_path = app
        .editor
        .active()
        .and_then(|d| d.path.as_deref())
        .map(std::path::Path::to_path_buf);
    let (created_date, modified_date) = app.active_file_dates(doc_path.as_deref());
    let word_count = app.word_count();
    let read_words = app.read_word_count();
    let heading_count = is_markdown.then_some(app.panels.outline.items.len());
    // 只读已有索引，不在信息面板打开时强行扫描整个笔记库。
    let backlink_count = if is_markdown {
        app.active_backlink_count()
    } else {
        None
    };

    let (title, status_label, status_color, path_label, stats, details) = {
        let Some(doc) = app.editor.active() else {
            return;
        };
        let raw_name = doc.name();
        let title = app.note_display_name(&raw_name).to_owned();
        let (status_label, status_color) = if doc.readonly_reason().is_some() {
            (t!("workspace-status-readonly").to_owned(), p.text_muted)
        } else if doc.is_dirty() {
            (
                t!("workspace-status-save-unsaved-title").to_owned(),
                p.modified_dot,
            )
        } else if doc.path.is_none() {
            (t!("workspace-status-unsaved").to_owned(), p.text_dim)
        } else {
            (t!("workspace-status-saved").to_owned(), p.text_muted)
        };
        let path_label = doc.path.as_deref().map(|path| {
            if let Some(root) = app.editor.root()
                && let Ok(rel) = path.strip_prefix(root)
            {
                return rel.to_string_lossy().into_owned();
            }
            app.workspace_path_label(path)
        });

        let mut stats: Vec<(String, String)> = Vec::new();
        if let Some((total, selected)) = word_count {
            let value = if selected > 0 {
                format!("{total} ({selected})")
            } else {
                total.to_string()
            };
            stats.push((t!("workspace-right-info-words").to_owned(), value));
        }
        if let Some(words) = read_words {
            let mins = crate::app::status::words::reading_minutes(words);
            stats.push((
                t!("workspace-right-info-reading-time").to_owned(),
                t!("workspace-right-info-minutes", count = mins),
            ));
        }
        if doc.shows_text() || doc.holds_file_text() {
            stats.push((
                t!("workspace-right-info-lines").to_owned(),
                doc.text().line_count().to_string(),
            ));
        }
        if let Some(count) = heading_count.filter(|&c| c > 0) {
            stats.push((
                t!("workspace-right-info-headings").to_owned(),
                count.to_string(),
            ));
        }
        if let Some(count) = backlink_count {
            stats.push((
                t!("workspace-right-info-backlinks").to_owned(),
                count.to_string(),
            ));
        }

        let mut details: Vec<(String, String)> = Vec::new();
        if doc.holds_file_text() {
            details.push((
                t!("workspace-right-info-encoding").to_owned(),
                format!("{} · {}", doc.encoding.label(), doc.line_ending.label()),
            ));
            let bytes = doc.text().rope().map_or(0, |r| r.len_bytes());
            details.push((
                t!("workspace-right-info-size").to_owned(),
                format_bytes(bytes),
            ));
        }
        if let Some(created) = created_date {
            details.push((t!("workspace-status-created").to_owned(), created));
        }
        if let Some(modified) = modified_date {
            details.push((t!("workspace-status-modified").to_owned(), modified));
        }
        (
            title,
            status_label,
            status_color,
            path_label,
            stats,
            details,
        )
    };

    let size = app.fonts.ui;
    let small = app.fonts.ui_small;
    let hover = p.controls().ghost.hover;
    let border = p.chrome_border().alpha(0.6);

    let mut content = vstack()
        .w_full()
        .px(BODY_PAD_X)
        .py(BODY_PAD_Y)
        .gap(SECTION_GAP);

    // 标题、状态与路径操作
    let mut heading_group = vstack()
        .w_full()
        .gap(4.0)
        .child(text(title).text_size(size).color(p.text))
        .child(
            hstack()
                .gap(6.0)
                .items_center()
                .child(text(status_label).text_size(small).color(status_color)),
        );
    if let Some(path_text) = path_label {
        let copy_btn = icon_action_btn(UiIcon::Copy, p, hover, RightSidebarHit::CopyPath);
        let reveal_btn = icon_action_btn(UiIcon::FolderOpen, p, hover, RightSidebarHit::RevealFile);
        heading_group = heading_group.child(
            hstack()
                .w_full()
                .gap(4.0)
                .items_center()
                .child(
                    text(path_text)
                        .text_size(small)
                        .color(p.text_dim)
                        .flex_1()
                        .min_w(0.0),
                )
                .child(copy_btn)
                .child(reveal_btn),
        );
    }
    content = content.child(heading_group);

    // 统计分组
    if !stats.is_empty() {
        content = content.child(divider(border)).child(build_kv_section(
            t!("workspace-right-info-stats"),
            &stats,
            small,
            p,
        ));
    }

    // 文件属性分组
    if !details.is_empty() {
        content = content.child(divider(border)).child(build_kv_section(
            t!("workspace-right-info-file"),
            &details,
            small,
            p,
        ));
    }

    let laid = plinth_cpui::layout(frame, basis, (Some(body.w), None), content);
    let content_h = laid.root_size().1;
    app.panels.right_sidebar.content_h = content_h;

    let view = app.right_sidebar_viewport();
    app.panels.right_sidebar.scroll = view.metrics().offset;
    let scroll_y = view.visual_offset();
    let input = app.shell_ui_input_in(body);
    let painted = frame.within(body, |frame| {
        laid.paint_with_input(frame, (body.x, body.y - scroll_y), body, input)
    });
    for (rect, hit) in painted.into_entries() {
        let clipped = rect.intersect(body);
        if clipped.w > 0.0 && clipped.h > 0.0 {
            all_hits.push(clipped, hit);
        }
    }

    if view.metrics().can_scroll() {
        draw_viewport_scrollbar(app, frame, ScrollArea::RightSidebar, 0, view);
    }
}

fn icon_action_btn(
    icon: UiIcon,
    p: &Palette,
    hover: plinth_theme::ColorPair,
    hit: RightSidebarHit,
) -> Node<'_, RightSidebarHit> {
    custom_tinted(
        (BUTTON_SMALL, BUTTON_SMALL),
        p.text_dim,
        move |f, r, c, color| {
            icons::ui(f, icon, center(r), 13.0, color, c);
        },
    )
    .rounded(p.control_radius)
    .flex_shrink(0.0)
    .hit(hit)
    .hover(move |s| s.colors(hover))
}

fn build_kv_section<'a>(
    heading: &'a str,
    rows: &'a [(String, String)],
    small: f32,
    p: &'a Palette,
) -> Node<'a, RightSidebarHit> {
    let mut section = vstack().w_full().gap(2.0).child(
        box_()
            .h(20.0)
            .justify_center()
            .child(text(heading).text_size(small).color(p.text_dim)),
    );
    for (label_text, value_text) in rows {
        section = section.child(
            hstack()
                .w_full()
                .h(ROW_H)
                .gap(8.0)
                .items_center()
                .child(
                    text(label_text.clone())
                        .text_size(small)
                        .color(p.text_muted)
                        .flex_shrink(0.0),
                )
                .child(spacer())
                .child(
                    text(value_text.clone())
                        .text_size(small)
                        .color(p.text)
                        .min_w(0.0),
                ),
        );
    }
    section
}

fn format_bytes(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{:.2} MB", b / MB)
    }
}
