//! 竖向终端列表：固定的新建入口、间隔排列的条目与悬停操作。

use super::*;
use crate::app::MenuButton;
use crate::app::TerminalHover;
use crate::app::terminal::strip::LIST_GAP;
use crate::theme::TREE_ROW;

pub(super) fn draw_list(app: &mut App, frame: &mut Frame<'_>) {
    let Some(list) = app.terminal_tab_list() else {
        return;
    };
    let p = &app.palette.clone();
    let clip = list.intersect(app.layout.terminal);
    frame.rect_clipped(
        Rect::new(list.x, list.y, 1.0, list.h),
        p.separator,
        0.0,
        clip,
    );
    let mut new_hits = plinth_cpui::HitMap::new();
    draw_new(app, frame, list, clip, &mut new_hits);
    app.hits.terminal.merge(new_hits);
    let Some(rows) = app.terminal_tab_rows() else {
        return;
    };
    let area = rows.inset(TAB_GAP, 0.0);
    let clip = area.intersect(clip);
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let animate = app.motion_on(plinth_config::Motion::Reorder);
    let count = app.terminal.tabs.len();
    let step = TREE_ROW + LIST_GAP;
    let current = app.terminal.tab().map(|tab| (tab.id, count, area.h));
    let strip = &mut app.terminal.strip;
    strip.step_slides(animate);
    strip.max_scroll = (count as f32 * step - LIST_GAP - area.h).max(0.0);
    let mut scroll = strip.scroll;
    if strip.revealed != current {
        strip.revealed = current;
        let top = app.terminal.active as f32 * step;
        scroll = scroll.min(top).max(top + TREE_ROW - area.h);
    }
    strip.scroll = scroll.clamp(0.0, strip.max_scroll);
    strip.sizes.clear();
    strip.sizes.resize(count, TREE_ROW);
    strip.start = area.y - drawn_scroll(strip.scroll);

    let mut rename = app.terminal.rename.take();
    let dragged = app.dragged_terminal_tab();
    let mut lifted = None;
    for i in 0..count {
        let id = app.terminal.tabs[i].id;
        let slot_y = app.terminal.strip.start + i as f32 * step;
        if let Some((_, y)) = dragged.filter(|(dragged, _)| *dragged == id) {
            lifted = Some((i, y, slot_y));
            continue;
        }
        let y = slot_y + app.terminal.strip.slide(id);
        let row = Rect::new(area.x, y, area.w, TREE_ROW);
        let mut row_hits = plinth_cpui::HitMap::new();
        let caret = draw_row(app, frame, i, row, clip, rename.as_mut(), &mut row_hits);
        app.hits.terminal.merge(row_hits);
        if caret.is_some() {
            app.ime.cursor = caret;
        }
    }
    if let Some((i, y, slot_y)) = lifted {
        let slot_rect = Rect::new(area.x, slot_y, area.w, TREE_ROW).inset(1.0, 1.0);
        frame.rect_clipped(slot_rect, crate::view::drag_slot_fill(p), RADIUS_ROW, clip);
        let row = Rect::new(area.x, y, area.w, TREE_ROW);
        crate::view::draw_elevated_drag_card(frame, p, row, RADIUS_ROW, 10.0, 2.0, clip);
        let mut row_hits = plinth_cpui::HitMap::new();
        let caret = draw_row(app, frame, i, row, clip, rename.as_mut(), &mut row_hits);
        app.hits.terminal.merge(row_hits);
        if caret.is_some() {
            app.ime.cursor = caret;
        }
    }
    app.terminal.rename = rename;
}

fn draw_new(
    app: &App,
    frame: &mut Frame<'_>,
    list: Rect,
    clip: Rect,
    hits: &mut plinth_cpui::HitMap<HeaderHit>,
) {
    let p = &app.palette;
    let row = Rect::new(
        list.x + TAB_GAP,
        list.y + TAB_GAP,
        (list.w - TAB_GAP * 2.0).max(0.0),
        TREE_ROW,
    );
    let shell_menu = app.terminal_shell_list().len() > 1;
    let group = row;
    let menu = shell_menu.then(|| {
        let width = BUTTON.min(group.w);
        Rect::new(group.right() - width, group.y, width, group.h)
    });
    let new = Rect::new(
        group.x,
        group.y,
        menu.map_or(group.w, |menu| menu.x - group.x),
        group.h,
    );
    let hovered = matches!(
        app.pointer.hover,
        Hover::Terminal(TerminalHover::Header(HeaderHit::New | HeaderHit::ShellMenu))
    );
    let open = app.overlays.menu_button == Some(MenuButton::TerminalShells);
    if hovered || open {
        frame.rect_clipped(group, p.hover_fill(), RADIUS_ROW, clip);
    }
    icons::plus(
        frame,
        (new.x + BUTTON_SMALL / 2.0, row.y + row.h / 2.0),
        8.0,
        p.text_muted,
        new.intersect(clip),
    );
    let text = Rect::new(
        new.x + BUTTON_SMALL,
        row.y,
        (new.w - BUTTON_SMALL - TAB_GAP).max(0.0),
        row.h,
    );
    let label = truncate_end(frame, t!("terminal-new"), app.fonts.ui, text.w);
    ui_text(
        frame,
        app,
        text.x,
        text,
        &label,
        p.text_muted,
        text.intersect(clip),
    );
    hits.push(new.intersect(clip), HeaderHit::New);
    if let Some(menu) = menu {
        if hovered || open {
            frame.rect_clipped(
                Rect::new(menu.x, menu.y + TAB_GAP, 1.0, menu.h - TAB_GAP * 2.0),
                p.separator,
                0.0,
                clip,
            );
        }
        icons::chevron(
            frame,
            center(menu),
            8.0,
            icons::Direction::Down,
            p.text_muted,
            clip,
        );
        hits.push(menu.intersect(clip), HeaderHit::ShellMenu);
    }
}

fn draw_row(
    app: &App,
    frame: &mut Frame<'_>,
    i: usize,
    row: Rect,
    clip: Rect,
    rename: Option<&mut (u16, TextField)>,
    hits: &mut plinth_cpui::HitMap<HeaderHit>,
) -> Option<Rect> {
    let hit = row.intersect(clip);
    if hit.w <= 0.0 || hit.h <= 0.0 {
        return None;
    }
    let p = &app.palette;
    let tab = &app.terminal.tabs[i];
    let active = i == app.terminal.active;
    let hovered = matches!(app.pointer.hover, Hover::Terminal(TerminalHover::Header(HeaderHit::Tab(j) | HeaderHit::Close(j))) if i == j);
    let pair = p.controls().tab.resolve(active, hovered);
    if active || hovered {
        frame.rect_clipped(row, pair.background, RADIUS_ROW, clip);
    }
    let text = Rect::new(
        row.x + 12.0,
        row.y,
        (row.w - 12.0 - BUTTON_SMALL).max(0.0),
        row.h,
    );
    let mut close_hit = None;
    let mut ime_cursor = None;
    if let Some((_, field)) = rename.filter(|(id, _)| *id == tab.id) {
        let field_rect = row.inset(6.0, 2.0);
        let focused = app.focus == Focus::TerminalRename;
        let caret = frame.within(clip, |frame| {
            field_box(
                app,
                frame,
                field_rect,
                p.editor_bg,
                FieldBoxState::focused(focused),
            );
            draw_bar_field(app, frame, field_rect.inset(4.0, 0.0), field, "", focused)
        });
        ime_cursor = caret
            .map(|caret| caret.intersect(clip))
            .filter(|caret| caret.w > 0.0 && caret.h > 0.0);
    } else {
        let color = if tab.ended.is_some() && !hovered {
            p.text_dim
        } else {
            pair.foreground
        };
        let label = truncate_end(frame, tab.label(), app.fonts.ui, text.w);
        ui_text(
            frame,
            app,
            text.x,
            text,
            &label,
            color,
            text.intersect(clip),
        );
        let dot = match tab.unseen {
            Some(true) => Some(p.error),
            Some(false) => Some(p.accent),
            None => tab.busy().map(|_| p.text_dim),
        };
        if let Some(color) = dot {
            frame.rect_clipped(
                Rect::new(row.x + 5.0, row.y + row.h / 2.0 - 2.0, 4.0, 4.0),
                color,
                2.0,
                clip,
            );
        }
        if hovered && app.terminal_close_visible(tab.id) {
            let close = Rect::new(
                row.right() - BUTTON_SMALL,
                row.y + (row.h - BUTTON_SMALL) / 2.0,
                BUTTON_SMALL,
                BUTTON_SMALL,
            );
            let on =
                app.pointer.hover == Hover::Terminal(TerminalHover::Header(HeaderHit::Close(i)));
            let pressed = app.pointer.armed_press
                == Some(crate::app::input::ArmedPress::TerminalTabClose(tab.id));
            workspace::top_bar::draw_tab_close(
                frame,
                p,
                close,
                workspace::top_bar::TabCloseState {
                    active,
                    hovered: on,
                    pressed,
                },
                clip,
            );
            close_hit = Some(close.intersect(clip));
        }
    }
    // 先追加标签再追加关闭按钮，确保 `HitMap::at` 逆序查找时关闭优先。
    hits.push(hit, HeaderHit::Tab(i));
    if let Some(close) = close_hit {
        hits.push(close, HeaderHit::Close(i));
    }
    ime_cursor
}
