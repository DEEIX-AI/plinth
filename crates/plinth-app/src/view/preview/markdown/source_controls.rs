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
const BTN_RADIUS: f32 = 6.0;
const MIN_IMG_W: f32 = 32.0;
const MIN_IMG_H: f32 = 28.0;

fn safe_byte_slice(rope: &ropey::Rope, range: std::ops::Range<usize>) -> Option<String> {
    if range.is_empty() {
        return None;
    }
    rope.get_byte_slice(range).map(|s| s.to_string())
}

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
    let open_range = md.source_drawer.as_ref().map(|d| d.range.clone());
    let parsed = md.session.parsed.as_ref();
    let mut covered_blocks: Vec<usize> = Vec::new();
    for (i, top_rel, block) in laid.iter_blocks() {
        let top = origin_y + top_rel;
        if top > area.bottom() || top + block.height < area.y {
            continue;
        }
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
                });
            }
        }
        for st in block.source_targets() {
            let rect = Rect::new(left + st.rect.x, top + st.rect.y, st.rect.w, st.rect.h);
            let mut preview_rect = st
                .preview_rect
                .map(|pr| Rect::new(left + pr.x, top + pr.y, pr.w, pr.h));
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
                if let Some(img) = images.iter().copied().find(|img| {
                    img.block == i && img.rect.w >= MIN_IMG_W && img.rect.h >= MIN_IMG_H
                }) {
                    preview_rect = Some(img.rect);
                    image = Some(img);
                } else {
                    preview_rect = None;
                }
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
            });
        }
    }

    // 补充图片目标（复用已排版的 `ImageAt` 矩形，用 `image_span` 精确定位单张图片源码）。
    for &img in images {
        if img.rect.w <= 0.0 || img.rect.h <= 0.0 {
            continue;
        }
        let Some(source) = img.source else {
            continue;
        };
        let Some(range) = rope.and_then(|r| laid.image_range_from(r, img.block, source)) else {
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
        });
    }

    // 补充原始 HTML 块（排除 `<details>`、YAML 属性面板和已有整块目标）。
    if let (Some(parsed), Some(rope)) = (md.session.parsed.as_ref(), rope) {
        for (i, top_rel, block) in laid.iter_blocks() {
            if covered_blocks.contains(&i) {
                continue;
            }
            if matches!(
                block,
                _ if i == 0 && parsed.properties.is_some()
            ) {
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
            if top > area.bottom() || top + block.height < area.y {
                continue;
            }
            let Some(br) = laid.block_range(i) else {
                continue;
            };
            let Some(text) = safe_byte_slice(rope, br.clone()) else {
                continue;
            };
            let trimmed = text.trim_start();
            if !trimmed.starts_with('<') {
                continue;
            }
            if trimmed
                .get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case("<details"))
            {
                continue;
            }
            // 仅将解析为非正文、非表格叶子的真正 HTML 块视为 Html，排除以 `<kbd>`/`<u>`/`<https://...>` 开头的普通段落。
            let html_start = br.start + (text.len() - trimmed.len());
            if !parsed.leaves.iter().any(|l| {
                !l.prose && !l.table && l.range.start <= html_start && html_start < l.range.end
            }) {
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
        && let Some(leaf) = md
            .leaves
            .iter()
            .find(|l| l.range.start <= s && s < l.range.end && l.range.end <= block_range.end)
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

fn draw_icon_button(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    active: bool,
    area: Rect,
    draw_icon: impl FnOnce(&mut Frame<'_>, (f32, f32), Color, Rect),
) {
    let mix = |a: Color, b: Color, t: f32| Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: 0.96,
    };
    let bg = if active {
        mix(p.editor_bg, p.text, if p.dark { 0.16 } else { 0.10 })
    } else {
        mix(p.editor_bg, p.text, if p.dark { 0.10 } else { 0.055 })
    };
    frame.rect_clipped(rect, bg, BTN_RADIUS, area);
    if active {
        frame.stroke(
            &icons::rounded_outline(
                rect.x + 0.5,
                rect.y + 0.5,
                rect.w - 1.0,
                rect.h - 1.0,
                BTN_RADIUS,
            ),
            1.0,
            p.separator.alpha(0.55),
            area,
        );
    }
    let center = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    let color = if active { p.text } else { p.text_muted };
    draw_icon(frame, center, color, area);
}

/// 预处理后的源码按钮绘制计划：先注册命中区再画表格控件，最后绘制按钮保证层级正确。
pub(super) struct SourceControlsPlan {
    open_drawers: Vec<(Rect, SourceButtonKind, usize)>,
    hover_outline: Option<(Rect, f32, f32)>,
    hover_buttons: Vec<(Rect, SourceButtonKind)>,
}

fn hover_outline_for(kind: SourceBlockKind, rect: Rect) -> (Rect, f32, f32) {
    match kind {
        SourceBlockKind::Mermaid => (rect.inset(0.5, 0.5), 8.0, 0.55),
        SourceBlockKind::Image => (rect.inset(-2.0, -2.0).inset(0.5, 0.5), 2.0, 0.35),
        _ => (rect, 4.0, 0.35),
    }
}

/// 收集并登记展开态抽屉 `[复制]`/`[×]`、展开态 Mermaid/图片预览 `[放大预览]` 以及闭合态悬停按钮的命中区。
pub(super) fn prepare_source_controls(
    targets: &[SourceTargetHit],
    editable: bool,
    image_hover: Option<Rect>,
    (area, mouse): (Rect, (f32, f32)),
    buttons_out: &mut Vec<SourceButtonHit>,
) -> SourceControlsPlan {
    let mut plan = SourceControlsPlan {
        open_drawers: Vec::new(),
        hover_outline: None,
        hover_buttons: Vec::new(),
    };

    // 展开后只在源码区登记工具按钮，预览区仍可独立放大。
    for target in targets.iter().filter(|t| t.drawer_open) {
        let tools = [
            SourceButtonKind::Split,
            SourceButtonKind::Copy,
            SourceButtonKind::Close,
        ];
        let first = usize::from(!target.kind.preview_first());
        let tools = &tools[first..];
        for (rect, &button) in top_right_buttons(target.rect, tools.len(), area)
            .into_iter()
            .zip(tools)
        {
            buttons_out.push(SourceButtonHit {
                rect,
                button,
                target: target.clone(),
            });
            plan.open_drawers.push((rect, button, target.range.start));
        }
    }

    if !area.contains(mouse.0, mouse.1) {
        return plan;
    }

    // 2. 展开态 Mermaid / 图片的实时预览仍可悬停并显示 [放大预览]。
    if let Some((target, pr)) = targets.iter().find_map(|t| {
        if !t.drawer_open || !t.kind.has_preview_zoom() {
            return None;
        }
        if t.kind == SourceBlockKind::Image
            && t.image.is_none_or(|img| image_hover != Some(img.rect))
        {
            return None;
        }
        let pr = t.preview_rect?;
        pr.inset(-4.0, -4.0)
            .contains(mouse.0, mouse.1)
            .then_some((t, pr))
    }) {
        plan.hover_outline = Some(hover_outline_for(target.kind, pr));
        let r = top_right_buttons(pr, 1, area)[0];
        buttons_out.push(SourceButtonHit {
            rect: r,
            button: SourceButtonKind::Zoom,
            target: target.clone(),
        });
        plan.hover_buttons.push((r, SourceButtonKind::Zoom));
        return plan;
    }

    // 3. 否则为当前鼠标命中的单个（面积最小）闭合目标登记悬停外框与右上角按钮。
    let Some(target) = targets
        .iter()
        .filter(|t| !t.drawer_open && t.rect.inset(-4.0, -4.0).contains(mouse.0, mouse.1))
        .min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)))
    else {
        return plan;
    };

    // 图片按钮与命中区一起延迟出现。缺图占位没有图片悬停状态，仍可直接改地址。
    if target
        .image
        .is_some_and(|img| image_hover != Some(img.rect))
    {
        return plan;
    }
    if target.kind.has_hover_outline() {
        plan.hover_outline = Some(hover_outline_for(target.kind, target.rect));
    }

    let show_zoom = target.kind.has_preview_zoom()
        && (target.kind != SourceBlockKind::Image
            || (target.image.is_some()
                && target.rect.w >= MIN_IMG_W
                && target.rect.h >= MIN_IMG_H));
    let show_source = editable;
    let count = usize::from(show_zoom) + usize::from(show_source);
    if count == 0 {
        return plan;
    }
    let rects = top_right_buttons(target.rect, count, area);
    let mut ri = 0;
    if show_zoom {
        let r = rects[ri];
        ri += 1;
        buttons_out.push(SourceButtonHit {
            rect: r,
            button: SourceButtonKind::Zoom,
            target: target.clone(),
        });
        plan.hover_buttons.push((r, SourceButtonKind::Zoom));
    }
    if show_source {
        let r = rects[ri];
        buttons_out.push(SourceButtonHit {
            rect: r,
            button: SourceButtonKind::ToggleSource,
            target: target.clone(),
        });
        plan.hover_buttons.push((r, SourceButtonKind::ToggleSource));
    }
    plan
}

/// 绘制预先登记好的源码抽屉 / 悬停按钮与外框（位于表格控件之上）。
pub(super) fn paint_source_controls(
    md: &MarkdownPreview,
    plan: &SourceControlsPlan,
    (area, mouse): (Rect, (f32, f32)),
    p: &Palette,
    frame: &mut Frame<'_>,
) {
    for &(rect, button, source_start) in &plan.open_drawers {
        let copied = md.copied_code.is_some_and(|(k, _)| k == source_start);
        draw_icon_button(
            frame,
            p,
            rect,
            rect.contains(mouse.0, mouse.1),
            area,
            |f, c, col, clip| match button {
                SourceButtonKind::Split => icons::split(f, c, col, clip),
                SourceButtonKind::Copy if copied => icons::check(f, c, 12.0, p.accent, clip),
                SourceButtonKind::Copy => icons::copy(f, c, col, clip),
                SourceButtonKind::Close => icons::close(f, c, 8.0, col, clip),
                SourceButtonKind::Zoom | SourceButtonKind::ToggleSource => {}
            },
        );
    }

    if let Some((outline_rect, radius, alpha)) = plan.hover_outline {
        let lines = icons::rounded_outline(
            outline_rect.x,
            outline_rect.y,
            outline_rect.w,
            outline_rect.h,
            radius,
        );
        frame.stroke(&lines, 1.0, p.accent.alpha(p.accent.a * alpha), area);
    }

    for &(r, kind) in &plan.hover_buttons {
        let active = r.contains(mouse.0, mouse.1);
        match kind {
            SourceButtonKind::Zoom => {
                draw_icon_button(frame, p, r, active, area, |f, c, col, clip| {
                    icons::diagonal_expand(f, c, col, clip);
                });
            }
            SourceButtonKind::ToggleSource => {
                draw_icon_button(frame, p, r, active, area, |f, c, col, clip| {
                    icons::code_scaled(f, c, 0.85, col, clip);
                });
            }
            SourceButtonKind::Split | SourceButtonKind::Copy | SourceButtonKind::Close => {}
        }
    }
}
