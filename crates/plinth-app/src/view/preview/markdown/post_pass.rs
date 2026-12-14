//! Markdown 块循环后的后置叠加层：装饰挂件、表格控件、图片把手、标题徽标与滚动条。

use plinth_render::{FontKind, Frame, Rect};
use plinth_typeset::Item;

use crate::app::preview::markdown::{BlockMotion, TableBar};
use crate::app::{App, Focus, ScrollArea};

use super::decorations::{
    WidgetDrawCtx, draw_broken_links, draw_decoration_widgets, draw_empty_search_matches,
};
use super::items::TableBarEntry;
use super::line_numbers::{draw_source_numbers, number_room};
use super::table::{
    draw_table_col_resize_guide, draw_table_controls, draw_table_fades, draw_table_scrollbar,
};
use super::{Point, block_handles, math_preview, resize, toolbar};
use crate::app::preview::markdown::laid::*;

const TOC_FLASH_RADIUS: f32 = 3.0;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_post_overlays(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    laid: Laid,
    motion: Option<BlockMotion>,
    (left, origin_y, scroll, pad): (f32, f32, f32, f32),
    key: Key,
    live: bool,
    live_caret: Option<usize>,
    live_selection: Option<(usize, usize)>,
    caret: Option<Point>,
    mouse: (f32, f32),
    bars: &[TableBarEntry],
) {
    let _ = pad;
    let p = &{ app.palette };
    let search = &app.bars.search;
    if live
        && app.layout.search.h > 0.0
        && let Some(doc) = app.editor.active()
        && search.document() == Some(doc.id)
        && let Some(rope) = doc.text().rope()
    {
        draw_empty_search_matches(
            frame,
            &laid,
            (search, rope),
            (left, origin_y),
            area,
            (p.search_match, p.search_current),
        );
    }
    let md = &mut app.preview.markdown;
    if (!md.session.decorations.is_empty() || laid.has_widgets())
        && motion.as_ref().is_none_or(|m| !m.moving())
    {
        let ctx = WidgetDrawCtx {
            palette: p,
            basis: crate::ui::text_basis(app.fonts.ui, app.metrics.ui),
            base: key.base,
            small: app.fonts.ui_small,
            left,
            origin_y,
            clip: area,
        };
        draw_decoration_widgets(
            frame,
            &laid,
            &md.session.decorations,
            &ctx,
            &mut app.hits.markdown_widget_actions,
        );
    }
    // 显示滚动条的表格：鼠标所在的表格，其次是最近一次横向滚动的表格。
    let mut chosen = None;
    for &entry in bars {
        let Some(scroller) = laid
            .block_at(entry.block)
            .and_then(|b| b.scroller(entry.scroller))
        else {
            continue;
        };
        if !scroller.clip_to_rect {
            draw_table_fades(
                frame,
                p,
                scroller,
                entry.strip,
                entry.off,
                entry.content_left,
                area,
            );
        }
        let track = entry.track.intersect(area);
        if track.w <= 0.0 || entry.max <= 0.0 {
            continue;
        }
        let bar = TableBar {
            key: (entry.block, entry.scroller),
            track,
            content: track.w + entry.max,
        };
        if entry.vis_strip.contains(mouse.0, mouse.1) {
            chosen = Some((bar, entry.off, true));
        } else if chosen.is_none() && md.last_table == Some((entry.block, entry.scroller)) {
            chosen = Some((bar, entry.off, false));
        }
    }
    let small = app.fonts.ui_small;
    let hovered_image_action = match app.pointer.hover {
        crate::app::Hover::ImageAction(action) => Some(action),
        _ => None,
    };
    resize::draw_image_resize(
        md,
        &app.hits.markdown_images,
        hovered_image_action,
        p,
        small,
        frame,
        area,
    );
    // 跳转到的脚注或脚注引用铺一层强调色的底色，慢慢淡出（同标题列表点过的标题）。
    if let Some(((y, h), clock)) = md.anchor_flash {
        let alpha = 0.14 * (1.0 - clock.linear());
        let band = Rect::new(left, origin_y + y, key.width, h);
        frame.rect_clipped(
            band,
            p.accent.alpha(p.accent.a * alpha),
            TOC_FLASH_RADIUS,
            area,
        );
    }
    // 竖条在内容左边的留白正中，宽 2 逻辑像素。
    let caret_bar =
        caret.map(|(_, y, h)| Rect::new(left - pad / 2.0 - 1.0, area.y - scroll + y, 2.0, h));
    app.preview.markdown.session.mount_view(laid);
    app.preview.markdown.motion = motion;
    draw_table_scrollbar(app, frame, chosen, area);
    draw_table_col_resize_guide(app, frame, area);
    if live {
        draw_table_controls(app, frame, area, mouse);
        super::table_drag::draw_floating_card(app, frame, area, left, origin_y);
    } else {
        app.preview.markdown.table_drag_fx.card_rect = None;
    }
    if let Some(bar) = caret_bar {
        frame.rect_clipped(bar, p.accent.alpha(0.7), 1.0, area);
    }
    draw_source_numbers(app, frame, area);
    draw_heading_badges(app, frame, area, left, origin_y, live_caret, live_selection);
    block_handles::draw_overlays(app, frame, area, left, origin_y);
    draw_broken_links(app, frame, area);
    toolbar::draw_selection_toolbar(app, frame, area);
    math_preview::draw_inline_math_preview(app, frame, area, (left, origin_y, key.base));
    super::seamless_popover::draw_seamless_popovers(app, frame, area);

    // 和编辑区的滚动条一样：平时隐藏，滚动、悬停时显示，可以拖动。
    let owner = app.editor.active().map_or(0, |doc| doc.id.0);
    let content = app.preview.markdown.height;
    crate::view::draw_scrollbar(
        app,
        frame,
        ScrollArea::Markdown,
        owner,
        area,
        scroll,
        content,
    );
}

/// 光标聚焦或选区覆盖某标题时，在其左侧空白处绘制轻量的 `h1`–`h6` 层级标识。
fn draw_heading_badges(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    left: f32,
    origin_y: f32,
    live_caret: Option<usize>,
    live_selection: Option<(usize, usize)>,
) {
    const BADGE_W: f32 = 22.0;
    const BADGE_H: f32 = 17.0;
    const BADGE_GAP: f32 = 8.0;
    if !app.markdown_live() || app.focus != Focus::Editor {
        return;
    }
    let (Some(parsed), Some(laid)) = (
        app.preview.markdown.session.parsed.as_ref(),
        app.preview.markdown.session.layout.as_ref(),
    ) else {
        return;
    };
    let reserved = if app.markdown_line_numbers_on() {
        number_room(app, frame)
    } else {
        0.0
    };
    let badge_x = (left - BADGE_W - BADGE_GAP - reserved).round();
    if badge_x < area.x + 2.0 {
        return;
    }
    let p = &{ app.palette };
    let label_size = (app.fonts.ui_small - 1.5).max(10.0);
    let fallback_offset = app.markdown_base_size() * 0.7;
    for (b, block) in parsed.blocks.iter().enumerate() {
        let plinth_preview::markdown::Block::Heading(level, _) = block else {
            continue;
        };
        let Some(range) = parsed.ranges.get(b) else {
            continue;
        };
        let active = match (live_selection, live_caret) {
            (Some((sel_a, sel_b)), _) => sel_a < range.end && sel_b > range.start,
            (None, Some(caret)) => {
                range.start <= caret && caret <= range.end && laid.blank_point(caret).is_none()
            }
            (None, None) => false,
        };
        if !active {
            continue;
        }
        // 当竖向胶囊手柄正在该标题左侧显示或收展动画进行中时隐藏 `h1..h6` 徽章，避免边距重叠。
        let blocks = &app.preview.markdown.blocks;
        if blocks.fx.handle_reveal(range) > 0.01
            || (blocks.handle_hover_ready() && blocks.hover_unit.as_ref() == Some(range))
        {
            continue;
        }
        let offset = app
            .preview
            .markdown
            .motion
            .as_ref()
            .map_or(0.0, |m| m.offset(b));
        let block_top = origin_y + laid.top(b) + offset;
        let center_y = laid
            .block_at(b)
            .and_then(|lb| {
                lb.items().iter().find_map(|item| match item {
                    Item::Text { baseline, size, .. } => Some(block_top + baseline - size * 0.36),
                    _ => None,
                })
            })
            .unwrap_or(block_top + fallback_offset);
        let rect = Rect::new(
            badge_x,
            (center_y - BADGE_H * 0.5).round(),
            BADGE_W,
            BADGE_H,
        );
        if rect.bottom() < area.y || rect.y > area.bottom() {
            continue;
        }
        frame.rect_clipped(rect, p.text_muted.alpha(p.text_muted.a * 0.35), 3.0, area);
        frame.rect_clipped(rect.inset(1.0, 1.0), p.editor_bg, 2.0, area);
        let label = format!("h{level}");
        let tx = rect.x + (rect.w - frame.measure(FontKind::Ui, label_size, &label)) * 0.5;
        let ty = crate::view::ui_baseline(app, rect, label_size);
        frame.text(FontKind::Ui, label_size, tx, ty, &label, p.text_muted, area);
    }
}
