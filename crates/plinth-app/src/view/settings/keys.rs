//! 设置中的「快捷键」页。
//!
//! 标题行右侧是搜索框（右端是「录制按键」按钮），有自定义修改时左侧显示「恢复全部默认」。
//! 正文按分组列出每个命令与右侧等宽圆角胶囊，未设置的命令显示「未设置」；点击行或胶囊原位
//! 录制新快捷键，无冲突时即刻保存生效，仅在冲突或纯打字键警告时展开确认条。

use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::*;
use crate::app::Focus;
use crate::keymap::{Action, Binding, Keys, Os, When};
use crate::layout::{KeysLayout, SettingsPart, settings_thumb};

/// 绘制「快捷键」页，返回搜索框内光标的矩形（供输入法候选框定位）。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) -> Option<Rect> {
    let keys = app.keys_layout_for(layout);
    let mut parts = plinth_cpui::HitMap::new();
    let mut query = std::mem::take(&mut app.settings.keys_query);
    let caret = draw_header_controls(app, frame, &keys, &mut query, &mut parts);
    app.settings.keys_query = query;
    let page = SettingsPage::Keys as u64;
    let shown = (keys.max_scroll() > 0.0).then_some(keys.list);
    let look = app.scrollbar_look(ScrollArea::Settings, page, app.settings.scroll, shown);
    frame.within(keys.list, |frame| {
        draw_list(app, frame, &keys, look, &mut parts)
    });
    app.hits.keys_parts = parts;
    caret
}

/// 绘制标题行中的「恢复全部默认」与搜索框，返回搜索框内光标的矩形。
fn draw_header_controls(
    app: &App,
    frame: &mut Frame<'_>,
    keys: &KeysLayout,
    field: &mut TextField,
    parts: &mut plinth_cpui::HitMap<SettingsPart>,
) -> Option<Rect> {
    if let Some(reset_all) = keys.header.reset_all {
        parts.merge(super::widgets::button_sized(
            app,
            frame,
            reset_all,
            super::widgets::ButtonStyle {
                label: t!("settings-keys-reset-all"),
                font_size: app.fonts.ui_small,
                role: ButtonRole::Normal,
                enabled: true,
                action: Some(SettingsPart::KeyResetAll),
            },
            reset_all,
        ));
    }

    let search = keys.header.search;
    let focused = app.focus == Focus::KeySearch;
    let recording = app.settings.recording;
    let record = keys.header.record;
    let clear = keys.header.clear;
    let placeholder = if recording {
        t!("settings-keys-recording")
    } else {
        t!("settings-keys-search")
    };
    let caret = super::widgets::search_field(
        app,
        frame,
        field,
        super::widgets::SearchField {
            palette: &app.palette,
            rect: search,
            placeholder,
            focused,
            clear,
            trailing_limit: record.x - 4.0,
        },
    );

    let p = &app.palette;
    let hovered = super::widgets::hovered_rect(app, record, record, None);
    if recording {
        frame.rounded(record, p.accent.alpha(0.18), RADIUS_ROW);
    } else if hovered {
        frame.rounded(record, p.hover_fill(), RADIUS_ROW);
    }
    let color = if recording { p.accent } else { p.text_muted };
    icons::keyboard(frame, center(record), color, record);

    caret
}

/// 绘制快捷键的分组列表：每组上方有小标题，组内一行一个命令，右侧为等宽圆角胶囊；
/// 冲突展开或已修改时绘制对应的确认条与恢复按钮，可点击区域记入 `parts`。
fn draw_list(
    app: &App,
    frame: &mut Frame<'_>,
    keys: &KeysLayout,
    look: ThumbLook,
    parts: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    let p = &app.palette;
    let list = keys.list;

    if keys.rows.is_empty() {
        let row = Rect::new(
            list.x + SETTINGS_PAD + SETTINGS_INSET,
            list.y,
            list.w,
            KEYS_ROW,
        );
        let message = if app.settings.keys_recorded {
            t!("settings-keys-no-command")
        } else {
            t!("settings-keys-no-match")
        };
        ui_text(frame, app, row.x, row, message, p.text_muted, list);
        return;
    }

    for &(rect, title) in &keys.headings {
        super::widgets::section_heading(app, frame, rect, title, list);
    }
    for &group in &keys.groups {
        super::widgets::card_surface(frame, p, group, list);
    }
    let divider = super::widgets::row_divider(p);
    for &line in &keys.separators {
        frame.rect_clipped(line, divider, 0.0, list);
    }

    let editing = app.settings.key_edit.as_ref();
    for (rect, row) in keys.rows() {
        if rect.bottom() < list.y || rect.y > list.bottom() {
            continue;
        }
        let action = row.action;
        let customized = app.shortcut_customized(action);
        let note = row.when.note().or_else(|| {
            (!row.keys.is_empty()
                && crate::keymap::current().iter().any(|b| {
                    b.action == action && matches!(b.when, When::Everywhere | When::Global)
                }))
            .then(|| t!("cmd-when-global"))
        });
        let active_edit = editing.filter(|edit| edit.action == action);

        let hovered = active_edit.is_none() && super::widgets::hovered_rect(app, rect, list, None);

        if let Some(edit) = active_edit
            && (edit.pending.is_some() || rect.h > KEYS_ROW + 0.5)
        {
            frame.rect_clipped(rect, p.selected_inactive, RADIUS_ROW, list);
        } else if hovered {
            frame.rect_clipped(rect, p.hover_fill(), RADIUS_ROW, list);
        }

        let top = Rect::new(rect.x, rect.y, rect.w, KEYS_ROW);
        let capsule = capsule_rect(top);
        let mut left_limit = capsule.x - 10.0;

        if customized && active_edit.is_none() {
            // 左侧边缘小圆点标记已修改，不影响右侧等宽胶囊列对齐。
            let dot = Rect::new(top.x + 5.0, (top.y + (top.h - 4.0) / 2.0).round(), 4.0, 4.0);
            frame.rect_clipped(dot, p.accent, 2.0, list);

            let reset = draw_reset_link(app, frame, top, capsule.x - 8.0, list);
            parts.push(reset, SettingsPart::KeyReset(action));
            left_limit = reset.x - 10.0;
        }

        draw_name(app, frame, top, action, note, left_limit, list);
        draw_capsule(
            app,
            frame,
            capsule,
            CapsuleState {
                row,
                edit: active_edit,
                row_hovered: hovered,
            },
            list,
            parts,
        );

        if let Some(edit) = active_edit
            && edit.pending.is_some()
        {
            let t = ((rect.h - KEYS_ROW) / (KEYS_EDIT_H - KEYS_ROW)).clamp(0.0, 1.0);
            frame.within(rect, |frame| {
                frame.with_opacity(t, |frame| {
                    draw_warning_bar(app, frame, rect, edit, list, parts);
                });
            });
        }
    }

    if let Some(thumb) = settings_thumb(list, app.settings.scroll, keys.max_scroll()) {
        let color = look.color(p.scrollbar, p.scrollbar_active);
        frame.rounded(thumb, color, 2.0);
    }
}

/// 返回一行 `row` 右侧等宽快捷键胶囊的位置。
fn capsule_rect(row: Rect) -> Rect {
    let w = KEYS_CAPSULE_W.min((row.w - SETTINGS_INSET * 2.0).max(0.0));
    let y = (row.y + (row.h - KEYS_CAPSULE_H) / 2.0).round();
    Rect::new(row.right() - SETTINGS_INSET - w, y, w, KEYS_CAPSULE_H)
}

/// 在胶囊左侧绘制「恢复默认」文字按钮，返回按钮位置。
fn draw_reset_link(app: &App, frame: &mut Frame<'_>, row: Rect, right: f32, clip: Rect) -> Rect {
    let p = &app.palette;
    let size = app.fonts.ui_small;
    let label = t!("settings-keys-reset");
    let w = frame.measure(FontKind::Ui, size, label) + 12.0;
    let h = 22.0;
    let y = (row.y + (row.h - h) / 2.0).round();
    let link = Rect::new(right - w, y, w, h);
    let hovered = super::widgets::hovered_rect(app, link, clip, None);
    if hovered {
        frame.rect_clipped(link, p.hover_fill(), RADIUS_ROW, clip);
    }
    let color = if hovered { p.accent } else { p.text_dim };
    ui_text_small(frame, app, link.x + 6.0, link, label, color, clip);
    link
}

/// 绘制一行的命令名称与可选作用域说明，不越过 `right`。
fn draw_name(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    action: Action,
    note: Option<&str>,
    right: f32,
    clip: Rect,
) {
    let p = &app.palette;
    let size = app.fonts.ui_small;
    let x = rect.x + SETTINGS_INSET;
    let room = (right - x).max(0.0);
    let reserve = note.map_or(0.0, |label| {
        (frame.measure(FontKind::Ui, size, label) + 10.0).min(room * 0.48)
    });
    let title =
        super::widgets::truncate_medium_end(frame, action.title(), app.fonts.ui, room - reserve);
    let end = super::widgets::ui_text_medium(
        frame,
        app,
        x,
        rect,
        &title,
        super::widgets::title_color(p),
        clip,
    );
    if let Some(note) = note {
        let room = (right - end - 8.0).max(0.0);
        if room > 24.0 {
            let note = ellipsize(frame, note, size, room);
            ui_text_small(
                frame,
                app,
                end + 8.0,
                rect,
                &note,
                super::widgets::desc_color(p),
                clip,
            );
        }
    }
}

struct CapsuleState<'a> {
    row: &'a crate::keymap::Row,
    edit: Option<&'a crate::app::KeyEdit>,
    row_hovered: bool,
}

/// 绘制右侧等宽快捷键胶囊（正常已绑定 / 未设置 / 正在录制 / 等待确认）。
fn draw_capsule(
    app: &App,
    frame: &mut Frame<'_>,
    capsule: Rect,
    state: CapsuleState<'_>,
    clip: Rect,
    parts: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    let CapsuleState {
        row,
        edit,
        row_hovered,
    } = state;
    let p = &app.palette;
    let size = app.fonts.ui_small;
    let r = KEYS_CAPSULE_RADIUS;

    if let Some(edit) = edit {
        frame.rect_clipped(capsule, p.control_bg, r, clip);
        let ring_color = if edit.pending.is_some() {
            p.warning
        } else {
            p.accent
        };
        let outline = icons::rounded_outline(capsule.x, capsule.y, capsule.w, capsule.h, r);
        frame.stroke(&outline, 1.5, ring_color, clip);

        if let Some(pending) = edit.pending {
            let spaced = keys_label(edit.action, pending, true);
            let compact = keys_label(edit.action, pending, false);
            let shown = fit_capsule_text(frame, size, &spaced, &compact, capsule.w - 16.0);
            let w = frame.measure(FontKind::Ui, size, &shown);
            let x = (capsule.x + (capsule.w - w) / 2.0).round();
            caps_label(frame, app, size, (x, capsule), &shown, p.text, clip);
            return;
        }

        let has_keys = !row.keys.is_empty();
        let text_area = if has_keys {
            let clear = Rect::new(
                capsule.right() - 22.0,
                capsule.y + 3.0,
                19.0,
                capsule.h - 6.0,
            );
            let clear_hovered = super::widgets::hovered_rect(app, clear, clip, None);
            if clear_hovered {
                frame.rect_clipped(clear, p.hover_fill(), r - 2.0, clip);
            }
            let icon_color = if clear_hovered { p.text } else { p.text_dim };
            icons::close(frame, center(clear), 6.5, icon_color, clip);
            parts.push(clear, SettingsPart::KeyClear);
            Rect::new(
                capsule.x + 6.0,
                capsule.y,
                (clear.x - capsule.x - 6.0).max(0.0),
                capsule.h,
            )
        } else {
            capsule.inset(8.0, 0.0)
        };
        let label = truncate_end(frame, t!("settings-keys-press"), size, text_area.w);
        let w = frame.measure(FontKind::Ui, size, &label);
        let x = (text_area.x + (text_area.w - w) / 2.0).round();
        caps_label(frame, app, size, (x, text_area), &label, p.accent, clip);
        return;
    }

    let bg = super::widgets::pill_bg(p, row_hovered);
    frame.rect_clipped(capsule, bg, r, clip);

    let (text, color) =
        if let (Some(spaced), Some(compact)) = (row.display_keys.first(), row.keys.first()) {
            (
                fit_capsule_text(frame, size, spaced, compact, capsule.w - 16.0),
                p.text,
            )
        } else {
            let unset =
                truncate_end(frame, t!("settings-keys-unset"), size, capsule.w - 16.0).into_owned();
            (unset, p.text_muted)
        };
    let w = frame.measure(FontKind::Ui, size, &text);
    let x = (capsule.x + (capsule.w - w) / 2.0).round();
    caps_label(frame, app, size, (x, capsule), &text, color, clip);
}

/// 优先使用带视觉留白的键位文字；超出胶囊宽度时退回紧凑写法并按需省略。
fn fit_capsule_text(
    frame: &mut Frame<'_>,
    size: f32,
    spaced: &str,
    compact: &str,
    max_w: f32,
) -> String {
    if frame.measure(FontKind::Ui, size, spaced) <= max_w {
        spaced.to_owned()
    } else {
        truncate_end(frame, compact, size, max_w).into_owned()
    }
}

/// 在发生快捷键冲突或纯打字键警告时，于行下方绘制确认替换与取消操作栏。
fn draw_warning_bar(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    edit: &crate::app::KeyEdit,
    clip: Rect,
    parts: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    let p = &app.palette;
    let size = app.fonts.ui_small;
    let bar = Rect::new(rect.x, rect.y + KEYS_ROW, rect.w, KEYS_EDIT_H - KEYS_ROW);
    let y = (bar.y + (bar.h - KEYS_FIELD_H) / 2.0).round();

    let conflicts = app.key_edit_conflicts();
    let confirm_label = if !conflicts.is_empty() {
        t!("settings-keys-replace")
    } else {
        t!("settings-keys-save")
    };

    let mut right = rect.right() - SETTINGS_INSET;
    for (label, role, part) in [
        (confirm_label, ButtonRole::Primary, SettingsPart::KeySave),
        (
            t!("settings-keys-cancel"),
            ButtonRole::Normal,
            SettingsPart::KeyCancel,
        ),
    ] {
        let w = (frame.measure(FontKind::Ui, size, label) + 20.0).round();
        let button = Rect::new(right - w, y, w, KEYS_FIELD_H);
        parts.merge(super::widgets::button_sized(
            app,
            frame,
            button,
            super::widgets::ButtonStyle {
                label,
                font_size: size,
                role,
                enabled: true,
                action: Some(part),
            },
            clip,
        ));
        right = button.x - 8.0;
    }

    let message = match edit.pending {
        Some(keys) if app.key_edit_takes_typing() => {
            let key = keys_label(edit.action, keys, false);
            t!("settings-keys-takes-typing", key = key)
        }
        Some(keys) if !conflicts.is_empty() => {
            let names: Vec<String> = (conflicts.iter())
                .map(|a| t!("workspace-quoted-name", name = a.title()))
                .collect();
            let names = names.join(t!("workspace-list-separator"));
            let key = keys_label(edit.action, keys, false);
            t!("settings-keys-conflict", key = key, names = names)
        }
        _ => String::new(),
    };
    let left = rect.x + SETTINGS_INSET;
    let room = (right - left - 8.0).max(0.0);
    let message = truncate_end(frame, &message, size, room);
    ui_text_small(frame, app, left, bar, &message, p.warning, clip);
}

/// 返回按键 `keys` 的显示文字。
fn keys_label(action: Action, (first, second): Keys, spaced: bool) -> String {
    let binding = Binding {
        action,
        first,
        second,
        when: When::Global,
    };
    if spaced {
        binding.spaced_label(Os::CURRENT)
    } else {
        binding.label(Os::CURRENT)
    }
}
