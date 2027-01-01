//! 写作工作区双模状态栏绘制（底部通栏 `Bar` / 右下角悬浮栏 `Floating`）与窄窗优先级降级。

use std::borrow::Cow;

use plinth_config::StatusBarMode;
use plinth_i18n::t;
use plinth_render::{Color, FontKind, Frame, Rect};

use super::*;
use crate::app::{StatusItem, StatusKey};
use crate::icons::UiIcon;

const FLOAT_MARGIN_X: f32 = 16.0;
const FLOAT_MARGIN_B: f32 = 12.0;
const BAR_PAD_X: f32 = 12.0;
const CHIP_PAD_X: f32 = 4.0;
const STATUS_ITEM_ICON_W: f32 = 13.5;

#[derive(Clone)]
struct WritingItem {
    icon: Option<StatusIcon>,
    text: String,
    item: Option<StatusItem>,
    priority: u8,
    accent: bool,
    error: bool,
    width: f32,
}

#[derive(Clone, Copy)]
enum StatusIcon {
    Icon(UiIcon),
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
    let show_dates = app.status_bar_show_created() || app.status_bar_show_modified();
    let active_path = app
        .editor
        .active()
        .filter(|d| !d.is_pending() && (show_dates || app.status_bar_show_backlinks()))
        .and_then(|d| d.path.as_deref())
        .map(std::path::Path::to_path_buf);
    // 旧版明确选过的常驻信息仍然生效。默认路径不查询日期或建立反向链接索引。
    let (created_date, modified_date) = if show_dates {
        app.active_file_dates(active_path.as_deref())
    } else {
        (None, None)
    };
    if app.status_bar_show_backlinks()
        && active_path
            .as_deref()
            .is_some_and(plinth_preview::markdown::is_markdown)
        && app.editor.root().is_some()
    {
        app.ensure_note_links();
    }

    let heading_summary = app
        .status_bar_show_position()
        .then(|| app.active_heading_summary())
        .flatten();
    let spell_issues = if app.status_bar_show_spell_check() {
        app.active_spell_issue_count()
    } else {
        0
    };
    let active_doc = app.editor.active();
    let picture_entries = picture_status_entries(active_doc);
    let pdf_entries = pdf_status_entries(app);

    let mut left = Vec::new();
    let mut right = Vec::new();
    let ctx = WritingItemCtx {
        size,
        created_date,
        modified_date,
        heading_summary,
        spell_issues,
    };

    if let Some(doc) = active_doc.filter(|d| d.edits_text() && !d.is_pending()) {
        if doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown) {
            collect_markdown_left_items(app, frame, doc, &ctx, &mut left);
            collect_markdown_right_items(app, frame, doc, &ctx, &mut right);
        } else {
            collect_plain_doc_items(app, frame, doc, size, &mut left, &mut right);
        }

        let zoom = app.config.ui_zoom.unwrap_or(100);
        if zoom != 100 {
            push_writing_item(
                &mut right,
                frame,
                size,
                StatusKey::Zoom,
                WritingItem {
                    icon: None,
                    text: format!("{zoom}%"),
                    item: Some(StatusItem::Zoom),
                    priority: 12,
                    accent: false,
                    error: false,
                    width: 0.0,
                },
            );
        }
    } else if !picture_entries.is_empty() || !pdf_entries.is_empty() {
        for (key, text, item) in picture_entries.into_iter().chain(pdf_entries) {
            push_writing_item(
                &mut right,
                frame,
                size,
                key,
                WritingItem {
                    icon: None,
                    text,
                    item,
                    priority: 12,
                    accent: false,
                    error: false,
                    width: 0.0,
                },
            );
        }
    } else if active_doc.is_none() {
        push_writing_item(
            &mut right,
            frame,
            size,
            StatusKey::WorkspaceInfo,
            WritingItem {
                icon: None,
                text: t!("workspace-status-no-document").to_owned(),
                item: None,
                priority: 99,
                accent: false,
                error: false,
                width: 0.0,
            },
        );
    }

    if !app.sidebar_footer_present()
        && let Some(button) = update_button(app)
    {
        push_writing_item(
            &mut right,
            frame,
            size,
            StatusKey::Update,
            WritingItem {
                icon: None,
                text: button.label,
                item: Some(StatusItem::Update),
                priority: 99,
                accent: true,
                error: false,
                width: 0.0,
            },
        );
    }

    (left, right)
}

struct WritingItemCtx {
    size: f32,
    created_date: Option<String>,
    modified_date: Option<String>,
    heading_summary: Option<(usize, String)>,
    spell_issues: usize,
}

fn push_writing_item(
    list: &mut Vec<WritingItem>,
    frame: &mut Frame<'_>,
    size: f32,
    _key: StatusKey,
    mut entry: WritingItem,
) {
    entry.width = measure_item(frame, size, entry.icon, &entry.text);
    list.push(entry);
}

fn collect_markdown_left_items(
    app: &App,
    frame: &mut Frame<'_>,
    doc: &plinth_editor::Document,
    ctx: &WritingItemCtx,
    left: &mut Vec<WritingItem>,
) {
    let size = ctx.size;
    let clickable = doc.title.is_none();
    let source = doc.preview_mode() == plinth_editor::PreviewMode::Source;
    if source || app.status_bar_show_position() {
        // 保留用户明确选择的标题跳转。源码模式默认只显示行列。
        if let Some((_, heading)) = &ctx.heading_summary {
            let selected = if app.status_bar_show_selection() {
                doc.selection.to() - doc.selection.from()
            } else {
                0
            };
            let mut text = heading.clone();
            if selected > 0 {
                text.push_str(&format!(" · {selected}"));
            }
            let max_heading_w = 200.0_f32.min((app.layout.editor.w * 0.28).max(90.0));
            let text = ellipsize(frame, &text, size, max_heading_w).into_owned();
            push_writing_item(
                left,
                frame,
                size,
                StatusKey::HeadingOutline,
                WritingItem {
                    icon: Some(StatusIcon::Icon(UiIcon::Hash)),
                    text,
                    item: Some(StatusItem::HeadingOutline),
                    priority: 11,
                    accent: false,
                    error: false,
                    width: 0.0,
                },
            );
        } else {
            push_writing_item(
                left,
                frame,
                size,
                StatusKey::Position,
                WritingItem {
                    icon: None,
                    text: format_position_filtered(doc, app.status_bar_show_selection()),
                    item: Some(StatusItem::Position),
                    priority: 11,
                    accent: false,
                    error: false,
                    width: 0.0,
                },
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
        } else if let Some(text) = pending_save_state(app, doc) {
            (Some(StatusIcon::Dot), text, true)
        } else if doc.path.is_none() {
            (
                Some(StatusIcon::Dot),
                t!("workspace-status-unsaved").to_owned(),
                false,
            )
        } else {
            (
                Some(StatusIcon::Check),
                if app.status_bar_mode() == StatusBarMode::Floating {
                    String::new()
                } else {
                    t!("workspace-status-saved").to_owned()
                },
                false,
            )
        };
        push_writing_item(
            left,
            frame,
            size,
            StatusKey::SaveState,
            WritingItem {
                icon,
                text,
                item: Some(StatusItem::SaveState),
                priority: 99,
                accent,
                error: false,
                width: 0.0,
            },
        );
    } else if doc.readonly_reason().is_some() {
        push_writing_item(
            left,
            frame,
            size,
            StatusKey::SaveState,
            WritingItem {
                icon: Some(StatusIcon::Lock),
                text: t!("workspace-status-readonly").to_owned(),
                item: Some(StatusItem::SaveState),
                priority: 13,
                accent: false,
                error: false,
                width: 0.0,
            },
        );
    }
    if doc.is_large() {
        push_writing_item(
            left,
            frame,
            size,
            StatusKey::SaveState,
            WritingItem {
                icon: None,
                text: t!("workspace-status-large-file").to_owned(),
                item: None,
                priority: 12,
                accent: false,
                error: false,
                width: 0.0,
            },
        );
    }

    let spell_enabled = app.config.markdown_spell_check == Some(true);
    if app.status_bar_show_spell_check() && (spell_enabled || ctx.spell_issues > 0) {
        let text = if app.source_spell.failed {
            t!("spell-check-failed").to_owned()
        } else if !app.spell_checkable_document() {
            t!("menu-spell-check-group").to_owned()
        } else if !app.spell_ready() {
            t!("spell-check-pending").to_owned()
        } else if app.source_spell.truncated {
            t!("spell-check-truncated").to_owned()
        } else if ctx.spell_issues > 0 {
            t!("workspace-status-spell-issues", count = ctx.spell_issues)
        } else {
            t!("workspace-status-spell-clean").to_owned()
        };
        push_writing_item(
            left,
            frame,
            size,
            StatusKey::SpellCheck,
            WritingItem {
                icon: None,
                text,
                item: Some(StatusItem::SpellCheck),
                priority: 10,
                accent: false,
                error: ctx.spell_issues > 0,
                width: 0.0,
            },
        );
    }

    if source || app.status_bar_show_encoding() {
        let text = format!("{} · {}", doc.encoding.label(), doc.line_ending.label());
        push_writing_item(
            left,
            frame,
            size,
            StatusKey::EncodingEol,
            WritingItem {
                icon: None,
                text,
                item: clickable.then_some(StatusItem::EncodingEol),
                priority: 3,
                accent: false,
                error: false,
                width: 0.0,
            },
        );
    }
}

fn collect_markdown_right_items(
    app: &App,
    frame: &mut Frame<'_>,
    doc: &plinth_editor::Document,
    ctx: &WritingItemCtx,
    right: &mut Vec<WritingItem>,
) {
    let size = ctx.size;
    if app.status_bar_show_created()
        && let Some(date) = &ctx.created_date
    {
        push_writing_item(
            right,
            frame,
            size,
            StatusKey::CreatedDate,
            WritingItem {
                icon: Some(StatusIcon::Icon(UiIcon::Calendar)),
                text: date.clone(),
                item: None,
                priority: 1,
                accent: false,
                error: false,
                width: 0.0,
            },
        );
    }
    if app.status_bar_show_modified()
        && let Some(date) = &ctx.modified_date
    {
        push_writing_item(
            right,
            frame,
            size,
            StatusKey::ModifiedDate,
            WritingItem {
                icon: Some(StatusIcon::Icon(UiIcon::Pencil)),
                text: date.clone(),
                item: None,
                priority: 2,
                accent: false,
                error: false,
                width: 0.0,
            },
        );
    }
    if app.status_bar_show_backlinks()
        && let Some(count) = app.active_backlink_count().filter(|&n| n > 0)
    {
        push_writing_item(
            right,
            frame,
            size,
            StatusKey::Backlinks,
            WritingItem {
                icon: Some(StatusIcon::Icon(UiIcon::Link)),
                text: t!("workspace-status-backlinks", count = count),
                item: Some(StatusItem::Backlinks),
                priority: 6,
                accent: false,
                error: false,
                width: 0.0,
            },
        );
    }
    if app.status_bar_show_lines() && doc.holds_file_text() && !doc.is_large() {
        push_writing_item(
            right,
            frame,
            size,
            StatusKey::Lines,
            WritingItem {
                icon: None,
                text: t!("workspace-status-lines", count = doc.text().line_count()),
                item: None,
                priority: 4,
                accent: false,
                error: false,
                width: 0.0,
            },
        );
    }
    if let Some((total, selected)) = app.word_count() {
        let read_words = app.read_word_count().unwrap_or(total);
        let minutes = crate::app::status::words::reading_minutes(read_words);
        let shown_selected = if app.status_bar_show_selection() {
            selected
        } else {
            0
        };
        if app.status_bar_show_read_time() && doc.selection.is_empty() && minutes > 1 {
            push_writing_item(
                right,
                frame,
                size,
                StatusKey::ReadTime,
                WritingItem {
                    icon: None,
                    text: t!("workspace-status-read-time", minutes = minutes),
                    item: Some(StatusItem::Words),
                    priority: 5,
                    accent: false,
                    error: false,
                    width: 0.0,
                },
            );
        }
        if app.status_bar_show_words() {
            push_writing_item(
                right,
                frame,
                size,
                StatusKey::Words,
                WritingItem {
                    icon: None,
                    text: word_count_label(total, shown_selected, app.word_count_unit()),
                    item: Some(StatusItem::Words),
                    priority: 99,
                    accent: false,
                    error: false,
                    width: 0.0,
                },
            );
        }
    }
    if app.status_bar_show_focus() {
        let active = app.config.markdown_focus_mode() != plinth_config::FocusMode::Off;
        push_writing_item(
            right,
            frame,
            size,
            StatusKey::FocusMode,
            WritingItem {
                icon: Some(StatusIcon::Icon(UiIcon::Eye)),
                text: String::new(),
                item: Some(StatusItem::FocusMode),
                priority: 9,
                accent: active,
                error: false,
                width: 0.0,
            },
        );
    }
    if app.status_bar_show_typewriter() {
        let active = app.config.markdown_typewriter == Some(true);
        push_writing_item(
            right,
            frame,
            size,
            StatusKey::TypewriterMode,
            WritingItem {
                icon: Some(StatusIcon::Icon(UiIcon::Rows2)),
                text: String::new(),
                item: Some(StatusItem::TypewriterMode),
                priority: 8,
                accent: active,
                error: false,
                width: 0.0,
            },
        );
    }
    if app.status_bar_show_text_direction() {
        let dir = app.markdown_text_direction();
        let active = dir != plinth_config::TextDirection::Auto;
        push_writing_item(
            right,
            frame,
            size,
            StatusKey::TextDirection,
            WritingItem {
                icon: Some(StatusIcon::Icon(UiIcon::ArrowLeftRight)),
                text: dir.name().to_uppercase(),
                item: Some(StatusItem::TextDirection),
                priority: 7,
                accent: active,
                error: false,
                width: 0.0,
            },
        );
    }
}

fn collect_plain_doc_items(
    app: &App,
    frame: &mut Frame<'_>,
    doc: &plinth_editor::Document,
    size: f32,
    left: &mut Vec<WritingItem>,
    right: &mut Vec<WritingItem>,
) {
    let clickable = doc.title.is_none();
    push_writing_item(
        left,
        frame,
        size,
        StatusKey::Position,
        WritingItem {
            icon: None,
            text: format_position_filtered(doc, app.status_bar_show_selection()),
            item: Some(StatusItem::Position),
            priority: 11,
            accent: false,
            error: false,
            width: 0.0,
        },
    );
    if let Some(state) = document_save_state(app, doc) {
        push_writing_item(
            left,
            frame,
            size,
            StatusKey::SaveState,
            WritingItem {
                icon: Some(StatusIcon::Dot),
                text: state,
                item: Some(StatusItem::SaveState),
                priority: 99,
                accent: true,
                error: false,
                width: 0.0,
            },
        );
    }
    push_writing_item(
        right,
        frame,
        size,
        StatusKey::EncodingEol,
        WritingItem {
            icon: None,
            text: format!("{} · {}", doc.encoding.label(), doc.line_ending.label()),
            item: clickable.then_some(StatusItem::EncodingEol),
            priority: 3,
            accent: false,
            error: false,
            width: 0.0,
        },
    );
    push_writing_item(
        right,
        frame,
        size,
        StatusKey::Language,
        WritingItem {
            icon: None,
            text: doc.highlighter.language().name.to_owned(),
            item: clickable.then_some(StatusItem::Language),
            priority: 12,
            accent: false,
            error: false,
            width: 0.0,
        },
    );
}

fn group_width(items: &[WritingItem], gap: f32) -> f32 {
    items.iter().map(|i| i.width).sum::<f32>() + gap * items.len().saturating_sub(1) as f32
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

#[derive(Clone, Copy)]
struct WritingStrip {
    size: f32,
    gap: f32,
    alpha: f32,
    floating: bool,
    container: Rect,
}

impl WritingStrip {
    fn draw_group(
        self,
        frame: &mut Frame<'_>,
        app: &App,
        items: &[WritingItem],
        mut x: f32,
        hits: &mut plinth_cpui::HitMap<crate::app::hits::StatusHit>,
    ) -> f32 {
        let Self {
            size,
            gap,
            alpha,
            floating,
            container,
        } = self;
        let p = &app.palette;
        let fade = |c: Color| c.alpha(c.a * alpha);
        let mut current_slot_hot = false;
        for (idx, entry) in items.iter().enumerate() {
            let (pad_y, slot_r) = if floating {
                let slot_h = (container.h - 6.0).max(12.0);
                (3.0, slot_h / 2.0)
            } else {
                (4.0, RADIUS_ROW)
            };
            // 时长和字数共用一次命中与悬停反馈，窄窗仍可单独让出时长的位置。
            let starts_group =
                entry.item.is_some() && (idx == 0 || items[idx - 1].item != entry.item);
            if starts_group {
                current_slot_hot = false;
            }
            if let Some(item) = entry.item
                && starts_group
            {
                let mut width = entry.width;
                if let Some(next) = items.get(idx + 1).filter(|next| next.item == Some(item)) {
                    width += gap + next.width;
                }
                let slot = Rect::new(
                    x - CHIP_PAD_X,
                    container.y + pad_y,
                    width + CHIP_PAD_X * 2.0,
                    (container.h - pad_y * 2.0).max(12.0),
                )
                .intersect(container);
                if slot.w > 0.0 {
                    let hovered = app.shell_hovered(slot, container);
                    let pressed = app.overlays.menu_button == Some(MenuButton::Status(item));
                    current_slot_hot = hovered || pressed;
                    if pressed {
                        frame.rect_clipped(slot, fade(p.selected), slot_r, container);
                    } else if hovered {
                        frame.rect_clipped(slot, fade(p.hover_fill()), slot_r, container);
                    }
                    hits.push(slot, crate::app::hits::StatusHit::Item(item));
                }
            } else if entry.item.is_none() {
                current_slot_hot = false;
            }

            let ink = if entry.error {
                fade(p.error)
            } else if entry.accent {
                fade(p.accent)
            } else if !floating {
                if current_slot_hot {
                    fade(p.text)
                } else {
                    fade(p.text_muted.alpha(p.text_muted.a * 0.78))
                }
            } else {
                fade(p.text_muted)
            };
            let icon_ink = if entry.error {
                fade(p.error)
            } else if entry.accent {
                fade(p.accent)
            } else if !floating && current_slot_hot {
                fade(p.text)
            } else if !floating {
                fade(p.text_muted.alpha(p.text_muted.a * 0.72))
            } else {
                fade(p.text_muted.alpha(p.text_muted.a * 0.85))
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
                    StatusIcon::Icon(icon) => {
                        icons::with_emphasized(entry.accent || entry.error, || {
                            icons::ui(frame, icon, (cx, cy), 10.0, icon_ink, container);
                        });
                    }
                    StatusIcon::Check => {
                        icons::check(frame, (cx, cy), 4.0, icon_ink, container);
                    }
                    StatusIcon::Lock => {
                        icons::with_emphasized(entry.accent || entry.error, || {
                            icons::lock(frame, (cx, cy), icon_ink, container);
                        });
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
            x += entry.width + gap;
        }
        x
    }
}

/// 绘制写作工作区的双模状态栏：`Bar`（底部通栏）或 `Floating`（右下角悬浮栏）。
pub(super) fn draw_writing_bar(app: &mut App, frame: &mut Frame<'_>, p: &Palette) {
    let mode = app.status_bar_mode();
    let size = writing_status_font_size(app);
    let (mut left, mut right) = collect_writing_groups(app, frame, size);
    let mut hits = plinth_cpui::HitMap::new();

    if mode == StatusBarMode::Bar {
        let bar = app.layout.status;
        let in_card = app.layout.card.w > 0.0;
        let bar_bg = if in_card {
            p.editor_bg
        } else {
            p.status_bar_bg
        };
        frame.rect(bar, bar_bg);

        let max_w = (bar.w - BAR_PAD_X * 2.0).max(40.0);
        degrade_for_width(&mut left, &mut right, max_w, WRITING_STATUS_GAP);

        let strip = WritingStrip {
            size,
            gap: WRITING_STATUS_GAP,
            alpha: 1.0,
            floating: false,
            container: bar,
        };
        let left_end = strip.draw_group(frame, app, &left, bar.x + BAR_PAD_X, &mut hits);
        let right_w = group_width(&right, WRITING_STATUS_GAP);
        let right_start = (bar.right() - BAR_PAD_X - right_w).max(left_end + 8.0);
        strip.draw_group(frame, app, &right, right_start, &mut hits);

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
    } else {
        let editor = app.layout.editor;
        if editor.w <= 0.0 || editor.h <= 0.0 {
            app.hits.status.clear();
            return;
        }
        let alpha = app.status_floating_alpha();
        let pill_h = PILL_H.min(editor.h);
        let pill_y =
            editor.bottom() - FLOAT_MARGIN_B.min((editor.h - pill_h) / 2.0).max(0.0) - pill_h;
        // 悬浮模式只保留一个靠右的工具区，临时提示单独靠左，不能挤掉保存状态或字数。
        let available = (editor.w - FLOAT_MARGIN_X * 2.0).max(0.0);
        let max_content = (available - PILL_PAD_X * 2.0).max(0.0);
        left.append(&mut right);
        degrade_for_width(&mut left, &mut right, max_content, WRITING_STATUS_GAP);
        let items = left;
        let width = if items.is_empty() {
            0.0
        } else {
            (group_width(&items, WRITING_STATUS_GAP) + PILL_PAD_X * 2.0).min(available)
        };
        let remaining = available - width - 8.0 - PILL_PAD_X * 2.0;
        let stack_message = remaining < 60.0;
        if let Some(message) = app.status.message.as_deref()
            && max_content > 0.0
        {
            let max_msg_w = if stack_message {
                max_content
            } else {
                remaining.min(available * 0.55)
            };
            let message_y = if stack_message {
                (pill_y - pill_h - 6.0).max(editor.y)
            } else {
                pill_y
            };
            let msg = ellipsize(frame, message, size, max_msg_w);
            let mw = frame.measure(FontKind::Ui, size, &msg);
            let pill = Rect::new(
                editor.x + FLOAT_MARGIN_X,
                message_y,
                (mw + PILL_PAD_X * 2.0).min((editor.w - FLOAT_MARGIN_X * 2.0).max(0.0)),
                pill_h,
            );
            draw_status_pill_alpha(frame, p, pill, alpha, editor);
            hits.push(pill, crate::app::hits::StatusHit::Capsule);
            label(
                frame,
                app,
                size,
                (pill.x + PILL_PAD_X, pill),
                &msg,
                p.status_message.alpha(p.status_message.a * alpha),
                pill.intersect(editor),
            );
        }
        if width > PILL_PAD_X * 2.0 {
            let pill = Rect::new(
                editor.right() - FLOAT_MARGIN_X - width,
                pill_y,
                width,
                pill_h,
            );
            draw_status_pill_alpha(frame, p, pill, alpha, editor);
            hits.push(pill, crate::app::hits::StatusHit::Capsule);
            WritingStrip {
                size,
                gap: WRITING_STATUS_GAP,
                alpha,
                floating: true,
                container: pill,
            }
            .draw_group(frame, app, &items, pill.x + PILL_PAD_X, &mut hits);
        }
    }

    app.hits.status = hits;
}
