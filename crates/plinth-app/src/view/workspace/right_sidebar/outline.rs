//! 右侧边栏「大纲」面板：分组小标题、轻盈缩进树与强调色当前行胶囊。

use plinth_cpui::{HitMap, Node, box_, custom_tinted, hstack, spacer, text, vstack};
use plinth_i18n::t;
use plinth_render::{Frame, Rect};

use super::{
    BODY_PAD_BOTTOM, BODY_PAD_TOP, MEDIUM, SEMIBOLD, draw_empty_state, paint_scrollable_body,
};
use crate::app::App;
use crate::app::workspace::right_sidebar::RightSidebarHit;
use crate::icons::{self, Direction};
use crate::view::workspace::workspace_active_row_colors;
use crate::view::{Palette, center, ellipsize};

const OUTLINE_ROW_H: f32 = 27.0;
const OUTLINE_INDENT: f32 = 12.0;

/// 绘制与左侧栏树形列表同源的「大纲」面板：分组小标题 + 轻盈缩进树 + 强调色当前行胶囊。
pub(super) fn draw_outline_panel(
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
    let hover = p.sidebar.row.hover;
    let (active_fill, active_text) = workspace_active_row_colors(app);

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
