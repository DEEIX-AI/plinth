//! Markdown 预览的排版和绘制，字号与间距都按逻辑像素算。
//!
//! 正文是编辑器字号的 16/13 倍。段距、行高和标题层级由 `plinth-typeset` 统一；
//! 排版要量字宽，所以在绘制
//! 时进行，结果按顶层块缓存（[`Laid`]）：文字改了只重排变了的块，宽度、字号、配色或图片大小
//! 变了才整份重排。换行时不在「，。」这类标点前面、「（“」这类标点后面断。

use plinth_i18n::t;
#[allow(
    unused_imports,
    reason = "re-exports shared items to Markdown preview submodules"
)]
use plinth_render::{Color, FontKind, Frame, Rect};
use plinth_typeset::Item;

use crate::app::preview::markdown::ImageTarget;
#[allow(
    unused_imports,
    reason = "re-exports shared items to Markdown preview submodules"
)]
use crate::app::preview::markdown::TableBar;
use crate::app::preview::markdown::properties::popup::PropertyInput;
#[allow(
    unused_imports,
    reason = "re-exports shared items to Markdown preview submodules"
)]
use crate::app::{App, Focus, ScrollArea};
#[allow(
    unused_imports,
    reason = "re-exports shared items to Markdown preview submodules"
)]
use crate::icons;
use crate::theme::Palette;

mod block_handles;
mod caret;
mod decorations;
pub(in crate::view) use decorations::draw_items;
mod guides;
mod items;
mod layout_pass;
mod line_numbers;
mod math_preview;
mod post_pass;
mod remote_image;
mod seamless_popover;
mod selection;
mod source_controls;
pub(crate) mod table;
mod table_drag;
mod toolbar;
mod viewer;

#[cfg(test)]
pub(crate) fn selection_rects_for_test(
    laid: &Laid,
    block: usize,
    body: Rect,
    range: (usize, usize),
    rope: Option<&ropey::Rope>,
) -> Vec<Rect> {
    let Some(items) = laid.block_at(block).map(plinth_typeset::LaidBlock::items) else {
        return Vec::new();
    };
    let shown: Vec<u32> = (0..items.len() as u32).collect();
    selection::row_rects(laid, block, &shown, body, range, rope)
}

pub(in crate::view) use decorations::draw_items as draw_sample_items;
pub(in crate::view) use items::draw_check as draw_task_check;
pub(in crate::view) use toolbar::{draw_strip as draw_selection_strip, toolbar_size};
pub(in crate::view) use viewer::{
    draw_diagram_view, draw_standalone_mermaid, with_isolated_typesetter,
};

use crate::app::preview::markdown::laid::*;

pub(super) type Point = (f32, f32, f32);

/// 表格被裁掉的一侧渐隐的宽度（逻辑像素），与标签栏两端的渐隐（`TAB_FADE`）相同。
const TABLE_FADE: f32 = 24.0;

impl App {
    /// 借用字体缓存更新键盘导航需要的排版坐标，不创建临时渲染器，也不改变命中区。
    pub(crate) fn layout_markdown_for_navigation(&mut self, fonts: &plinth_render::FontSystem) {
        let md = &self.preview.markdown;
        let Some(parsed) = md.session.parsed.clone() else {
            return;
        };
        let area = md.area;
        let scroll = md.scroll().min(md.max_scroll());
        self.preview.markdown.preserve_source_frame();
        let mut measurer = fonts.measurer();
        self.sync_markdown_decorations();
        let Some(layout_pass::LayoutOutcome { laid, still, .. }) = layout_pass::resolve_layout(
            self,
            &mut measurer,
            area,
            &parsed,
            scroll,
            self.active_block_selection().is_some(),
        ) else {
            return;
        };
        if !self.preview.markdown.suppress_caret_scroll_once {
            self.keep_markdown_caret_still(still, &laid);
        }
        self.preview.markdown.session.mount_view(laid);
    }
}

/// 在 `area`（窗口坐标，逻辑像素）里画当前文档的 Markdown 预览，分栏时是右半边，只看预览时
/// 是整个编辑区。
///
/// 排版结果和光标位置写回 `app.preview.markdown`，可点击范围记入 `app.hits`；需要读取的图片记进请求，下一帧再画。
fn active_live_selection(app: &App, block_selected: bool) -> Option<(usize, usize)> {
    (app.markdown_live() && !block_selected)
        .then(|| {
            let doc = app.editor.active()?;
            let rope = doc.text().rope()?;
            let (a, b) = (doc.selection.from(), doc.selection.to());
            let byte = |c: usize| rope.char_to_byte(c.min(rope.len_chars()));
            Some((byte(a), byte(b)))
        })
        .flatten()
        .filter(|(a, b)| a < b)
}

pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    let p = &app.palette.clone();
    super::background(app, frame, area);
    let md = &mut app.preview.markdown;
    md.area = area;
    let prev_scroll = md.scroll().min(md.max_scroll());
    if app
        .editor
        .active()
        .and_then(|doc| doc.path.as_deref())
        .is_some_and(|path| app.note_in_library(path))
    {
        app.ensure_note_links();
    }
    // 可编辑的预览在排版之前取得当前文字的解析结果，本帧即按最新的结构显示。
    app.parse_markdown_inline();
    app.sync_markdown_decorations();
    // 第一次解析还没回来：先留空。
    let Some(parsed) = app.preview.markdown.session.parsed.clone() else {
        return;
    };
    // A composition needs an editable leaf and a candidate-window anchor.
    // Retain the object identity until commit or cancellation.
    let rule = app
        .preedit_at(Focus::Editor)
        .is_empty()
        .then(|| app.selected_rule())
        .flatten();
    let block_selected = app.active_block_selection().is_some() || rule.is_some();
    let Some(layout_pass::LayoutOutcome {
        laid,
        reveal,
        still,
        before,
        key,
        pad,
        left,
        blank,
    }) = layout_pass::resolve_layout(
        app,
        &mut frame.measurer(),
        area,
        &parsed,
        prev_scroll,
        block_selected,
    )
    else {
        if let Some(building) = &app.preview.markdown.building {
            let percent = (building.completed_blocks() * 100 / parsed.blocks.len().max(1)) as u32;
            let text = t!("preview-markdown-layout-loading", percent = percent);
            let size = app.fonts.ui_small;
            let w = frame.measure(FontKind::Ui, size, &text);
            frame.text(
                FontKind::Ui,
                size,
                area.x + (area.w - w) * 0.5,
                area.y + (area.h + size * 0.62) * 0.5,
                &text,
                p.text_muted,
                area,
            );
        }
        return;
    };

    let suppress_scroll = std::mem::take(&mut app.preview.markdown.suppress_caret_scroll_once);
    if !suppress_scroll {
        app.keep_markdown_caret_still(still, &laid);
    }
    app.preview.markdown.session.mount_view(laid);
    app.follow_live_caret(suppress_scroll);
    // 分栏时右边跟着左边滚；刚换成只看预览时对齐一次。
    let split = area != app.layout.editor;
    if split {
        app.sync_markdown_scroll();
    } else {
        app.align_markdown_once();
    }
    app.scroll_to_pending_anchor();
    app.scroll_to_pending_source_jump();
    app.hold_book_place();
    // `layout` 刚在上面放进去，取出时一定存在。
    let mut laid = app
        .preview
        .markdown
        .session
        .layout
        .take()
        .expect("刚放进去");

    // 临时帧可以裁到可见范围，但不能用尚未计入空行的高度截短阅读位置。
    app.prepare_markdown_viewport(
        laid.pending() || (app.markdown_live() && !laid.has_source_rows()),
    );
    let scroll = app.preview.markdown.drawn.visual_offset();
    let origin_y = laid.origin_y(area.y, scroll);
    if std::mem::take(&mut app.preview.markdown.first_paint_pending) {
        let targets =
            collect_image_targets_in_band(&laid, origin_y, area.y, area.bottom(), frame.scale());
        app.warm_first_paint_markdown_images(targets);
    }
    if let Some((before, slide)) = before {
        let muted = p.text_muted;
        let moves = laid.motion_from(&before, scroll, muted, slide);
        app.start_markdown_motion(moves);
    }
    let motion = app.preview.markdown.motion.take();
    // 拖着选文字时不出复制按钮。
    let mouse = if !app.dragging() {
        app.mouse()
    } else {
        (f32::NAN, f32::NAN)
    };
    // 分栏时标出编辑区光标所在的行，便于对照两侧的位置；键盘焦点在预览上时不标出。
    let caret = (split && !app.preview.markdown.focused)
        .then(|| app.markdown_caret_source())
        .flatten()
        .and_then(|source| laid.caret_point(source));
    // 可编辑的预览：文字光标和选区（原文位置），画在预览上。在预览上点过、移过光标或者打过
    // 字之后才显示光标；刚打开、只是阅读时不显示，光标停在文首也不会落在居中的图片旁边。
    let editing = app.live_caret_shown();
    let live_caret = (app.markdown_live() && !block_selected && editing)
        .then(|| app.live_caret_source())
        .flatten();
    if let Some(source) = live_caret {
        laid.follow_caret(source);
    }
    let live_selection = active_live_selection(app, block_selected);
    let drag_paint = block_handles::prepare(
        app,
        frame,
        block_handles::PrepareDragInput {
            parsed: &parsed,
            laid: &laid,
            motion: motion.as_ref(),
            area,
            left,
            origin_y,
            live_caret,
            live_selection,
        },
    );
    let table_drag_paint = table_drag::prepare(app, &laid, motion.as_ref(), left, origin_y);
    let selection_color = if app.focus == Focus::Editor && app.window.focused {
        p.selection
    } else {
        p.selected_unfocused
    };
    let focus = app.markdown_focus() && app.focus == crate::app::Focus::Editor;
    let live = app.markdown_live();
    let virtual_tail = live && app.virtual_tail_active();
    let focus_blank_line = app.live_caret_on_blank_line();
    let preedit = app.preedit_at(Focus::Editor);
    let preedit_cursor = app.ime.prefix(preedit).chars().count();
    let focused = live_caret
        .filter(|&source| {
            focus && !virtual_tail && !focus_blank_line && laid.blank_point(source).is_none()
        })
        .and_then(|source| laid.block_at_source(source));
    let focus_sentence = (app.markdown_focus_mode() == plinth_config::FocusMode::Sentence)
        .then(|| {
            let block_idx = focused?;
            let block_range = laid.block_range(block_idx)?;
            let caret = live_caret?;
            let rope = app.editor.active()?.text().rope()?;
            let len = rope.len_bytes();
            let s0 = block_range.start.min(len);
            let s1 = block_range.end.min(len).max(s0);
            let block_str = rope.byte_slice(s0..s1).to_string();
            Some(plinth_richtext::sentence_range_at(&block_str, s0, caret))
        })
        .flatten();
    let focus_active = focus && (live_caret.is_some() || virtual_tail);
    let editing_yaml = !app.panes.drawing_background
        && app
            .overlays
            .picker
            .property
            .as_ref()
            .is_some_and(|p| p.input == PropertyInput::Source);
    let property_hover = app.overlays.context_menu.is_none()
        && !app.settings.open
        && !(app
            .overlays
            .picker
            .property
            .as_ref()
            .is_some_and(|p| p.calendar() || p.choices())
            && app.layout.picker.contains(mouse.0, mouse.1));
    let active_property = app.overlays.picker.property.as_ref().and_then(|p| p.row());

    let live_point = caret::resolve_live_caret_point(
        &laid,
        &parsed,
        motion.as_ref(),
        live_caret,
        (key.base, pad, blank, virtual_tail),
        preedit_cursor,
    );
    app.publish_source_frame(&laid, reveal);
    let drawn = {
        let md = &app.preview.markdown;
        let selection = md.selected_offsets().filter(|(a, b)| a < b);
        // 查找条在查预览的文字时，标出匹配（可编辑预览的查找匹配已统一走 `DecorationLayer::Search`）。
        let search_bar = &app.bars.search;
        let search = (app.layout.search.h > 0.0
            && md.find_doc.is_some()
            && search_bar.document() == md.find_doc.as_ref().map(|d| d.id))
        .then(|| (search_bar, search_bar.current_match()));
        let active_rope = app
            .editor
            .active()
            .and_then(|doc| doc.text().rope())
            .cloned();
        let variant = app.theme_variant();
        let wikilink_hover = (variant.style.wikilink_style != plinth_theme::WikilinkStyle::Text)
            .then(|| {
                (
                    plinth_typeset::Colors::from_theme(variant).wikilink_hover(),
                    variant.style.wikilink_radius,
                )
            });
        let ctx = items::BlockDrawCtx {
            palette: p,
            laid: &laid,
            md,
            rope: active_rope.as_ref(),
            motion: motion.as_ref(),
            drag_paint: drag_paint.as_ref(),
            table_drag_paint: table_drag_paint.as_ref(),
            search,
            selection,
            live_selection,
            selection_color,
            focused,
            focus_sentence,
            focus_active,
            live,
            key_width: key.width,
            left,
            origin_y,
            area,
            mouse,
            editing_yaml,
            property_hover,
            active_property,
            wikilink_hover,
        };
        app.hits.markdown_version = md.parsed_version();
        let mut guides = if app.markdown_layout_guides() && !app.dragging() && !app.settings.open {
            guides::Guides::new(
                &ctx,
                app.ui_input::<()>(),
                live_point.map(|(point, _)| point),
                app.pointer.modifiers.alt_key(),
            )
        } else {
            None
        };
        let drawn = items::draw_blocks(frame, &ctx, &mut app.hits, guides.as_mut());
        if let Some(guides) = guides {
            guides.paint(frame, &ctx, &parsed, &app.theme_variant().style);
        }
        drawn
    };

    if rule.is_some()
        && let Some(top) = (if let Some(next) = app.selected_rule_gap() {
            // No divider block yet. Use the space between the two measured
            // paragraph lines, only when both are laid out and leave room.
            laid.caret_point(parsed.ranges[next - 1].end - 1)
                .zip(laid.caret_point(parsed.ranges[next].start))
                .and_then(|((_, y, h), (_, bottom, _))| {
                    (bottom - y - h >= 4.).then_some((y + h + bottom) * 0.5)
                })
        } else {
            app.selected_rule_layout().and_then(|range| {
                laid.block_at_source(range.end - 1)
                    .filter(|&i| {
                        laid.block_range(i)
                            .is_some_and(|r| range.contains(&r.start) && r.end >= range.end)
                    })
                    .map(|i| laid.top(i))
            })
        })
    {
        let y = origin_y + top;
        frame.rect_clipped(
            Rect::new(left, y - 1.5, laid.width(), 4.),
            p.accent,
            2.,
            area,
        );
    }
    let prefetch_targets = collect_image_targets_in_band(
        &laid,
        origin_y,
        area.y - area.h,
        area.bottom() + area.h * 1.5,
        frame.scale(),
    );
    app.preview.markdown.session.mount_view(laid);
    app.preview.markdown.motion = motion;
    if let Some(c) =
        caret::draw_live_caret_overlay(app, frame, live_point, live_selection, (left, area, scroll))
    {
        app.ime.cursor = Some(c);
    }

    app.sync_markdown_image_requests(drawn.wanted, drawn.images, prefetch_targets);

    let laid = app
        .preview
        .markdown
        .session
        .layout
        .take()
        .expect("刚放进去");
    let motion = app.preview.markdown.motion.take();
    post_pass::draw_post_overlays(
        app,
        frame,
        post_pass::PostOverlayInput {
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
            bars: &drawn.bars,
        },
    );
}

fn collect_image_targets_in_band(
    laid: &Laid,
    origin_y: f32,
    y_min: f32,
    y_max: f32,
    scale: f32,
) -> Vec<(std::path::PathBuf, (u32, u32))> {
    let mut targets = Vec::new();
    let mut shown = Vec::new();
    let first = laid.first_visible_block(origin_y, y_min);
    for (_i, block_top, block) in laid.iter_blocks().skip(first) {
        let top = origin_y + block_top;
        if top > y_max {
            break;
        }
        if top + block.height < y_min {
            continue;
        }
        shown.clear();
        block.visible(y_min - top, y_max - top, &mut shown);
        let items = block.items();
        for &k in &shown {
            if let Item::Image { rect, path, .. } = &items[k as usize]
                && rect.w > 0.0
                && rect.h > 0.0
            {
                let size = (
                    (rect.w * scale).round() as u32,
                    (rect.h * scale).round() as u32,
                );
                // 大图由可见块提交局部请求，首帧预热和预取都不能分配整张长图。
                if !ImageTarget::needs_region(size) {
                    targets.push((path.clone(), size));
                }
            }
        }
    }
    targets
}
