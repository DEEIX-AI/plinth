//! 状态栏配置实时缩略图，随模式和条目联动。

use super::super::*;
use crate::icons::UiIcon;
use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

pub(super) fn draw_status_bar_slot(app: &App, frame: &mut Frame<'_>, rect: Rect, clip: Rect) {
    let p = &app.palette;
    let card = rect.inset(SETTINGS_INSET, 10.0);
    let card_clip = card.intersect(clip);
    if card_clip.w <= 0.0 || card_clip.h <= 0.0 {
        return;
    }

    frame.rect_clipped(card, p.editor_bg, 8.0, clip);

    // 左侧窄边栏缩影（26 px）+ 1 px 分割线，模拟真实编辑窗角落环境。
    let sidebar = Rect::new(card.x, card.y, 26.0_f32.min(card.w * 0.2), card.h);
    let side_clip = sidebar.intersect(card_clip);
    frame.rect_clipped(
        Rect::new(sidebar.x, sidebar.y, sidebar.w + 8.0, sidebar.h),
        p.secondary_bg(),
        8.0,
        side_clip,
    );
    frame.rect_clipped(
        Rect::new(sidebar.right(), card.y, 1.0, card.h),
        p.chrome_border(),
        0.0,
        card_clip,
    );
    for (i, w) in [14.0_f32, 12.0, 15.0].into_iter().enumerate() {
        let bar_y = card.y + 14.0 + i as f32 * 10.0;
        frame.rect_clipped(
            Rect::new(card.x + 6.0, bar_y, w, 3.0),
            p.text.alpha(0.09),
            1.5,
            side_clip,
        );
    }

    // 编辑区正文占位排印线条（标题 + 两行轻淡正文条）。
    let body_x = sidebar.right() + 22.0;
    let max_body = (card.right() - body_x - 20.0).max(0.0);
    if max_body > 40.0 {
        frame.rect_clipped(
            Rect::new(body_x, card.y + 16.0, 108.0_f32.min(max_body), 8.0),
            p.text.alpha(0.14),
            4.0,
            card_clip,
        );
        frame.rect_clipped(
            Rect::new(body_x, card.y + 34.0, 192.0_f32.min(max_body), 5.0),
            p.text.alpha(0.075),
            2.5,
            card_clip,
        );
        frame.rect_clipped(
            Rect::new(body_x, card.y + 45.0, 146.0_f32.min(max_body), 5.0),
            p.text.alpha(0.065),
            2.5,
            card_clip,
        );
    }

    // 实时模拟状态栏模式（隐藏 / 底部通栏 / 悬浮胶囊）与芯片条目。
    let mode = app.status_bar_mode();
    let size = super::status::writing_status_font_size(app);
    if mode == plinth_config::StatusBarMode::Hidden {
        let hidden = t!("settings-status-bar-mode-hidden");
        let hw = frame.measure(FontKind::Ui, size, hidden);
        let row = Rect::new(
            (sidebar.right() + (card.right() - sidebar.right() - hw) / 2.0)
                .max(sidebar.right() + 8.0),
            card.bottom() - 24.0,
            hw + 8.0,
            20.0,
        );
        label(
            frame,
            app,
            size,
            (row.x, row),
            hidden,
            p.text_dim,
            card_clip,
        );
        if card.y >= clip.y && card.bottom() <= clip.bottom() {
            frame.round_corners(card, 8.0, super::widgets::card_bg(p));
        }
        let outline = icons::rounded_outline(card.x, card.y, card.w, card.h, 8.0);
        frame.stroke(&outline, 1.0, super::widgets::card_border(p), clip);
        return;
    }

    #[derive(Clone, Copy)]
    enum DemoIcon {
        Icon(UiIcon),
        Check,
    }

    struct DemoItem {
        icon: Option<DemoIcon>,
        text: String,
        priority: u8,
        width: f32,
    }

    let push_demo = |list: &mut Vec<DemoItem>,
                     frame: &mut Frame<'_>,
                     icon: Option<DemoIcon>,
                     text: String,
                     priority: u8| {
        let icon_w = if icon.is_some() {
            if text.is_empty() {
                11.0
            } else {
                super::status::DATE_ICON_W
            }
        } else {
            0.0
        };
        let text_w = if text.is_empty() {
            0.0
        } else {
            frame.measure(FontKind::Ui, size, &text)
        };
        list.push(DemoItem {
            icon,
            text,
            priority,
            width: (icon_w + text_w).max(12.0),
        });
    };

    let fmt = app.status_bar_date_format();
    let sample_created = crate::app::status::format_status_date_parts(
        (2026, 12, 11, 9, 30),
        (2026, 12, 12),
        (2026, 12, 11),
        86_400 + 5 * 3600,
        fmt,
    );
    let sample_modified = crate::app::status::format_status_date_parts(
        (2026, 12, 12, 14, 18),
        (2026, 12, 12),
        (2026, 12, 11),
        12 * 60,
        fmt,
    );
    let mut left_items: Vec<DemoItem> = Vec::new();
    if app.status_bar_show_position() {
        push_demo(
            &mut left_items,
            frame,
            Some(DemoIcon::Icon(UiIcon::Hash)),
            t!("settings-status-bar-demo-heading").to_owned(),
            11,
        );
    }
    if app.status_bar_show_save_state() {
        push_demo(
            &mut left_items,
            frame,
            Some(DemoIcon::Check),
            t!("settings-status-bar-demo-saved").to_owned(),
            99,
        );
    }
    if app.status_bar_show_spell_check() {
        push_demo(
            &mut left_items,
            frame,
            None,
            t!("workspace-status-spell-clean").to_owned(),
            10,
        );
    }
    if app.status_bar_show_encoding() {
        push_demo(&mut left_items, frame, None, "UTF-8 · LF".to_owned(), 3);
    }

    let mut right_items: Vec<DemoItem> = Vec::new();
    if app.status_bar_show_created() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Icon(UiIcon::Calendar)),
            sample_created,
            1,
        );
    }
    if app.status_bar_show_modified() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Icon(UiIcon::Pencil)),
            sample_modified,
            2,
        );
    }
    if app.status_bar_show_backlinks() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Icon(UiIcon::Link)),
            "2".to_owned(),
            6,
        );
    }
    if app.status_bar_show_lines() {
        push_demo(
            &mut right_items,
            frame,
            None,
            t!("workspace-status-lines", count = 68),
            4,
        );
    }
    if app.status_bar_show_read_time() {
        push_demo(
            &mut right_items,
            frame,
            None,
            t!("workspace-status-read-time", minutes = 4),
            5,
        );
    }
    if app.status_bar_show_words() {
        let words_text = match app.word_count_unit() {
            plinth_config::WordCountUnit::Words => t!("workspace-status-words", count = 1280),
            plinth_config::WordCountUnit::Characters
            | plinth_config::WordCountUnit::CharactersWithSpaces => {
                t!("workspace-status-chars", count = 3420)
            }
        };
        push_demo(&mut right_items, frame, None, words_text, 99);
    }
    if app.status_bar_show_focus() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Icon(UiIcon::Eye)),
            String::new(),
            9,
        );
    }
    if app.status_bar_show_typewriter() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Icon(UiIcon::Rows2)),
            String::new(),
            8,
        );
    }
    if app.status_bar_show_text_direction() {
        push_demo(
            &mut right_items,
            frame,
            Some(DemoIcon::Icon(UiIcon::ArrowLeftRight)),
            app.markdown_text_direction().name().to_uppercase(),
            7,
        );
    }

    let gap = 9.0;
    let demo_width = |items: &[DemoItem]| -> f32 {
        if items.is_empty() {
            0.0
        } else {
            items.iter().map(|i| i.width).sum::<f32>() + gap * items.len().saturating_sub(1) as f32
        }
    };
    let degrade_demo = |left: &mut Vec<DemoItem>, right: &mut Vec<DemoItem>, max_w: f32| loop {
        let lw = demo_width(left);
        let rw = demo_width(right);
        let sep = if lw > 0.0 && rw > 0.0 { 10.0 } else { 0.0 };
        if lw + rw + sep <= max_w {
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
    };

    let fade_alpha = if mode == plinth_config::StatusBarMode::Floating && app.status_bar_auto_fade()
    {
        0.42
    } else {
        1.0
    };
    let draw_items = |frame: &mut Frame<'_>,
                      container: Rect,
                      items: &[DemoItem],
                      start_x: f32,
                      clip: Rect|
     -> f32 {
        let icon_w = super::status::DATE_ICON_W;
        let mut x = start_x;
        let fg = p.text_muted.alpha(fade_alpha);
        let dim = p.text_dim.alpha(fade_alpha);
        for item in items {
            let mut tx = x;
            if let Some(icon) = item.icon {
                let cy = if item.text.is_empty() {
                    container.y + container.h / 2.0
                } else {
                    super::text::text_icon_center_y(app, container, size, &item.text)
                };
                let cx = if item.text.is_empty() {
                    tx + item.width / 2.0
                } else {
                    tx + 5.0
                };
                match icon {
                    DemoIcon::Icon(icon) => {
                        icons::ui(frame, icon, (cx, cy), 10.0, dim, clip);
                    }
                    DemoIcon::Check => {
                        icons::check(frame, (cx, cy), 3.8, dim, clip);
                    }
                }
                tx += icon_w;
            }
            if !item.text.is_empty() {
                let room = (container.right() - tx - 4.0).max(0.0);
                if room > 4.0 {
                    let text = truncate_end(frame, &item.text, size, room);
                    label(frame, app, size, (tx, container), &text, fg, clip);
                }
            }
            x += item.width + gap;
        }
        x
    };

    if left_items.is_empty() && right_items.is_empty() {
        let empty = t!("settings-status-bar-demo-empty");
        let ew = frame.measure(FontKind::Ui, size, empty);
        let row = Rect::new(
            card.right() - ew - 14.0,
            card.bottom() - 22.0,
            ew + 8.0,
            20.0,
        );
        label(frame, app, size, (row.x, row), empty, p.text_dim, card_clip);
    } else if mode == plinth_config::StatusBarMode::Bar {
        let bar_h = 22.0_f32.min(card.h);
        let bar = Rect::new(
            sidebar.right(),
            card.bottom() - bar_h,
            (card.right() - sidebar.right()).max(40.0),
            bar_h,
        );
        let bar_clip = bar.intersect(card_clip);
        frame.rect(bar, p.editor_bg);
        if bar.w > 16.0 {
            frame.rect(
                Rect::new(bar.x + 8.0, bar.y, bar.w - 16.0, 1.0),
                p.cpui_theme().divider,
            );
        }
        degrade_demo(&mut left_items, &mut right_items, (bar.w - 20.0).max(40.0));
        let left_end = if left_items.is_empty() {
            bar.x + 10.0
        } else {
            draw_items(frame, bar, &left_items, bar.x + 10.0, bar_clip)
        };
        let right_w = demo_width(&right_items);
        let rx = (bar.right() - 10.0 - right_w).max(left_end + 8.0);
        draw_items(frame, bar, &right_items, rx, bar_clip);
    } else {
        let pad_x = 10.0;
        let margin_b = 10.0;
        let pill_h = 22.0_f32.min(card.h);
        let pill_y = card.bottom() - margin_b - pill_h;
        let editor_left = sidebar.right() + 10.0;
        let editor_right = card.right() - 10.0;
        let max_combined = (editor_right - editor_left - pad_x * 4.0 - 12.0).max(40.0);
        degrade_demo(&mut left_items, &mut right_items, max_combined);

        let left_w = if left_items.is_empty() {
            0.0
        } else {
            (demo_width(&left_items) + pad_x * 2.0)
                .min((editor_right - editor_left - 8.0).max(40.0))
        };
        let right_max =
            (editor_right - editor_left - if left_w > 0.0 { left_w + 8.0 } else { 0.0 }).max(40.0);
        if !left_items.is_empty() {
            let left_pill = Rect::new(editor_left, pill_y, left_w, pill_h);
            super::status::draw_status_pill_alpha(frame, p, left_pill, fade_alpha, card_clip);
            let lclip = left_pill.intersect(card_clip);
            draw_items(frame, left_pill, &left_items, left_pill.x + pad_x, lclip);
        }
        if !right_items.is_empty() {
            let right_w = (demo_width(&right_items) + pad_x * 2.0).min(right_max);
            let right_pill = Rect::new(editor_right - right_w, pill_y, right_w, pill_h);
            super::status::draw_status_pill_alpha(frame, p, right_pill, fade_alpha, card_clip);
            let rclip = right_pill.intersect(card_clip);
            draw_items(frame, right_pill, &right_items, right_pill.x + pad_x, rclip);
        }
    }

    if card.y >= clip.y && card.bottom() <= clip.bottom() {
        frame.round_corners(card, 8.0, super::widgets::card_bg(p));
    }
    let outline = icons::rounded_outline(card.x, card.y, card.w, card.h, 8.0);
    frame.stroke(&outline, 1.0, super::widgets::card_border(p), clip);
}
