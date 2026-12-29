//! 统一绘制源码抽屉按钮与块级悬停按钮（`[放大预览]`、`[</>]`、`[复制]`、`[×]`）。

use plinth_render::{Color, Frame, Rect};
use plinth_typeset::SourceBlockKind;

use crate::app::hits::{SourceButtonHit, SourceButtonKind, SourceTargetHit};
use crate::app::preview::markdown::MarkdownPreview;
use crate::app::preview::markdown::resize::ImageAt;
use crate::icons;
use crate::theme::Palette;

const BTN_SIZE: f32 = 26.0;
const BTN_GAP: f32 = 5.0;
const BTN_INSET: f32 = 8.0;
const MIN_IMG_W: f32 = 32.0;
const MIN_IMG_H: f32 = 28.0;

/// 收集当前帧可见的所有悬停/抽屉目标（排版块目标 + 图片 + 原始 HTML 块）。
pub(super) fn collect_source_targets(
    md: &MarkdownPreview,
    laid: &super::Laid,
    rope: Option<&ropey::Rope>,
    images: &[ImageAt],
    (left, origin_y): (f32, f32),
    area: Rect,
    out: &mut Vec<SourceTargetHit>,
) {
    let version = md.parsed_version();
    let open_range = md
        .session
        .drawer
        .as_ref()
        .map(|d| plinth_richtext::ByteOffset::raw_range(&d.range));
    let parsed = md.session.parsed.as_ref();
    let mut covered_blocks: Vec<usize> = Vec::new();
    for (i, top_rel, block) in laid.visible_blocks(origin_y, area.y, area.bottom()) {
        let top = origin_y + top_rel;
        let Some(br) = laid.block_range(i) else {
            continue;
        };
        // 加载失败的图片只有占位符，仍需保留编辑地址的入口。
        if let Some(rope) = rope {
            for (item, rect, (_, source)) in block.source_spots() {
                if block.image_source(item).is_some() {
                    continue;
                }
                let start = br.start + source as usize;
                let Some(range) = laid.image_range_from(rope, i, source) else {
                    continue;
                };
                if open_range.as_ref().is_some_and(|r| r.contains(&start)) {
                    continue;
                }
                let (shift, clip) = laid.shift(i, item);
                let rect = Rect::new(rect.x - shift, rect.y, rect.w, rect.h);
                let rect = clip.map_or(rect, |clip| rect.intersect(clip));
                if rect.w <= 0.0 || rect.h <= 0.0 {
                    continue;
                }
                out.push(SourceTargetHit {
                    version,
                    block: i,
                    rect: Rect::new(left + rect.x, top + rect.y, rect.w, rect.h),
                    preview_rect: None,
                    range,
                    kind: SourceBlockKind::Image,
                    drawer_open: false,
                    text: std::sync::Arc::from(""),
                    image: None,
                    toggle_id: None,
                });
            }
        }
        for st in block.source_targets() {
            let place = |r: Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);
            let mut rect = place(st.rect);
            let mut preview_rect = st.preview_rect.map(place);
            // 展开态预览没有可编辑的 TableHit。两种状态都按横滚后实际可见的列边界定位。
            if st.kind == SourceBlockKind::Table {
                let table = if st.drawer_open {
                    preview_rect.as_mut()
                } else {
                    Some(&mut rect)
                };
                if let Some(table) = table
                    && let Some((s, scroll)) = block.scroller_at_y(table.y - top + 0.5)
                    && !scroll.clip_to_rect
                {
                    let visible = place(laid.scroller_visible_strip(i, s, scroll)).intersect(area);
                    table.x = visible.x;
                    table.w = visible.w;
                }
            }
            if rect.bottom() < area.y && preview_rect.is_none_or(|pr| pr.bottom() < area.y) {
                continue;
            }
            if rect.y > area.bottom() && preview_rect.is_none_or(|pr| pr.y > area.bottom()) {
                continue;
            }
            let range = resolve_range(br.clone(), &st.rel_range, parsed.map(|v| &**v));
            if range.is_empty() {
                continue;
            }
            if !st.drawer_open
                && open_range
                    .as_ref()
                    .is_some_and(|or| or.start <= range.start && range.end <= or.end)
            {
                continue;
            }
            if st.rel_range.end == u32::MAX {
                covered_blocks.push(i);
            }
            let mut image = None;
            if st.drawer_open && st.kind == SourceBlockKind::Image {
                image = images
                    .iter()
                    .copied()
                    .find(|img| img.block == i && Some(img.rect) == preview_rect);
            }
            out.push(SourceTargetHit {
                version,
                block: i,
                rect,
                preview_rect,
                range,
                kind: st.kind,
                drawer_open: st.drawer_open,
                text: std::sync::Arc::clone(&st.text),
                image,
                toggle_id: st.toggle_id,
            });
        }
    }

    // 补充图片目标，复用已排版图片的矩形和原文范围。
    for &img in images {
        if img.rect.w <= 0.0 || img.rect.h <= 0.0 {
            continue;
        }
        let Some(range) = rope.and_then(|r| laid.image_item_range(r, img.block, img.item)) else {
            continue;
        };
        if open_range
            .as_ref()
            .is_some_and(|or| or.start <= range.start && range.end <= or.end)
        {
            continue;
        }
        out.push(SourceTargetHit {
            version,
            block: img.block,
            rect: img.rect,
            preview_rect: None,
            range,
            kind: SourceBlockKind::Image,
            drawer_open: false,
            text: std::sync::Arc::from(""),
            image: Some(img),
            toggle_id: None,
        });
    }

    // 补充原始 HTML 块（排除 `<details>`、YAML 属性面板和已有整块目标）。
    if let (Some(parsed), Some(rope)) = (md.session.parsed.as_ref(), rope) {
        for (i, top_rel, block) in laid.visible_blocks(origin_y, area.y, area.bottom()) {
            if covered_blocks.contains(&i) {
                continue;
            }
            if i == 0 && parsed.properties.is_some() {
                continue;
            }
            if matches!(
                parsed.blocks.get(i),
                Some(
                    plinth_preview::markdown::Block::Code { .. }
                        | plinth_preview::markdown::Block::Math(..)
                        | plinth_preview::markdown::Block::Table(..)
                        | plinth_preview::markdown::Block::Rule(_)
                )
            ) {
                continue;
            }
            let top = origin_y + top_rel;
            let Some(br) = laid.block_range(i) else {
                continue;
            };
            let Some(slice) = rope.get_byte_slice(br.clone()) else {
                continue;
            };
            if slice.chars().find(|c| !c.is_whitespace()) != Some('<') {
                continue;
            }
            let text = slice.to_string();
            let trimmed = text.trim_start();
            if trimmed
                .get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case("<details"))
            {
                continue;
            }
            // 仅将解析为非正文、非表格叶子的真正 HTML 块视为 Html，排除以 `<kbd>`/`<u>`/`<https://...>` 开头的普通段落。
            let html_start = br.start + (text.len() - trimmed.len());
            if !plinth_richtext::leaf_at_or_before(parsed, html_start)
                .is_some_and(|l| !l.kind.uses_text_position() && l.range.contains(&html_start))
            {
                continue;
            }
            // 纯 `<img>` / `<picture>` 单图段落交给 Image 目标，不重复添加 Html `[</>]`。
            if plinth_preview::markdown::resize::image_span(trimmed)
                .is_some_and(|r| trimmed.get(r.end..).is_some_and(|t| t.trim().is_empty()))
            {
                continue;
            }
            if open_range
                .as_ref()
                .is_some_and(|or| or.start <= br.start && br.end <= or.end)
            {
                continue;
            }
            let rect = Rect::new(left, top, laid.key.width, block.height);
            out.push(SourceTargetHit {
                version,
                block: i,
                rect,
                preview_rect: None,
                range: br.clone(),
                kind: SourceBlockKind::Html,
                drawer_open: false,
                text: std::sync::Arc::from(text),
                image: None,
                toggle_id: None,
            });
        }
    }
}

fn resolve_range(
    block_range: std::ops::Range<usize>,
    rel: &std::ops::Range<u32>,
    parsed: Option<&plinth_preview::markdown::Markdown>,
) -> std::ops::Range<usize> {
    if rel.end == u32::MAX {
        return block_range;
    }
    let s = (block_range.start + rel.start as usize).min(block_range.end);
    let e = (block_range.start + rel.end as usize).min(block_range.end);
    if s < e {
        return s..e;
    }
    if let Some(md) = parsed
        && let Some(leaf) = plinth_richtext::leaf_at_or_before(md, s)
            .filter(|l| l.range.contains(&s) && l.range.end <= block_range.end)
    {
        return leaf.range.clone();
    }
    s..block_range.end
}

/// 在目标矩形右上角计算紧凑圆角按钮的位置（从左到右）。
fn top_right_buttons(target: Rect, count: usize, area: Rect) -> Vec<Rect> {
    let mut rects = Vec::with_capacity(count);
    let raw_y = if target.h < BTN_SIZE + BTN_INSET * 2.0 {
        target.y + (target.h - BTN_SIZE) * 0.5
    } else {
        target.y + BTN_INSET
    };
    let y = raw_y.clamp(
        area.y + 4.0,
        (area.bottom() - BTN_SIZE - 4.0).max(area.y + 4.0),
    );
    let raw_right = if target.w < BTN_SIZE + 2.0 * BTN_INSET {
        target.x + (target.w + BTN_SIZE) * 0.5
    } else {
        target.right() - BTN_INSET
    };
    let right = raw_right.clamp(
        area.x + BTN_SIZE + 4.0,
        (area.right() - 4.0).max(area.x + BTN_SIZE + 4.0),
    );
    for idx in (0..count).rev() {
        let x = right - BTN_SIZE - (idx as f32) * (BTN_SIZE + BTN_GAP);
        rects.push(Rect::new(x.round(), y.round(), BTN_SIZE, BTN_SIZE));
    }
    rects
}

/// 表格右侧必须留出完整按钮和滚动条的空间，不足时由整表菜单提供入口。
fn table_source_button(target: Rect, area: Rect) -> Option<Rect> {
    let x = (target.right() + 4.).ceil();
    if x + BTN_SIZE + BTN_INSET > area.right() {
        return None;
    }
    let y = top_right_buttons(target, 1, area)[0].y;
    Some(Rect::new(x, y, BTN_SIZE, BTN_SIZE))
}

fn draw_icon_button(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    active: bool,
    area: Rect,
    draw_icon: impl FnOnce(&mut Frame<'_>, (f32, f32), Color, Rect),
) {
    let bg = p.toolbar_bg(active).alpha(0.96);
    frame.rect_clipped(rect, bg, p.control_radius, area);
    let center = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    draw_icon(frame, center, p.text_muted, area);
}

fn hover_outline_for(kind: SourceBlockKind, rect: Rect, p: &Palette) -> (Rect, f32, f32, f32) {
    match kind {
        SourceBlockKind::Mermaid => {
            let r = p.mermaid_frame_radius.unwrap_or_else(|| {
                if p.control_radius_explicit {
                    p.control_radius
                } else {
                    8.0
                }
            });
            (rect.inset(0.5, 0.5), r, 0.55, p.mermaid_frame_border_width)
        }
        SourceBlockKind::Image => (
            rect.inset(-2.0, -2.0).inset(0.5, 0.5),
            if p.control_radius_explicit {
                p.control_radius.min(2.0)
            } else {
                2.0
            },
            0.35,
            1.0,
        ),
        _ => (
            rect,
            if p.control_radius_explicit {
                p.control_radius
            } else {
                4.0
            },
            0.35,
            1.0,
        ),
    }
}

/// 先登记命中区，最后按同一份命中区绘制，按钮始终位于表格控件之上。
pub(super) fn prepare_source_controls(
    targets: &[SourceTargetHit],
    remote_images: &[(Rect, plinth_typeset::RemoteImage)],
    editable: bool,
    image_hover: Option<Rect>,
    (area, mouse): (Rect, (f32, f32)),
    p: &Palette,
    buttons_out: &mut Vec<SourceButtonHit>,
) -> Option<(Rect, f32, f32, f32)> {
    for target in targets.iter().filter(|t| t.drawer_open) {
        if target.rect.y >= area.bottom() || target.rect.bottom() <= area.y {
            continue;
        }
        let tools: &[SourceButtonKind] = if target.kind == SourceBlockKind::Mermaid {
            &[
                SourceButtonKind::ToggleSplit,
                SourceButtonKind::Copy,
                SourceButtonKind::Close,
            ]
        } else {
            &[SourceButtonKind::Copy, SourceButtonKind::Close]
        };
        for (rect, &button) in top_right_buttons(target.rect, tools.len(), area)
            .into_iter()
            .zip(tools)
        {
            buttons_out.push(SourceButtonHit {
                rect,
                button,
                target: target.clone(),
            });
        }
    }

    if !area.contains(mouse.0, mouse.1) {
        return None;
    }
    // 展开前后共用预览的同一组按钮位置，右侧源码原位变为关闭，左侧放大不移动。
    let (target, preview) = targets
        .iter()
        .filter_map(|t| {
            let rect = if t.drawer_open {
                if !t.kind.preview_first() {
                    return None;
                }
                t.preview_rect?
            } else {
                t.rect
            };
            let hovered = rect.inset(-4., -4.).contains(mouse.0, mouse.1)
                || (t.kind == SourceBlockKind::Table
                    && table_source_button(rect, area)
                        .is_some_and(|r| r.inset(-1., -1.).contains(mouse.0, mouse.1)));
            hovered.then_some((t, rect))
        })
        .min_by(|(_, a), (_, b)| (a.w * a.h).total_cmp(&(b.w * b.h)))?;

    // 首次悬停图片仍有延时。展开后鼠标不动就能点回原位，不必重新触发图片悬停。
    if !target.drawer_open
        && target
            .image
            .is_some_and(|img| image_hover != Some(img.rect))
    {
        return None;
    }
    // The placeholder paints its own hover border. In a narrow table cell
    // leave the icon clickable instead of centering the source button on it.
    let remote = target.kind == SourceBlockKind::Image
        && target.image.is_none()
        && remote_images
            .iter()
            .any(|(r, _)| *r == preview.intersect(area));
    if remote && preview.w < BTN_SIZE + BTN_INSET + 36. {
        return None;
    }
    let outline = (!remote && target.kind.has_hover_outline())
        .then(|| hover_outline_for(target.kind, preview, p));
    let zoom = target.kind.has_preview_zoom()
        && (target.kind != SourceBlockKind::Image
            || (target.image.is_some() && preview.w >= MIN_IMG_W && preview.h >= MIN_IMG_H));
    let toggle = if target.drawer_open {
        SourceButtonKind::Close
    } else {
        SourceButtonKind::ToggleSource
    };
    if target.kind == SourceBlockKind::Mermaid {
        let first = if target.drawer_open {
            editable.then_some(SourceButtonKind::ToggleSplit)
        } else {
            editable.then_some(SourceButtonKind::ToggleSource)
        };
        let buttons = [
            first,
            Some(SourceButtonKind::Copy),
            Some(SourceButtonKind::Zoom),
        ];
        let count = buttons.iter().flatten().count();
        let rects = top_right_buttons(preview, count, area);
        for (rect, button) in rects.into_iter().zip(buttons.into_iter().flatten()) {
            buttons_out.push(SourceButtonHit {
                rect,
                button,
                target: target.clone(),
            });
        }
        return outline;
    }
    let count = usize::from(zoom) + usize::from(editable);
    if count == 0 {
        return outline;
    }
    let rects = if target.kind == SourceBlockKind::Table {
        vec![table_source_button(preview, area)?]
    } else {
        top_right_buttons(preview, count, area)
    };
    let buttons = [
        zoom.then_some(SourceButtonKind::Zoom),
        editable.then_some(toggle),
    ];
    for (rect, button) in rects.into_iter().zip(buttons.into_iter().flatten()) {
        buttons_out.push(SourceButtonHit {
            rect,
            button,
            target: target.clone(),
        });
    }
    outline
}

pub(super) fn paint_source_controls(
    md: &MarkdownPreview,
    buttons: &[SourceButtonHit],
    hover_outline: Option<(Rect, f32, f32, f32)>,
    (area, mouse): (Rect, (f32, f32)),
    p: &Palette,
    frame: &mut Frame<'_>,
) {
    if let Some((outline_rect, radius, alpha, stroke_w)) = hover_outline
        && stroke_w > 0.0
    {
        let lines = icons::rounded_outline(
            outline_rect.x,
            outline_rect.y,
            outline_rect.w,
            outline_rect.h,
            radius,
        );
        frame.stroke(&lines, stroke_w, p.accent.alpha(p.accent.a * alpha), area);
    }

    for hit in buttons {
        let active = hit.rect.contains(mouse.0, mouse.1);
        draw_icon_button(
            frame,
            p,
            hit.rect,
            active,
            area,
            |f, c, col, clip| match hit.button {
                SourceButtonKind::Zoom => icons::diagonal_expand(f, c, col, clip),
                SourceButtonKind::ToggleSource => icons::code_scaled(f, c, 0.85, col, clip),
                SourceButtonKind::ToggleSplit => {
                    let icon = match md.session.drawer.layout {
                        plinth_typeset::SourceDrawerLayout::Stacked => icons::UiIcon::Columns2,
                        plinth_typeset::SourceDrawerLayout::SideBySide => icons::UiIcon::Rows2,
                    };
                    icons::ui(f, icon, c, 14.0, col, clip);
                }
                SourceButtonKind::Copy
                    if md
                        .copied_code
                        .is_some_and(|(k, _)| k == hit.target.range.start) =>
                {
                    icons::check(f, c, 12.0, p.accent, clip)
                }
                SourceButtonKind::Copy => icons::copy(f, c, col, clip),
                SourceButtonKind::Close => icons::close(f, c, 8.0, col, clip),
            },
        );
    }
}
