//! Markdown 预览排版决策管线：缓存命中、`Near` 就地刷新、单块快路径与分帧重排。

use std::path::PathBuf;

use plinth_render::{FontMeasurer, Rect};
use plinth_richtext::LiveLeaf;

use crate::app::{App, Focus};
use crate::frame_log::time_layout;
use crate::layout::drawn_scroll;

use crate::app::preview::markdown::laid::*;

/// mermaid 图的高度上限占预览区高度的比例。
const TALL_SHARE: f32 = 0.66;
/// mermaid 图高度上限的最小值（逻辑像素）。
const TALL_MIN: f32 = 320.0;

pub(super) struct LayoutOutcome {
    pub(super) laid: Laid,
    pub(super) reveal: Option<usize>,
    pub(super) still: Option<(usize, f32)>,
    pub(super) before: Option<(Before, bool)>,
    pub(super) key: Key,
    pub(super) pad: f32,
    pub(super) left: f32,
    pub(super) blank: bool,
}

fn compute_near(
    app: &App,
    area: Rect,
    pad: f32,
    live: Option<&LiveLeaf>,
    block_selected: bool,
) -> Near {
    let view = drawn_scroll(
        app.preview
            .markdown
            .scroll()
            .min(app.preview.markdown.max_scroll()),
    ) - pad;
    let around = |block: usize| block.saturating_sub(NEAR_BLOCKS)..block + NEAR_BLOCKS + 1;
    let chosen = app.preview.markdown.selected_offsets();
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
}

struct LayoutContext<'a> {
    colors: plinth_typeset::Colors,
    style: &'a plinth_theme::TypesetStyle,
    preedit: &'a str,
    base_embeds_rev: u64,
    hidden_blocks_rev: u64,
}

impl<'a> LayoutContext<'a> {
    fn args<T: plinth_typeset::BaseEmbedResolver + 'a>(
        &self,
        properties: Option<plinth_preview::markdown::Block>,
        base_embeds: Option<&'a T>,
        hidden_blocks: &'a [bool],
    ) -> LayoutInputArgs<'a> {
        LayoutInputArgs {
            colors: self.colors,
            style: self.style,
            preedit: self.preedit,
            properties,
            base_embeds: base_embeds.map(|r| r as &dyn plinth_typeset::BaseEmbedResolver),
            base_embeds_rev: self.base_embeds_rev,
            hidden_blocks,
            hidden_blocks_rev: self.hidden_blocks_rev,
        }
    }
}

struct LayoutInputArgs<'a> {
    colors: plinth_typeset::Colors,
    style: &'a plinth_theme::TypesetStyle,
    preedit: &'a str,
    properties: Option<plinth_preview::markdown::Block>,
    base_embeds: Option<&'a dyn plinth_typeset::BaseEmbedResolver>,
    base_embeds_rev: u64,
    hidden_blocks: &'a [bool],
    hidden_blocks_rev: u64,
}

fn with_layout_input<R>(
    app: &mut App,
    args: LayoutInputArgs<'_>,
    f: impl FnOnce(LayoutInput<'_>) -> R,
) -> R {
    let LayoutInputArgs {
        colors,
        style,
        preedit,
        properties,
        base_embeds,
        base_embeds_rev,
        hidden_blocks,
        hidden_blocks_rev,
    } = args;
    let p = app.palette.clone();
    let doc_path = app.editor.active().and_then(|d| d.path.clone());
    let active_doc_id = app.editor.active().map(|d| d.id);
    let remote_images = app.config.remote_images_enabled();
    let editable = app.markdown_live();
    let checked = app
        .editor
        .active()
        .is_some_and(|d| app.preview.markdown.is_checked(d));
    let image_path = |url: &str| {
        crate::app::preview::markdown::image_path(doc_path.as_deref(), url, remote_images)
    };
    let token = |kind| p.token(kind);
    let token_style = |kind| p.token_style(kind);
    let source_drawer = app.prepare_source_drawer_for_layout();
    let rope = app.editor.active().and_then(|d| d.text().rope());
    let md = &mut app.preview.markdown;
    let input = LayoutInput {
        paragraph_starts: app
            .editor
            .active()
            .map_or(&[], |doc| doc.paragraph_starts()),
        rope,
        preedit,
        surface: p.editor_bg,
        accent: p.accent,
        colors,
        style,
        dark: p.dark,
        token: &token,
        token_style: Some(&token_style),
        images: &md.images,
        image_path: &image_path,
        memo: &mut md.memo,
        toggled: &md.toggled,
        editable,
        checked,
        properties,
        decorations: Some(&md.session.decorations),
        table_widths: active_doc_id.and_then(|id| md.table_col_widths.get(&id)),
        table_widths_rev: md.table_widths_rev,
        base_embeds,
        base_embeds_rev,
        source_drawer,
        hidden_blocks,
        hidden_blocks_rev,
    };
    f(input)
}

fn request_wanted_images(app: &mut App, wanted_images: Vec<(PathBuf, String)>) {
    for (path, url) in wanted_images {
        app.request_markdown_image(&path, &url);
    }
}

/// 组字只替换本帧的显示范围，保留原文选区和撤销记录。
fn layout_leaf(app: &App, block_selected: bool) -> Option<LiveLeaf> {
    if block_selected {
        return None;
    }
    let mut leaf = app.live_layout_leaf()?;
    if !app.preedit_at(Focus::Editor).is_empty()
        && let Some((from, to)) = preedit_selection(app, &leaf)
    {
        leaf.at = from;
        leaf.preedit_end = Some(to);
    }
    Some(leaf)
}

/// 正文、单元格或整条分隔线上的组字只替换显示。确认前保留文档的选区方向和历史。
fn preedit_selection(app: &App, leaf: &LiveLeaf) -> Option<(usize, usize)> {
    let (from, to) = super::active_live_selection(app)?;
    // 只有经导航或点击选中的对象才会整行替换。顶层分隔线前的缩进
    // 属于原文选择，但解析器将它留在叶子外，排版时从首个符号开始。
    if leaf.kind == plinth_richtext::LeafKind::Rule
        && app.selected_rule() == Some(from..to)
        && (from..to).contains(&leaf.leaf.start)
        && to <= leaf.leaf.end
    {
        return Some((leaf.leaf.start, to));
    }
    if from < leaf.leaf.start || to > leaf.leaf.end {
        return None;
    }
    let replaceable = if leaf.kind.is_table() {
        let doc = app.editor.active()?;
        plinth_richtext::commands::selection_in_table_cell(doc.text().rope()?, leaf, doc.selection)
    } else {
        leaf.kind.is_prose()
    };
    replaceable.then_some((from, to))
}

struct ResolvedColumn {
    left: f32,
    width: f32,
    pad_x: f32,
    pad: f32,
    outline: bool,
    pinned: bool,
    gutter: f32,
}

fn resolve_reading_column(
    app: &App,
    fonts: &mut FontMeasurer<'_>,
    area: Rect,
    parsed: &plinth_preview::markdown::Markdown,
) -> ResolvedColumn {
    let crate::layout::ReadingColumn {
        left,
        width,
        padding_x: pad_x,
        padding_y: pad,
    } = app.markdown_column(area);
    let gutter = super::line_numbers::number_room(app, fonts);
    let handle_gutter = if app.markdown_live() {
        super::block_handles::TOP_HANDLE_GUTTER
    } else {
        0.0
    };
    let narrowed = |to: f32| (area.right() - pad_x - to).floor().max(1.0);
    let outline = super::outline::shows_outline(app) && super::outline::has_outline(parsed);
    let bars_floor = area.x + super::outline::toc_room(handle_gutter) + gutter;
    let pushed = area.x
        + super::outline::TOC_PINNED_EDGE
        + super::outline::TOC_PINNED_COLUMN
        + gutter
        + handle_gutter;
    let pinned = outline
        && app.state.markdown_toc_pinned
        && narrowed(pushed) >= super::outline::TOC_PINNED_BODY;
    let (left, width) = match (outline, pinned) {
        (true, true) if left < pushed => (pushed, width.min(narrowed(pushed))),
        (true, _) if left < bars_floor => (bars_floor, width.min(narrowed(bars_floor))),
        _ => (left, width),
    };
    ResolvedColumn {
        left,
        width,
        pad_x,
        pad,
        outline,
        pinned,
        gutter,
    }
}

fn place_in_column(
    laid: &mut Laid,
    area: Rect,
    col: &ResolvedColumn,
    left: f32,
    upstream: Option<usize>,
) {
    laid.place(left, col.pad, upstream);
    let left_bleed = if col.pinned || col.gutter > 0.0 {
        0.0
    } else {
        ((area.x + col.pad_x) - left).min(0.0)
    };
    laid.set_viewport(left_bleed, (area.right() - col.pad_x) - left);
}

pub(super) fn resolve_layout(
    app: &mut App,
    fonts: &mut FontMeasurer<'_>,
    area: Rect,
    parsed: &plinth_preview::markdown::Markdown,
    prev_scroll: f32,
    block_selected: bool,
) -> Option<LayoutOutcome> {
    let col = resolve_reading_column(app, fonts, area, parsed);
    let (width, pad) = (col.width, col.pad);
    let left = if col.outline {
        app.preview.markdown.toc.body_left(col.left)
    } else {
        app.preview.markdown.toc.reset_body_left(col.left)
    };
    let base = app.markdown_base_size();
    let style = app.theme_variant().style;
    let colors = plinth_typeset::Colors::from_theme(app.theme_variant());
    let source = app.preview.markdown.session.parse_serial;
    let live = layout_leaf(app, block_selected);
    let live_key = (live.as_ref()).map(|l| l.key(app.preedit_at(Focus::Editor)));
    let current_rev = app.editor.active().map(|d| d.revision);
    let active_doc_path = app.editor.active().and_then(|d| d.path.clone());
    let has_base_embeds = app.preview.markdown.has_base_embeds_cached(parsed);
    let base_embeds_rev =
        base_embeds_revision(app, parsed, active_doc_path.as_deref(), has_base_embeds);
    let mut base_resolver = None;
    app.preprobe_markdown_images(parsed);
    let (images_version, loaded) = app.begin_markdown_layout(width, current_rev, live_key.as_ref());
    let hide_front_matter = markdown_hide_front_matter(app, parsed);
    let key = build_layout_key(
        app,
        area,
        LayoutKeyInput {
            width,
            base,
            images_version,
            base_embeds_rev,
            hide_front_matter,
        },
    );
    let blank = live.as_ref().is_some_and(|l| l.blank);
    let toggled = app.preview.markdown.toggled_now.take();
    let property_changed = std::mem::take(&mut app.preview.markdown.property_layout_dirty);
    // 重排之前光标在旧排版里的高度：重排后据此保持光标在屏幕上不动（见 [`keep_caret_still`]）。
    let mut still = None;
    // 记录重排之前各块的绘制位置，重排后各块从该位置滑动到新位置（见 `BlockMotion`）。
    let mut before = None;
    // 很长的文档只保留这个范围内的块的排版结果：视口前后各两屏，以及光标、选区所在的块前后。
    let mut near = compute_near(app, area, pad, live.as_ref(), block_selected);
    let old_toggle = prepare_toggle_anchor(
        app.preview.markdown.session.layout.as_ref(),
        toggled,
        &mut near,
        area.h,
    );
    let frame_match = build_frame_match(app, key, source, live_key.as_ref());
    let mut building = app.preview.markdown.building.take();
    if !loaded.is_empty() || toggled.is_some() || property_changed {
        building = None;
    }
    let mut laid = time_layout(|| match app.preview.markdown.session.layout.take() {
        Some(laid)
            if laid_matches_frame(&laid, frame_match, &near, area.h)
                && loaded.is_empty()
                && toggled.is_none()
                && !property_changed =>
        {
            Some(laid)
        }
        Some(mut laid)
            if laid_can_resume(&laid, frame_match)
                && !laid.pending()
                && loaded.is_empty()
                && toggled.is_none()
                && !property_changed =>
        {
            // 纯滚动或跳转跨出 `Near` 缓冲：就地释放离屏块、重排新进入视口的块，不重建整篇排版。
            let properties = markdown_properties_panel(app, parsed, hide_front_matter);
            let preedit = app.preedit_at(Focus::Editor).to_owned();
            if has_base_embeds && base_resolver.is_none() {
                base_resolver =
                    app.prepare_markdown_base_resolver(active_doc_path.as_deref(), parsed);
            }
            let wanted_images = with_layout_input(
                app,
                LayoutContext {
                    colors,
                    style: &style,
                    preedit: &preedit,
                    base_embeds_rev,
                    hidden_blocks_rev: frame_match.hidden_blocks_rev,
                }
                .args(properties, base_resolver.as_ref(), &[]),
                |input| laid.refresh_near(input, fonts, parsed, live.as_ref(), near),
            );
            request_wanted_images(app, wanted_images);
            Some(laid)
        }
        old => {
            // 继续上一帧未完成的排版，或视口移到了保留的范围之外：排版条件和文字都未变，选区、
            // 查找结果和光标位置保留。
            let resumed = old.as_ref().is_some_and(|l| {
                laid_can_resume(l, frame_match) && loaded.is_empty() && toggled.is_none()
            });
            // 文字变了：选区、查找用的文字作废。只是重排（宽度、图片变了）时选区留着。
            if old.as_ref().is_none_or(|l| l.source != source) {
                app.preview.markdown.selection = None;
            }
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
                // 纯文字输入（已有编辑态且版本号或 IME preedit 变化）不触发块滑动与淡入动画，跳过对整篇拍快照并清理旧动画。
                let typing = old
                    .as_ref()
                    .is_some_and(|l| l.is_typing_update(current_rev, live_key.as_ref()));
                if app.editing_below_preview() {
                    // 避免下面的段落从预览底部滑过源码，旧光标位置也不参与锚定。
                    still = None;
                    app.preview.markdown.motion = None;
                } else if (typing && !slide) || app.preview.markdown.table_col_resize.is_some() {
                    app.preview.markdown.motion = None;
                } else {
                    before = snapshot_before_relayout(
                        app,
                        old.as_ref(),
                        key,
                        prev_scroll,
                        current_rev,
                        slide,
                    );
                }
            }
            // 单块常规实时输入快路径：条件、挂件与块数未变且无需过渡动画时，就地重排改动的块。
            let properties = markdown_properties_panel(app, parsed, hide_front_matter);
            let preedit = app.preedit_at(Focus::Editor).to_owned();
            let hidden_blocks = app.active_hidden_blocks(parsed);
            let ctx = LayoutContext {
                colors,
                style: &style,
                preedit: &preedit,
                base_embeds_rev,
                hidden_blocks_rev: frame_match.hidden_blocks_rev,
            };
            let mut old = old;
            let patch_eligible = before.is_none()
                && !slide
                && !resumed
                && loaded.is_empty()
                && toggled.is_none()
                && !property_changed
                && old.as_ref().is_some_and(|l| {
                    l.key == key && !l.pending() && l.block_count() == parsed.blocks.len()
                });
            let patched = if patch_eligible {
                if has_base_embeds && base_resolver.is_none() {
                    base_resolver =
                        app.prepare_markdown_base_resolver(active_doc_path.as_deref(), parsed);
                }
                let mut candidate = old.take().unwrap();
                let result = with_layout_input(
                    app,
                    ctx.args(properties.clone(), base_resolver.as_ref(), &hidden_blocks),
                    |input| {
                        candidate.patch_edited(
                            input,
                            fonts,
                            parsed,
                            source,
                            live.as_ref(),
                            near.clone(),
                        )
                    },
                );
                match result {
                    Some(wanted_images) => {
                        request_wanted_images(app, wanted_images);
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
                Some(laid)
            } else {
                // 文字未变时保留旧的各块供沿用，并记录视口顶边所在的块，排版期间保持其屏幕位置。
                let initial = old.is_none();
                let same = (old.as_ref())
                    .filter(|l| l.source == source && l.block_count() == parsed.blocks.len());
                let top = markdown_scroll_top(app);
                let anchor = relayout_anchor(same, key.width, top, area.h);
                let mut window = anchor.window;
                let mut kept = same.map(Laid::clone_blocks);
                // 有图片刚读好时，用到它的块大小变了，需要重排；折叠块开合时，它所在的块需要
                // 重排；其余块沿用上次的结果。
                let mut reuse = reuse_unchanged_blocks(&mut old, key, &loaded, toggled);
                let deadline = app.preview.markdown.catch_up_deadline();
                // 视口上方的块高度变化后，视口内的块可能与排版前估计的不同：仍有未排的块时再排一轮。
                if has_base_embeds && base_resolver.is_none() {
                    base_resolver =
                        app.prepare_markdown_base_resolver(active_doc_path.as_deref(), parsed);
                }
                let mut laid = loop {
                    let later = (kept.as_deref().zip(window.clone())).map(|(old, window)| Later {
                        old,
                        window,
                        deadline,
                    });
                    let fresh = reuse.take().unwrap_or_default();
                    let budget = layout_budget(app.editor.active(), parsed, initial, &mut building);
                    let (laid, wanted_images) = with_layout_input(
                        app,
                        ctx.args(properties.clone(), base_resolver.as_ref(), &hidden_blocks),
                        |input| {
                            Laid::build_frame(
                                input,
                                fonts,
                                parsed,
                                key,
                                source,
                                live.as_ref(),
                                fresh,
                                later,
                                Some(near.clone()),
                                budget,
                            )
                        },
                    );
                    request_wanted_images(app, wanted_images);
                    let Some(laid) = laid else {
                        app.preview.markdown.building = building;
                        app.preview.markdown.finish_catch_up(true);
                        // 初排每段有时间预算，交回事件循环后即可继续，不必等下一次屏幕刷新。
                        app.request_redraw();
                        return None;
                    };
                    let seen = visible_blocks_after_build(&laid, anchor.held, top, pad, area.h);
                    if window.as_ref() == Some(&seen) || !laid.has_stale_in(seen.clone()) {
                        break laid;
                    }
                    (reuse, window) = (Some(laid.fresh()), Some(seen));
                    kept = Some(laid.into_blocks());
                };
                // 分帧排版和图片加载完成后，视口顶边所在块的屏幕位置不变。
                let anchored = anchor.width_changed
                    || anchor.was_pending
                    || laid.pending()
                    || !loaded.is_empty();
                if let Some((i, off)) = anchor.held.filter(|_| anchored) {
                    let y = laid.top(i) + off.min(laid.room_below(i)) + pad;
                    app.preview.markdown.set_scroll(y);
                    still = None;
                }
                app.preview.markdown.finish_catch_up(laid.pending());
                // 释放了要画的项的块不再使用排版缓存，缓存只保留其余的块用到的条目。
                laid.sweep_memo(&mut app.preview.markdown.memo);
                laid.restore_hscroll_from(old.as_ref());
                Some(laid)
            }
        }
    })?;
    app.sync_source_drawer_after_layout(&laid);
    time_layout(|| place_in_column(&mut laid, area, &col, left, app.live_upstream()));
    app.preview.markdown.height = compute_height_with_overscroll(app, &laid, area.h, pad);
    if app.maybe_anchor_collapsed_diagram_scroll(&laid, toggled, old_toggle, prev_scroll) {
        (still, before) = (None, None);
    }
    let reveal = live
        .as_ref()
        .filter(|l| laid.live_revision() == Some(l.revision))
        .map(|l| l.at);
    Some(LayoutOutcome {
        laid,
        reveal,
        still,
        before,
        key,
        pad,
        left,
        blank,
    })
}

/// 初次排版时，大量段落即使未达到分段读取上限也会长时间阻塞界面。
/// 阅读标签、HTML 和转换后的文档沿用原路径。
fn layout_budget<'a>(
    doc: Option<&plinth_editor::Document>,
    parsed: &plinth_preview::markdown::Markdown,
    initial: bool,
    building: &'a mut Option<Building>,
) -> Option<LayoutBudget<'a>> {
    let doc = doc?;
    // 已有布局时沿用原来的局部更新，避免编辑或缩放时切回进度提示。
    let long_prose = initial && parsed.len >= 1024 * 1024 && parsed.blocks.len() > SHED_BLOCKS;
    if !(long_prose || plinth_editor::markdown_budget::is_candidate(parsed.len as u64))
        || doc.reading.is_some()
        || doc.preview_kind() != Some(plinth_editor::PreviewKind::Markdown)
    {
        return None;
    }
    Some(LayoutBudget {
        duration: LAYOUT_BUDGET,
        revision: doc.revision,
        building,
    })
}

struct LayoutKeyInput {
    width: f32,
    base: f32,
    images_version: u64,
    base_embeds_rev: u64,
    hide_front_matter: bool,
}

fn base_embeds_revision(
    app: &App,
    parsed: &plinth_preview::markdown::Markdown,
    active_doc_path: Option<&std::path::Path>,
    has_base_embeds: bool,
) -> u64 {
    if !has_base_embeds {
        return 0;
    }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    app.preview.base.embed_rev.hash(&mut h);
    active_doc_path.hash(&mut h);
    if let Some((line_end, fields)) = &parsed.properties {
        line_end.hash(&mut h);
        fields.len().hash(&mut h);
        for field in fields {
            field.name.hash(&mut h);
            field.input.hash(&mut h);
        }
    }
    h.finish() | 1
}

fn markdown_hide_front_matter(app: &App, parsed: &plinth_preview::markdown::Markdown) -> bool {
    app.markdown_front_matter_view() == plinth_config::FrontMatterView::Hidden
        || (app.markdown_hide_empty_front_matter_on()
            && parsed
                .properties
                .as_ref()
                .is_some_and(|(_, fields)| fields.is_empty()))
}

fn build_layout_key(app: &App, area: Rect, input: LayoutKeyInput) -> Key {
    let p = &app.palette;
    Key {
        theme_rev: app.theme.rev,
        width: input.width,
        base: input.base,
        line_height: app.markdown_line_height(),
        paragraph_gap: app.markdown_paragraph_gap(),
        first_line_indent: app.markdown_first_line_indent(),
        letter_spacing: app.markdown_letter_spacing(),
        body_weight: app.markdown_body_weight(),
        text_direction: crate::app::to_typeset_text_direction(app.markdown_text_direction()),
        fonts: app.font_rev,
        text: p.text,
        background: p.editor_bg,
        images: input.images_version,
        numbers: app.markdown_code_line_numbers_on(),
        draft_heading: app.draft_heading_start(),
        code_tab_width: app.editor.active_tab_width(),
        tall: if app.markdown_diagram_collapse_tall_on() {
            (area.h * TALL_SHARE).round().max(TALL_MIN)
        } else {
            f32::INFINITY
        },
        horizontal_scroll: true,
        code_toolbar: true,
        code_word_wrap: app.markdown_code_word_wrap_on(),
        table_horizontal_scroll: app.markdown_table_horizontal_scroll_on(),
        task_strikethrough: app.markdown_task_strikethrough_on(),
        mermaid_enabled: app.markdown_mermaid_enabled_on(),
        math_left_align: app.markdown_math_align() == plinth_config::MathAlign::Left,
        hide_front_matter: input.hide_front_matter,
        hide_syntax: app.markdown_hide_syntax(),
        base_embeds_rev: input.base_embeds_rev,
    }
}

fn compute_height_with_overscroll(app: &App, laid: &Laid, area_h: f32, pad: f32) -> f32 {
    let floating_clearance = if app.status_bar_mode() == plinth_config::StatusBarMode::Floating {
        36.0
    } else {
        0.0
    };
    if app.markdown_live() && app.markdown_typewriter() {
        let mut bottom = laid.height + pad;
        if app.virtual_tail_active() {
            let (_, y, h) = App::virtual_tail_caret_point(laid);
            bottom = bottom.max(y + h);
        }
        return bottom + area_h * (1.0 - plinth_richtext::TYPEWRITER_POSITION);
    }
    let mut height = laid.height + pad * 2.0 + floating_clearance;
    if app.markdown_live() && app.virtual_tail_active() {
        let (_, tail_y, tail_h) = App::virtual_tail_caret_point(laid);
        height = height.max(tail_y + tail_h + pad);
    }
    // 可编辑的预览与编辑区相同：末行进入下方留白区后即可向上滚出至多 OVERSCROLL 屏高的空白，
    // 让用户在将近写满一页时也能把末行停在舒适的阅读位置，且不会在刚满一屏时发生高度跳变。
    if app.markdown_live() && height > area_h * (1.0 - crate::layout::OVERSCROLL) {
        height += area_h * crate::layout::OVERSCROLL;
    }
    height
}

#[derive(Clone, Copy)]
struct FrameMatch<'a> {
    key: Key,
    source_rows: bool,
    source: usize,
    live_key: Option<&'a plinth_richtext::LayoutLiveKey>,
    widgets_hash: u64,
    table_widths_rev: u64,
    hidden_blocks_rev: u64,
}

fn laid_matches_frame(laid: &Laid, m: FrameMatch<'_>, near: &Near, area_h: f32) -> bool {
    laid.has_source_rows() == m.source_rows
        && laid.matches_frame(
            m.key,
            m.source,
            m.live_key,
            m.widgets_hash,
            m.table_widths_rev,
            m.hidden_blocks_rev,
            near,
            area_h,
        )
}

fn laid_can_resume(laid: &Laid, m: FrameMatch<'_>) -> bool {
    laid.has_source_rows() == m.source_rows
        && laid.can_resume(
            m.key,
            m.source,
            m.live_key,
            m.widgets_hash,
            m.table_widths_rev,
            m.hidden_blocks_rev,
        )
}

fn markdown_properties_panel(
    app: &App,
    parsed: &plinth_preview::markdown::Markdown,
    hide_front_matter: bool,
) -> Option<plinth_preview::markdown::Block> {
    parsed
        .properties
        .as_ref()
        .filter(|_| app.note_properties_available() && !hide_front_matter)
        .map(|(_, fields)| app.property_panel(fields))
}

fn snapshot_before_relayout(
    app: &App,
    old: Option<&Laid>,
    key: Key,
    prev_scroll: f32,
    current_rev: Option<u64>,
    slide: bool,
) -> Option<(Before, bool)> {
    let motion = app.preview.markdown.motion.as_ref();
    old.filter(|l| l.key == key && app.markdown_live())
        .map(|l| {
            (
                l.snapshot_before(
                    prev_scroll,
                    |i| motion.map_or(0.0, |m| m.offset(i)),
                    current_rev,
                ),
                slide,
            )
        })
}

fn build_frame_match<'a>(
    app: &App,
    key: Key,
    source: usize,
    live_key: Option<&'a plinth_richtext::LayoutLiveKey>,
) -> FrameMatch<'a> {
    FrameMatch {
        key,
        source_rows: app.markdown_live()
            && app
                .editor
                .active()
                .is_some_and(|doc| app.preview.markdown.is_checked(doc)),
        source,
        live_key,
        widgets_hash: app
            .preview
            .markdown
            .session
            .decorations
            .block_widget_fingerprint(),
        table_widths_rev: app.preview.markdown.table_widths_rev,
        hidden_blocks_rev: app.preview.markdown.session.folds.rev(),
    }
}

fn prepare_toggle_anchor(
    old: Option<&Laid>,
    toggled: Option<u64>,
    near: &mut Near,
    area_h: f32,
) -> Option<(f32, f32)> {
    let (old, id) = old.zip(toggled)?;
    let (block_idx, old_y, old_h) = old.details_box(id)?;
    near.rows.0 = near.rows.0.min(old.top(block_idx) - area_h);
    Some((old_y, old_h))
}

fn markdown_scroll_top(app: &App) -> f32 {
    drawn_scroll(
        app.preview
            .markdown
            .scroll()
            .min(app.preview.markdown.max_scroll()),
    )
}

struct RelayoutAnchor {
    width_changed: bool,
    held: Option<(usize, f32)>,
    window: Option<std::ops::Range<usize>>,
    was_pending: bool,
}

fn relayout_anchor(same: Option<&Laid>, width: f32, top: f32, area_h: f32) -> RelayoutAnchor {
    RelayoutAnchor {
        width_changed: same.is_some_and(|l| l.key.width != width),
        held: same.and_then(|l| l.place_at(l.content_y(top))),
        window: same.map(|l| l.blocks_in(l.content_y(top) - area_h, top + area_h * 2.0)),
        was_pending: same.is_some_and(Laid::pending),
    }
}

fn reuse_unchanged_blocks(
    old: &mut Option<Laid>,
    key: Key,
    loaded: &[PathBuf],
    toggled: Option<u64>,
) -> Option<Vec<(u64, std::sync::Arc<plinth_typeset::LaidBlock>)>> {
    // 保留锚点和分帧所需的块后，完整的旧布局只剩横向滚动位置需要交接。
    // 没有这些状态时，直接转交块列表，省去每一块的引用计数增减。
    let invalidated = !loaded.is_empty() || toggled.is_some();
    if !invalidated
        && let Some(laid) = old.take_if(|l| l.key == key && !l.pending() && !l.has_hscroll())
    {
        return Some(laid.into_blocks());
    }
    let mut blocks = old.as_ref().filter(|l| l.key == key)?.fresh();
    if invalidated {
        blocks.retain(|(_, block)| {
            !block.uses_any(loaded) && toggled.is_none_or(|id| !block.has_details(id))
        });
    }
    Some(blocks)
}

fn visible_blocks_after_build(
    laid: &Laid,
    held: Option<(usize, f32)>,
    top: f32,
    pad: f32,
    area_h: f32,
) -> std::ops::Range<usize> {
    let y = held.map_or(top - pad, |(i, off)| {
        laid.top(i) + off.min(laid.room_below(i))
    });
    laid.blocks_in(y, y + area_h)
}
