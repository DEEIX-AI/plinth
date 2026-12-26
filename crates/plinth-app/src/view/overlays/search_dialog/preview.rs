//! Show the selected file preview card beside the result list, or below it on compact cards.
//!
//! Reuses the main editor's Markdown parser (`plinth-preview::markdown`), isolated typesetter
//! (`with_isolated_typesetter`), and static painter (`plinth_typeset::paint::paint_static_items`)
//! while rendering refined empty, attachment, image thumbnail, and non-file preview states.

use std::path::Path;

use plinth_preview::markdown::{self, Block};
use plinth_typeset::BlockLayoutOptions;
use plinth_typeset::paint::{CheckboxPaint, StaticPaintOptions, paint_static_items};

use super::*;
use crate::app::workspace::picker::{PickerPreviewCache, PreviewContent, QuickHit};
use crate::view::preview::markdown::with_isolated_typesetter;

const MAX_PREVIEW_BYTES: usize = 16 * 1024;
const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PREVIEW_BLOCKS: usize = 28;
const MAX_PREVIEW_CODE_LINES: usize = 48;

struct PreviewTarget {
    display_path: String,
    copy_key: String,
    file_name: String,
    abs: std::path::PathBuf,
    title: String,
    title_marks: Vec<usize>,
    excerpt: Option<(String, Vec<usize>)>,
}

fn resolve_preview_target(app: &App) -> Option<PreviewTarget> {
    let picker = &app.overlays.picker;
    match picker.quick_hit(picker.selected)? {
        QuickHit::File(i) => {
            let file = picker.index.file(i)?;
            let abs = picker.index.absolute(i)?;
            let detail = picker.quick_detail(picker.selected);
            let (title, title_marks) = detail.map_or_else(
                || (display_note_title(file.name).to_owned(), Vec::new()),
                |d| (d.title.text.clone(), d.title.marks.clone()),
            );
            let excerpt = detail
                .filter(|d| !d.body.marks.is_empty() && !d.body.text.is_empty())
                .map(|d| (d.body.text.clone(), d.body.marks.clone()));
            Some(PreviewTarget {
                display_path: file.path.to_owned(),
                copy_key: file.path.to_owned(),
                file_name: file.name.to_owned(),
                abs,
                title,
                title_marks,
                excerpt,
            })
        }
        QuickHit::Open(id) => {
            let doc = app.editor.document(id)?;
            let path = doc.path.as_ref()?;
            let file_name = doc.name().into_owned();
            let title = display_note_title(&file_name).to_owned();
            Some(PreviewTarget {
                display_path: app.workspace_path_label(path),
                copy_key: path.display().to_string(),
                file_name,
                abs: path.clone(),
                title,
                title_marks: Vec::new(),
                excerpt: None,
            })
        }
        QuickHit::Location(i) => {
            let Recent::File(path) = picker.locations.get(i)? else {
                return None;
            };
            if !app.may_exist(path) {
                return None;
            }
            let file_name = plinth_editor::display_name(path).into_owned();
            let title = display_note_title(&file_name).to_owned();
            Some(PreviewTarget {
                display_path: app.workspace_path_label(path),
                copy_key: path.display().to_string(),
                file_name,
                abs: path.clone(),
                title,
                title_marks: Vec::new(),
                excerpt: None,
            })
        }
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct PreviewCardChrome {
    rect: Rect,
    card: Rect,
    inner: Rect,
    card_bg: Color,
    hairline: Color,
    beside: bool,
}

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    beside: bool,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
) {
    if !beside {
        let rule = Rect::new(rect.x + 1.0, rect.y, rect.w - 2.0, 1.0);
        frame.rect_clipped(rule, app.palette.popup_ui.divider, 0.0, rect);
    }

    let card = if beside {
        Rect::new(
            rect.x + 8.0,
            rect.y + 10.0,
            (rect.w - 22.0).max(0.0),
            (rect.h - 22.0).max(0.0),
        )
    } else {
        rect.inset(12.0, 8.0)
    };
    if card.w < 40.0 || card.h < 40.0 {
        return;
    }

    let card_bg = app.palette.editor_bg;
    let card_r = 10.0;
    let covered = frame.covered(card, card_r);
    paint_shadow(
        frame,
        card,
        card_r,
        crate::theme::ShadowSpec {
            blur: 8.0,
            offset_y: 2.0,
            color: Color::hex(0x000000).alpha(if app.palette.dark { 0.28 } else { 0.055 }),
        },
        Some(covered),
    );
    let hairline = app
        .palette
        .text
        .alpha(if app.palette.dark { 0.09 } else { 0.07 });
    frame.rect_clipped(card, hairline, card_r, rect);
    frame.rect_clipped(card.inset(1.0, 1.0), card_bg, (card_r - 1.0).max(0.0), rect);

    let chrome = PreviewCardChrome {
        rect,
        card,
        inner: card.inset(20.0, 18.0),
        card_bg,
        hairline,
        beside,
    };

    let Some(target) = resolve_preview_target(app) else {
        draw_non_file_preview(app, frame, chrome.inner);
        return;
    };

    let Some(body_area) = draw_preview_header(app, frame, chrome, &target, hits) else {
        return;
    };

    let base = (app.fonts.ui + 0.5).clamp(13.0, 14.5);
    let width = body_area.w.max(60.0);
    let paragraph_gap_em = (app.markdown_paragraph_gap() * 0.75).clamp(0.55, 0.80);
    let block_gap_px = (base * paragraph_gap_em).clamp(8.0, 12.0);
    if let Some((reset_scroll, cache)) = compute_preview_cache(
        app,
        frame,
        PreviewLayoutRequest {
            abs: &target.abs,
            file_name: &target.file_name,
            title: &target.title,
            width,
            base,
            paragraph_gap_em,
            block_gap_px,
            surface: chrome.card_bg,
        },
    ) {
        if reset_scroll {
            app.overlays.picker.preview_scroll = 0.0;
        }
        app.overlays.picker.preview_cache = Some(cache);
    }

    let scroll = if let Some(cache) = app.overlays.picker.preview_cache.as_ref() {
        let max_scroll = (cache.total_height() - body_area.h).max(0.0);
        let clamped = app.overlays.picker.preview_scroll.clamp(0.0, max_scroll);
        app.overlays.picker.preview_scroll = clamped;
        clamped
    } else {
        return;
    };
    draw_preview_body(app, frame, chrome, body_area, &target.abs, scroll, hits);
}

fn draw_preview_header(
    app: &App,
    frame: &mut Frame<'_>,
    chrome: PreviewCardChrome,
    target: &PreviewTarget,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
) -> Option<Rect> {
    let inner = chrome.inner;
    let card = chrome.card;
    let x = inner.x;

    // Compact action capsule aligned with the bold note title in the top-right corner.
    let pill_w = 56.0;
    let pill_h = 26.0;
    let capsule = Rect::new(inner.right() - pill_w, inner.y - 1.0, pill_w, pill_h);
    let capsule_r = 7.0;
    let capsule_border = app
        .palette
        .text
        .alpha(if app.palette.dark { 0.11 } else { 0.08 });
    frame.rect_clipped(capsule, capsule_border, capsule_r, card);
    frame.rect_clipped(
        capsule.inset(1.0, 1.0),
        chrome.card_bg,
        (capsule_r - 1.0).max(0.0),
        card,
    );
    frame.rect_clipped(
        Rect::new(
            capsule.x + pill_w * 0.5,
            capsule.y + 5.0,
            1.0,
            pill_h - 10.0,
        ),
        chrome.hairline,
        0.0,
        capsule,
    );
    let copy_btn = Rect::new(capsule.x + 1.0, capsule.y + 1.0, 27.0, pill_h - 2.0);
    let open_btn = Rect::new(capsule.right() - 28.0, capsule.y + 1.0, 27.0, pill_h - 2.0);
    let can_hover = !app.overlays.picker.has_open_popover();
    let copied = app
        .overlays
        .picker
        .preview_copied
        .as_ref()
        .is_some_and(|(p, _)| p == &target.copy_key);
    for (btn, is_copy, part) in [
        (copy_btn, true, PickerPart::PreviewCopyPath),
        (open_btn, false, PickerPart::PreviewOpen),
    ] {
        let hovered = can_hover && app.picker_hovered(btn, capsule);
        if hovered {
            frame.rect_clipped(
                btn.inset(1.0, 1.0),
                app.palette.tint_neutral(TintTier::Hover),
                5.0,
                capsule,
            );
        }
        if is_copy && copied {
            icons::check(frame, center(btn), 11.5, app.palette.accent, capsule);
        } else {
            let icon = if is_copy {
                icons::UiIcon::Copy
            } else {
                icons::UiIcon::ExternalLink
            };
            icons::ui(
                frame,
                icon,
                center(btn),
                13.0,
                if hovered {
                    app.palette.text
                } else {
                    app.palette.text_muted
                },
                capsule,
            );
        }
        if can_hover {
            hits.push(btn, part);
        }
    }

    // Prominent bold title on top, followed by muted breadcrumb path.
    let title_size = (app.fonts.ui + 5.0).clamp(17.0, 20.0);
    let title_w = (capsule.x - x - 10.0).max(0.0);
    let title_shown = truncate_end(frame, &target.title, title_size, title_w);
    let heading = Rect::new(x, inner.y, title_w, 26.0);
    super::picker_rows::marked_label_weighted(
        frame,
        app,
        super::picker_rows::WeightedTextStyle {
            size: title_size,
            weight: 600,
            color: app.palette.text,
        },
        (x, heading),
        MarkedText {
            text: &title_shown,
            marked: &target.title_marks,
        },
        inner,
    );

    let crumb_size = (app.fonts.ui_small - 0.5).max(10.5);
    let breadcrumb_raw = target
        .display_path
        .trim_start_matches('/')
        .replace('/', " › ");
    let path_shown = shorten_path(frame, &breadcrumb_raw, crumb_size, inner.w);
    let source = Rect::new(x, heading.bottom() + 4.0, inner.w, 16.0);
    label(
        frame,
        app,
        crumb_size,
        (x, source),
        &path_shown,
        app.palette.text_muted.alpha(0.75),
        inner,
    );

    let y = source.bottom() + if chrome.beside { 18.0 } else { 10.0 };
    let mut body_area = Rect::new(x, y, inner.w, (inner.bottom() - y).max(0.0));
    if body_area.h <= 0.0 || body_area.w <= 0.0 {
        return None;
    }

    // Whisper-quiet 2-line highlighted match strip when a search query matched the note body.
    if let Some((text, marks)) = &target.excerpt {
        let strip_h = 40.0_f32.min(body_area.h);
        if strip_h >= 24.0 {
            let strip = Rect::new(body_area.x, body_area.y, body_area.w, strip_h);
            frame.rect_clipped(
                strip,
                app.palette
                    .text
                    .alpha(if app.palette.dark { 0.055 } else { 0.035 }),
                6.0,
                body_area,
            );
            draw_excerpt(app, frame, strip.inset(10.0, 4.0), text, marks);
            let consumed = strip_h + 10.0;
            body_area.y += consumed;
            body_area.h = (body_area.h - consumed).max(0.0);
            if body_area.h <= 0.0 {
                return None;
            }
        }
    }

    Some(body_area)
}

fn draw_preview_body(
    app: &App,
    frame: &mut Frame<'_>,
    chrome: PreviewCardChrome,
    body_area: Rect,
    abs: &Path,
    scroll: f32,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
) {
    let Some(cache) = app.overlays.picker.preview_cache.as_ref() else {
        return;
    };
    let can_hover = !app.overlays.picker.has_open_popover();
    let meta_line = format_file_meta(cache.file_size, cache.modified_secs);
    let ext_badge = abs
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_uppercase())
        .filter(|s| !s.is_empty() && s.len() <= 8);

    match &cache.content {
        PreviewContent::Image(pixels) => {
            draw_image_preview(
                app,
                frame,
                body_area,
                pixels,
                ext_badge.as_deref(),
                &meta_line,
            );
        }
        PreviewContent::Attachment => {
            let (icon, tint, kind_label) = attachment_visual(app, abs);
            let action = can_hover.then_some(t!("workspace-search-dialog-preview-open-tab"));
            let btn = draw_emblem_state(
                app,
                frame,
                body_area,
                EmblemSpec {
                    icon,
                    tint,
                    badge: ext_badge.as_deref(),
                    title: kind_label,
                    meta: &meta_line,
                    subtitle: None,
                    action,
                    shortcut: action.map(|_| "↵"),
                },
            );
            if let Some(btn) = btn {
                hits.push(btn, PickerPart::PreviewOpen);
            }
        }
        PreviewContent::EmptyNote => {
            let icon = if markdown::is_markdown(abs) {
                icons::UiIcon::Markdown
            } else {
                icons::UiIcon::FileText
            };
            let action = can_hover.then_some(t!("workspace-search-dialog-preview-start-writing"));
            let btn = draw_emblem_state(
                app,
                frame,
                body_area,
                EmblemSpec {
                    icon,
                    tint: app.palette.accent,
                    badge: ext_badge.as_deref(),
                    title: t!("workspace-search-dialog-preview-blank-title"),
                    meta: &meta_line,
                    subtitle: Some(t!("workspace-search-dialog-preview-blank-hint")),
                    action,
                    shortcut: action.map(|_| "↵"),
                },
            );
            if let Some(btn) = btn {
                hits.push(btn, PickerPart::PreviewOpen);
            }
        }
        PreviewContent::Blocks {
            blocks,
            offsets,
            total_height,
        } => {
            let total_height = *total_height;
            let max_scroll = (total_height - body_area.h).max(0.0);

            let mut checkbox = CheckboxPaint::from_theme(
                &app.theme_variant().style,
                &app.theme_variant().colors,
                &app.palette,
            );
            checkbox.background = chrome.card_bg;
            let paint_opts = StaticPaintOptions {
                cull_y: true,
                cull_pad: 8.0,
                draw_vectors: true,
                checkbox: Some(checkbox),
            };

            for (block, &offset) in blocks.iter().zip(offsets.iter()) {
                let y = body_area.y - scroll + offset;
                let bottom = y + block.height;
                if bottom >= body_area.y - 8.0 && y <= body_area.bottom() + 8.0 {
                    paint_static_items(
                        frame,
                        block.items(),
                        (body_area.x, y),
                        body_area,
                        paint_opts,
                        |_, _, _, _| {},
                    );
                }
            }

            if total_height > body_area.h + 1.0 {
                let track_h = body_area.h;
                let thumb_h = ((track_h / total_height) * track_h).clamp(24.0, track_h);
                let ratio = if max_scroll > 0.0 {
                    scroll / max_scroll
                } else {
                    0.0
                };
                let thumb_y = body_area.y + (track_h - thumb_h) * ratio;
                let hovered = can_hover && app.picker_hovered(chrome.card, chrome.rect);
                let thumb = Rect::new(chrome.card.right() - 7.5, thumb_y, 3.5, thumb_h);
                frame.rect_clipped(
                    thumb,
                    app.palette
                        .text_muted
                        .alpha(if hovered { 0.42 } else { 0.22 }),
                    1.75,
                    chrome.card,
                );
            }
        }
    }
}

struct EmblemSpec<'a> {
    icon: icons::UiIcon,
    tint: Color,
    badge: Option<&'a str>,
    title: &'a str,
    meta: &'a str,
    subtitle: Option<&'a str>,
    action: Option<&'a str>,
    shortcut: Option<&'a str>,
}

fn draw_emblem_state(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    spec: EmblemSpec<'_>,
) -> Option<Rect> {
    let p = &app.palette;
    let cx = area.x + area.w * 0.5;
    let icon_box_size = if area.h >= 190.0 { 56.0 } else { 44.0 };
    let icon_size = if area.h >= 190.0 { 25.0 } else { 20.0 };

    let title_size = app.fonts.ui;
    let sub_size = app.fonts.ui_small;
    let mut stack_h = icon_box_size + 16.0 + 22.0;
    if spec.badge.is_some() || !spec.meta.is_empty() {
        stack_h += 22.0;
    }
    let wrapped_sub: Vec<String> = spec
        .subtitle
        .map(|s| {
            crate::layout::wrap_text(s, (area.w - 32.0).max(80.0), |t| {
                frame.measure(FontKind::Ui, sub_size, t)
            })
            .into_iter()
            .take(2)
            .map(str::to_owned)
            .collect()
        })
        .unwrap_or_default();
    if !wrapped_sub.is_empty() {
        stack_h += 6.0 + wrapped_sub.len() as f32 * (sub_size * 1.48);
    }
    let show_btn = spec.action.is_some() && area.h >= 150.0;
    if show_btn {
        stack_h += 18.0 + 30.0;
    }

    let mut y = (area.y + area.h * 0.44 - stack_h * 0.5).max(area.y + 8.0);

    // Soft squircle emblem with hairline border.
    let emblem = Rect::new(
        (cx - icon_box_size * 0.5).round(),
        y.round(),
        icon_box_size,
        icon_box_size,
    );
    let r = if icon_box_size >= 50.0 { 14.0 } else { 11.0 };
    let border_alpha = if p.dark { 0.24 } else { 0.18 };
    let fill_alpha = if p.dark { 0.13 } else { 0.085 };
    frame.rect_clipped(emblem, spec.tint.alpha(border_alpha), r, area);
    frame.rect_clipped(
        emblem.inset(1.0, 1.0),
        spec.tint.alpha(fill_alpha),
        (r - 1.0).max(0.0),
        area,
    );
    icons::ui(
        frame,
        spec.icon,
        center(emblem),
        icon_size,
        spec.tint,
        emblem,
    );
    y = emblem.bottom() + 16.0;

    // Centered medium-weight headline.
    let title_w = (area.w - 24.0).max(40.0);
    let shown_title = truncate_end(frame, spec.title, title_size, title_w);
    let tw = frame.measure_faux(
        FontKind::Ui,
        Faux {
            bold: false,
            italic: false,
            weight: Some(500),
        },
        title_size,
        &shown_title,
    );
    let title_row = Rect::new(area.x, y, area.w, 22.0);
    frame.text_faux(
        FontKind::Ui,
        Faux {
            bold: false,
            italic: false,
            weight: Some(500),
        },
        title_size,
        (cx - tw * 0.5).max(area.x + 8.0),
        ui_baseline(app, title_row, title_size),
        &shown_title,
        p.text.alpha(0.92),
        area,
    );
    y = title_row.bottom() + 4.0;

    // Compact format pill + metadata line.
    if spec.badge.is_some() || !spec.meta.is_empty() {
        let badge_size = (sub_size - 1.0).max(9.5);
        let badge_w = spec
            .badge
            .map_or(0.0, |b| frame.measure(FontKind::Mono, badge_size, b) + 12.0);
        let meta_w = if spec.meta.is_empty() {
            0.0
        } else {
            frame.measure(FontKind::Ui, sub_size, spec.meta)
        };
        let gap = if badge_w > 0.0 && meta_w > 0.0 {
            8.0
        } else {
            0.0
        };
        let total_w = badge_w + gap + meta_w;
        let mut mx = (cx - total_w * 0.5).max(area.x + 8.0);
        let meta_row = Rect::new(area.x, y, area.w, 18.0);
        if let Some(badge) = spec.badge {
            let pill = Rect::new(mx, y + 1.0, badge_w, 16.0);
            frame.rect_clipped(
                pill,
                p.text.alpha(if p.dark { 0.08 } else { 0.055 }),
                4.0,
                area,
            );
            let bm = frame.metrics(FontKind::Mono, badge_size);
            frame.text(
                FontKind::Mono,
                badge_size,
                pill.x + 6.0,
                baseline_in(pill, bm.ascent, bm.descent),
                badge,
                p.text_muted,
                pill,
            );
            mx += badge_w + gap;
        }
        if !spec.meta.is_empty() {
            let shown_meta = truncate_end(
                frame,
                spec.meta,
                sub_size,
                (area.right() - mx - 8.0).max(0.0),
            );
            ui_text_small(frame, app, mx, meta_row, &shown_meta, p.text_muted, area);
        }
        y = meta_row.bottom() + 6.0;
    }

    // Optional calm centered subtitle.
    for line in &wrapped_sub {
        let lw = frame.measure(FontKind::Ui, sub_size, line);
        let row = Rect::new(area.x, y, area.w, sub_size * 1.48);
        ui_text_small(
            frame,
            app,
            (cx - lw * 0.5).max(area.x + 8.0),
            row,
            line,
            p.text_muted,
            area,
        );
        y += row.h;
    }

    // Optional tactile action pill button.
    if show_btn && let Some(label_text) = spec.action {
        y += 16.0;
        let label_w = frame.measure(FontKind::Ui, sub_size, label_text);
        let key_w = spec
            .shortcut
            .map_or(0.0, |k| frame.measure(FontKind::Ui, sub_size, k) + 14.0);
        let btn_w = (label_w + key_w + 28.0).min((area.w - 32.0).max(80.0));
        let btn_h = 30.0;
        let btn = Rect::new((cx - btn_w * 0.5).round(), y.round(), btn_w.round(), btn_h);
        if btn.bottom() <= area.bottom() + 2.0 {
            let hovered = app.picker_hovered(btn, area);
            frame.rect_clipped(
                btn,
                if hovered {
                    p.accent.alpha(if p.dark { 0.42 } else { 0.34 })
                } else {
                    p.popup_ui.divider
                },
                8.0,
                area,
            );
            frame.rect_clipped(
                btn.inset(1.0, 1.0),
                if hovered {
                    p.tint_accent(TintTier::Subtle)
                } else {
                    p.popup_bg
                },
                7.0,
                area,
            );
            let mut bx = btn.x + 14.0;
            ui_text_small(
                frame,
                app,
                bx,
                btn,
                label_text,
                if hovered { p.text } else { p.text.alpha(0.9) },
                btn,
            );
            if let Some(key) = spec.shortcut {
                bx += label_w + 8.0;
                let cap_w = frame.measure(FontKind::Ui, sub_size - 0.5, key) + 8.0;
                let cap = Rect::new(bx, center(btn).1 - 8.5, cap_w, 17.0);
                frame.rect_clipped(
                    cap,
                    p.text.alpha(if p.dark { 0.09 } else { 0.06 }),
                    4.0,
                    btn,
                );
                let km = frame.metrics(FontKind::Ui, sub_size - 0.5);
                frame.text(
                    FontKind::Ui,
                    sub_size - 0.5,
                    cap.x + 4.0,
                    baseline_in(cap, km.ascent, km.descent),
                    key,
                    p.text_muted,
                    cap,
                );
            }
            return Some(btn);
        }
    }
    None
}

fn draw_image_preview(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    pixels: &plinth_preview::image::Pixels,
    ext_badge: Option<&str>,
    meta_line: &str,
) {
    let p = &app.palette;
    let footer_h = 24.0;
    let max_w = (area.w - 8.0).max(24.0);
    let max_h = (area.h - footer_h - 12.0).max(40.0);
    let nw = pixels.width.max(1) as f32;
    let nh = pixels.height.max(1) as f32;
    let scale = (max_w / nw).min(max_h / nh).min(1.0);
    let draw_w = (nw * scale).round().max(1.0);
    let draw_h = (nh * scale).round().max(1.0);
    let img_x = (area.x + (area.w - draw_w) * 0.5).round();
    let img_y = (area.y + (max_h - draw_h) * 0.46).round().max(area.y + 4.0);
    let img_rect = Rect::new(img_x, img_y, draw_w, draw_h);

    let frame_rect = img_rect.inset(-1.0, -1.0);
    frame.rect_clipped(frame_rect, p.popup_ui.divider, 4.0, area);
    frame.rect_clipped(img_rect, p.popup_bg, 3.0, area);
    frame.pixels_scaled(
        img_rect,
        pixels.width,
        pixels.height,
        &pixels.rgba,
        img_rect,
    );

    let mut parts: Vec<String> = Vec::new();
    if let Some(ext) = ext_badge {
        parts.push(ext.to_owned());
    }
    parts.push(format!("{} × {}", pixels.width, pixels.height));
    if !meta_line.is_empty() {
        parts.push(meta_line.to_owned());
    }
    let summary = parts.join(" · ");
    let sub_size = app.fonts.ui_small;
    let sw = frame.measure(FontKind::Ui, sub_size, &summary);
    let meta_row = Rect::new(
        area.x,
        (img_rect.bottom() + 10.0).min(area.bottom() - footer_h),
        area.w,
        18.0,
    );
    ui_text_small(
        frame,
        app,
        (area.x + (area.w - sw) * 0.5).max(area.x + 4.0),
        meta_row,
        &summary,
        p.text_muted,
        area,
    );
}

fn draw_non_file_preview(app: &App, frame: &mut Frame<'_>, area: Rect) {
    let picker = &app.overlays.picker;
    let p = &app.palette;
    match picker.quick_hit(picker.selected) {
        Some(QuickHit::Command(action)) => {
            let shortcut = crate::keymap::shortcut(action);
            let title = action.title();
            let _ = draw_emblem_state(
                app,
                frame,
                area,
                EmblemSpec {
                    icon: icons::UiIcon::Command,
                    tint: p.accent,
                    badge: None,
                    title,
                    meta: "",
                    subtitle: Some(t!("workspace-search-dialog-preview-run-hint")),
                    action: shortcut.as_deref(),
                    shortcut: None,
                },
            );
        }
        Some(QuickHit::Setting(setting)) => {
            let desc = setting.description(app.extensions_enabled());
            let _ = draw_emblem_state(
                app,
                frame,
                area,
                EmblemSpec {
                    icon: icons::UiIcon::Settings,
                    tint: p.accent,
                    badge: None,
                    title: setting.label(),
                    meta: "",
                    subtitle: desc.or(Some(t!("workspace-search-dialog-preview-setting-hint"))),
                    action: None,
                    shortcut: None,
                },
            );
        }
        Some(QuickHit::Location(idx)) => {
            if let Some(loc) = picker.locations.get(idx) {
                let path = loc.path();
                let is_folder = matches!(loc, Recent::Folder(_));
                let title = plinth_editor::display_name(path);
                let breadcrumb = path.display().to_string().replace('/', " › ");
                let _ = draw_emblem_state(
                    app,
                    frame,
                    area,
                    EmblemSpec {
                        icon: if is_folder {
                            icons::UiIcon::Folder
                        } else {
                            icons::UiIcon::FileText
                        },
                        tint: if is_folder { p.accent } else { p.text_muted },
                        badge: None,
                        title: &title,
                        meta: &breadcrumb,
                        subtitle: Some(t!("workspace-search-dialog-preview-open-hint")),
                        action: None,
                        shortcut: None,
                    },
                );
            }
        }
        _ => {
            if app.picker_show_indexing_skeleton() {
                draw_preview_skeleton(app, frame, area);
            }
        }
    }
}

fn draw_preview_skeleton(app: &App, frame: &mut Frame<'_>, area: Rect) {
    let p = &app.palette;
    let title_alpha = if p.dark { 0.075 } else { 0.06 };
    let body_alpha = if p.dark { 0.045 } else { 0.038 };
    frame.rect_clipped(
        Rect::new(area.x, area.y + 2.0, (area.w * 0.48).max(40.0), 16.0),
        p.text.alpha(title_alpha),
        6.0,
        area,
    );
    frame.rect_clipped(
        Rect::new(area.x, area.y + 24.0, (area.w * 0.30).max(28.0), 9.0),
        p.text.alpha(body_alpha),
        4.5,
        area,
    );
    let lines: [(f32, f32); 4] = [(0.92, 0.90), (0.84, 0.78), (0.90, 0.64), (0.62, 0.48)];
    for (i, (frac, fade)) in lines.into_iter().enumerate() {
        let y = area.y + 52.0 + i as f32 * 22.0;
        if y + 10.0 > area.bottom() {
            break;
        }
        frame.rect_clipped(
            Rect::new(area.x, y, (area.w * frac).max(32.0), 10.0),
            p.text.alpha(body_alpha * fade),
            5.0,
            area,
        );
    }
}

#[derive(Clone, Copy)]
enum AttachmentKind {
    Pdf,
    Spreadsheet,
    OfficeDoc,
    Audio,
    Video,
    Archive,
}

fn media_or_archive_kind(path: &Path) -> Option<AttachmentKind> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)?;
    match ext.as_str() {
        "pdf" => Some(AttachmentKind::Pdf),
        "xlsx" | "xls" | "ods" => Some(AttachmentKind::Spreadsheet),
        "docx" | "doc" | "odt" | "pptx" | "ppt" | "odp" | "epub" => Some(AttachmentKind::OfficeDoc),
        "mp3" | "wav" | "m4a" | "ogg" | "flac" | "aac" => Some(AttachmentKind::Audio),
        "mp4" | "mov" | "webm" | "mkv" | "avi" => Some(AttachmentKind::Video),
        "zip" | "tar" | "gz" | "bz2" | "xz" | "7z" | "rar" => Some(AttachmentKind::Archive),
        _ => None,
    }
}

fn attachment_visual(app: &App, path: &Path) -> (icons::UiIcon, Color, &'static str) {
    let p = &app.palette;
    let dark = p.dark;
    match media_or_archive_kind(path) {
        Some(AttachmentKind::Pdf) => (
            icons::UiIcon::FileText,
            if dark {
                Color::hex(0xE06C75)
            } else {
                Color::hex(0xC94141)
            },
            t!("workspace-search-dialog-kind-pdf"),
        ),
        Some(AttachmentKind::Spreadsheet) => (
            icons::UiIcon::FileSpreadsheet,
            if dark {
                Color::hex(0x47B881)
            } else {
                Color::hex(0x1E8F5B)
            },
            t!("workspace-search-dialog-kind-spreadsheet"),
        ),
        Some(AttachmentKind::OfficeDoc) => (
            icons::UiIcon::FileText,
            p.accent,
            t!("workspace-search-dialog-kind-document"),
        ),
        Some(AttachmentKind::Audio) => (
            icons::UiIcon::FileMusic,
            if dark {
                Color::hex(0xA78BFA)
            } else {
                Color::hex(0x754BC9)
            },
            t!("workspace-search-dialog-kind-audio"),
        ),
        Some(AttachmentKind::Video) => (
            icons::UiIcon::FileVideo,
            if dark {
                Color::hex(0xE5A246)
            } else {
                Color::hex(0xB87318)
            },
            t!("workspace-search-dialog-kind-video"),
        ),
        Some(AttachmentKind::Archive) => (
            icons::UiIcon::FileZip,
            p.text_muted,
            t!("workspace-search-dialog-kind-archive"),
        ),
        None if plinth_preview::image::is_image(path) || plinth_preview::image::is_svg(path) => (
            icons::UiIcon::Image,
            p.accent,
            t!("workspace-search-dialog-kind-image"),
        ),
        None if plinth_preview::docxml::is_docxml_extension(path) => (
            icons::UiIcon::FileText,
            p.accent,
            t!("workspace-search-dialog-kind-document"),
        ),
        None => (
            icons::UiIcon::Binary,
            p.text_muted,
            t!("workspace-search-dialog-preview-empty"),
        ),
    }
}

fn format_file_meta(file_size: Option<u64>, modified_secs: Option<u64>) -> String {
    let mut parts = Vec::new();
    if let Some(size) = file_size {
        parts.push(plinth_editor::size_text(size));
    }
    if modified_secs.is_some() {
        let rel = crate::app::workspace::flat_list::format_relative_time(modified_secs);
        if !rel.is_empty() {
            parts.push(rel);
        }
    }
    parts.join(" · ")
}

#[derive(Clone, Copy)]
struct PreviewLayoutRequest<'a> {
    abs: &'a Path,
    file_name: &'a str,
    title: &'a str,
    width: f32,
    base: f32,
    paragraph_gap_em: f32,
    block_gap_px: f32,
    surface: Color,
}

fn compute_preview_cache(
    app: &App,
    frame: &mut Frame<'_>,
    req: PreviewLayoutRequest<'_>,
) -> Option<(bool, PickerPreviewCache)> {
    let width_px = req.width.round() as u32;
    let theme_rev = app.theme.rev;
    let base_bits = req.base.to_bits();
    let open_doc_rev = open_doc_match(app, req.abs).map(|d| (d.id, d.revision));

    if let Some(cache) = app.overlays.picker.preview_cache.as_ref()
        && cache.path == req.abs
        && cache.width_px == width_px
        && cache.theme_rev == theme_rev
        && cache.base_bits == base_bits
        && cache.open_doc_rev == open_doc_rev
    {
        return None;
    }

    let reset_scroll = app
        .overlays
        .picker
        .preview_cache
        .as_ref()
        .is_none_or(|c| c.path != req.abs);

    let (file_size, modified_secs) = if !plinth_backend::is_remote(req.abs) {
        plinth_backend::fs::metadata(req.abs).map_or((None, None), |meta| {
            let secs = meta.modified.and_then(|s| u64::try_from(s.secs).ok());
            (Some(meta.len), secs)
        })
    } else {
        (None, None)
    };

    let content = build_preview_content(app, frame, req, file_size);

    Some((
        reset_scroll,
        PickerPreviewCache {
            path: req.abs.to_path_buf(),
            width_px,
            theme_rev,
            base_bits,
            open_doc_rev,
            file_size,
            modified_secs,
            content,
        },
    ))
}

fn is_image_only_inline(inline: &markdown::Inline) -> bool {
    !inline.images.is_empty()
        && inline
            .text
            .chars()
            .all(|c| c == markdown::IMAGE_MARK || c.is_whitespace())
}

fn first_standalone_image_url(blocks: &[Block]) -> Option<String> {
    for block in blocks {
        if let Block::Paragraph(inline) = block
            && is_image_only_inline(inline)
            && let Some(img) = inline.images.first()
        {
            return Some(img.url.clone());
        }
    }
    None
}

fn prune_unrendered_preview_blocks(blocks: Vec<Block>) -> Vec<Block> {
    let mut out = Vec::with_capacity(blocks.len());
    for block in blocks {
        match block {
            Block::Paragraph(inline)
                if is_image_only_inline(&inline) || inline.text.trim().is_empty() => {}
            Block::Quote(alert, inner) => {
                let inner = prune_unrendered_preview_blocks(inner);
                if !inner.is_empty() {
                    out.push(Block::Quote(alert, inner));
                }
            }
            Block::List(start, items) => {
                let items: Vec<_> = items
                    .into_iter()
                    .filter_map(|mut item| {
                        item.blocks = prune_unrendered_preview_blocks(item.blocks);
                        (!item.blocks.is_empty()).then_some(item)
                    })
                    .collect();
                if !items.is_empty() {
                    out.push(Block::List(start, items));
                }
            }
            Block::Footnote(label, inner) => {
                let inner = prune_unrendered_preview_blocks(inner);
                if !inner.is_empty() {
                    out.push(Block::Footnote(label, inner));
                }
            }
            Block::Details {
                open,
                summary,
                blocks: inner,
            } => {
                let inner = prune_unrendered_preview_blocks(inner);
                if !inner.is_empty() {
                    out.push(Block::Details {
                        open,
                        summary,
                        blocks: inner,
                    });
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn build_preview_content(
    app: &App,
    frame: &mut Frame<'_>,
    req: PreviewLayoutRequest<'_>,
    file_size: Option<u64>,
) -> PreviewContent {
    let abs = req.abs;
    let is_image = plinth_preview::image::is_image(abs) || plinth_preview::image::is_svg(abs);
    if is_image {
        if !plinth_backend::is_remote(abs)
            && file_size.is_some_and(|s| s > 0 && s <= MAX_IMAGE_BYTES)
            && let Ok(bytes) = plinth_backend::fs::read(abs)
            && let Ok(pixels) = plinth_preview::image::decode_thumbnail(abs, &bytes, 640)
        {
            return PreviewContent::Image(pixels);
        }
        return PreviewContent::Attachment;
    }

    if is_non_text_preview(abs) || media_or_archive_kind(abs).is_some() {
        return PreviewContent::Attachment;
    }

    let Some(source) = load_preview_source(app, abs) else {
        return PreviewContent::Attachment;
    };
    let source = source.trim_start_matches('\u{feff}');
    if source.trim().is_empty() {
        return PreviewContent::EmptyNote;
    }

    let blocks = if markdown::is_markdown(abs) {
        let mut parsed = markdown::parse_with_options(source, app.markdown_parse_options());
        if parsed.properties.is_some() && !parsed.blocks.is_empty() {
            parsed.blocks.remove(0);
        }
        if let Some(Block::Heading(1, heading_text)) = parsed.blocks.first()
            && heading_text.text.trim() == req.title.trim()
        {
            parsed.blocks.remove(0);
        }
        let fallback_img = first_standalone_image_url(&parsed.blocks);
        let mut pruned = prune_unrendered_preview_blocks(parsed.blocks);
        if pruned.is_empty() {
            if let Some(url) = fallback_img
                && let Some(parent) = abs.parent()
                && !url.contains("://")
            {
                let img_path = parent.join(url);
                if !plinth_backend::is_remote(&img_path)
                    && (plinth_preview::image::is_image(&img_path)
                        || plinth_preview::image::is_svg(&img_path))
                    && plinth_backend::fs::metadata(&img_path)
                        .is_ok_and(|m| m.len > 0 && m.len <= MAX_IMAGE_BYTES)
                    && let Ok(bytes) = plinth_backend::fs::read(&img_path)
                    && let Ok(pixels) =
                        plinth_preview::image::decode_thumbnail(&img_path, &bytes, 640)
                {
                    return PreviewContent::Image(pixels);
                }
            }
            return PreviewContent::EmptyNote;
        }
        pruned.truncate(MAX_PREVIEW_BLOCKS);
        pruned
    } else {
        let snippet: String = source
            .lines()
            .take(MAX_PREVIEW_CODE_LINES)
            .collect::<Vec<_>>()
            .join("\n");
        if snippet.trim().is_empty() {
            return PreviewContent::EmptyNote;
        }
        let lang = plinth_syntax::detect(req.file_name).id;
        let fence = fence_for(&snippet);
        let fenced = format!("{fence}{lang}\n{snippet}\n{fence}");
        markdown::parse(&fenced).blocks
    };

    if blocks.is_empty() {
        return PreviewContent::EmptyNote;
    }

    let laid: Vec<_> = with_isolated_typesetter(app, &mut frame.measurer(), req.base, |cx, env| {
        cx.surface = req.surface;
        cx.line_height = 1.62;
        cx.paragraph_gap = req.paragraph_gap_em;
        cx.tall = 180.0;
        cx.horizontal_scroll = false;
        blocks
            .iter()
            .filter_map(|block| {
                let laid = cx.layout_block_with_options(
                    block,
                    req.width,
                    env,
                    None,
                    BlockLayoutOptions::default(),
                );
                (laid.height > 0.5 && !laid.items().is_empty())
                    .then_some((laid, matches!(block, Block::Heading(..))))
            })
            .collect::<Vec<_>>()
    });
    if laid.is_empty() {
        return PreviewContent::EmptyNote;
    }
    let mut offsets = Vec::with_capacity(laid.len());
    let mut cursor = 0.0_f32;
    let mut prev_heading = false;
    for (idx, (block, is_heading)) in laid.iter().enumerate() {
        if idx > 0 {
            cursor += if *is_heading {
                req.block_gap_px + 10.0
            } else if prev_heading {
                (req.block_gap_px * 0.55).round().max(4.0)
            } else {
                req.block_gap_px
            };
        }
        offsets.push(cursor);
        cursor += block.height;
        prev_heading = *is_heading;
    }
    let total_height = cursor;
    let blocks = laid.into_iter().map(|(b, _)| b).collect();
    PreviewContent::Blocks {
        blocks,
        offsets,
        total_height,
    }
}

fn open_doc_match<'a>(app: &'a App, abs: &Path) -> Option<&'a plinth_editor::Document> {
    let canonical = plinth_config::files::canonicalize(abs).ok();
    app.editor.documents.iter().find(|doc| {
        doc.text().rope().is_some()
            && doc
                .path
                .as_deref()
                .is_some_and(|p| p == abs || canonical.as_deref().is_some_and(|c| p == c))
    })
}

fn is_non_text_preview(path: &Path) -> bool {
    plinth_preview::pdf::is_pdf(path)
        || plinth_preview::docx::is_docx(path)
        || plinth_preview::epub::is_epub(path)
        || plinth_preview::table::is_workbook(path)
        || plinth_preview::docxml::is_docxml_extension(path)
}

fn truncate_preview_text(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let slice = &text[..end];
    match slice.rfind('\n') {
        Some(nl) if nl > 0 => slice[..nl].to_owned(),
        _ => slice.to_owned(),
    }
}

fn load_preview_source(app: &App, abs: &Path) -> Option<String> {
    if let Some(doc) = open_doc_match(app, abs)
        && let Some(rope) = doc.text().rope()
    {
        let byte_len = rope.len_bytes();
        let end = if byte_len > MAX_PREVIEW_BYTES {
            rope.char_to_byte(rope.byte_to_char(MAX_PREVIEW_BYTES))
        } else {
            byte_len
        };
        let raw = rope.byte_slice(0..end).to_string();
        if byte_len > MAX_PREVIEW_BYTES
            && let Some(nl) = raw.rfind('\n')
            && nl > 0
        {
            return Some(raw[..nl].to_owned());
        }
        return Some(raw);
    }

    if !plinth_backend::is_remote(abs) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok((bytes, at_end)) =
            plinth_backend::fs::read_range(abs, 0, MAX_PREVIEW_BYTES as u32)
        {
            if plinth_editor::looks_binary(&bytes) {
                return None;
            }
            let raw = String::from_utf8_lossy(&bytes);
            if !at_end
                && let Some(nl) = raw.rfind('\n')
                && nl > 0
            {
                return Some(raw[..nl].to_owned());
            }
            return Some(raw.into_owned());
        }

        #[cfg(target_arch = "wasm32")]
        if let Ok(text) = plinth_backend::fs::read_to_string(abs) {
            return Some(truncate_preview_text(&text, MAX_PREVIEW_BYTES));
        }
    }

    app.overlays
        .picker
        .notebook_cache
        .quick_index()
        .and_then(|idx| idx.note(abs))
        .map(|n| truncate_preview_text(n.preview_text(), MAX_PREVIEW_BYTES))
}

fn fence_for(snippet: &str) -> String {
    let max_run = snippet.split(|c| c != '~').map(str::len).max().unwrap_or(0);
    "~".repeat(max_run.max(3) + 1)
}

fn draw_excerpt(app: &App, frame: &mut Frame<'_>, area: Rect, text: &str, marks: &[usize]) {
    let size = app.fonts.ui_small;
    let line_h = (size * 1.45).ceil();
    let count = (area.h / line_h).floor().clamp(1.0, 2.0) as usize;
    let mut remaining = text;
    let mut offset = 0;
    let mut lines = Vec::new();
    let mut hit = None;
    for line in text
        .lines()
        .flat_map(|paragraph| {
            crate::layout::wrap_text(paragraph, area.w, |s| frame.measure(FontKind::Ui, size, s))
        })
        .filter(|line| !line.is_empty())
    {
        let Some(skipped) = remaining.find(line) else {
            break;
        };
        let start = offset + remaining[..skipped].chars().count();
        remaining = &remaining[skipped + line.len()..];
        offset = start + line.chars().count();
        if hit.is_none() && marks.first().is_none_or(|&m| m < offset) {
            hit = Some(lines.len());
        }
        lines.push((line, start, offset));
        if hit.is_some_and(|i| lines.len() > i + count) {
            break;
        }
    }
    let hit = hit.unwrap_or(0);
    let start = hit
        .saturating_sub(count / 2)
        .min(lines.len().saturating_sub(count));
    let mut positions = Vec::new();
    for (i, &(line, offset, end)) in lines.iter().skip(start).take(count).enumerate() {
        positions.clear();
        let range = marks.partition_point(|&m| m < offset)..marks.partition_point(|&m| m < end);
        positions.extend(marks[range].iter().map(|pos| pos - offset));
        let row = Rect::new(area.x, area.y + i as f32 * line_h, area.w, line_h);
        let tail;
        let shown = if i + 1 == count && lines.len() > start + count && positions.is_empty() {
            tail = format!("{line}…");
            truncate_end(frame, &tail, size, area.w)
        } else {
            std::borrow::Cow::Borrowed(line)
        };
        marked_label(
            frame,
            app,
            size,
            (row.x, row),
            MarkedText {
                text: &shown,
                marked: &positions,
            },
            app.palette.text,
            area,
        );
    }
}
