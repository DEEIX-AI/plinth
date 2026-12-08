//! Markdown 预览的排版和绘制，字号与间距都按逻辑像素算。
//!
//! 正文是编辑器字号的 16/13 倍。段距、行高和标题层级由 `plinth-typeset` 统一；
//! 排版要量字宽，所以在绘制
//! 时进行，结果按顶层块缓存（[`Laid`]）：文字改了只重排变了的块，宽度、字号、配色或图片大小
//! 变了才整份重排。换行时不在「，。」这类标点前面、「（“」这类标点后面断。

use plinth_i18n::t;
use plinth_preview::markdown::properties::control::{NestedAction, PropertyControl, RowAction};
use plinth_render::{Color, FontKind, Frame, Rect, Stroke};
use plinth_richtext::{ByteOffset, overlay::ControlHandle};

use crate::app::preview::markdown::TableBar;
use crate::app::preview::markdown::properties::popup::PropertyInput;
use crate::app::preview::markdown::resize::ImageAt;
use crate::app::{App, Focus, ScrollArea};
use crate::icons;
use crate::theme::Palette;

mod block_handles;
mod caret;
mod decorations;
mod line_numbers;
mod math_preview;
mod resize;
mod selection;
pub(crate) mod table;
mod toolbar;
mod viewer;

use caret::draw_live_caret;
use line_numbers::{draw_source_numbers, number_room};
use table::{
    draw_table_col_resize_guide, draw_table_controls, draw_table_fades, draw_table_scrollbar,
};

const TOC_FLASH_RADIUS: f32 = 3.0;

use plinth_typeset::Item;
pub(in crate::view) use viewer::{draw_diagram_view, draw_standalone_mermaid};

use crate::app::preview::markdown::laid::*;
use crate::layout::drawn_scroll;

use decorations::{
    WidgetDrawCtx, draw_broken_links, draw_decoration_gaps, draw_decoration_widgets,
    draw_dimmed_directional, draw_dimmed_text_slices, draw_mark_overlay, draw_plain,
};
/// 在 `area`（窗口坐标，逻辑像素）里画当前文档的 Markdown 预览，分栏时是右半边，只看预览时
/// 是整个编辑区。
///
/// 排版结果和光标位置写回 `app.preview.markdown`，可点击范围记入 `app.hits`；需要读取的图片记进请求，下一帧再画。
pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    let p = &{ app.palette };
    frame.rect(area, p.editor_bg);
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
    let pad = if area.w >= 600.0 { PAD } else { PAD_NARROW };
    let widest = app.markdown_content_width();
    let width = (area.w - pad * 2.0).clamp(1.0, widest).floor();
    let left = (area.x + (area.w - width) / 2.0).round();
    let _ = number_room(app, frame);
    let base = app.markdown_base_size();
    let (images_version, loaded) = app.preview.markdown.images.begin_layout();
    let style = app.theme_variant().style;
    let colors = plinth_typeset::Colors::from_theme(app.theme_variant());
    let key = Key {
        theme_rev: app.theme_rev,
        width,
        base,
        line_height: app.markdown_line_height(),
        paragraph_gap: app.markdown_paragraph_gap(),
        letter_spacing: app.markdown_letter_spacing(),
        fonts: app.font_rev,
        text: p.text,
        background: p.editor_bg,
        images: images_version,
        // 可编辑的预览在左侧按原文编行号，代码块里不再另编。
        numbers: app.markdown_line_numbers_on() && !app.markdown_live(),
        tall: (area.h * TALL_SHARE).round().max(TALL_MIN),
        horizontal_scroll: true,
    };
    let source = app.preview.markdown.parse_serial;
    let block_selected = app.active_block_selection().is_some();
    let live = (!block_selected).then(|| app.live_layout_leaf()).flatten();
    let live_key = (live.as_ref()).map(|l| l.key(app.preedit_at(Focus::Editor)));
    let blank = live.as_ref().is_some_and(|l| l.blank);
    let toggled = app.preview.markdown.toggled_now.take();
    let property_changed = std::mem::take(&mut app.preview.markdown.property_layout_dirty);
    // 重排之前光标在旧排版里的高度：重排后据此保持光标在屏幕上不动（见 [`keep_caret_still`]）。
    let mut still = None;
    // 记录重排之前各块的绘制位置，重排后各块从该位置滑动到新位置（见 `BlockMotion`）。
    let mut before = None;
    // 很长的文档只保留这个范围内的块的排版结果：视口前后各两屏，以及光标、选区所在的块前后。
    let near = {
        let view = drawn_scroll(
            app.preview
                .markdown
                .scroll()
                .min(app.preview.markdown.max_scroll()),
        ) - pad;
        let around = |block: usize| block.saturating_sub(NEAR_BLOCKS)..block + NEAR_BLOCKS + 1;
        let chosen = app.preview.markdown.selection;
        let picked = (app.preview.markdown.session.layout.as_ref().zip(chosen))
            .map(|(laid, (a, b))| laid.block_range_for_selection(a, b));
        let caret = live.as_ref().map(|live| around(live.block));
        let head = (app.markdown_live() && app.live_caret_shown() && !block_selected)
            .then(|| app.live_caret_source())
            .flatten()
            .filter(|&source| live.as_ref().is_none_or(|live| live.at != source))
            .and_then(|_| app.live_leaf())
            .map(|leaf| around(leaf.block));
        Near {
            rows: (view - area.h, view + area.h * 2.0),
            blocks: caret.into_iter().chain(head).chain(picked).collect(),
        }
    };
    let active_doc_id = app.editor.active().map(|d| d.id);
    let table_widths_rev = app.preview.markdown.table_widths_rev;
    let widgets_hash = app
        .preview
        .markdown
        .session
        .decorations
        .block_widget_fingerprint();
    let mut laid =
        crate::frame_log::time_layout(|| match app.preview.markdown.session.layout.take() {
            Some(laid)
                if laid.matches_frame(
                    key,
                    source,
                    live_key.as_ref(),
                    widgets_hash,
                    table_widths_rev,
                    &near,
                    area.h,
                ) && loaded.is_empty()
                    && toggled.is_none()
                    && !property_changed =>
            {
                laid
            }
            Some(mut laid)
                if laid.can_resume(
                    key,
                    source,
                    live_key.as_ref(),
                    widgets_hash,
                    table_widths_rev,
                ) && !laid.pending()
                    && loaded.is_empty()
                    && toggled.is_none()
                    && !property_changed =>
            {
                // 纯滚动或跳转跨出 `Near` 缓冲：就地释放离屏块、重排新进入视口的块，不重建整篇排版。
                let doc_path = app.editor.active().and_then(|d| d.path.clone());
                let remote_images = app.config.markdown_remote_images != Some(false);
                let editable = app.markdown_live();
                let checked = app
                    .editor
                    .active()
                    .is_some_and(|d| app.preview.markdown.is_checked(d.revision));
                let properties = parsed
                    .properties
                    .as_ref()
                    .filter(|_| app.note_properties_available())
                    .map(|(_, fields)| app.property_panel(fields));
                let preedit = app.preedit_at(Focus::Editor).to_owned();
                let image_path = |url: &str| {
                    crate::app::preview::markdown::image_path(
                        doc_path.as_deref(),
                        url,
                        remote_images,
                    )
                };
                let token = |kind| p.token(kind);
                let input = LayoutInput {
                    rope: app.editor.active().and_then(|d| d.text().rope()),
                    preedit: &preedit,
                    surface: p.editor_bg,
                    accent: p.accent,
                    colors,
                    style: &style,
                    dark: p.dark,
                    token: &token,
                    images: &app.preview.markdown.images,
                    image_path: &image_path,
                    memo: &mut app.preview.markdown.memo,
                    toggled: &app.preview.markdown.toggled,
                    editable,
                    checked,
                    properties,
                    decorations: Some(&app.preview.markdown.session.decorations),
                    table_widths: active_doc_id
                        .and_then(|id| app.preview.markdown.table_col_widths.get(&id)),
                    table_widths_rev,
                };
                let wanted_images = laid.refresh_near(input, frame, &parsed, live.as_ref(), near);
                for (path, url) in wanted_images {
                    app.request_markdown_image(&path, &url);
                }
                laid
            }
            old => {
                // 继续上一帧未完成的排版，或视口移到了保留的范围之外：排版条件和文字都未变，选区、
                // 查找结果和光标位置保留。
                let resumed = old.as_ref().is_some_and(|l| {
                    l.can_resume(
                        key,
                        source,
                        live_key.as_ref(),
                        widgets_hash,
                        table_widths_rev,
                    ) && loaded.is_empty()
                        && toggled.is_none()
                });
                // 文字变了：选区、查找用的文字作废。只是重排（宽度、图片变了）时选区留着。
                if old.as_ref().is_none_or(|l| l.source != source) {
                    app.preview.markdown.selection = None;
                }
                let current_rev = app.editor.active().map(|d| d.revision);
                let mut slide = false;
                if !resumed {
                    app.preview.markdown.find_doc = None;
                    still = app
                        .markdown_live()
                        .then(|| app.live_caret_source())
                        .flatten()
                        .and_then(|caret| {
                            app.old_markdown_caret(old.as_ref(), source, live_key.as_ref(), caret)
                        });
                    slide = std::mem::take(&mut app.preview.markdown.slide);
                    let motion = app.preview.markdown.motion.as_ref();
                    // 纯文字输入（已有编辑态且版本号或 IME preedit 变化）不触发块滑动与淡入动画，跳过对整篇拍快照并清理旧动画。
                    let typing = old
                        .as_ref()
                        .is_some_and(|l| l.is_typing_update(current_rev, live_key.as_ref()));
                    if (typing && !slide) || app.preview.markdown.table_col_resize.is_some() {
                        app.preview.markdown.motion = None;
                    } else {
                        before = old
                            .as_ref()
                            .filter(|l| l.key == key && app.markdown_live())
                            .map(|l| {
                                (
                                    l.snapshot_before(
                                        prev_scroll,
                                        |i| motion.map_or(0.0, |m| m.offset(i)),
                                        current_rev,
                                    ),
                                    slide,
                                )
                            });
                    }
                }
                // 单块常规实时输入快路径：条件、挂件与块数未变且无需过渡动画时，就地重排改动的块。
                let doc_path = app.editor.active().and_then(|d| d.path.clone());
                let remote_images = app.config.markdown_remote_images != Some(false);
                let editable = app.markdown_live();
                let checked = app
                    .editor
                    .active()
                    .is_some_and(|d| app.preview.markdown.is_checked(d.revision));
                let properties = parsed
                    .properties
                    .as_ref()
                    .filter(|_| app.note_properties_available())
                    .map(|(_, fields)| app.property_panel(fields));
                let preedit = app.preedit_at(Focus::Editor).to_owned();
                let mut old = old;
                let patched = if before.is_none()
                    && !slide
                    && !resumed
                    && loaded.is_empty()
                    && toggled.is_none()
                    && !property_changed
                    && properties.is_none()
                    && old.as_ref().is_some_and(|l| {
                        l.key == key && !l.pending() && l.block_count() == parsed.blocks.len()
                    }) {
                    let mut candidate = old.take().unwrap();
                    let image_path = |url: &str| {
                        crate::app::preview::markdown::image_path(
                            doc_path.as_deref(),
                            url,
                            remote_images,
                        )
                    };
                    let token = |kind| p.token(kind);
                    let input = LayoutInput {
                        rope: app.editor.active().and_then(|d| d.text().rope()),
                        preedit: &preedit,
                        surface: p.editor_bg,
                        accent: p.accent,
                        colors,
                        style: &style,
                        dark: p.dark,
                        token: &token,
                        images: &app.preview.markdown.images,
                        image_path: &image_path,
                        memo: &mut app.preview.markdown.memo,
                        toggled: &app.preview.markdown.toggled,
                        editable,
                        checked,
                        properties: None,
                        decorations: Some(&app.preview.markdown.session.decorations),
                        table_widths: active_doc_id
                            .and_then(|id| app.preview.markdown.table_col_widths.get(&id)),
                        table_widths_rev,
                    };
                    match candidate.patch_edited(
                        input,
                        frame,
                        &parsed,
                        source,
                        live.as_ref(),
                        near.clone(),
                    ) {
                        Some(wanted_images) => {
                            for (path, url) in wanted_images {
                                app.request_markdown_image(&path, &url);
                            }
                            Some(candidate)
                        }
                        None => {
                            old = Some(candidate);
                            None
                        }
                    }
                } else {
                    None
                };
                if let Some(laid) = patched {
                    laid
                } else {
                    // 文字未变时保留旧的各块供沿用，并记录视口顶边所在的块，排版期间保持其屏幕位置。
                    let same = (old.as_ref())
                        .filter(|l| l.source == source && l.block_count() == parsed.blocks.len());
                    let width_changed = same.is_some_and(|l| l.key.width != key.width);
                    let top = drawn_scroll(
                        app.preview
                            .markdown
                            .scroll()
                            .min(app.preview.markdown.max_scroll()),
                    );
                    let held = same.and_then(|l| l.place_at(l.content_y(top)));
                    let mut window =
                        same.map(|l| l.blocks_in(l.content_y(top) - area.h, top + area.h * 2.0));
                    let mut kept = same.map(Laid::clone_blocks);
                    let was_pending = same.is_some_and(Laid::pending);
                    // 有图片刚读好时，用到它的块大小变了，需要重排；折叠块开合时，它所在的块需要
                    // 重排；其余块沿用上次的结果。
                    let mut reuse = old.as_ref().filter(|l| l.key == key).map(|l| {
                        l.fresh()
                            .into_iter()
                            .filter(|(_, block)| {
                                !block.uses_any(&loaded)
                                    && toggled.as_deref().is_none_or(|url| !block.links_to(url))
                            })
                            .collect()
                    });
                    let deadline = app.preview.markdown.catch_up_deadline();
                    // 视口上方的块高度变化后，视口内的块可能与排版前估计的不同：仍有未排的块时再排一轮。
                    let mut laid = loop {
                        let later =
                            (kept.as_deref().zip(window.clone())).map(|(old, window)| Later {
                                old,
                                window,
                                deadline,
                            });
                        let fresh = reuse.take().unwrap_or_default();
                        let image_path = |url: &str| {
                            crate::app::preview::markdown::image_path(
                                doc_path.as_deref(),
                                url,
                                remote_images,
                            )
                        };
                        let token = |kind| p.token(kind);
                        let input = LayoutInput {
                            rope: app.editor.active().and_then(|d| d.text().rope()),
                            preedit: &preedit,
                            surface: p.editor_bg,
                            accent: p.accent,
                            colors,
                            style: &style,
                            dark: p.dark,
                            token: &token,
                            images: &app.preview.markdown.images,
                            image_path: &image_path,
                            memo: &mut app.preview.markdown.memo,
                            toggled: &app.preview.markdown.toggled,
                            editable,
                            checked,
                            properties: properties.clone(),
                            decorations: Some(&app.preview.markdown.session.decorations),
                            table_widths: active_doc_id
                                .and_then(|id| app.preview.markdown.table_col_widths.get(&id)),
                            table_widths_rev,
                        };
                        let (laid, wanted_images) = Laid::build(
                            input,
                            frame,
                            &parsed,
                            key,
                            source,
                            live.as_ref(),
                            fresh,
                            later,
                            Some(near.clone()),
                        );
                        for (path, url) in wanted_images {
                            app.request_markdown_image(&path, &url);
                        }
                        let y = held.map_or(top - pad, |(i, off)| {
                            laid.top(i) + off.min(laid.room_below(i))
                        });
                        let seen = laid.blocks_in(y, y + area.h);
                        if window.as_ref() == Some(&seen) || !laid.has_stale_in(seen.clone()) {
                            break laid;
                        }
                        (reuse, window) = (Some(laid.fresh()), Some(seen));
                        kept = Some(laid.into_blocks());
                    };
                    // 分帧排版和图片加载完成后，视口顶边所在块的屏幕位置不变。
                    let anchored =
                        width_changed || was_pending || laid.pending() || !loaded.is_empty();
                    if let Some((i, off)) = held.filter(|_| anchored) {
                        let y = laid.top(i) + off.min(laid.room_below(i)) + pad;
                        app.preview.markdown.set_scroll(y);
                        still = None;
                    }
                    app.preview.markdown.finish_catch_up(laid.pending());
                    // 释放了要画的项的块不再使用排版缓存，缓存只保留其余的块用到的条目。
                    laid.sweep_memo(&mut app.preview.markdown.memo);
                    laid.restore_hscroll_from(old.as_ref());
                    laid
                }
            }
        });
    crate::frame_log::time_layout(|| laid.place(left, pad, app.live_upstream()));
    app.preview.markdown.height = laid.height + pad * 2.0;
    if app.markdown_live() && app.virtual_tail_active() {
        let (_, tail_y, tail_h) = App::virtual_tail_caret_point(&laid);
        app.preview.markdown.height = app.preview.markdown.height.max(tail_y + tail_h + pad);
    }
    // 可编辑的预览与编辑区相同：内容高于一屏时，最后一行下方可以滚出一段空白。
    if app.markdown_live() && app.preview.markdown.height > area.h {
        app.preview.markdown.height += area.h * crate::layout::OVERSCROLL;
    }
    app.keep_markdown_caret_still(still, &laid);
    app.preview.markdown.session.mount_view(laid);
    app.follow_live_caret();
    // 分栏时右边跟着左边滚；刚换成只看预览时对齐一次。
    let split = area != app.layout.editor;
    if split {
        app.sync_markdown_scroll();
    } else {
        app.align_markdown_once();
    }
    app.scroll_to_pending_anchor();
    app.hold_book_place();
    // `layout` 刚在上面放进去，取出时一定存在。
    let mut laid = app
        .preview
        .markdown
        .session
        .layout
        .take()
        .expect("刚放进去");

    let scroll = app.clamp_markdown_scroll(laid.pending());
    let origin_y = laid.origin_y(area.y, scroll);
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
    let live_selection = live_caret
        .and_then(|_| {
            let doc = app.editor.active()?;
            let rope = doc.text().rope()?;
            let (a, b) = (doc.selection.from(), doc.selection.to());
            let byte = |c: usize| rope.char_to_byte(c.min(rope.len_chars()));
            Some((byte(a), byte(b)))
        })
        .filter(|(a, b)| a < b);
    let focus = app.markdown_focus() && app.focus == crate::app::Focus::Editor;
    let live = app.markdown_live();
    let can_pick_code_lang = live
        && app
            .editor
            .active()
            .is_some_and(|d| d.readonly_reason().is_none());
    let label_size = app.fonts.ui_small;
    let virtual_tail = live && app.virtual_tail_active();
    let focus_blank_line = app.live_caret_on_blank_line();
    let preedit = app.preedit_at(Focus::Editor);
    let preedit_cursor = app.ime.prefix(preedit).chars().count();
    let md = &mut app.preview.markdown;
    let selection = md
        .selection
        .map(|(a, b)| (a.min(b), a.max(b)))
        .filter(|(a, b)| a < b);
    // 查找条在查预览的文字时，标出匹配（可编辑预览的查找匹配已统一走 `DecorationLayer::Search`）。
    let search = &app.bars.search;
    let matches = (app.layout.search.h > 0.0
        && md.find_doc.is_some()
        && search.document() == md.find_doc.as_ref().map(|d| d.id))
    .then(|| (search, search.current_match()));
    let mut wanted = Vec::new();
    // 这一帧绘制范围内的图片。
    let mut images = Vec::new();
    let mut shown = Vec::new();
    // 可横向滚动的表格的滚动条，各块绘制完成后再绘制：（块，表格，显示区域，滚动位置）。
    let mut bars = Vec::new();
    let first = laid.first_visible_block(origin_y, area.y);
    // 专注模式：光标所在的块以外画得淡一些；位于空行或文末虚拟新增空行时所有块均淡化。
    let focused = live_caret
        .filter(|&source| {
            focus && !virtual_tail && !focus_blank_line && laid.blank_point(source).is_none()
        })
        .and_then(|source| laid.block_at_source(source));
    let focus_active = focus && (live_caret.is_some() || virtual_tail);
    let editing_yaml = !app.panes.drawing_background
        && app
            .overlays
            .picker
            .property
            .as_ref()
            .is_some_and(|p| p.input == PropertyInput::Source);
    if let Some(range) = live_selection.filter(|_| motion.as_ref().is_none_or(|m| !m.moving())) {
        selection::draw_gaps(frame, &laid, left, origin_y, area, range, p.selection);
    }
    if !md.session.decorations.is_empty() && motion.as_ref().is_none_or(|m| !m.moving()) {
        draw_decoration_gaps(frame, &laid, &md.session.decorations, left, origin_y, area);
    }
    for (i, block_top, block) in laid.iter_blocks().skip(first) {
        let opacity = if focus_active {
            if focused == Some(i) {
                1.0
            } else {
                crate::theme::FOCUS_DIM
            }
        } else {
            1.0
        };
        let offset = |i: usize| motion.as_ref().map_or(0.0, |m| m.offset(i));
        let top = origin_y + block_top + offset(i);
        if top > area.bottom() {
            break;
        }
        if top + block.height < area.y {
            continue;
        }
        let whole = area;
        // 滑动过程中每块只绘制到下一块（同样在滑动）的上边缘：变高的块逐渐显露，
        // 变矮的块不与下方滑上来的块重叠。
        let area = match &motion {
            Some(m) if m.moving() => {
                let next = laid
                    .tops()
                    .get(i + 1)
                    .map_or(f32::INFINITY, |t| origin_y + t + offset(i + 1));
                let (y0, y1) = (top.max(area.y), next.min(area.bottom()));
                Rect::new(area.x, y0, area.w, (y1 - y0).max(0.0))
            }
            _ => area,
        };
        let fading = motion.as_ref().map_or(&[][..], |m| m.fading(i));
        let fade = motion.as_ref().map_or(1.0, |m| m.clock.progress());
        let fixed = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);
        // 刚显示原文的块：渲染结果另有偏移，原文裁剪到渲染结果的上边缘。
        let inner = motion.as_ref().and_then(|m| m.inner(i));
        let reach = inner.map_or(0.0, |(_, d)| d.abs());
        block.visible(
            area.y - top - reach,
            area.bottom() - top + reach,
            &mut shown,
        );
        if let Some(leaving) = motion.as_ref().and_then(|m| m.leaving(i)) {
            let at = origin_y + laid.top(i) + leaving.offset * (1.0 - fade);
            let clip = Rect::new(whole.x, whole.y, whole.w, (top - whole.y).max(0.0));
            let alpha = 1.0 - motion.as_ref().map_or(1.0, |m| m.clock.linear());
            let source = &leaving.old.items()[..leaving.items as usize];
            frame.with_opacity(alpha, |frame| draw_plain(frame, source, (left, at), clip));
        }
        // The inline YAML editor paints directly on the panel, replacing the preview text.
        let yaml_editor = (i == 0 && editing_yaml)
            .then(|| block.property_control_box(&PropertyControl::Raw))
            .flatten();
        frame.with_fade(p.editor_bg, opacity, |frame| {
            let items = block.items();
            let row_selection = live_selection.filter(|_| {
                inner.is_none()
                    && motion.as_ref().is_none_or(|m| !m.moving())
                    && !shown.iter().any(|&k| {
                        matches!(items[k as usize], Item::Code { .. } | Item::Table { .. })
                    })
            });
            if let Some(range) = row_selection {
                selection::draw(
                    frame,
                    &laid,
                    i,
                    &shown,
                    Rect::new(left, top, key.width, block.height),
                    area,
                    range,
                    p.selection,
                );
            }
            let property_hover = app.overlays.context_menu.is_none()
                && !app.settings.open
                && !(app
                    .overlays
                    .picker
                    .property
                    .as_ref()
                    .is_some_and(|p| p.calendar() || p.choices())
                    && app.layout.picker.contains(mouse.0, mouse.1));
            let hovered_property = (i == 0 && property_hover)
                .then(|| {
                    shown.iter().find_map(|&index| {
                        let Item::Control {
                            rect,
                            handle: PropertyControl::Row(index, RowAction::Highlight),
                        } = &items[index as usize]
                        else {
                            return None;
                        };
                        fixed(rect)
                            .intersect(area)
                            .contains(mouse.0, mouse.1)
                            .then_some(*index)
                    })
                })
                .flatten();
            let active_property = app.overlays.picker.property.as_ref().and_then(|p| p.row());
            for (k, item) in shown.iter().map(|&k| (k as usize, &items[k as usize])) {
                let (top, area) = match inner {
                    Some((first, d)) if k >= first => (top + d, area),
                    Some((_, d)) => {
                        let edge = (top + block.preview_split().map_or(0.0, |p| p.1) + d)
                            .min(area.bottom());
                        (
                            top,
                            Rect::new(area.x, area.y, area.w, (edge - area.y).max(0.0)),
                        )
                    }
                    None => (top, area),
                };
                // 可横向滚动的表格中的项：按滚动位置左移，裁剪到正文一栏内。
                let (off, strip) = laid.shift(i, k);
                let area = strip.map_or(area, |s| area.intersect(fixed(&s)));
                let left = left - off;
                let at = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);
                match item {
                    Item::Text {
                        x,
                        baseline,
                        text,
                        font,
                        faux,
                        size,
                        color,
                        span,
                    } => {
                        if yaml_editor.is_some_and(|(y, h)| (y..y + h).contains(baseline)) {
                            continue;
                        }
                        let mut span_overlays: Vec<(Rect, plinth_richtext::MarkStyle)> = Vec::new();
                        let mut dimmed_ranges: Vec<(usize, usize, f32)> = Vec::new();
                        if let Some(span) = span {
                            let from = laid.block_start(i) + span.start;
                            let to = from + span.advances.len();
                            let span_rect = |a: usize, b: usize| -> Option<Rect> {
                                let (a, b) = (a.max(from), b.min(to));
                                if a >= b {
                                    return None;
                                }
                                let (a, b) = (a - from, b - from);
                                let (x0, x1) = span.visual_range(a, b);
                                let (y0, h) = line_box(top + baseline, *size);
                                Some(Rect::new(left + x + x0, y0, x1 - x0, h))
                            };
                            let mut mark = |a: usize, b: usize, color: Color| {
                                if a == b {
                                    let (x0, _) = span.visual_range(a - from, a - from);
                                    let (y0, h) = line_box(top + baseline, *size);
                                    let rect = Rect::new(left + x + x0, y0, 2.0, h);
                                    frame.rect_clipped(rect, color, 1.0, area);
                                } else if let Some(r) = span_rect(a, b) {
                                    frame.rect_clipped(r, color, 2.0, area);
                                }
                            };
                            if let Some((search, current)) = matches {
                                for &(a, b) in search.matches_in(from, to) {
                                    let color = if current == Some((a, b)) {
                                        p.search_current
                                    } else {
                                        p.search_match
                                    };
                                    mark(a, b, color);
                                }
                            }
                            if let Some((a, b)) = selection {
                                mark(a, b, p.selection);
                            }
                            let start = laid.block_range(i).map_or(0, |r| r.start);
                            let local = |s: usize| span.chars_before(text, s.saturating_sub(start));
                            if !md.session.decorations.is_empty()
                                && let Some(first) = span.source_of(text, 0)
                                && let Some(last) = span.source_of(text, span.advances.len())
                            {
                                let (s0, s1) = (start + first, start + last);
                                for dec in md.session.decorations.in_range(
                                    plinth_richtext::ByteOffset::range(s0..s1.max(s0 + 1)),
                                ) {
                                    if let plinth_richtext::DecorationKind::Mark { style } =
                                        dec.kind
                                    {
                                        let l0 = local(dec.range.start.0).min(span.advances.len());
                                        let l1 = local(dec.range.end.0).min(span.advances.len());
                                        let (a, b) = (from + l0, from + l1);
                                        match style {
                                            plinth_richtext::MarkStyle::Background(bg) => {
                                                mark(a, b, bg);
                                            }
                                            plinth_richtext::MarkStyle::Dimmed(factor) => {
                                                if l0 < l1 {
                                                    dimmed_ranges.push((l0, l1, factor));
                                                }
                                            }
                                            other => {
                                                if let Some(r) = span_rect(a, b) {
                                                    span_overlays.push((r, other));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some((a, b)) = live_selection
                                && row_selection.is_none()
                                && span.source.is_some()
                            {
                                mark(from + local(a), from + local(b), p.selection);
                            }
                        }
                        let draw_color = if fading.contains(&k) {
                            color.alpha(color.a * fade)
                        } else {
                            *color
                        };
                        if let Some(span) = span {
                            if span.rtl || text.chars().any(plinth_render::needs_shaping) {
                                if dimmed_ranges.is_empty() {
                                    frame.directional_text(
                                        *font,
                                        *faux,
                                        *size,
                                        (left + x, top + baseline),
                                        text,
                                        &span.advances,
                                        span.rtl,
                                        draw_color,
                                        area,
                                    );
                                } else {
                                    draw_dimmed_directional(
                                        frame,
                                        (*font, *faux, *size),
                                        (left + x, top + baseline),
                                        text,
                                        span,
                                        (draw_color, &dimmed_ranges),
                                        area,
                                    );
                                }
                            } else if dimmed_ranges.is_empty() {
                                frame.text_faux_advances(
                                    *font,
                                    *faux,
                                    *size,
                                    left + x,
                                    top + baseline,
                                    text,
                                    &span.advances,
                                    span.lead_shift,
                                    draw_color,
                                    area,
                                );
                            } else {
                                draw_dimmed_text_slices(
                                    frame,
                                    (*font, *faux, *size),
                                    (left + x, top + baseline),
                                    text,
                                    (&span.advances, span.lead_shift),
                                    (draw_color, &dimmed_ranges),
                                    area,
                                );
                            }
                        } else {
                            frame.text_faux(
                                *font,
                                *faux,
                                *size,
                                left + x,
                                top + baseline,
                                text,
                                draw_color,
                                area,
                            );
                        }
                        for (r, style) in span_overlays {
                            draw_mark_overlay(frame, r, style, area);
                        }
                    }
                    Item::Fill {
                        rect,
                        color,
                        radius,
                    } => frame.rect_clipped(at(rect), *color, *radius, area),
                    Item::Corners { rect, color, radii } => {
                        frame.rect_corners(at(rect), *color, *radii, area);
                    }
                    Item::Image {
                        rect,
                        path,
                        at: spot,
                    } => {
                        let r = at(rect);
                        let image = ImageAt {
                            rect: r,
                            block: i,
                            item: k,
                            editable: spot.is_some() && live,
                        };
                        app.hits.markdown_images.push(image);
                        let scale = frame.scale();
                        let size = ((r.w * scale).round() as u32, (r.h * scale).round() as u32);
                        let drawn = md.images.pixels_for(path, size);
                        match drawn {
                            Some(px) => {
                                frame.pixels((r.x, r.y), px.width, px.height, &px.rgba, area)
                            }
                            None => wanted.push((path.clone(), size)),
                        }
                        images.push(path.clone());
                        // 本地图片可从右键菜单在新标签中打开。
                        if md.images.is_local(path) {
                            app.hits.markdown_pictures.push((r, path.clone()));
                        }
                    }
                    Item::Control { rect, handle } => {
                        let r = at(rect).intersect(area);
                        if r.w <= 0.0 || r.h <= 0.0 {
                            continue;
                        }
                        let hovered = property_hover && r.contains(mouse.0, mouse.1);
                        match handle {
                            PropertyControl::Row(index, RowAction::Highlight) => {
                                if active_property == Some(*index) {
                                    frame.rect_clipped(r, p.selected_unfocused, 6.0, area);
                                } else if hovered_property == Some(*index) {
                                    frame.rect_clipped(r, p.hover, 6.0, area);
                                }
                                continue;
                            }
                            PropertyControl::Row(index, RowAction::Delete) => {
                                if hovered_property == Some(*index)
                                    || active_property == Some(*index)
                                {
                                    if hovered {
                                        frame.rect_clipped(
                                            r.inset(2.0, 3.0),
                                            p.error.alpha(0.12),
                                            5.0,
                                            area,
                                        );
                                    }
                                    draw_property_delete(
                                        frame,
                                        r,
                                        if hovered { p.error } else { p.text_muted },
                                        area,
                                    );
                                }
                            }
                            PropertyControl::Row(_, RowAction::RemoveItem(_))
                            | PropertyControl::Nested(_, NestedAction::Delete)
                                if hovered =>
                            {
                                let (rx, ry) = (r.x + r.w * 0.48, r.y + r.h * 0.5);
                                let d = 2.6;
                                frame.rect_clipped(r.inset(1.5, 2.5), p.hover, 4.0, area);
                                frame.stroke(
                                    &[
                                        Stroke::Line(rx - d, ry - d, rx + d, ry + d),
                                        Stroke::Line(rx + d, ry - d, rx - d, ry + d),
                                    ],
                                    1.1,
                                    p.text_muted,
                                    area,
                                );
                            }
                            _ if hovered && property_button(handle) => {
                                frame.rect_clipped(r.inset(1.0, 1.0), p.hover, 6.0, area)
                            }
                            _ => {}
                        }
                        app.hits
                            .push_control(r, ControlHandle::Property(handle.clone()));
                    }
                    Item::Link {
                        rect,
                        url,
                        underline,
                    } => {
                        let r = at(rect).intersect(area);
                        if r.w > 0.0 && r.h > 0.0 {
                            if let Some((line, color)) = underline
                                && r.contains(mouse.0, mouse.1)
                            {
                                frame.rect_clipped(at(line), *color, 0.0, area);
                            }
                            if let Some(rel) = url.strip_prefix(CALLOUT)
                                && let Ok(rel) = rel.parse::<usize>()
                            {
                                if live && r.contains(mouse.0, mouse.1) {
                                    frame.rect_clipped(r, p.hover, 5.0, area);
                                }
                                let start = laid.block_range(i).map_or(0, |br| br.start);
                                let abs = start.saturating_add(rel);
                                app.hits.push_control(
                                    r,
                                    ControlHandle::CalloutKindBadge(ByteOffset::range(abs..abs)),
                                );
                                continue;
                            }
                            app.hits.markdown_links.push((r, url.to_string()));
                        }
                    }
                    Item::Check {
                        rect,
                        checked,
                        source,
                    } => {
                        let r = at(rect);
                        draw_check(frame, p, r, *checked, area);
                        // 可点击范围比框向外扩展一圈，较小的框也易于点中。
                        let hit = r.inset(-3.0, -3.0).intersect(area);
                        if hit.w > 0.0 && hit.h > 0.0 {
                            let start = laid.block_range(i).map_or(0, |r| r.start);
                            let at = start.saturating_add(*source as usize);
                            app.hits.markdown_links.push((hit, format!("{TASK}{at}")));
                        }
                    }
                    Item::Path {
                        strokes,
                        width,
                        color,
                        ..
                    } => {
                        let moved: Vec<Stroke> = strokes
                            .iter()
                            .map(|&s| plinth_typeset::shift(s, left, top))
                            .collect();
                        frame.stroke(&moved, *width, *color, area);
                    }
                    Item::Polygon { points, color, .. } => {
                        let moved: Vec<(f32, f32)> =
                            points.iter().map(|&(x, y)| (x + left, y + top)).collect();
                        frame.polygon(&moved, *color, area);
                    }
                    Item::Table {
                        rect,
                        aligns,
                        cols,
                        rows,
                        ..
                    } => {
                        let r = at(rect);
                        let visible = r.intersect(area);
                        if visible.w > 0.0 && visible.h > 0.0 {
                            let range = laid.block_range(i).cloned().unwrap_or(0..0);
                            app.hits.markdown_tables.push(crate::app::hits::TableHit {
                                block: i,
                                range,
                                rect: r,
                                visible,
                                cols: cols.clone(),
                                rows: rows.clone(),
                                aligns: aligns.clone(),
                            });
                        }
                    }
                    Item::Spot { .. } => {}
                    Item::Code {
                        rect,
                        text,
                        lang,
                        fence,
                        diagram,
                    } => {
                        let r = at(rect);
                        app.hits.markdown_codes.push(r);
                        let hovered =
                            r.contains(mouse.0, mouse.1) && area.contains(mouse.0, mouse.1);
                        let button = copy_button(r);
                        let leftmost = if *diagram {
                            Rect {
                                x: button.x - button.w - 4.0,
                                ..button
                            }
                        } else {
                            button
                        };
                        let label = if lang.is_empty() {
                            t!("preview-markdown-code-plain")
                        } else if lang.eq_ignore_ascii_case("mermaid") {
                            "Mermaid"
                        } else {
                            plinth_syntax::resolve_fence(lang).map_or(lang.as_ref(), |l| l.name)
                        };
                        let can_pick = fence.is_some() && can_pick_code_lang;
                        let lang_w = (frame.measure(FontKind::Ui, label_size, label) + 16.0).ceil();
                        let active_block = live_caret.is_some_and(|c| {
                            laid.block_range(i)
                                .is_some_and(|br| br.start <= c && c <= br.end)
                        });
                        let lang_rect = if hovered {
                            let x = leftmost.x - lang_w - 4.0;
                            (x >= r.x + 6.0).then(|| Rect::new(x, button.y, lang_w, button.h))
                        } else if (!*diagram && !lang.is_empty()) || (can_pick && active_block) {
                            let x = r.right() - lang_w - 6.0;
                            (x >= r.x + 6.0).then(|| Rect::new(x, button.y, lang_w, button.h))
                        } else {
                            None
                        };
                        if let Some(lang_rect) = lang_rect {
                            let pill_hovered = can_pick && lang_rect.contains(mouse.0, mouse.1);
                            if hovered || (lang.is_empty() && can_pick && active_block) {
                                frame.rect_clipped(lang_rect, p.editor_bg, 6.0, area);
                                let bg_alpha = if pill_hovered {
                                    0.14
                                } else if hovered {
                                    0.08
                                } else {
                                    0.05
                                };
                                frame.rect_clipped(lang_rect, p.text.alpha(bg_alpha), 6.0, area);
                            }
                            let ink = if pill_hovered {
                                p.text
                            } else if hovered {
                                p.text_muted
                            } else {
                                p.text_muted.alpha(p.text_muted.a * 0.8)
                            };
                            let ty = lang_rect.y + lang_rect.h * 0.5 + label_size * 0.35;
                            frame.text(
                                FontKind::Ui,
                                label_size,
                                lang_rect.x + 8.0,
                                ty,
                                label,
                                ink,
                                area,
                            );
                            if can_pick && let Some(fence) = fence {
                                let abs_fence =
                                    laid.block_range(i).map_or(0, |br| br.start) + *fence as usize;
                                app.hits.push_control(
                                    lang_rect,
                                    ControlHandle::CodeLanguageBadge(ByteOffset::range(
                                        abs_fence..abs_fence,
                                    )),
                                );
                            }
                        }
                        if hovered {
                            code_button(frame, p, button, area, icons::copy);
                            app.hits.markdown_links.push((button, COPY.to_owned()));
                            app.hits.markdown_copy = Some(text.clone());
                            // 图的复制按钮左侧另有全屏查看按钮。
                            if *diagram {
                                code_button(frame, p, leftmost, area, icons::expand);
                                app.hits.markdown_links.push((leftmost, EXPAND.to_owned()));
                                app.hits.markdown_expand = Some(text.clone());
                            }
                        }
                    }
                }
            }
        });
        for (s, scroller) in block.scrollers().iter().enumerate() {
            bars.push((i, s, fixed(&scroller.rect), laid.hscroll_of(i, s)));
        }
    }
    if live
        && app.layout.search.h > 0.0
        && let Some(doc) = app.editor.active()
        && search.document() == Some(doc.id)
        && let Some(rope) = doc.text().rope()
    {
        decorations::draw_empty_search_matches(
            frame,
            &laid,
            (search, rope),
            (left, origin_y),
            area,
            (p.search_match, p.search_current),
        );
    }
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
    for &(i, s, strip, off) in &bars {
        let Some(scroller) = laid.block_at(i).and_then(|b| b.scroller(s)) else {
            continue;
        };
        draw_table_fades(frame, p, scroller, strip, off, area);
        let bar = TableBar {
            key: (i, s),
            track: strip.intersect(area),
            content: scroller.content,
        };
        if strip.contains(mouse.0, mouse.1) {
            chosen = Some((bar, off, true));
        } else if chosen.is_none() && md.last_table == Some((i, s)) {
            chosen = Some((bar, off, false));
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
    // 光标的绘制位置：找不到时（空文档、光标在第一块之前）位于内容左上角。
    // 滑动过程中随所在的块移动。
    let live_point = if virtual_tail {
        let (x, y, h) = App::virtual_tail_caret_point(&laid);
        let body = (plinth_render::FontKind::Body, Default::default(), key.base);
        Some(((x, y, h), Some(Some(body))))
    } else {
        live_caret.and_then(|source| {
            let point = laid
                .preedit_point(source, preedit_cursor)
                .or_else(|| laid.caret_point(source));
            if point.is_none()
                && parsed
                    .properties
                    .as_ref()
                    .is_some_and(|&(end, _)| source < end)
            {
                return None;
            }
            let (x, y, h) = point.unwrap_or((0.0, pad, line_box(0.0, key.base).1));
            let gap_row = laid.blank_point(source).is_some();
            // 空行的命中高度由段距决定：槽位高于正文光标时按正文字号居中，窄槽位保留安全高度避免撞进邻接段落。
            let (y, h) = if gap_row {
                let (_, body_height) = line_box(0.0, key.base);
                if h > body_height {
                    (y + (h - body_height) / 2.0, body_height)
                } else {
                    (y, h)
                }
            } else {
                (y, h)
            };
            let block = laid.block_at_source(source);
            let shift = motion.as_ref().zip(block).map_or(0.0, |(m, b)| {
                // 光标位于刚显示原文的块的渲染结果中时，加上渲染结果的偏移。
                let below = laid
                    .block_at(b)
                    .and_then(|block| block.preview_split())
                    .map(|(_, top)| top + laid.top(b) + pad);
                let inner = m
                    .inner(b)
                    .filter(|_| below.is_some_and(|top| y + h / 2.0 >= top));
                m.offset(b) + inner.map_or(0.0, |(_, d)| d)
            });
            let point = (x, y + shift, h);
            // 正文中的组字文字已排入所在的行，不再在其上重复绘制。
            let inline = laid.has_preedit();
            // 段落之后的空行上组字使用正文的字体，不沿用上方标题的字体。
            let body = (plinth_render::FontKind::Body, Default::default(), key.base);
            let font = if blank || gap_row {
                Some(body)
            } else {
                laid.font_at(source)
            };
            Some((point, (!inline).then_some(font)))
        })
    };
    md.session.mount_view(laid);
    md.motion = motion;
    // 与源代码的光标相同，只在编辑区持有焦点时绘制；焦点在终端、查找条等处时不显示，
    // 也不占用输入法候选窗的位置。
    if let Some(((x, y, h), font)) = live_point.filter(|_| {
        app.focus == Focus::Editor
            && app.active_table_selection().is_none()
            && app.active_block_selection().is_none()
            && (live_selection.is_none() || !app.preedit_at(Focus::Editor).is_empty())
    }) {
        let (x, y) = (left + x, area.y - scroll + y);
        app.ime.cursor = Some(draw_live_caret(app, frame, (x, y, h), font, area));
        if app.slash_hint_visible() {
            caret::draw_slash_hint(frame, p, (x, y, h), key.base, area);
        }
    }
    let missing: Vec<_> = wanted.iter().map(|(path, _)| path.clone()).collect();
    for (path, size) in wanted {
        app.request_markdown_pixels(&path, size);
    }
    app.release_markdown_images(&images, &missing);
    draw_table_scrollbar(app, frame, chosen, area);
    draw_table_col_resize_guide(app, frame, area);
    if live {
        draw_table_controls(app, frame, area, mouse);
    }
    if let Some(bar) = caret_bar {
        frame.rect_clipped(bar, p.accent.alpha(0.7), 1.0, area);
    }
    draw_source_numbers(app, frame, area);
    draw_heading_badges(app, frame, area, left, origin_y, live_caret, live_selection);
    block_handles::sync_and_draw(app, frame, area, left, origin_y, live_caret, live_selection);
    draw_broken_links(app, frame, area);
    toolbar::draw_selection_toolbar(app, frame, area);
    math_preview::draw_inline_math_preview(app, frame, area, (left, origin_y, key.base));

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

fn draw_property_delete(frame: &mut Frame<'_>, rect: Rect, color: Color, clip: Rect) {
    let x = rect.x + rect.w * 0.5;
    let y = rect.y + rect.h * 0.5;
    frame.stroke(
        &[
            Stroke::Line(x - 5.0, y - 3.0, x + 5.0, y - 3.0),
            Stroke::Line(x - 1.5, y - 5.0, x + 1.5, y - 5.0),
            Stroke::Line(x - 3.5, y - 3.0, x - 3.0, y + 5.0),
            Stroke::Line(x + 3.5, y - 3.0, x + 3.0, y + 5.0),
            Stroke::Line(x - 3.0, y + 5.0, x + 3.0, y + 5.0),
            Stroke::Line(x - 1.0, y - 0.75, x - 1.0, y + 2.5),
            Stroke::Line(x + 1.0, y - 0.75, x + 1.0, y + 2.5),
        ],
        1.1,
        color,
        clip,
    );
}

fn property_button(handle: &PropertyControl) -> bool {
    matches!(
        handle,
        PropertyControl::Add
            | PropertyControl::Toggle
            | PropertyControl::Fields
            | PropertyControl::Source
            | PropertyControl::Cancel
            | PropertyControl::Row(_, RowAction::Type | RowAction::AddItem)
            | PropertyControl::Nested(
                _,
                NestedAction::Type
                    | NestedAction::Bool
                    | NestedAction::AddKey
                    | NestedAction::AddItem
            )
    )
}

/// 表格被裁掉的一侧渐隐的宽度（逻辑像素），与标签栏两端的渐隐（`TAB_FADE`）相同。
const TABLE_FADE: f32 = 24.0;

/// mermaid 图的高度上限占预览区高度的比例。
const TALL_SHARE: f32 = 0.66;
/// mermaid 图高度上限的最小值（逻辑像素）。
const TALL_MIN: f32 = 320.0;

/// 绘制代码块或图右上角的一个按钮：不透明底色遮住下方内容，中间绘制图标 `icon`。
fn code_button(
    frame: &mut Frame<'_>,
    p: &Palette,
    button: Rect,
    clip: Rect,
    icon: fn(&mut Frame<'_>, (f32, f32), Color, Rect),
) {
    frame.rect_clipped(button, p.editor_bg, 6.0, clip);
    frame.rect_clipped(button, p.text.alpha(0.08), 6.0, clip);
    let center = (button.x + button.w / 2.0, button.y + button.h / 2.0);
    icon(frame, center, p.text_muted, clip);
}

/// 返回代码块 `code`（屏幕坐标，逻辑像素）右上角的复制按钮。
///
/// 边长 28 逻辑像素，离代码块右边和上边各 6 逻辑像素（经验值）。
pub(crate) fn copy_button(code: Rect) -> Rect {
    const SIZE: f32 = 28.0;
    Rect::new(code.right() - SIZE - 6.0, code.y + 6.0, SIZE, SIZE)
}

/// 任务列表的勾选框（逻辑像素）：选中时填强调色并画对勾，未选中时只画一个细边框。
fn draw_check(frame: &mut Frame<'_>, p: &Palette, r: Rect, checked: bool, clip: Rect) {
    if checked {
        frame.rect_clipped(r, p.accent, 3.0, clip);
        let (x, y, w, h) = (r.x, r.y, r.w, r.h);
        let mark = [
            Stroke::Line(x + w * 0.26, y + h * 0.52, x + w * 0.43, y + h * 0.69),
            Stroke::Line(x + w * 0.43, y + h * 0.69, x + w * 0.75, y + h * 0.33),
        ];
        frame.stroke(&mark, 1.5, p.text_on_accent, clip);
    } else {
        frame.rect_clipped(r, p.text_muted.alpha(0.6), 3.0, clip);
        frame.rect_clipped(r.inset(1.0, 1.0), p.editor_bg, 2.0, clip);
    }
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

#[cfg(test)]
pub(crate) mod tests;
