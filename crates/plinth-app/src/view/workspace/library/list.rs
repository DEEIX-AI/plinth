//! 笔记库紧凑列表视图（`#207`）：基于 `plinth-cpui` 2.0 `.group("lib-row")` 与
//! `.visible_on_hover("lib-row")` 声明式渲染每一行条目与文件夹行尾快捷按钮。

use std::borrow::Cow;

use plinth_cpui::{FrameInput, Node, custom, hstack, render_with_input, text};
use plinth_i18n::t;
use plinth_render::{Color, Frame, Rect};

use super::super::*;
use super::cards::skeleton_wave;
use crate::app::workspace::library::{
    Card, CardContent, Grid, LibraryTarget, OutgoingLibrary, PreviewLine,
};

fn row_summary(card: &Card) -> Cow<'_, str> {
    match &card.content {
        CardContent::Folder(Some(info)) => t!("workspace-library-count", count = info.count).into(),
        CardContent::Folder(None) => t!("workspace-library-folder").into(),
        CardContent::Note(lines) => {
            if let Some(snippet) = lines.iter().find_map(|line| match line {
                PreviewLine::Text(s) | PreviewLine::List(s) | PreviewLine::Quote(s) => {
                    (!s.trim().is_empty()).then_some(s.as_str())
                }
                _ => None,
            }) {
                Cow::Borrowed(snippet)
            } else {
                t!("workspace-library-type-note").into()
            }
        }
        CardContent::PendingNote => t!("workspace-library-type-note").into(),
        CardContent::Attachment(_) => t!("workspace-library-type-attachment").into(),
        CardContent::File => t!("workspace-library-type-file").into(),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_list_row<'a>(
    frame: &mut Frame<'_>,
    palette: &'a Palette,
    theme: &'a plinth_cpui::Theme,
    font_ui: f32,
    font_small: f32,
    row_rect: Rect,
    card: &'a Card,
    index: usize,
    drop_over: bool,
    show_hover: bool,
    show_actions: bool,
) -> Node<'a, LibraryTarget> {
    let is_folder = card.is_folder();
    let title_room = if is_folder && show_actions {
        (row_rect.w * 0.42).max(110.0)
    } else {
        (row_rect.w * 0.50).max(120.0)
    };
    let name = truncate_end(frame, &card.name, font_ui, title_room).into_owned();
    let name_w = frame
        .measure(FontKind::Ui, font_ui, &name)
        .min(title_room)
        .ceil();
    let summary_text = row_summary(card).into_owned();
    let actions_w = if is_folder && show_actions { 52.0 } else { 0.0 };
    let summary_room = (row_rect.w - 20.0 - 18.0 - 8.0 - name_w - 12.0 - actions_w).max(0.0);
    let summary = truncate_end(frame, &summary_text, font_small, summary_room).into_owned();

    let card_name = card.name.clone();
    let icon_palette = *palette;
    let leading_icon = custom((18.0, row_rect.h), move |frame, rect, clip| {
        let at = (rect.x + 1.0, (rect.y + rect.h * 0.5 - 6.0).round());
        if is_folder {
            icons::folder(frame, at, false, icon_palette.folder, clip);
        } else {
            let icon_y = rect.y + (rect.h - 15.0) * 0.5;
            let _ = draw_file_icon(
                frame,
                &icon_palette,
                (rect.x + 2.0, icon_y),
                &card_name,
                clip,
            );
        }
    })
    .flex_shrink(0.0);

    let title_node = text(name)
        .text_size(font_ui)
        .line_height(row_rect.h)
        .color(theme.text)
        .flex_shrink(0.0);

    let summary_node = text(summary)
        .text_size(font_small)
        .line_height(row_rect.h)
        .color(theme.text_dim)
        .min_w(0.0)
        .flex_1();

    let mut row = hstack()
        .w(row_rect.w)
        .h(row_rect.h)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .overflow_hidden()
        .rounded(RADIUS_ROW)
        .group("lib-row")
        .when(drop_over, |n| {
            n.bg(theme.selected_inactive).border(1.5, theme.accent)
        })
        .when(!drop_over && show_hover, |n| {
            n.hover(|s| s.bg(theme.ghost_hover))
        })
        .hit(LibraryTarget::Card(index))
        .child(leading_icon)
        .child(title_node)
        .child(summary_node);

    if is_folder && show_actions {
        let icon_color = theme.text_muted;
        let plus_btn = custom((24.0, 24.0), move |frame, rect, clip| {
            icons::plus(frame, center(rect), 11.0, icon_color, clip);
        })
        .rounded(RADIUS_ROW)
        .visible_on_hover("lib-row")
        .hover(|s| s.bg(theme.element_hover))
        .active(|s| s.bg(theme.element_active))
        .hit(LibraryTarget::NewInFolder(index));

        let more_btn = custom((24.0, 24.0), move |frame, rect, clip| {
            icons::more(frame, center(rect), icon_color, clip);
        })
        .rounded(RADIUS_ROW)
        .visible_on_hover("lib-row")
        .hover(|s| s.bg(theme.element_hover))
        .active(|s| s.bg(theme.element_active))
        .hit(LibraryTarget::FolderMenu(index));

        row = row.child(plus_btn).child(more_btn);
    }

    row
}

pub(super) fn draw_list_rows(
    app: &mut App,
    frame: &mut Frame<'_>,
    grid: &Grid,
    scroll: f32,
    show_hover: bool,
    record_hits: bool,
) {
    let p = &{ app.palette };
    let theme = p.cpui_theme();
    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    let ui_input: FrameInput<'static, LibraryTarget> = if show_hover {
        app.shell_ui_input_in(grid.body)
    } else {
        FrameInput::default()
    };

    for index in grid.visible(app.library.cards.len(), scroll) {
        let c = &app.library.cards[index];
        let base_rect = grid.card(index, scroll, c.is_folder());
        let [ox, oy] = app.library.card_offset(index);
        let row_rect = Rect::new(base_rect.x + ox, base_rect.y + oy, base_rect.w, base_rect.h);
        let clip = row_rect.intersect(grid.body);
        if clip.w <= 0.0 || clip.h <= 0.0 {
            continue;
        }
        if app.library.card_dragging(&c.path) {
            frame.rect_clipped(row_rect, p.hover, RADIUS_ROW, clip);
            continue;
        }
        let drop_over = app.library.drop_over_folder() == Some(c.path.as_path());
        let row_node = build_list_row(
            frame,
            p,
            &theme,
            app.fonts.ui,
            app.fonts.ui_small,
            row_rect,
            c,
            index,
            drop_over,
            show_hover,
            show_hover && record_hits,
        );
        frame.within(clip, |frame| {
            let hits = render_with_input(frame, basis, row_rect, row_node, ui_input);
            if record_hits {
                for (r, action) in hits.into_entries().into_iter().rev() {
                    let clipped = r.intersect(clip);
                    if clipped.w > 0.0 && clipped.h > 0.0 {
                        app.hits.library.push((clipped, action));
                    }
                }
            }
        });
    }
}

pub(super) fn draw_outgoing_list(
    app: &App,
    frame: &mut Frame<'_>,
    grid: &Grid,
    old: &OutgoingLibrary,
) {
    let p = &app.palette;
    let theme = p.cpui_theme();
    let basis = crate::ui::text_basis(app.fonts.ui, app.metrics.ui);
    let scroll = old.scroll.min(grid.max_scroll(old.cards.len()));
    for index in grid.visible(old.cards.len(), scroll) {
        let c = &old.cards[index];
        let row_rect = grid.card(index, scroll, c.is_folder());
        let clip = row_rect.intersect(grid.body);
        if clip.w <= 0.0 || clip.h <= 0.0 {
            continue;
        }
        let row_node = build_list_row(
            frame,
            p,
            &theme,
            app.fonts.ui,
            app.fonts.ui_small,
            row_rect,
            c,
            index,
            false,
            false,
            false,
        );
        frame.within(clip, |frame| {
            let _ = render_with_input(frame, basis, row_rect, row_node, FrameInput::default());
        });
    }
}

pub(super) fn draw_list_skeleton(
    frame: &mut Frame<'_>,
    p: &Palette,
    area: Rect,
    phase: f32,
    animate: bool,
) {
    let grid = Grid::for_mode(area, &[], true);
    let count = ((grid.body.h / (grid.height + grid.gap)).floor() as usize).clamp(4, 10);
    let ink = if p.dark {
        Color::hex(0xffffff)
    } else {
        Color::hex(0)
    };
    for index in 0..count {
        let rect = grid.card(index, 0.0, false);
        let clip = rect.intersect(grid.body);
        if clip.w <= 0.0 || clip.h <= 0.0 {
            continue;
        }
        let wave = skeleton_wave(phase, index, animate);
        frame.rect_clipped(rect, ink.alpha(0.03 + 0.02 * wave), RADIUS_ROW, clip);
        let bar_w = (rect.w * [0.32, 0.24, 0.40, 0.28][index % 4]).min(240.0);
        let title_bar = Rect::new(rect.x + 36.0, rect.y + 14.0, bar_w, 12.0);
        frame.rect_clipped(title_bar, ink.alpha(0.075 + 0.045 * wave), 4.0, clip);
    }
}
