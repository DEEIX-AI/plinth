//! 写作工作区双模状态栏绘制（底部通栏 `Bar` / 左右悬浮胶囊 `Floating`）与窄窗优先级降级。

use std::borrow::Cow;

use plinth_config::StatusBarMode;
use plinth_i18n::t;
use plinth_render::{Color, FontKind, Frame, Rect};

use super::*;
use crate::app::{StatusItem, StatusKey};
use crate::icons::LucideIcon;

const FLOAT_MARGIN_X: f32 = 16.0;
const FLOAT_MARGIN_B: f32 = 12.0;
const BAR_PAD_X: f32 = 12.0;
const CHIP_PAD_X: f32 = 4.0;
const GROUP_DIVIDER_EXTRA: f32 = 8.0;
const STATUS_ITEM_ICON_W: f32 = 13.5;

#[derive(Clone)]
struct WritingItem {
    icon: Option<StatusIcon>,
    text: String,
    item: Option<StatusItem>,
    priority: u8,
    group: u8,
    accent: bool,
    error: bool,
    width: f32,
}

#[derive(Clone, Copy)]
enum StatusIcon {
    Lucide(LucideIcon),
    Check,
    Lock,
    Dot,
}

fn measure_item(frame: &mut Frame<'_>, size: f32, icon: Option<StatusIcon>, text: &str) -> f32 {
    let icon_w = if icon.is_some() {
        if text.is_empty() {
            11.0
        } else {
            STATUS_ITEM_ICON_W
        }
    } else {
        0.0
    };
    let text_w = if text.is_empty() {
        0.0
    } else {
        frame.measure(FontKind::Ui, size, text)
    };
    (icon_w + text_w).max(12.0)
}

fn format_position_filtered(doc: &plinth_editor::Document, show_selection: bool) -> String {
    let (line, col) = doc.text().pos_to_line_col(doc.selection.head);
    if !show_selection {
        return format!("{}:{}", line + 1, col + 1);
    }
    let selected = doc.selection.to() - doc.selection.from();
    let extra = doc.extra_selections();
    if extra.is_empty() {
        match selected {
            0 => format!("{}:{}", line + 1, col + 1),
            n => t!(
                "workspace-status-position-selected",
                position = format!("{}:{}", line + 1, col + 1),
                count = n
            ),
        }
    } else {
        let count = extra.len() + 1;
        match selected + doc.extra_selected_chars() {
            0 => t!("workspace-status-selections", count = count),
            n => t!(
                "workspace-status-selections-chars",
                count = count,
                chars = n
            ),
        }
    }
}

fn collect_writing_groups(
    app: &mut App,
    frame: &mut Frame<'_>,
    size: f32,
) -> (Vec<WritingItem>, Vec<WritingItem>) {
    let active_path = (!app.library_shown())
        .then(|| app.editor.active())
        .flatten()
        .filter(|d| !d.is_pending())
        .and_then(|d| d.path.as_deref())
        .map(std::path::Path::to_path_buf);
    let (created_date, modified_date) = app.active_file_dates(active_path.as_deref());
    if active_path
        .as_deref()
        .is_some_and(plinth_preview::markdown::is_markdown)
        && app.library_root().is_some()
    {
        app.ensure_note_links();
    }

    let heading_summary = app
        .status_bar_show_position()
        .then(|| app.active_heading_summary())
        .flatten();
    let spell_issues = app.active_spell_issue_count();
    let active_doc = (!app.library_shown())
        .then(|| app.editor.active())
        .flatten();
    let picture_entries = picture_status_entries(active_doc);
    let pdf_entries = pdf_status_entries(app);

    let mut left = Vec::new();
    let mut right = Vec::new();

    let push_item = |list: &mut Vec<WritingItem>,
                     frame: &mut Frame<'_>,
                     _key: crate::app::StatusKey,
                     icon: Option<StatusIcon>,
                     text: String,
                     item: Option<StatusItem>,
                     priority: u8,
                     group: u8,
                     accent: bool,
                     error: bool| {
        let width = measure_item(frame, size, icon, &text);
        list.push(WritingItem {
            icon,
            text,
            item,
            priority,
            group,
            accent,
            error,
            width,
        });
    };

    if let Some(doc) = active_doc.filter(|d| d.edits_text() && !d.is_pending()) {
        let is_md = doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown);
        let clickable = doc.title.is_none();

        if is_md {
            if app.status_bar_show_position() {
                if let Some((_, heading)) = heading_summary {
                    let selected = if app.status_bar_show_selection() {
                        doc.selection.to() - doc.selection.from()
                    } else {
                        0
                    };
                    let mut text = heading;
                    if selected > 0 {
                        text.push_str(&format!(" · {selected}"));
                    }
                    let max_heading_w = 200.0_f32.min((app.layout.editor.w * 0.28).max(90.0));
                    let text = ellipsize(frame, &text, size, max_heading_w).into_owned();
                    push_item(
                        &mut left,
                        frame,
                        StatusKey::HeadingOutline,
                        Some(StatusIcon::Lucide(LucideIcon::Hash)),
                        text,
                        Some(StatusItem::HeadingOutline),
                        11,
                        0,
                        false,
                        false,
                    );
                } else {
                    push_item(
                        &mut left,
                        frame,
                        StatusKey::Position,
                        None,
                        format_position_filtered(doc, app.status_bar_show_selection()),
                        Some(StatusItem::Position),
                        11,
                        0,
                        false,
                        false,
                    );
                }
            }

            if app.status_bar_show_save_state() {
                let (icon, text, accent) = if doc.readonly_reason().is_some() {
                    (
                        Some(StatusIcon::Lock),
                        t!("workspace-status-readonly").to_owned(),
                        false,
                    )
                } else if app.saving(doc.id) {
                    (
                        Some(StatusIcon::Dot),
                        t!("workspace-status-saving").to_owned(),
                        true,
                    )
                } else if doc.is_dirty() {
                    let text = if app.effective_auto_save() == plinth_config::AutoSave::Off {
                        t!("workspace-status-unsaved")
                    } else {
                        t!("workspace-status-editing")
                    };
                    (Some(StatusIcon::Dot), text.to_owned(), true)
                } else if doc.path.is_none() {
                    (
                        Some(StatusIcon::Dot),
                        t!("workspace-status-unsaved").to_owned(),
                        false,
                    )
                } else {
                    (
                        Some(StatusIcon::Check),
                        t!("workspace-status-saved").to_owned(),
                        false,
                    )
                };
                push_item(
                    &mut left,
                    frame,
                    StatusKey::SaveState,
                    icon,
                    text,
                    Some(StatusItem::SaveState),
                    99,
                    1,
                    accent,
                    false,
                );
            } else if doc.readonly_reason().is_some() {
                push_item(
                    &mut left,
                    frame,
                    StatusKey::SaveState,
                    Some(StatusIcon::Lock),
                    t!("workspace-status-readonly").to_owned(),
                    Some(StatusItem::SaveState),
                    13,
                    1,
                    false,
                    false,
                );
            }
            if doc.is_large() {
                push_item(
                    &mut left,
                    frame,
                    StatusKey::SaveState,
                    None,
                    t!("workspace-status-large-file").to_owned(),
                    None,
                    12,
                    1,
                    false,
                    false,
                );
            }

            let spell_enabled = app.config.markdown_spell_check == Some(true);
            if app.status_bar_show_spell_check() && (spell_enabled || spell_issues > 0) {
                let text = if spell_issues > 0 {
                    t!("workspace-status-spell-issues", count = spell_issues)
                } else {
                    t!("workspace-status-spell-clean").to_owned()
                };
                push_item(
                    &mut left,
                    frame,
                    StatusKey::SpellCheck,
                    None,
                    text,
                    Some(StatusItem::SpellCheck),
                    10,
                    1,
                    false,
                    spell_issues > 0,
                );
            }

            if app.status_bar_show_encoding() {
                let text = format!("{} · {}", doc.encoding.label(), doc.line_ending.label());
                push_item(
                    &mut left,
                    frame,
                    StatusKey::EncodingEol,
                    None,
                    text,
                    clickable.then_some(StatusItem::EncodingEol),
                    3,
                    1,
                    false,
                    false,
                );
            }

            if app.status_bar_show_created()
                && let Some(date) = created_date
            {
                push_item(
                    &mut right,
                    frame,
                    StatusKey::CreatedDate,
                    Some(StatusIcon::Lucide(LucideIcon::Calendar)),
                    date,
                    None,
                    1,
                    0,
                    false,
                    false,
                );
            }
            if app.status_bar_show_modified()
                && let Some(date) = modified_date
            {
                push_item(
                    &mut right,
                    frame,
                    StatusKey::ModifiedDate,
                    Some(StatusIcon::Lucide(LucideIcon::Pencil)),
                    date,
                    None,
                    2,
                    0,
                    false,
                    false,
                );
            }
            if app.status_bar_show_backlinks()
                && let Some(count) = app.active_backlink_count().filter(|&n| n > 0)
            {
                push_item(
                    &mut right,
                    frame,
                    StatusKey::Backlinks,
                    Some(StatusIcon::Lucide(LucideIcon::Link)),
                    t!("workspace-status-backlinks", count = count),
                    Some(StatusItem::Backlinks),
                    6,
                    0,
                    false,
                    false,
                );
            }
            if let Some((total, selected)) = app.word_count() {
                let lines = doc.text().line_count();
                let read_words = app.read_word_count().unwrap_or(total);
                let minutes = crate::app::status::words::reading_minutes(read_words);
                let shown_selected = if app.status_bar_show_selection() {
                    selected
                } else {
                    0
                };
                if app.status_bar_show_lines() {
                    push_item(
                        &mut right,
                        frame,
                        StatusKey::Lines,
                        None,
                        t!("workspace-status-lines", count = lines),
                        None,
                        4,
                        0,
                        false,
                        false,
                    );
                }
                if app.status_bar_show_read_time() {
                    push_item(
                        &mut right,
                        frame,
                        StatusKey::ReadTime,
                        None,
                        t!("workspace-status-read-time", minutes = minutes),
                        None,
                        5,
                        0,
                        false,
                        false,
                    );
                }
                if app.status_bar_show_words() {
                    push_item(
                        &mut right,
                        frame,
                        StatusKey::Words,
                        None,
                        word_count_label(total, shown_selected, app.word_count_unit()),
                        Some(StatusItem::Words),
                        99,
                        0,
                        false,
                        false,
                    );
                }
            }
            if app.status_bar_show_focus() {
                let active = app.config.markdown_focus_mode() != plinth_config::FocusMode::Off;
                push_item(
                    &mut right,
                    frame,
                    StatusKey::FocusMode,
                    Some(StatusIcon::Lucide(LucideIcon::Eye)),
                    String::new(),
                    Some(StatusItem::FocusMode),
                    9,
                    1,
                    active,
                    false,
                );
            }
            if app.status_bar_show_typewriter() {
                let active = app.config.markdown_typewriter == Some(true);
                push_item(
                    &mut right,
                    frame,
                    StatusKey::TypewriterMode,
                    Some(StatusIcon::Lucide(LucideIcon::Rows2)),
                    String::new(),
                    Some(StatusItem::TypewriterMode),
                    8,
                    1,
                    active,
                    false,
                );
            }
            if app.status_bar_show_text_direction() {
                let dir = app.markdown_text_direction();
                let active = dir != plinth_config::TextDirection::Auto;
                push_item(
                    &mut right,
                    frame,
                    StatusKey::TextDirection,
                    Some(StatusIcon::Lucide(LucideIcon::ArrowLeftRight)),
                    dir.name().to_uppercase(),
                    Some(StatusItem::TextDirection),
                    7,
                    1,
                    active,
                    false,
                );
            }
        } else {
            push_item(
                &mut left,
                frame,
                StatusKey::Position,
                None,
                format_position_filtered(doc, app.status_bar_show_selection()),
                Some(StatusItem::Position),
                11,
                0,
                false,
                false,
            );
            if let Some(state) = document_save_state(app, doc) {
                push_item(
                    &mut left,
                    frame,
                    StatusKey::SaveState,
                    Some(StatusIcon::Dot),
                    state,
                    Some(StatusItem::SaveState),
                    99,
                    1,
                    true,
                    false,
                );
            }
            push_item(
                &mut right,
                frame,
                StatusKey::EncodingEol,
                None,
                format!("{} · {}", doc.encoding.label(), doc.line_ending.label()),
                clickable.then_some(StatusItem::EncodingEol),
                3,
                0,
                false,
                false,
            );
            push_item(
                &mut right,
                frame,
                StatusKey::Language,
                None,
                doc.highlighter.language().name.to_owned(),
                clickable.then_some(StatusItem::Language),
                12,
                0,
                false,
                false,
            );
        }

        let zoom = app.config.ui_zoom.unwrap_or(100);
        if zoom != 100 {
            push_item(
                &mut right,
                frame,
                StatusKey::Zoom,
                None,
                format!("{zoom}%"),
                Some(StatusItem::Zoom),
                12,
                2,
                false,
                false,
            );
        }
    } else if !picture_entries.is_empty() || !pdf_entries.is_empty() {
        for (key, text, item) in picture_entries.into_iter().chain(pdf_entries) {
            push_item(
                &mut right, frame, key, None, text, item, 12, 0, false, false,
            );
        }
    } else if app.library_shown() {
        let cards = &app.library.cards;
        let folders = cards
            .iter()
            .filter(|card| {
                matches!(
                    card.content,
                    crate::app::workspace::library::CardContent::Folder(_)
                )
            })
            .count();
        let notes = cards.len() - folders;
        let label = match (folders, notes) {
            (f, n) if f > 0 && n > 0 => format!(
                "{} · {}",
                t!("workspace-status-library-folders", count = f),
                t!("workspace-status-library-notes", count = n),
            ),
            (_, n) if n > 0 => t!("workspace-status-library-notes", count = n),
            (f, _) if f > 0 => t!("workspace-status-library-folders", count = f),
            _ => t!("workspace-breadcrumb-empty").to_owned(),
        };
        push_item(
            &mut right,
            frame,
            StatusKey::WorkspaceInfo,
            None,
            label,
            None,
            99,
            0,
            false,
            false,
        );
    } else if active_doc.is_none() {
        push_item(
            &mut right,
            frame,
            StatusKey::WorkspaceInfo,
            None,
            t!("workspace-status-no-document").to_owned(),
            None,
            99,
            0,
            false,
            false,
        );
    }

    if let Some(button) = update_button(app) {
        push_item(
            &mut right,
            frame,
            StatusKey::Update,
            None,
            button.label,
            Some(StatusItem::Update),
            99,
            2,
            true,
            false,
        );
    }

    (left, right)
}

fn group_width(items: &[WritingItem], gap: f32) -> f32 {
    if items.is_empty() {
        return 0.0;
    }
    let dividers = items
        .windows(2)
        .filter(|pair| pair[0].group != pair[1].group)
        .count();
    items.iter().map(|i| i.width).sum::<f32>()
        + gap * items.len().saturating_sub(1) as f32
        + GROUP_DIVIDER_EXTRA * dividers as f32
}

fn degrade_for_width(
    left: &mut Vec<WritingItem>,
    right: &mut Vec<WritingItem>,
    max_total_w: f32,
    gap: f32,
) {
    loop {
        let lw = group_width(left, gap);
        let rw = group_width(right, gap);
        let gap_between = if lw > 0.0 && rw > 0.0 { 12.0 } else { 0.0 };
        if lw + rw + gap_between <= max_total_w {
            break;
        }
        let min_left = left
            .iter()
            .enumerate()
            .filter(|(_, item)| item.priority < 99)
            .min_by_key(|(_, item)| item.priority);
        let min_right = right
            .iter()
            .enumerate()
            .filter(|(_, item)| item.priority < 99)
            .min_by_key(|(_, item)| item.priority);
        match (min_left, min_right) {
            (Some((li, l)), Some((ri, r))) => {
                if r.priority <= l.priority {
                    right.remove(ri);
                } else {
                    left.remove(li);
                }
            }
            (Some((li, _)), None) => {
                left.remove(li);
            }
            (None, Some((ri, _))) => {
                right.remove(ri);
            }
            (None, None) => break,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_writing_group(
    frame: &mut Frame<'_>,
    app: &App,
    items: &[WritingItem],
    size: f32,
    gap: f32,
    alpha: f32,
    floating: bool,
    container: Rect,
    mut x: f32,
    hits: &mut Vec<(Rect, StatusItem)>,
) -> f32 {
    let p = &app.palette;
    let fade = |c: Color| c.alpha(c.a * alpha);
    for (idx, entry) in items.iter().enumerate() {
        if idx > 0 && items[idx - 1].group != entry.group {
            let sep_x = (x - (gap + GROUP_DIVIDER_EXTRA) / 2.0 - 0.5).round();
            let sep = Rect::new(sep_x, container.y + (container.h - 10.0) / 2.0, 1.0, 10.0);
            frame.rect_clipped(sep, fade(p.chrome_border().alpha(0.75)), 0.0, container);
        }
        let (pad_y, slot_r) = if floating {
            let slot_h = (container.h - 6.0).max(12.0);
            (3.0, slot_h / 2.0)
        } else {
            (4.0, RADIUS_ROW)
        };
        let slot = Rect::new(
            x - CHIP_PAD_X,
            container.y + pad_y,
            entry.width + CHIP_PAD_X * 2.0,
            (container.h - pad_y * 2.0).max(12.0),
        );
        if let Some(item) = entry.item {
            let hovered = app.pointer.hover == Hover::Status(item);
            let pressed = app.overlays.menu_button == Some(MenuButton::Status(item));
            if pressed {
                frame.rect_clipped(slot, fade(p.selected), slot_r, container);
            } else if hovered {
                frame.rect_clipped(slot, fade(p.hover), slot_r, container);
            }
            hits.push((slot, item));
        }

        let ink = if entry.error {
            fade(p.error)
        } else if entry.accent {
            fade(p.accent)
        } else {
            fade(p.text_muted)
        };
        let icon_ink = if entry.error {
            fade(p.error)
        } else if entry.accent {
            fade(p.accent)
        } else {
            fade(p.text_dim)
        };

        let mut tx = x;
        if let Some(icon) = entry.icon {
            let cy = if entry.text.is_empty() {
                container.y + container.h / 2.0
            } else {
                text_icon_center_y(app, container, size, &entry.text)
            };
            let cx = if entry.text.is_empty() {
                tx + entry.width / 2.0
            } else {
                tx + 5.0
            };
            match icon {
                StatusIcon::Lucide(lucide) => {
                    icons::lucide(frame, lucide, (cx, cy), 10.0, icon_ink, container);
                }
                StatusIcon::Check => {
                    icons::check(frame, (cx, cy), 4.0, icon_ink, container);
                }
                StatusIcon::Lock => {
                    icons::lock(frame, (cx, cy), icon_ink, container);
                }
                StatusIcon::Dot => {
                    frame.rounded(Rect::new(cx - 2.5, cy - 2.5, 5.0, 5.0), icon_ink, 2.5);
                }
            }
            tx += STATUS_ITEM_ICON_W;
        }
        if !entry.text.is_empty() {
            let room = (container.right() - tx).max(0.0);
            let text: Cow<'_, str> = if entry.width > room + 1.0 {
                ellipsize(frame, &entry.text, size, room)
            } else {
                Cow::Borrowed(&entry.text)
            };
            label(frame, app, size, (tx, container), &text, ink, container);
        }
        let extra = if items
            .get(idx + 1)
            .is_some_and(|next| next.group != entry.group)
        {
            GROUP_DIVIDER_EXTRA
        } else {
            0.0
        };
        x += entry.width + gap + extra;
    }
    x
}

/// 绘制写作工作区的双模状态栏：`Bar`（底部通栏）或 `Floating`（左右悬浮胶囊）。
pub(super) fn draw_writing_bar(app: &mut App, frame: &mut Frame<'_>, p: &Palette) {
    let mode = app.status_bar_mode();
    let size = writing_status_font_size(app);
    let (mut left, mut right) = collect_writing_groups(app, frame, size);
    let mut hits = Vec::new();
    let mut capsules = Vec::new();

    if mode == StatusBarMode::Bar {
        let bar = app.layout.status;
        let floating_bar = app.layout.card_radius > 0.25;
        frame.rect(bar, p.status_bar_bg);
        if !floating_bar {
            frame.rect(Rect::new(bar.x, bar.y, bar.w, 1.0), p.chrome_border());
        }

        let max_w = (bar.w - BAR_PAD_X * 2.0).max(40.0);
        degrade_for_width(&mut left, &mut right, max_w, WRITING_STATUS_GAP);

        let left_end = draw_writing_group(
            frame,
            app,
            &left,
            size,
            WRITING_STATUS_GAP,
            1.0,
            false,
            bar,
            bar.x + BAR_PAD_X,
            &mut hits,
        );
        let right_w = group_width(&right, WRITING_STATUS_GAP);
        let right_start = (bar.right() - BAR_PAD_X - right_w).max(left_end + 8.0);
        draw_writing_group(
            frame,
            app,
            &right,
            size,
            WRITING_STATUS_GAP,
            1.0,
            false,
            bar,
            right_start,
            &mut hits,
        );

        let msg_left = left_end + 8.0;
        let msg_room = right_start - 12.0 - msg_left;
        if let Some(message) = app.status.message.as_deref()
            && msg_room > 60.0
        {
            let message = ellipsize(frame, message, size, msg_room);
            let msg_clip = Rect::new(msg_left, bar.y, msg_room, bar.h);
            label(
                frame,
                app,
                size,
                (msg_left, bar),
                &message,
                p.status_message,
                msg_clip,
            );
        }

        if floating_bar && bar.w > 0.0 && bar.h > 0.0 {
            let share = (app.layout.card_radius / RADIUS_ISLAND).clamp(0.0, 1.0);
            let bar_radius = (RADIUS_POPUP * share).min(bar.h * 0.5);
            let side_bg = crate::view::workspace_sidebar_bg(app);
            let shadows = crate::view::floating_card_shadows(p.dark, share * 0.72);
            let clip_y = if app.layout.card.h > 0.0 {
                app.layout.card.bottom().min(bar.y)
            } else {
                0.0
            };
            let clip = Rect::new(
                0.0,
                clip_y,
                app.layout.window.w,
                (app.layout.window.h - clip_y).max(0.0),
            );
            frame.within(clip, |frame| {
                frame.finish_card(bar, bar_radius, side_bg, None, &shadows);
            });
        }
    } else {
        let editor = app.layout.editor;
        if editor.w <= 0.0 || editor.h <= 0.0 {
            app.hits.status.clear();
            app.hits.status_capsules.clear();
            return;
        }
        let alpha = app.status_floating_alpha();
        let pill_h = PILL_H.min(editor.h);
        let pill_y =
            editor.bottom() - FLOAT_MARGIN_B.min((editor.h - pill_h) / 2.0).max(0.0) - pill_h;
        let max_combined = (editor.w - FLOAT_MARGIN_X * 2.0 - PILL_PAD_X * 4.0 - 16.0).max(40.0);
        degrade_for_width(&mut left, &mut right, max_combined, WRITING_STATUS_GAP);

        if let Some(message) = app.status.message.as_deref() {
            let max_msg_w = ((editor.w - FLOAT_MARGIN_X * 2.0) * 0.45).max(80.0);
            let msg = ellipsize(frame, message, size, max_msg_w);
            let mw = frame.measure(FontKind::Ui, size, &msg);
            let pill = Rect::new(
                editor.x + FLOAT_MARGIN_X,
                pill_y,
                (mw + PILL_PAD_X * 2.0).min((editor.w - FLOAT_MARGIN_X * 2.0).max(0.0)),
                pill_h,
            );
            draw_status_pill_alpha(frame, p, pill, alpha, editor);
            capsules.push(pill);
            label(
                frame,
                app,
                size,
                (pill.x + PILL_PAD_X, pill),
                &msg,
                p.status_message.alpha(p.status_message.a * alpha),
                pill.intersect(editor),
            );
        } else if !left.is_empty() {
            let lw = group_width(&left, WRITING_STATUS_GAP);
            let pill_w = (lw + PILL_PAD_X * 2.0).min((editor.w - FLOAT_MARGIN_X * 2.0).max(0.0));
            let pill = Rect::new(editor.x + FLOAT_MARGIN_X, pill_y, pill_w, pill_h);
            draw_status_pill_alpha(frame, p, pill, alpha, editor);
            capsules.push(pill);
            draw_writing_group(
                frame,
                app,
                &left,
                size,
                WRITING_STATUS_GAP,
                alpha,
                true,
                pill,
                pill.x + PILL_PAD_X,
                &mut hits,
            );
        }

        if !right.is_empty() {
            let rw = group_width(&right, WRITING_STATUS_GAP);
            let left_block = capsules.first().map_or(editor.x, |r| r.right() + 8.0);
            let max_right_w = (editor.right() - FLOAT_MARGIN_X - left_block).max(0.0);
            let pill_w = (rw + PILL_PAD_X * 2.0).min(max_right_w);
            if pill_w > 24.0 {
                let pill = Rect::new(
                    editor.right() - FLOAT_MARGIN_X - pill_w,
                    pill_y,
                    pill_w,
                    pill_h,
                );
                draw_status_pill_alpha(frame, p, pill, alpha, editor);
                capsules.push(pill);
                draw_writing_group(
                    frame,
                    app,
                    &right,
                    size,
                    WRITING_STATUS_GAP,
                    alpha,
                    true,
                    pill,
                    pill.x + PILL_PAD_X,
                    &mut hits,
                );
            }
        }
    }

    app.hits.status = hits;
    app.hits.status_capsules = capsules;
}
