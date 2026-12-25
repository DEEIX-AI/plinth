//! 右侧边栏「信息」面板：文档摘要卡片、分组统计网格卡片与文件属性卡片。

use plinth_core::Lines;
use plinth_cpui::widgets::{BadgeTone, Theme, badge, card_surface};
use plinth_cpui::{HitMap, Node, divider, hstack, spacer, text, vdivider, vstack};
use plinth_i18n::t;
use plinth_render::{Frame, Rect};

use super::{
    BODY_PAD_BOTTOM, BODY_PAD_TOP, BODY_PAD_X, SEMIBOLD, draw_empty_state, icon_action_btn,
    paint_scrollable_body, section_heading,
};
use crate::app::App;
use crate::app::workspace::right_sidebar::RightSidebarHit;
use crate::icons::UiIcon;
use crate::view::Palette;

const SECTION_GAP: f32 = 14.0;

/// 绘制 Plinth 卡片风格的「信息」面板：文档摘要卡片 + 分组指标网格卡片 + 文件属性卡片。
pub(super) fn draw_info_panel(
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
