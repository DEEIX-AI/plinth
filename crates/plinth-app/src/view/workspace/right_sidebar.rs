//! 右侧边栏与内置面板（「信息」「大纲」，基于 `plinth-cpui` 声明式布局与命中测试）。

use plinth_core::Lines;
use plinth_cpui::{
    HitMap, Node, box_, custom_tinted, divider, hstack, render_with_input, spacer, text, vstack,
};
use plinth_i18n::t;
use plinth_render::{Faux, Frame, Rect};

use super::*;
use crate::app::workspace::right_sidebar::{RightPanelId, RightSidebarHit};
use crate::icons::{Direction, UiIcon};

const HEADER_PAD_X: f32 = 10.0;
const TAB_H: f32 = 26.0;
const BODY_PAD_X: f32 = 14.0;
const BODY_PAD_Y: f32 = 14.0;
const FIELD_GAP: f32 = 12.0;
const OUTLINE_ROW_H: f32 = 26.0;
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

/// 绘制右侧边栏外壳（单行顶栏面板切换）及当前激活的面板内容。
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

    // 顶栏面板标签：停靠时与右上角 `[◨]` 开关共用顶栏同一行，并在右侧为开关与窗口按钮让位。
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
            let header_node = build_header_node(app, &p);
            let header_hits = frame.within(sidebar, |frame| {
                render_with_input(frame, basis, tab_area, header_node, header_input)
            });
            for (rect, hit) in header_hits.into_entries() {
                all_hits.push(rect, hit);
            }
        }
        frame.rect_clipped(
            Rect::new(
                header.x + HEADER_PAD_X,
                header.bottom() - 1.0,
                (header.w - HEADER_PAD_X * 2.0).max(0.0),
                1.0,
            ),
            p.chrome_border().alpha(0.45),
            0.0,
            sidebar,
        );
    }

    // 内容区（交由当前面板自由排版，预留完整 `body` 矩形以适配未来的消息流+输入框）
    if body.w > 0.0 && body.h > 0.0 {
        match app.panels.right_sidebar.active {
            RightPanelId::Info => {
                draw_info_panel(app, frame, body, &p, basis, &mut all_hits);
            }
            RightPanelId::Outline => {
                draw_outline_panel(app, frame, body, &p, basis, &mut all_hits);
            }
        }
    }

    app.hits.right_sidebar = all_hits;
}

/// 构造单行检查器顶栏标签：当前激活面板展开为「图标 + 标题」胶囊，其余面板收成紧凑图标按钮。
fn build_header_node<'a>(app: &'a App, p: &'a Palette) -> Node<'a, RightSidebarHit> {
    let active = app.panels.right_sidebar.active;
    let hover = p.controls().ghost.hover;
    let selected_bg = p.sidebar_selected();

    let mut strip = hstack()
        .w_full()
        .h_full()
        .px(HEADER_PAD_X)
        .gap(4.0)
        .items_center();

    for &panel in RightPanelId::ALL {
        let is_active = panel == active;
        let icon = panel.icon();
        if is_active {
            let pill = hstack()
                .h(TAB_H)
                .px(9.0)
                .gap(5.0)
                .items_center()
                .rounded(p.control_radius)
                .bg(selected_bg)
                .flex_shrink(0.0)
                .hit(RightSidebarHit::Tab(panel))
                .child(
                    custom_tinted((13.5, 13.5), p.text, move |f, r, c, color| {
                        icons::ui_variant(f, icon, center(r), 13.5, true, color, c);
                    })
                    .flex_shrink(0.0),
                )
                .child(
                    text(panel.label())
                        .text_size(app.fonts.ui_small)
                        .color(p.text)
                        .faux(MEDIUM),
                );
            strip = strip.child(pill);
        } else {
            let icon_btn = hstack()
                .w(TAB_H)
                .h(TAB_H)
                .justify_center()
                .items_center()
                .rounded(p.control_radius)
                .flex_shrink(0.0)
                .hit(RightSidebarHit::Tab(panel))
                .hover(move |s| s.colors(hover))
                .child(
                    custom_tinted((13.5, 13.5), p.text_muted, move |f, r, c, color| {
                        icons::ui_variant(f, icon, center(r), 13.5, false, color, c);
                    })
                    .flex_shrink(0.0),
                );
            strip = strip.child(icon_btn);
        }
    }

    strip
}

/// 绘制「信息」检查器：纵向元数据字段 + 底部大字号统计指标网格。
fn draw_info_panel(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    p: &Palette,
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
        status_dot,
        size_text,
        encoding_text,
        primary_metrics,
        secondary_metrics,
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

        let (status_label, status_dot) = if doc.readonly_reason().is_some() {
            (t!("workspace-status-readonly").to_owned(), None)
        } else if doc.is_dirty() {
            (
                t!("workspace-status-save-unsaved-title").to_owned(),
                Some(p.modified_dot),
            )
        } else if doc.path.is_none() {
            (t!("workspace-status-unsaved").to_owned(), Some(p.text_dim))
        } else {
            (t!("workspace-status-saved").to_owned(), None)
        };

        let size_text = if let Some(rope) = doc.text().rope() {
            Some(format_bytes_detailed(rope.len_bytes()))
        } else {
            doc.picture()
                .map(|pic| format_bytes_detailed(pic.file_size as usize))
        };
        let encoding_text = doc
            .holds_file_text()
            .then(|| format!("{} · {}", doc.encoding.label(), doc.line_ending.label()));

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

        (
            name_text,
            dir_text,
            status_label,
            status_dot,
            size_text,
            encoding_text,
            primary,
            secondary,
        )
    };

    let label_size = (app.fonts.ui_small - 0.5).max(10.5);
    let value_size = app.fonts.ui_small;
    let big_size = (app.fonts.ui + 3.0).clamp(15.0, 18.0);
    let mid_size = (app.fonts.ui + 0.5).clamp(13.0, 15.0);
    let hover = p.controls().ghost.hover;
    let border = p.chrome_border().alpha(0.45);

    let mut fields = vstack().w_full().gap(FIELD_GAP);

    // 名称
    fields = fields.child(meta_field(
        t!("workspace-right-info-name"),
        name_text,
        label_size,
        value_size,
        p,
    ));

    // 目录（附快捷复制路径与访达定位按钮）
    if let Some(dir_value) = dir_text {
        let copy_btn = icon_action_btn(UiIcon::Copy, p, hover, RightSidebarHit::CopyPath);
        let reveal_btn = icon_action_btn(UiIcon::FolderOpen, p, hover, RightSidebarHit::RevealFile);
        fields = fields.child(
            vstack()
                .w_full()
                .gap(2.0)
                .child(
                    hstack()
                        .w_full()
                        .items_center()
                        .gap(2.0)
                        .child(
                            text(t!("workspace-right-info-dir"))
                                .text_size(label_size)
                                .color(p.text_dim),
                        )
                        .child(spacer())
                        .child(copy_btn)
                        .child(reveal_btn),
                )
                .child(
                    text(dir_value)
                        .text_size(value_size)
                        .line_height(value_size * 1.45)
                        .color(p.text)
                        .wrap(),
                ),
        );
    }

    // 状态
    let mut status_row = hstack().gap(5.0).items_center();
    if let Some(dot_color) = status_dot {
        status_row = status_row.child(
            box_()
                .w(6.0)
                .h(6.0)
                .rounded(3.0)
                .bg(dot_color)
                .flex_shrink(0.0),
        );
    }
    status_row = status_row.child(text(status_label).text_size(value_size).color(p.text));
    fields = fields.child(
        vstack()
            .w_full()
            .gap(2.0)
            .child(
                text(t!("workspace-right-info-status"))
                    .text_size(label_size)
                    .color(p.text_dim),
            )
            .child(status_row),
    );

    // 创建时间 / 修改时间
    if let Some(created) = created_date {
        fields = fields.child(meta_field(
            t!("workspace-status-created"),
            created,
            label_size,
            value_size,
            p,
        ));
    }
    if let Some(modified) = modified_date {
        fields = fields.child(meta_field(
            t!("workspace-status-modified"),
            modified,
            label_size,
            value_size,
            p,
        ));
    }

    // 大小与编码
    if let Some(size_val) = size_text {
        fields = fields.child(meta_field(
            t!("workspace-right-info-size"),
            size_val,
            label_size,
            value_size,
            p,
        ));
    }
    if let Some(enc_val) = encoding_text {
        fields = fields.child(meta_field(
            t!("workspace-right-info-encoding"),
            enc_val,
            label_size,
            value_size,
            p,
        ));
    }

    let mut content = vstack()
        .w_full()
        .px(BODY_PAD_X)
        .py(BODY_PAD_Y)
        .gap(16.0)
        .child(fields);

    // 大字号统计指标网格
    if !primary_metrics.is_empty() || !secondary_metrics.is_empty() {
        let mut metrics_box = vstack().w_full().gap(12.0);
        if !primary_metrics.is_empty() {
            metrics_box =
                metrics_box.child(build_metric_row(&primary_metrics, big_size, label_size, p));
        }
        if !secondary_metrics.is_empty() {
            metrics_box = metrics_box.child(build_metric_row(
                &secondary_metrics,
                mid_size,
                label_size,
                p,
            ));
        }
        content = content.child(divider(border)).child(metrics_box);
    }

    paint_scrollable_body(app, frame, body, basis, content, all_hits);
}

/// 绘制「大纲」面板：支持标题层级缩进、折叠/展开与当前位置高亮。
fn draw_outline_panel(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    p: &Palette,
    basis: plinth_cpui::TextBasis,
    all_hits: &mut HitMap<RightSidebarHit>,
) {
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
    let hover = p.controls().ghost.hover;
    let selected_bg = p.sidebar_selected();

    let mut list = vstack().w_full().px(8.0).py(8.0).gap(1.0);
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
        let avail_w = (body.w - 16.0 - indent - 26.0).max(24.0);
        let label_text = ellipsize(frame, &sym.name, small, avail_w).into_owned();

        let toggle_node: Node<'_, RightSidebarHit> = if has_children {
            let dir = if is_collapsed {
                Direction::Right
            } else {
                Direction::Down
            };
            custom_tinted((16.0, 16.0), p.text_dim, move |f, r, c, color| {
                icons::chevron(f, center(r), 6.5, dir, color, c);
            })
            .rounded(4.0)
            .flex_shrink(0.0)
            .hit(RightSidebarHit::OutlineToggle(idx))
            .hover(move |s| s.text_color(p.text))
        } else {
            box_().w(16.0).h(16.0).flex_shrink(0.0)
        };

        let text_color = if is_active || depth == 0 {
            p.text
        } else {
            p.text_muted
        };
        let mut title_node = text(label_text).text_size(small).color(text_color);
        if is_active || depth == 0 {
            title_node = title_node.faux(SEMIBOLD);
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
            .pr(6.0)
            .gap(2.0)
            .items_center()
            .rounded(p.control_radius)
            .child(toggle_node)
            .child(title_hit);

        if !has_children {
            row = row.hit(RightSidebarHit::OutlineRow(idx));
        }
        if is_active {
            row = row.bg(selected_bg);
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
    let empty: Node<'_, RightSidebarHit> =
        vstack().w_full().px(BODY_PAD_X).py(BODY_PAD_Y + 8.0).child(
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

fn meta_field<'a>(
    label_text: &'a str,
    value_text: String,
    label_size: f32,
    value_size: f32,
    p: &'a Palette,
) -> Node<'a, RightSidebarHit> {
    vstack()
        .w_full()
        .gap(2.0)
        .child(text(label_text).text_size(label_size).color(p.text_dim))
        .child(
            text(value_text)
                .text_size(value_size)
                .line_height(value_size * 1.45)
                .color(p.text)
                .wrap(),
        )
}

fn build_metric_row<'a>(
    metrics: &'a [(String, String)],
    value_size: f32,
    label_size: f32,
    p: &'a Palette,
) -> Node<'a, RightSidebarHit> {
    let mut row = hstack().w_full().gap(6.0);
    for (value, label_text) in metrics {
        row = row.child(
            vstack()
                .flex_1()
                .min_w(0.0)
                .gap(2.0)
                .items_center()
                .child(
                    text(value.clone())
                        .text_size(value_size)
                        .color(p.text)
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
    custom_tinted((20.0, 20.0), p.text_dim, move |f, r, c, color| {
        icons::ui(f, icon, center(r), 12.0, color, c);
    })
    .rounded(4.0)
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

/// 格式化文件大小并附带精确字节数（如 `8.0 KB (8,184 bytes)`）。
fn format_bytes_detailed(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{} B", format_count(bytes))
    } else if b < MB {
        format!("{:.1} KB ({} bytes)", b / KB, format_count(bytes))
    } else {
        format!("{:.2} MB ({} bytes)", b / MB, format_count(bytes))
    }
}
