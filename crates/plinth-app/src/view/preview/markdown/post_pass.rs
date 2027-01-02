//! Markdown 块循环后的后置叠加层：装饰挂件、表格控件、图片把手与滚动条。

use plinth_render::{Frame, Rect};

use crate::app::preview::markdown::{BlockMotion, TableBar};
use crate::app::{App, ScrollArea};

use super::decorations::{
    WidgetDrawCtx, draw_broken_links, draw_decoration_widgets, draw_empty_search_matches,
};
use super::items::TableBarEntry;
use super::line_numbers::draw_source_numbers;
use super::table::{
    draw_table_col_resize_guide, draw_table_controls, draw_table_fades, draw_table_scrollbar,
};
use super::{Point, block_handles, math_preview, outline, source_controls, toolbar};
use crate::app::preview::markdown::laid::*;

pub(super) struct PostOverlayInput<'a> {
    pub area: Rect,
    pub laid: Laid,
    pub motion: Option<BlockMotion>,
    pub left: f32,
    pub origin_y: f32,
    pub scroll: f32,
    pub pad: f32,
    pub key: Key,
    pub live: bool,
    pub caret: Option<Point>,
    pub mouse: (f32, f32),
    pub bars: &'a [TableBarEntry],
}

pub(super) fn draw_post_overlays(
    app: &mut App,
    frame: &mut Frame<'_>,
    input: PostOverlayInput<'_>,
) {
    let PostOverlayInput {
        area,
        laid,
        motion,
        left,
        origin_y,
        scroll,
        pad,
        key,
        live,
        caret,
        mouse,
        bars,
    } = input;
    let p = &app.palette.clone();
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
    let rope = app.editor.active().and_then(|d| d.text().rope());
    let md = &app.preview.markdown;
    source_controls::collect_source_targets(
        md,
        &laid,
        rope,
        &app.hits.markdown_images,
        (left, origin_y),
        area,
        &mut app.hits.markdown_source_targets,
    );
    let hover_outline = source_controls::prepare_source_controls(
        &app.hits.markdown_source_targets,
        &app.hits.markdown_remote_images,
        live && !app.markdown_hide_syntax(),
        md.image_hover,
        (area, mouse),
        p,
        &mut app.hits.markdown_source_buttons,
    );
    // 跳转到的脚注或脚注引用铺一层强调色的底色，慢慢淡出（同标题列表点过的标题）。
    if let Some(((y, h), clock)) = md.anchor_flash {
        let alpha = 0.14 * (1.0 - clock.linear());
        let band = Rect::new(left, origin_y + y, key.width, h);
        frame.rect_clipped(
            band,
            p.accent.alpha(p.accent.a * alpha),
            outline::TOC_FLASH_RADIUS,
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
        for (rect, handle) in draw_table_controls(app, frame, area, mouse) {
            app.hits.push_control(rect, handle);
        }
        if let Some(card_rect) =
            super::table_drag::draw_floating_card(app, frame, area, left, origin_y)
        {
            app.preview.markdown.table_drag_fx.card_rect = card_rect;
        }
    } else {
        app.preview.markdown.table_drag_fx.card_rect = None;
    }
    source_controls::paint_source_controls(
        &app.preview.markdown,
        &app.hits.markdown_source_buttons,
        hover_outline,
        (area, mouse),
        p,
        frame,
    );
    if let Some(bar) = caret_bar {
        frame.rect_clipped(bar, p.accent.alpha(0.7), 1.0, area);
    }
    draw_source_numbers(app, frame, area);
    if app.markdown_live() {
        app.preview.markdown.blocks.fx.card_rect =
            block_handles::draw_overlays(app, frame, area, left, origin_y);
    } else if app.markdown_collapsible_headings_on() {
        block_handles::draw_heading_folds(app, frame, area, false);
    }
    draw_broken_links(app, frame, area);
    match toolbar::draw_selection_toolbar(app, frame, area) {
        toolbar::SelectionToolbarOutput::Cleared => {
            app.preview.markdown.toolbar = None;
            app.preview.markdown.toolbar_left = None;
        }
        toolbar::SelectionToolbarOutput::Hidden => {}
        toolbar::SelectionToolbarOutput::Drawn(hits) => {
            app.hits.selection_bar = hits;
        }
    }
    math_preview::draw_inline_math_preview(app, frame, area, (left, origin_y, key.base));
    super::seamless_popover::draw_seamless_popovers(app, frame, area);

    match outline::draw_toc(app, frame, area, pad) {
        outline::TocPaintOutput::Inactive => {
            app.preview.markdown.toc.reset_inactive();
        }
        outline::TocPaintOutput::Drawn(drawn) => {
            if let Some((track, scroll, content)) = drawn.scrollbar {
                let owner = app.editor.active().map_or(0, |doc| doc.id.0);
                crate::view::draw_scrollbar(
                    app,
                    frame,
                    ScrollArea::MarkdownToc,
                    owner,
                    track,
                    scroll,
                    content,
                );
            }
            app.hits.markdown_toc = drawn.hits;
            app.preview.markdown.toc.apply_paint_state(drawn.state);
        }
    }

    // 和编辑区的滚动条一样：平时隐藏，滚动、悬停时显示，可以拖动。
    let owner = app.editor.active().map_or(0, |doc| doc.id.0);
    crate::view::draw_viewport_scrollbar(
        app,
        frame,
        ScrollArea::Markdown,
        owner,
        app.preview.markdown.drawn,
    );
}
