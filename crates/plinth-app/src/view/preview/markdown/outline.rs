//! Markdown 预览左侧页内标题大纲：固定在预览最左侧的指示条与极简可展开目录。

use plinth_render::{Color, Faux, FontKind, Frame, Rect};
use plinth_theme::ColorPair;

use super::App;
use super::block_handles::TOP_HANDLE_GUTTER;
use super::line_numbers::number_room;
use crate::app::preview::markdown::TocTarget;
use crate::app::preview::markdown::toc::{
    TocDisplay, TocDisplayInput, TocListLayout, TocMeasure, TocMeasureKey, TocPaintState,
};
use crate::app::{Hover, MarkdownHover};
use crate::layout::drawn_scroll;
use crate::theme::{Palette, RADIUS_ROW};
use plinth_preview::markdown::{Block, Markdown};
use plinth_richtext::Laid;

/// 展开卡片左边离预览区域左边的距离（逻辑像素）。
const TOC_CARD_LEFT: f32 = 4.0;
/// 标题列表的内边距（逻辑像素）。
const TOC_PAD: f32 = 5.0;
/// 指示条与列表行内横线离卡片左边的距离（逻辑像素）。
const TOC_INNER: f32 = 10.0;
/// 标题指示条左边离预览区域左边的距离（逻辑像素）：始终固定在最左侧。
const TOC_X: f32 = TOC_CARD_LEFT + TOC_INNER;
/// 指示条中一条的长度（逻辑像素）；当前所在的一节为 [`TOC_CURRENT`]。
const TOC_DASH: f32 = 10.0;
/// 指示条中当前所在一节那一条的长度（逻辑像素）：比其他各条长，一眼看出读到哪里。
const TOC_CURRENT: f32 = 14.0;
/// 只读预览画标题指示条所需的最小左侧留白（逻辑像素）。
pub(super) const TOC_ROOM: f32 = 44.0;
/// 指示条中相邻两条的间距（逻辑像素）；标题过多时缩小，见 [`draw_toc`]。
const TOC_STEP: f32 = 8.0;
/// 指示条中一条的粗细（逻辑像素）；当前所在的一节再粗 1。
const TOC_BAR: f32 = 1.5;
/// 鼠标不在指示条上时，当前所在一节以外的各条的不透明度（0–1）。
const TOC_REST: f32 = 0.5;
/// 标题列表一行的高度（逻辑像素）。
const TOC_ROW: f32 = 26.0;
/// 点过的标题在正文里铺的底色的圆角半径（逻辑像素）。
pub(super) const TOC_FLASH_RADIUS: f32 = 3.0;
/// 标题列表里每深一级标题，文字缩进的宽度（逻辑像素）。
const TOC_INDENT: f32 = 12.0;
/// 标题列表右上角图钉按钮的宽高（逻辑像素）：第一行文字与悬停底色让出这一段。
const TOC_PIN: f32 = TOC_ROW;
/// 钉住的标题列表最窄的宽度（逻辑像素）；左侧留白比它还窄时收成指示条。
const TOC_PINNED_MIN: f32 = 140.0;

/// 展开的标题列表的最小和最大宽度（逻辑像素）；超出最大宽度的标题文字被省略。
const TOC_WIDTHS: (f32, f32) = (180.0, 320.0);
/// 正文为钉住的标题列表让出的列宽（逻辑像素），等于列表的最小宽度。
pub(super) const TOC_PINNED_COLUMN: f32 = TOC_WIDTHS.0;
/// 钉住的标题列表两侧间距之和（逻辑像素）：左侧距预览区域 4，右侧距正文或行号/把手 8。
pub(super) const TOC_PINNED_EDGE: f32 = TOC_CARD_LEFT + 8.0;
/// 让出一列后正文的最小宽度（逻辑像素），等于区域宽 600 逻辑像素、使用窄留白时的正文宽度；
/// 不足时不让出，列表显示为指示条。
pub(super) const TOC_PINNED_BODY: f32 = 600.0 - 2.0 * plinth_richtext::PAD_NARROW;

/// [`draw_toc`] 的本帧输出，由调用方统一绘制滚动条并回写命中表与状态机。
pub(super) enum TocPaintOutput {
    Inactive,
    Drawn(Box<TocDrawn>),
}

pub(super) struct TocDrawn {
    pub(super) hits: plinth_cpui::HitMap<TocTarget>,
    pub(super) state: TocPaintState,
    pub(super) scrollbar: Option<(Rect, f32, f32)>,
}

/// 考虑实时编辑块手柄后，绘制标题指示条所需的最小左侧留白。
///
/// 只读预览为 `44.0`；实时编辑预览为 `56.0`，保证指示条命中区（右缘 `area.x + 34.0`）
/// 不会覆盖块拖动手柄（`left - gutter - 22.0 >= area.x + 34.0`）。
pub(super) fn toc_room(handle_gutter: f32) -> f32 {
    TOC_ROOM.max(TOC_X + TOC_CURRENT + 6.0 + handle_gutter)
}

/// 设置中是否打开了页内标题大纲（`markdown.outline`），且当前活动文档属于可展示页内大纲的 Markdown 文档。
pub(super) fn shows_outline(app: &App) -> bool {
    app.markdown_outline_on()
        && !app.settings.standalone
        && app.editor.active().is_some_and(|doc| {
            doc.unsupported.is_none()
                && doc.reading.is_none()
                && doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
        })
}

/// 文档是否有标题列表：至少两个文字不为空的标题，与 [`draw_toc`] 的条件相同。
pub(super) fn has_outline(parsed: &plinth_preview::markdown::Markdown) -> bool {
    parsed.render_index.heading_blocks().len() >= 2
}

/// 只在展开时测量。达到最大卡片宽度后，后面的标题不会再改变宽度。
fn measure_list(
    frame: &mut Frame<'_>,
    parsed: &Markdown,
    headings: &[usize],
    key: TocMeasureKey,
) -> TocMeasure {
    let top_level = headings
        .iter()
        .filter_map(|&i| match &parsed.blocks[i] {
            Block::Heading(level, _) => Some(*level),
            _ => None,
        })
        .min()
        .unwrap_or(1);
    let mut widest = 0.0_f32;
    for &i in headings {
        if let Block::Heading(level, inline) = &parsed.blocks[i] {
            let indent = f32::from(level.saturating_sub(top_level).min(3)) * TOC_INDENT;
            widest = widest
                .max(indent + frame.measure(FontKind::Ui, key.size, &heading_title(&inline.text)));
            if widest >= TOC_WIDTHS.1 {
                break;
            }
        }
    }
    TocMeasure {
        key,
        top_level,
        widest,
    }
}

/// 标题指示条和列表里一条横线的颜色与粗细：已经读过的各节用次要色，当前所在的一节用强调色并
/// 加粗，还没读到的用更淡的颜色，像阅读进度。
fn toc_dash(p: &Palette, active_accent: Color, i: usize, current: Option<usize>) -> (Color, f32) {
    match current {
        Some(c) if i == c => (active_accent, TOC_BAR + 1.0),
        Some(c) if i < c => (p.text_muted, TOC_BAR),
        _ => (p.text_dim, TOC_BAR),
    }
}

/// 展开大纲在不同背景（浮动卡片 ↔ 钉住纸面）上经过对比度校验的前景与底色集合。
#[derive(Clone, Copy)]
struct TocColors {
    chapter_fg: ColorPair,
    sub_fg: ColorPair,
    dim_fg: Color,
    folded_fg: Color,
    hover_pill: Color,
    hover_fg: ColorPair,
}

impl TocColors {
    fn resolve(p: &Palette, surface: Color) -> Self {
        let clear = Color::hex(0).alpha(0.0);
        let hover_pill = p.hover_fill();
        let sub_fg = ColorPair::on(surface, clear, p.text_muted);
        Self {
            chapter_fg: ColorPair::on(surface, clear, p.text),
            sub_fg,
            dim_fg: ColorPair::on(surface, clear, p.text_dim).foreground,
            folded_fg: sub_fg.foreground.alpha(0.72),
            hover_pill,
            hover_fg: ColorPair::on(surface, hover_pill, p.text),
        }
    }
}

struct OpenTocCtx<'a> {
    area: Rect,
    bars: Rect,
    headings: &'a [usize],
    parsed: &'a Markdown,
    laid: &'a Laid,
    top_level: u8,
    current: Option<usize>,
    active_accent: Color,
    pinned: bool,
    display: TocDisplay,
    fit: usize,
    shown: usize,
    step: f32,
    y0: f32,
    card_x: f32,
    card_w: f32,
}

/// 在预览最左侧的留白中绘制标题指示条与可选的展开大纲卡片，返回命中表与待回写状态。
pub(super) fn draw_toc(app: &App, frame: &mut Frame<'_>, area: Rect, pad: f32) -> TocPaintOutput {
    if !shows_outline(app) {
        return TocPaintOutput::Inactive;
    }
    let (Some(parsed), Some(laid)) = (
        app.preview.markdown.session.parsed.as_ref(),
        app.preview.markdown.session.layout.as_ref(),
    ) else {
        return TocPaintOutput::Inactive;
    };
    // 可编辑的预览在正文左侧显示原文行号和块拖动手柄，指示条位于二者左侧。
    let gutter = number_room(app, &mut frame.measurer());
    let handle_gutter = if app.markdown_live() {
        TOP_HANDLE_GUTTER
    } else {
        0.0
    };
    let col_left = laid.column_bounds().0;
    if col_left - gutter - area.x < toc_room(handle_gutter) {
        return TocPaintOutput::Inactive;
    }
    // 局部重绘可能在同一帧多次进入这里。直接借用解析索引，只读取需要的坐标。
    let index = parsed.render_index.heading_blocks();
    let headings = &index[..index.partition_point(|&i| i < laid.block_count())];
    if headings.len() < 2 {
        return TocPaintOutput::Inactive;
    }
    let p = &app.palette;
    let active_accent = if app.window_active() {
        p.accent
    } else {
        p.text_muted
    };
    let scroll = drawn_scroll(app.preview.markdown.drawn.visual_offset());
    let max = (app.preview.markdown.height - area.h).max(0.0);
    let (current, keep_picked) = app.preview.markdown.toc.compute_current(
        scroll,
        max,
        scroll + area.h - pad * 2.0,
        headings,
        laid,
    );
    let room = (area.h - pad * 2.0).max(0.0);
    let step = (room / headings.len() as f32).clamp(TOC_BAR + 2.0, TOC_STEP);
    let shown = ((room / step).floor() as usize).min(headings.len());
    let x0 = area.x + TOC_X;
    let card_x = area.x + TOC_CARD_LEFT;
    let y0 = area.y + pad;

    // 点过的标题在正文里铺一层强调色的底色，慢慢淡出；被折叠隐藏时不绘制。
    if let Some((i, alpha)) = app.preview.markdown.toc.flash_highlight()
        && let Some(&block) = headings.get(i)
        && !laid.is_block_hidden(block)
        && let Some(item) = laid.block_at(block)
    {
        let top = laid.top(block);
        let height = item.height;
        let band = Rect::new(col_left, y0 - scroll + top, laid.key.width, height);
        frame.rect_clipped(
            band,
            p.accent.alpha(p.accent.a * alpha),
            TOC_FLASH_RADIUS,
            area,
        );
    }

    let on_bar = app.scrollbar_active(crate::layout::Scrollbar::MarkdownToc);
    let on_toc = on_bar || matches!(app.pointer.hover, Hover::Markdown(MarkdownHover::Toc(_)));
    let pinned = app.state.markdown_toc_pinned;
    let right_reserved = gutter + handle_gutter;
    let display = app.preview.markdown.toc.display_state(TocDisplayInput {
        pinned,
        on_toc_or_bar: on_toc,
        area_x: area.x,
        right_reserved,
        min_width: TOC_PINNED_MIN,
    });
    let fit = ((area.h - 16.0 - TOC_PAD * 2.0) / TOC_ROW).floor().max(1.0) as usize;
    let scroll_pad = if headings.len() > fit { 8.0 } else { 0.0 };
    let measure = display.open.then(|| {
        let key = TocMeasureKey {
            doc: app.preview.markdown.session.doc_id,
            serial: app.preview.markdown.session.parse_serial,
            count: headings.len(),
            fonts: app.font_rev,
            size: app.fonts.ui,
            scale: frame.scale(),
        };
        app.preview
            .markdown
            .toc
            .measure
            .filter(|m| m.key == key)
            .unwrap_or_else(|| measure_list(frame, parsed, headings, key))
    });
    let card = measure.map(|m| {
        let widest = m.widest;
        let natural = (widest + TOC_INNER + TOC_DASH + 10.0 + 8.0 + scroll_pad + TOC_PAD)
            .clamp(TOC_WIDTHS.0, TOC_WIDTHS.1);
        let avail = (col_left - right_reserved - 8.0 - card_x).max(0.0);
        let floating = natural.min(area.right() - 16.0 - card_x);
        (
            m.top_level,
            floating + (natural.min(avail) - floating) * display.pinning,
        )
    });

    if !display.open {
        let opacity = app.preview.markdown.toc.lit_opacity(TOC_REST);
        for (i, &block) in headings.iter().enumerate().take(shown) {
            let is_current = current == Some(i);
            let (color, thick) = toc_dash(p, active_accent, i, current);
            let color = if is_current {
                color
            } else {
                let hidden_dim = if laid.is_block_hidden(block) {
                    0.65
                } else {
                    1.0
                };
                color.alpha(color.a * opacity * hidden_dim)
            };
            let len = if is_current { TOC_CURRENT } else { TOC_DASH };
            let y = y0 + i as f32 * step + (TOC_BAR - thick) / 2.0;
            frame.rect_clipped(Rect::new(x0, y, len, thick), color, thick / 2.0, area);
        }
    }

    let bars_h = (shown.max(1) - 1) as f32 * step + TOC_BAR;
    let bars = Rect::new(x0 - 6.0, y0 - 8.0, TOC_CURRENT + 12.0, bars_h + 16.0);
    // HitMap::at 逆序匹配：先放最低优先级的 bars，再放 card、各标题行，最后放 pin。
    let mut hits = plinth_cpui::HitMap::new();
    hits.push(bars, TocTarget::Bars);

    let result = if let Some((top_level, w)) = card {
        let ctx = OpenTocCtx {
            area,
            bars,
            headings,
            parsed,
            laid,
            top_level,
            current,
            active_accent,
            pinned,
            display,
            fit,
            shown,
            step,
            y0,
            card_x,
            card_w: w,
        };
        draw_open_toc(app, frame, &ctx, &mut hits)
    } else {
        OpenTocResult {
            open_list: None,
            targets: Vec::new(),
            truncated: Vec::new(),
            scrollbar: None,
            painted_right: (shown > 0).then_some(x0 + TOC_CURRENT + 2.0),
        }
    };

    TocPaintOutput::Drawn(Box::new(TocDrawn {
        hits,
        state: TocPaintState {
            current,
            keep_picked,
            open_list: result.open_list,
            painted_right: result.painted_right,
            targets: result.targets,
            measure,
            truncated: result.truncated,
        },
        scrollbar: result.scrollbar,
    }))
}

struct OpenTocResult {
    targets: Vec<(usize, f32)>,
    open_list: Option<(Option<f32>, crate::app::preview::markdown::toc::TocList)>,
    truncated: Vec<(usize, String)>,
    scrollbar: Option<(Rect, f32, f32)>,
    painted_right: Option<f32>,
}

fn draw_open_toc(
    app: &App,
    frame: &mut Frame<'_>,
    ctx: &OpenTocCtx<'_>,
    hits: &mut plinth_cpui::HitMap<TocTarget>,
) -> OpenTocResult {
    let p = &app.palette;
    let size = app.fonts.ui;
    let rows = ctx.headings.len().min(ctx.fit);
    let natural_start = ctx
        .current
        .unwrap_or(0)
        .saturating_sub(rows / 2)
        .min(ctx.headings.len() - rows);
    let bar_y = |i: usize| ctx.y0 + i as f32 * ctx.step + TOC_BAR / 2.0;
    let docked_y = bar_y(0) - (TOC_PAD + TOC_ROW / 2.0);
    let (list_frame, next_top, next_list) = app.preview.markdown.toc.compute_list_layout(
        TocListLayout {
            area: ctx.area,
            x: ctx.card_x,
            w: ctx.card_w,
            rows,
            total: ctx.headings.len(),
            natural: natural_start,
            current: ctx.current,
            docked_y,
            pad: TOC_PAD,
            row_h: TOC_ROW,
            pinning: ctx.display.pinning,
            stays: ctx.display.stays,
            shown: ctx.shown,
        },
        bar_y,
    );
    let start = list_frame.start;
    let mut targets = Vec::with_capacity(rows);
    let card = list_frame.card;
    let progress = ctx.display.progress;
    let pinning = ctx.display.pinning;
    let live = ctx.display.live;
    let grow = |from: f32, to: f32| from + (to - from) * progress;
    let seed = ctx.bars.intersect(card);
    let reveal = Rect::new(
        grow(seed.x, card.x),
        grow(seed.y, card.y),
        grow(seed.w, card.w),
        grow(seed.h, card.h),
    );
    let hovered_row = match app.pointer.hover {
        Hover::Markdown(MarkdownHover::Toc(TocTarget::Heading(i))) => Some(i),
        _ => None,
    };
    let surface = p
        .editor_bg
        .over(p.frame_bg)
        .mix(p.popup_bg.alpha(1.0), pinning);
    let colors = TocColors::resolve(p, surface);
    let hover_radius = p.control_radius.min(RADIUS_ROW);
    let text_x = TOC_INNER + TOC_DASH + 10.0;
    let mut dashes = Vec::with_capacity(rows);
    let mut truncated = Vec::new();

    if live {
        hits.push(card, TocTarget::Bars);
    }

    frame.with_opacity(progress, |frame| {
        // 钉住后列表与预览融为一体：卡片的底色、边框和阴影随钉住的程度完全淡出。
        frame.with_opacity(1.0 - pinning, |frame| {
            crate::view::draw_card(frame, p, reveal, p.popup_radius, p.popup_bg.alpha(1.0));
        });
        for (n, i) in (start..start + rows).enumerate() {
            let block = ctx.headings[i];
            let Block::Heading(level, inline) = &ctx.parsed.blocks[block] else {
                continue;
            };
            let title = &heading_title(&inline.text);
            let is_hidden = ctx.laid.is_block_hidden(block);
            let hit_band = Rect::new(
                card.x + TOC_PAD,
                card.y + TOC_PAD + n as f32 * TOC_ROW,
                (card.w - TOC_PAD * 2.0).max(0.0),
                TOC_ROW,
            );
            let is_current = ctx.current == Some(i);
            let row_hovered = hovered_row == Some(i);
            if row_hovered {
                let hover_w = (hit_band.w - if n == 0 { TOC_PIN } else { 0.0 }).max(0.0);
                let hover_rect = Rect::new(hit_band.x, hit_band.y, hover_w, hit_band.h);
                frame.rect_clipped(hover_rect, colors.hover_pill, hover_radius, reveal);
            }
            let row_mid = hit_band.y + hit_band.h / 2.0;
            let from = if i < ctx.shown { bar_y(i) } else { row_mid };
            dashes.push((i, from + (row_mid - from) * progress));

            let depth_steps = level.saturating_sub(ctx.top_level).min(3);
            let tx = card.x + text_x + f32::from(depth_steps) * TOC_INDENT;
            let right_pad = if n == 0 {
                TOC_PIN
            } else if list_frame.scrollbar.is_some() {
                8.0
            } else {
                0.0
            };
            let text_room = (hit_band.right() - 8.0 - right_pad - tx).max(0.0);
            if live && frame.measure(FontKind::Ui, size, title) > text_room + 0.5 {
                truncated.push((i, title.clone()));
            }
            let shown_title = crate::view::ellipsize(frame, title, size, text_room);
            let faux = if is_current {
                Faux {
                    weight: Some(580),
                    ..Default::default()
                }
            } else {
                Faux::default()
            };
            let ink = if is_current {
                colors.chapter_fg.foreground
            } else if row_hovered {
                colors.hover_fg.foreground
            } else if depth_steps == 0 {
                colors.chapter_fg.foreground
            } else if is_hidden {
                colors.folded_fg
            } else {
                colors.sub_fg.foreground
            };
            let baseline = crate::view::ui_baseline(app, hit_band, size);
            frame.text_faux(
                FontKind::Ui,
                faux,
                size,
                tx,
                baseline,
                &shown_title,
                ink,
                reveal,
            );
            if live {
                targets.push((block, ctx.laid.top(block)));
                hits.push(hit_band, TocTarget::Heading(i));
            }
        }
        // 图钉按钮只绘制图标，不铺设任何底色；最后插入以保证优先于首行命中。
        let pin = Rect::new(
            card.right() - TOC_PAD - TOC_PIN,
            card.y + TOC_PAD,
            TOC_PIN,
            TOC_ROW,
        );
        let pin_hovered = app.pointer.hover == Hover::Markdown(MarkdownHover::Toc(TocTarget::Pin));
        let pin_color = match (ctx.pinned, pin_hovered) {
            (true, _) => ctx.active_accent,
            (false, true) => colors.chapter_fg.foreground,
            (false, false) => colors.dim_fg,
        };
        let pin_center = (pin.x + pin.w / 2.0, pin.y + pin.h / 2.0);
        crate::icons::with_emphasized(ctx.pinned, || {
            crate::icons::ui(
                frame,
                crate::icons::UiIcon::Pin,
                pin_center,
                13.0,
                pin_color,
                reveal,
            );
        });
        if live {
            hits.push(pin, TocTarget::Pin);
        }
    });

    // 横线不随卡片淡入，始终不透明：展开的第一帧与指示条完全重合。
    for (i, mid) in dashes {
        let (color, thick) = toc_dash(p, ctx.active_accent, i, ctx.current);
        let len = if ctx.current == Some(i) {
            TOC_CURRENT
        } else {
            TOC_DASH
        };
        let dash = Rect::new(card.x + TOC_INNER, mid - thick / 2.0, len, thick);
        frame.rect_clipped(dash, color, thick / 2.0, ctx.area);
    }

    let scrollbar = list_frame
        .scrollbar
        .filter(|_| live)
        .map(|(scroll, content)| (list_frame.track, scroll, content));
    let pad_right = if pinning < 1.0 { 16.0 } else { 2.0 };
    let painted_right = Some(card.right().max(reveal.right()) + pad_right);
    OpenTocResult {
        open_list: Some((next_top, next_list)),
        targets,
        truncated,
        scrollbar,
        painted_right,
    }
}

/// 标题列表里显示的标题文字：硬换行换成空格，去掉图片占位符和控制字符，首尾不留空白。
fn heading_title(text: &str) -> String {
    let text: String = text
        .chars()
        .filter(|&c| c != plinth_preview::markdown::IMAGE_MARK)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toc_colors_meet_control_contrast_on_builtin_themes() {
        for theme in plinth_theme::builtin_themes() {
            for dark in [false, true] {
                let Some(v) = theme.variant(dark) else {
                    continue;
                };
                let p = Palette::resolve(v.palette, v, &theme.layout);
                for surface in [p.popup_bg.alpha(1.0), p.editor_bg.over(p.frame_bg)] {
                    let c = TocColors::resolve(&p, surface);
                    for pair in [c.chapter_fg, c.sub_fg, c.hover_fg] {
                        assert!(
                            pair.contrast_on(surface) >= plinth_theme::CONTROL_CONTRAST,
                            "{} dark={dark} contrast={}",
                            theme.meta.id,
                            pair.contrast_on(surface)
                        );
                    }
                }
            }
        }
    }
}
