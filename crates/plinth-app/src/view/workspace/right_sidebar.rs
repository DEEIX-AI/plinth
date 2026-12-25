//! 右侧边栏与内置面板（「信息」「大纲」，遵循 Plinth 统一视觉语言与 `plinth-cpui` 组件体系）。

use plinth_core::Lines;
use plinth_cpui::widgets::{BadgeTone, Theme, badge, card_surface};
use plinth_cpui::{
    HitMap, Node, box_, custom_tinted, divider, hstack, render_with_input, spacer, text, vdivider,
    vstack,
};
use plinth_i18n::t;
use plinth_render::{Color, Faux, Frame, Rect, Stroke};

use super::*;
use crate::app::workspace::right_sidebar::{RightPanelId, RightSidebarHit};
use crate::icons::{Direction, UiIcon};

const HEADER_PAD_X: f32 = 10.0;
const SEGMENT_H: f32 = 26.0;
const BODY_PAD_X: f32 = 10.0;
const BODY_PAD_TOP: f32 = 4.0;
const BODY_PAD_BOTTOM: f32 = 14.0;
const SECTION_GAP: f32 = 14.0;
const OUTLINE_ROW_H: f32 = 27.0;
const OUTLINE_INDENT: f32 = 12.0;

const MEDIUM: Faux = Faux {
    bold: false,
    italic: false,
    weight: Some(500),
};

const SEMIBOLD: Faux = Faux {
    bold: false,
    italic: false,
    weight: Some(600),
};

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

/// 绘制右侧边栏外壳（单行顶栏分段切换）及当前激活的面板内容。
pub(in crate::view) fn draw_right_sidebar(app: &mut App, frame: &mut Frame<'_>) {
    let sidebar = app.layout.right_sidebar;
    let header = app.layout.right_sidebar_header;
    let body = app.layout.right_sidebar_body;
    if sidebar.w <= 0.0 || sidebar.h <= 0.0 {
        return;
    }
    let p = app.palette.clone();
    let theme = p.cpui_theme().clone();
    let side_bg = workspace_sidebar_bg(app);
    let translucent = sidebar_backdrop_translucent(app);
    let floating = app.panels.right_sidebar.peek && !app.right_sidebar_open();
    if !floating && !translucent && app.layout.card.w <= 0.0 {
        frame.rect(sidebar, side_bg);
    }
    if !floating && (app.layout.card.w <= 0.0 || app.layout.card_radius <= 0.25) {
        frame.rect(
            Rect::new(sidebar.x, sidebar.y, 1.0, sidebar.h),
            p.chrome_border(),
        );
    }

    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    let mut all_hits = HitMap::new();

    // 顶栏面板分段切换：复用 Plinth 底槽 + 凸起白胶囊分段控件，与左侧栏保持无分割线的通透过渡。
    if header.w > 0.0 && header.h > 0.0 {
        let tab_area = if !floating
            && app.right_sidebar_button_shown()
            && app.layout.right_sidebar_button.w > 0.0
            && app.layout.right_sidebar_button.x > header.x
        {
            Rect::new(
                header.x,
                header.y,
                (app.layout.right_sidebar_button.x - header.x - 4.0).max(0.0),
                header.h,
            )
        } else {
            header
        };
        if tab_area.w > 0.0 {
            let header_input = app.shell_ui_input_in(tab_area);
            let header_node = build_header_node(app, &p, &theme, side_bg);
            let header_hits = frame.within(sidebar, |frame| {
                render_with_input(frame, basis, tab_area, header_node, header_input)
            });
            for (rect, hit) in header_hits.into_entries() {
                all_hits.push(rect, hit);
            }
        }
    }

    // 内容区（交由当前面板自由排版，预留完整 `body` 矩形以适配未来的消息流+输入框）
    if body.w > 0.0 && body.h > 0.0 {
        match app.panels.right_sidebar.active {
            RightPanelId::Info => {
                app.clear_history_inspector_hits();
                draw_info_panel(app, frame, body, &p, &theme, basis, &mut all_hits);
            }
            RightPanelId::Outline => {
                app.clear_history_inspector_hits();
                draw_outline_panel(app, frame, body, &p, basis, &mut all_hits);
            }
            RightPanelId::History => {
                let out = crate::view::inspector::draw_in(app, frame, body);
                app.apply_inspector_frame(out);
            }
        }
    }

    app.hits.right_sidebar = all_hits;
}

/// 构造 Plinth 风格的单行分段切换条：浅色底槽内当前项凸起为「图标 + 标题」白底胶囊，其余收成紧凑图标。
fn build_header_node<'a>(
    app: &'a App,
    p: &'a Palette,
    theme: &'a Theme,
    side_bg: Color,
) -> Node<'a, RightSidebarHit> {
    let active = app.panels.right_sidebar.active;
    let track_tint = p.sidebar.search.normal.background;
    let track_bg = over(side_bg, track_tint);
    let (raised, edge) = theme.segment_colors(track_bg);
    let hover = p.sidebar.search.hover;
    let radius = theme.row_radius;

    let mut track = hstack()
        .h(SEGMENT_H)
        .p(2.0)
        .gap(2.0)
        .bg(track_tint)
        .rounded(radius + 2.0)
        .items_center()
        .flex_shrink(0.0);

    for &panel in RightPanelId::ALL {
        let is_active = panel == active;
        let icon = panel.icon();
        if is_active {
            let pill = hstack()
                .h_full()
                .px(8.0)
                .gap(5.0)
                .items_center()
                .rounded(radius)
                .bg(raised)
                .border(1.0, edge)
                .flex_shrink(0.0)
                .hit(RightSidebarHit::Tab(panel))
                .child(
                    custom_tinted((13.0, 13.0), p.text, move |f, r, c, color| {
                        draw_panel_tab_icon(f, icon, center(r), true, color, c);
                    })
                    .flex_shrink(0.0),
                )
                .child(
                    text(panel.label())
                        .text_size(app.fonts.ui_small)
                        .color(p.text)
                        .faux(MEDIUM),
                );
            track = track.child(pill);
        } else {
            let icon_btn = hstack()
                .w(24.0)
                .h_full()
                .justify_center()
                .items_center()
                .rounded(radius)
                .flex_shrink(0.0)
                .hit(RightSidebarHit::Tab(panel))
                .hover(move |s| s.colors(hover))
                .child(
                    custom_tinted((13.0, 13.0), p.text_muted, move |f, r, c, color| {
                        draw_panel_tab_icon(f, icon, center(r), false, color, c);
                    })
                    .flex_shrink(0.0),
                );
            track = track.child(icon_btn);
        }
    }

    hstack()
        .w_full()
        .h_full()
        .px(HEADER_PAD_X)
        .items_center()
        .child(track)
}

/// 绘制右侧边栏标签页图标：内置 SVG 图标直接走 `ui_variant`，历史面板绘制逆时针时钟箭头。
fn draw_panel_tab_icon(
    frame: &mut Frame<'_>,
    icon: Option<UiIcon>,
    c: (f32, f32),
    filled: bool,
    color: Color,
    clip: Rect,
) {
    if let Some(icon) = icon {
        icons::ui_variant(frame, icon, c, 13.0, filled, color, clip);
    } else {
        let (x, y) = c;
        let r = 5.4;
        let stroke = if filled { 1.35 } else { 1.2 };
        frame.stroke(
            &[
                Stroke::Arc(
                    x,
                    y,
                    r,
                    -std::f32::consts::PI * 0.96,
                    std::f32::consts::PI * 0.8,
                ),
                Stroke::Line(x - r, y, x - r, y - 3.0),
                Stroke::Line(x - r, y, x - r + 2.8, y),
                Stroke::Line(x, y - 2.9, x, y),
                Stroke::Line(x, y, x + 2.3, y + 1.3),
            ],
            stroke,
            color,
            clip,
        );
    }
}

/// 绘制 Plinth 卡片风格的「信息」面板：文档摘要卡片 + 分组指标网格卡片 + 文件属性卡片。
fn draw_info_panel(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    p: &Palette,
    theme: &Theme,
    basis: plinth_cpui::TextBasis,
    all_hits: &mut HitMap<RightSidebarHit>,
) {
    if app.editor.active().is_none() {
        draw_empty_state(app, frame, body, p, basis, t!("workspace-right-info-empty"));
        return;
    }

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
    let (created_date, modified_date) = app.active_file_full_dates(doc_path.as_deref());
    let word_count = app.word_count();
    let read_words = app.read_word_count();
    let char_count = app.right_sidebar_char_count();
    let heading_count = is_markdown.then(|| app.active_document_headings().len());
    let backlink_count = if is_markdown {
        app.active_backlink_count()
    } else {
        None
    };

    let (
        name_text,
        dir_text,
        status_label,
        status_tone,
        primary_metrics,
        secondary_metrics,
        file_rows,
    ) = {
        let Some(doc) = app.editor.active() else {
            return;
        };
        let name_text = doc.name().into_owned();
        let dir_text = doc
            .path
            .as_deref()
            .and_then(|path| path.parent())
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|parent| app.workspace_path_label(parent));

        let (status_label, status_tone) = if doc.readonly_reason().is_some() {
            (
                t!("workspace-status-readonly").to_owned(),
                BadgeTone::Neutral,
            )
        } else if doc.is_dirty() {
            (
                t!("workspace-status-save-unsaved-title").to_owned(),
                BadgeTone::Warning,
            )
        } else if doc.path.is_none() {
            (
                t!("workspace-status-unsaved").to_owned(),
                BadgeTone::Warning,
            )
        } else {
            (t!("workspace-status-saved").to_owned(), BadgeTone::Success)
        };

        let mut primary: Vec<(String, String)> = Vec::new();
        let mut secondary: Vec<(String, String)> = Vec::new();

        if is_markdown {
            if let Some((total, _)) = word_count {
                primary.push((
                    format_count(total),
                    t!("workspace-right-info-words").to_owned(),
                ));
            }
            if let Some(chars) = char_count {
                primary.push((
                    format_count(chars),
                    t!("workspace-right-info-chars").to_owned(),
                ));
            }
            if let Some(count) = heading_count {
                primary.push((
                    format_count(count),
                    t!("workspace-right-info-headings").to_owned(),
                ));
            }
            if doc.shows_text() || doc.holds_file_text() {
                secondary.push((
                    format_count(doc.text().line_count()),
                    t!("workspace-right-info-lines").to_owned(),
                ));
            }
            if let Some(words) = read_words {
                let mins = crate::app::status::words::reading_minutes(words);
                secondary.push((
                    t!("workspace-right-info-minutes", count = mins),
                    t!("workspace-right-info-reading-time").to_owned(),
                ));
            }
            if let Some(count) = backlink_count {
                secondary.push((
                    format_count(count),
                    t!("workspace-right-info-backlinks").to_owned(),
                ));
            }
        } else if doc.shows_text() || doc.holds_file_text() {
            if let Some(chars) = char_count {
                primary.push((
                    format_count(chars),
                    t!("workspace-right-info-chars").to_owned(),
                ));
            }
            primary.push((
                format_count(doc.text().line_count()),
                t!("workspace-right-info-lines").to_owned(),
            ));
        }

        let mut file_rows: Vec<(String, String)> = Vec::new();
        if let Some(rope) = doc.text().rope() {
            file_rows.push((
                t!("workspace-right-info-size").to_owned(),
                format_bytes_compact(rope.len_bytes()),
            ));
        } else if let Some(pic) = doc.picture() {
            file_rows.push((
                t!("workspace-right-info-size").to_owned(),
                format_bytes_compact(pic.file_size as usize),
            ));
        }
        if doc.holds_file_text() {
            file_rows.push((
                t!("workspace-right-info-encoding").to_owned(),
                format!("{} · {}", doc.encoding.label(), doc.line_ending.label()),
            ));
        }
        if let Some(created) = created_date {
            file_rows.push((t!("workspace-status-created").to_owned(), created));
        }
        if let Some(modified) = modified_date {
            file_rows.push((t!("workspace-status-modified").to_owned(), modified));
        }

        (
            name_text,
            dir_text,
            status_label,
            status_tone,
            primary,
            secondary,
            file_rows,
        )
    };

    let small = app.fonts.ui_small;
    let caption_size = (small - 0.5).max(10.5);
    let badge_size = (small - 1.0).max(10.0);
    let big_size = (app.fonts.ui + 2.5).clamp(15.0, 17.5);
    let mid_size = (app.fonts.ui + 0.5).clamp(13.0, 14.5);
    let hover = theme.controls.ghost.hover;

    let mut content = vstack()
        .w_full()
        .px(BODY_PAD_X)
        .pt(BODY_PAD_TOP)
        .pb(BODY_PAD_BOTTOM)
        .gap(SECTION_GAP);

    // 1. 文档摘要卡片（名称 + 状态胶囊 + 目录与快捷操作）
    let mut doc_card_body = vstack().w_full().child(
        hstack()
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(8.0)
            .items_center()
            .child(
                text(name_text)
                    .flex_1()
                    .min_w(0.0)
                    .text_size(app.fonts.ui)
                    .line_height(app.fonts.ui * 1.35)
                    .color(theme.title_color())
                    .faux(SEMIBOLD)
                    .wrap(),
            )
            .child(badge(theme, badge_size, 19.0, status_label, status_tone)),
    );

    if let Some(dir_value) = dir_text {
        let copy_btn = icon_action_btn(UiIcon::Copy, p, hover, RightSidebarHit::CopyPath);
        let reveal_btn = icon_action_btn(UiIcon::FolderOpen, p, hover, RightSidebarHit::RevealFile);
        doc_card_body = doc_card_body.child(divider(theme.divider)).child(
            hstack()
                .w_full()
                .pl(12.0)
                .pr(6.0)
                .py(7.0)
                .gap(4.0)
                .items_center()
                .child(
                    text(dir_value)
                        .flex_1()
                        .min_w(0.0)
                        .text_size(caption_size)
                        .line_height(caption_size * 1.4)
                        .color(p.text_muted)
                        .wrap(),
                )
                .child(copy_btn)
                .child(reveal_btn),
        );
    }

    content = content.child(card_surface(theme, doc_card_body));

    // 2. 统计指标分组卡片（复用设置卡片底面与极细分割线）
    if !primary_metrics.is_empty() || !secondary_metrics.is_empty() {
        let mut stats_body = vstack().w_full();
        if !primary_metrics.is_empty() {
            stats_body = stats_body.child(build_metric_row(
                &primary_metrics,
                big_size,
                caption_size,
                11.0,
                theme,
                p,
            ));
        }
        if !secondary_metrics.is_empty() {
            if !primary_metrics.is_empty() {
                stats_body = stats_body.child(divider(theme.divider));
            }
            stats_body = stats_body.child(build_metric_row(
                &secondary_metrics,
                mid_size,
                caption_size,
                9.5,
                theme,
                p,
            ));
        }
        content = content.child(
            vstack()
                .w_full()
                .gap(6.0)
                .child(section_heading(t!("workspace-right-info-stats"), small, p))
                .child(card_surface(theme, stats_body)),
        );
    }

    // 3. 文件属性分组卡片（紧凑左右键值对 + 发丝行分隔线）
    if !file_rows.is_empty() {
        let mut rows_body = vstack().w_full();
        for (i, (label_text, value_text)) in file_rows.into_iter().enumerate() {
            if i > 0 {
                rows_body = rows_body.child(divider(theme.divider));
            }
            rows_body = rows_body.child(
                hstack()
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .gap(8.0)
                    .items_center()
                    .child(
                        text(label_text)
                            .text_size(small)
                            .color(p.text_muted)
                            .flex_shrink(0.0),
                    )
                    .child(spacer())
                    .child(
                        text(value_text)
                            .text_size(small)
                            .color(p.text)
                            .flex_shrink(1.0),
                    ),
            );
        }
        content = content.child(
            vstack()
                .w_full()
                .gap(6.0)
                .child(section_heading(t!("workspace-right-info-file"), small, p))
                .child(card_surface(theme, rows_body)),
        );
    }

    paint_scrollable_body(app, frame, body, basis, content, all_hits);
}

/// 绘制与左侧栏树形列表同源的「大纲」面板：分组小标题 + 轻盈缩进树 + 强调色当前行胶囊。
fn draw_outline_panel(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    p: &Palette,
    basis: plinth_cpui::TextBasis,
    all_hits: &mut HitMap<RightSidebarHit>,
) {
    let side_bg = workspace_sidebar_bg(app);
    let translucent = sidebar_backdrop_translucent(app);
    let Some(doc_id) = app.editor.active().map(|d| d.id) else {
        draw_empty_state(
            app,
            frame,
            body,
            p,
            basis,
            t!("workspace-right-outline-empty-doc"),
        );
        return;
    };

    if app.panels.right_sidebar.outline_collapsed_doc != Some(doc_id) {
        app.panels.right_sidebar.outline_collapsed_doc = Some(doc_id);
        app.panels.right_sidebar.outline_collapsed.clear();
    }

    let headings = app.active_document_headings();
    if headings.is_empty() {
        draw_empty_state(
            app,
            frame,
            body,
            p,
            basis,
            t!("workspace-right-outline-empty"),
        );
        return;
    }

    let active_idx = app.right_sidebar_outline_current(&headings);
    let min_heading = headings.iter().map(|h| h.heading.max(1)).min().unwrap_or(1);
    let small = app.fonts.ui_small;
    let hover = p.sidebar.row.hover;

    // 复用左侧栏 (`notebook.rs`) 的当前激活行强调色胶囊，让左右侧栏呈现同一套视觉体系。
    let active_fill = if translucent {
        p.accent.alpha(if p.dark { 0.24 } else { 0.16 })
    } else {
        over(side_bg, p.accent.alpha(if p.dark { 0.17 } else { 0.11 }))
    };
    let active_text = if p.dark {
        over(p.text, p.accent.alpha(0.35))
    } else {
        over(p.accent, p.text.alpha(0.28))
    };

    let header_row = hstack()
        .w_full()
        .px(6.0)
        .h(22.0)
        .items_center()
        .child(
            text(t!("workspace-right-panel-outline"))
                .text_size(small)
                .color(p.text_dim)
                .faux(SEMIBOLD),
        )
        .child(spacer())
        .child(
            text(headings.len().to_string())
                .text_size((small - 0.5).max(10.5))
                .color(p.text_dim),
        );

    let mut list = vstack()
        .w_full()
        .px(8.0)
        .pt(BODY_PAD_TOP)
        .pb(BODY_PAD_BOTTOM)
        .gap(1.0)
        .child(header_row)
        .child(box_().h(3.0));

    let mut hidden_until_level: Option<u8> = None;

    for (idx, sym) in headings.iter().enumerate() {
        let level = sym.heading.max(1);
        if let Some(parent_level) = hidden_until_level {
            if level > parent_level {
                continue;
            }
            hidden_until_level = None;
        }
        let has_children = headings
            .get(idx + 1)
            .is_some_and(|next| next.heading.max(1) > level);
        let is_collapsed =
            has_children && app.panels.right_sidebar.outline_collapsed.contains(&idx);
        if is_collapsed {
            hidden_until_level = Some(level);
        }

        let depth = level.saturating_sub(min_heading).min(5);
        let indent = depth as f32 * OUTLINE_INDENT;
        let is_active = active_idx == Some(idx);

        // 预计算标题可用宽度并截断，确保超长标题整齐显示省略号。
        let avail_w = (body.w - 16.0 - indent - 28.0).max(24.0);
        let label_text = ellipsize(frame, &sym.name, small, avail_w).into_owned();

        let toggle_color = if is_active { active_text } else { p.text_dim };
        let toggle_node: Node<'_, RightSidebarHit> = if has_children {
            let dir = if is_collapsed {
                Direction::Right
            } else {
                Direction::Down
            };
            custom_tinted((16.0, 16.0), toggle_color, move |f, r, c, color| {
                icons::chevron(f, center(r), 4.8, dir, color, c);
            })
            .rounded(4.0)
            .flex_shrink(0.0)
            .hit(RightSidebarHit::OutlineToggle(idx))
            .hover(move |s| s.text_color(p.text))
        } else {
            box_().w(16.0).h(16.0).flex_shrink(0.0)
        };

        let text_color = if is_active {
            active_text
        } else if depth == 0 {
            p.text
        } else if depth == 1 {
            p.text_muted
        } else {
            p.text_dim
        };
        let mut title_node = text(label_text).text_size(small).color(text_color);
        if is_active {
            title_node = title_node.faux(MEDIUM);
        }

        let mut title_hit = hstack()
            .flex_1()
            .min_w(0.0)
            .h_full()
            .items_center()
            .child(title_node);
        if has_children {
            title_hit = title_hit.hit(RightSidebarHit::OutlineRow(idx));
        }

        let mut row = hstack()
            .w_full()
            .h(OUTLINE_ROW_H)
            .pl(4.0 + indent)
            .pr(8.0)
            .gap(2.0)
            .items_center()
            .rounded(6.0)
            .child(toggle_node)
            .child(title_hit);

        if !has_children {
            row = row.hit(RightSidebarHit::OutlineRow(idx));
        }
        if is_active {
            row = row.bg(active_fill);
        } else {
            row = row.hover(move |s| s.colors(hover));
        }

        list = list.child(row);
    }

    paint_scrollable_body(app, frame, body, basis, list, all_hits);
}

fn draw_empty_state(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    p: &Palette,
    basis: plinth_cpui::TextBasis,
    message: &str,
) {
    let empty: Node<'_, RightSidebarHit> = vstack().w_full().px(BODY_PAD_X + 4.0).py(20.0).child(
        text(message)
            .text_size(app.fonts.ui_small)
            .color(p.text_dim)
            .wrap(),
    );
    let layout = plinth_cpui::layout(frame, basis, (Some(body.w), None), empty);
    app.panels.right_sidebar.content_h = layout.root_size().1;
    drop(layout.paint_with_input(frame, (body.x, body.y), body, app.shell_ui_input_in(body)));
}

fn paint_scrollable_body(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    basis: plinth_cpui::TextBasis,
    content: Node<'_, RightSidebarHit>,
    all_hits: &mut HitMap<RightSidebarHit>,
) {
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

/// 分组小标题：与左侧栏「置顶 / 文档」保持同字号、同字重与同色阶。
fn section_heading<'a>(title: &'a str, size: f32, p: &'a Palette) -> Node<'a, RightSidebarHit> {
    hstack()
        .w_full()
        .px(4.0)
        .child(text(title).text_size(size).color(p.text_dim).faux(SEMIBOLD))
}

fn build_metric_row<'a>(
    metrics: &'a [(String, String)],
    value_size: f32,
    label_size: f32,
    pad_y: f32,
    theme: &'a Theme,
    p: &'a Palette,
) -> Node<'a, RightSidebarHit> {
    let mut row = hstack().w_full();
    for (i, (value, label_text)) in metrics.iter().enumerate() {
        if i > 0 {
            row = row.child(vdivider(theme.divider));
        }
        row = row.child(
            vstack()
                .flex_1()
                .min_w(0.0)
                .py(pad_y)
                .px(4.0)
                .gap(2.0)
                .items_center()
                .child(
                    text(value.clone())
                        .text_size(value_size)
                        .color(theme.title_color())
                        .faux(SEMIBOLD),
                )
                .child(
                    text(label_text.clone())
                        .text_size(label_size)
                        .color(p.text_dim),
                ),
        );
    }
    row
}

fn icon_action_btn(
    icon: UiIcon,
    p: &Palette,
    hover: plinth_theme::ColorPair,
    hit: RightSidebarHit,
) -> Node<'_, RightSidebarHit> {
    custom_tinted((22.0, 22.0), p.text_dim, move |f, r, c, color| {
        icons::ui(f, icon, center(r), 12.5, color, c);
    })
    .rounded(5.0)
    .flex_shrink(0.0)
    .hit(hit)
    .hover(move |s| s.colors(hover))
}

/// 将整数按千分位分组格式化（如 `4,758`）。
fn format_count(n: usize) -> String {
    let raw = n.to_string();
    let len = raw.len();
    if len <= 3 {
        return raw;
    }
    let mut out = String::with_capacity(len + (len - 1) / 3);
    for (i, ch) in raw.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// 紧凑格式化文件大小并附带字节数（如 `8.0 KB · 8,184 B`）。
fn format_bytes_compact(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{} B", format_count(bytes))
    } else if b < MB {
        format!("{:.1} KB · {} B", b / KB, format_count(bytes))
    } else {
        format!("{:.2} MB · {} B", b / MB, format_count(bytes))
    }
}
