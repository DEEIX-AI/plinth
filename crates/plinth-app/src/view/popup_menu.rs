//! 窗口内绘制的菜单（没有系统菜单时，见 `app/input/context_menu/popup.rs`）：一张和其他浮层
//! 同样的卡片，各行左边留出打勾的一列，右边是快捷键或子菜单的箭头。各级菜单的位置在这里算好，
//! 记回菜单里，悬停和点击按它判断。

use super::*;
use crate::app::{
    CHECK_COLUMN, ICON_COLUMN, MenuCommand, MenuEntry, MenuIcon, POPUP_PAD, PopupHit, PopupLevel,
    PopupRow,
};
use crate::icons::Direction;
use crate::ui::{self, HitMap, Node, Sizable, Widget};

/// 一行的高度（逻辑像素）。
pub(super) const ROW: f32 = 24.0;
/// 标题下面还有一行小字时，一行的高度（逻辑像素）。
const ROW_TALL: f32 = 40.0;
const WORKSPACE_ROW: f32 = 28.0;
const WORKSPACE_INSET: f32 = 14.0;
/// 分隔线那一行的高度（逻辑像素）。
const SEPARATOR: f32 = 9.0;
/// 文字右边到快捷键、箭头的最小间距（逻辑像素）。
const KEY_GAP: f32 = 28.0;
/// 右边留白（逻辑像素）。
const RIGHT_PAD: f32 = 12.0;
/// 带分栏数值的菜单项在左栏文字与右栏数值之间的最小间距（逻辑像素）。
const DETAIL_GAP: f32 = 16.0;
/// 菜单的最小、最大宽度（逻辑像素）。
const WIDTH: (f32, f32) = (160.0, 420.0);
/// 菜单离窗口边缘至少留出的距离（逻辑像素）。
pub(super) const MARGIN: f32 = 8.0;
/// 行底色左右缩进的距离（逻辑像素）。
pub(super) const ROW_INSET: f32 = 4.0;
/// 选中底色上的文字颜色和次要文字颜色。
pub(super) fn band_ink(p: &Palette) -> (Color, Color) {
    let ink = p.popup_ui.controls.primary.normal.foreground;
    (ink, ink)
}

/// 绘制窗口内的菜单（打开着时），并把各级菜单的位置记回菜单。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let workspace =
        app.notebook_menu_open(crate::app::workspace::notebook::SidebarTarget::FolderMenu);
    let row_base = if workspace { WORKSPACE_ROW } else { ROW };
    let Some(mut popup) = app
        .overlays
        .context_menu
        .as_mut()
        .and_then(|menu| menu.popup.take())
    else {
        return;
    };
    let window = app.layout.window;

    let level_count = popup.levels.len();
    for l in 0..level_count {
        let search = (l == 0)
            .then_some((
                popup.search_placeholder.as_deref().unwrap_or(""),
                popup.preedit.as_str(),
            ))
            .filter(|(placeholder, pre)| !placeholder.is_empty() || !pre.is_empty());
        let (w, content) = measure(app, frame, &popup.levels[l].rows, row_base, search);
        let w = if l == 0 && workspace {
            popup.min_width
        } else if l == 0 {
            w.max(popup.min_width)
        } else {
            w
        };
        let rect = if l == 0 {
            let below_space = (window.bottom() - MARGIN - popup.at.1).max(0.0);
            let above_space = (popup.at.1 - (window.y + MARGIN)).max(0.0);
            let sidebar_new =
                app.notebook_menu_open(crate::app::workspace::notebook::SidebarTarget::NewMenu);
            let anchor_y_offset = if popup.at_checked {
                checked_offset(&popup.levels[0].rows).unwrap_or(0.0)
            } else if (sidebar_new && popup.at.1 > window.h * 0.5)
                || (workspace && popup.at.1 > window.h * 0.5)
                || (content > below_space && above_space > below_space)
            {
                content
            } else {
                0.0
            };
            crate::ui::place_at_point(
                window,
                (w, content),
                crate::ui::PointPlacement {
                    point: popup.at,
                    margin: MARGIN,
                    right_aligned: popup.right_aligned,
                    anchor_y_offset,
                },
            )
        } else {
            // 子菜单贴着展开它的那一行，在上一级的右边；放不下时放到左边。
            let parent = &popup.levels[l - 1];
            let trigger_row = popup.levels[l]
                .parent
                .and_then(|r| parent.row_rects.get(r))
                .copied()
                .unwrap_or(parent.rect);
            crate::ui::place_submenu(
                window,
                (w, content),
                crate::ui::SubmenuPlacement {
                    parent_card: parent.rect,
                    trigger_row,
                    margin: MARGIN,
                    overlap: 2.0,
                    pad_y: POPUP_PAD,
                },
            )
        };
        let level = &mut popup.levels[l];
        level.rect = rect;
        level.content = content;
        level.scroll =
            crate::ui::ScrollMetrics::new(rect.h, content, level.scroll).clamp(level.scroll);
        let mut top = rect.y + POPUP_PAD - drawn_scroll(level.scroll);
        level.row_rects = level
            .rows
            .iter()
            .map(|row| {
                let row_rect = Rect::new(rect.x, top, rect.w, row_height(row, row_base));
                top += row_rect.h;
                row_rect
            })
            .collect();
        let entries: &[MenuEntry] = app
            .overlays
            .context_menu
            .as_ref()
            .map_or(&[], |menu| &menu.entries);
        let hits = draw_level(
            app,
            frame,
            level,
            l + 1 == level_count,
            workspace,
            entries,
            search,
        );
        level.hits = hits;
    }
    if let Some(menu) = app.overlays.context_menu.as_mut() {
        menu.popup = Some(popup);
    }
}

/// 仅在设置的主题选择器中，为本机保存的主题提供独立删除按钮。
fn theme_delete_hit(app: &App, row: &PopupRow) -> Option<PopupHit> {
    #[cfg(target_arch = "wasm32")]
    let _ = (app, row);
    #[cfg(not(target_arch = "wasm32"))]
    if let PopupRow::Item {
        tag, enabled: true, ..
    } = row
        && let Some(menu) = &app.overlays.context_menu
        && matches!(
            menu.target,
            crate::app::MenuTarget::LightTheme | crate::app::MenuTarget::DarkTheme
        )
        && let Some(MenuCommand::ThemeCustom(i)) = MenuEntry::command_at(&menu.entries, *tag)
        && app.themes.is_user_theme_index(i)
    {
        return Some(PopupHit::RemoveTheme(i));
    }
    None
}

/// 一级菜单需要的宽度和内容高度（逻辑像素）。
fn measure(
    app: &App,
    frame: &mut Frame<'_>,
    rows: &[PopupRow],
    row_base: f32,
    search: Option<(&str, &str)>,
) -> (f32, f32) {
    let size = app.fonts.ui;
    let small = app.fonts.ui_small;
    let detail_col = detail_title_column(frame, rows, size);
    let mut w: f32 = 0.0;
    let mut h = 2.0 * POPUP_PAD;
    let lead = CHECK_COLUMN + icon_column(rows);
    for row in rows {
        h += row_height(row, row_base);
        let text = match row {
            PopupRow::Separator => continue,
            PopupRow::Heading(text) => frame.measure(FontKind::Ui, small, text),
            PopupRow::Item {
                label, icon, key, ..
            } => {
                let key = if key.is_empty() {
                    0.0
                } else {
                    KEY_GAP + frame.measure(FontKind::Ui, small, key)
                };
                let tail = if theme_delete_hit(app, row).is_some() {
                    24.0
                } else if matches!(icon, Some(MenuIcon::Workspace { pinned: true, .. })) {
                    18.0
                } else {
                    0.0
                };
                if let Some(detail) = label.detail.as_deref().filter(|_| label.subtitle.is_none()) {
                    detail_col + DETAIL_GAP + frame.measure(FontKind::Ui, size, detail) + key + tail
                } else {
                    let title = frame.measure(FontKind::Ui, size, &label.title);
                    let subtitle = label
                        .subtitle
                        .as_deref()
                        .map_or(0.0, |s| frame.measure(FontKind::Ui, small, s));
                    title.max(subtitle) + key + tail
                }
            }
            PopupRow::Submenu { label, .. } => {
                frame.measure(FontKind::Ui, size, &label.title) + KEY_GAP
            }
            PopupRow::Entry { name, dir, .. } => {
                let arrow = if *dir { KEY_GAP } else { 0.0 };
                frame.measure(FontKind::Ui, size, name) + arrow
            }
            PopupRow::Query(query) => {
                if query.is_empty() && search.is_some_and(|(_, pre)| pre.is_empty()) {
                    let placeholder = search.map_or("", |(p, _)| p);
                    frame.measure(FontKind::Ui, size, placeholder)
                } else {
                    let pre = search.map_or(0.0, |(_, p)| frame.measure(FontKind::Ui, size, p));
                    frame.measure(FontKind::Ui, size, query) + pre
                }
            }
        };
        w = w.max(lead + text + RIGHT_PAD);
    }
    (w.clamp(WIDTH.0, WIDTH.1), h)
}

/// 同级菜单中含 `detail` 的项共享的最大左侧标题宽度（逻辑像素）。
fn detail_title_column(frame: &mut Frame<'_>, rows: &[PopupRow], size: f32) -> f32 {
    let mut max_w = 0.0_f32;
    for row in rows {
        if let PopupRow::Item { label, .. } = row
            && label.detail.is_some()
            && label.subtitle.is_none()
        {
            max_w = max_w.max(frame.measure(FontKind::Ui, size, &label.title));
        }
    }
    max_w
}

/// 图标那一列的宽度：有一行带图标时为 [`ICON_COLUMN`]，否则为 0，文字紧接打勾的一列。
fn icon_column(rows: &[PopupRow]) -> f32 {
    let any = rows.iter().any(|row| {
        matches!(
            row,
            PopupRow::Item { icon: Some(_), .. }
                | PopupRow::Submenu { icon: Some(_), .. }
                | PopupRow::Entry { .. }
        )
    });
    if any { ICON_COLUMN } else { 0.0 }
}

/// 一行的高度。
fn row_height(row: &PopupRow, row_base: f32) -> f32 {
    match row {
        PopupRow::Separator => SEPARATOR,
        PopupRow::Heading(_) => 20.0,
        PopupRow::Query(_) => 30.0,
        PopupRow::Item { label, .. } if label.subtitle.is_some() => ROW_TALL,
        _ => row_base,
    }
}

/// 打勾的那一行的中线离菜单顶边的距离；没有打勾的行时为 `None`。
fn checked_offset(rows: &[PopupRow]) -> Option<f32> {
    let mut top = POPUP_PAD;
    for row in rows {
        if matches!(
            row,
            PopupRow::Item { checked: true, .. } | PopupRow::Entry { checked: true, .. }
        ) {
            return Some(top + row_height(row, ROW) / 2.0);
        }
        top += row_height(row, ROW);
    }
    None
}

/// 使用 [`crate::ui`] 声明式布局绘制一级菜单：卡片、可见行切片、悬停底色、勾、文字、快捷键和子菜单箭头。
fn draw_level(
    app: &App,
    frame: &mut Frame<'_>,
    level: &PopupLevel,
    topmost: bool,
    workspace: bool,
    entries: &[MenuEntry],
    search: Option<(&str, &str)>,
) -> HitMap<PopupHit> {
    let p = &app.palette;
    let theme = p.cpui_theme();
    let ctx = app.ui_ctx(theme);
    let card = level.rect;
    let clip = card.inset(0.0, POPUP_PAD);
    let icons = icon_column(&level.rows);
    let (size, small) = (app.fonts.ui, app.fonts.ui_small);
    let detail_col = detail_title_column(frame, &level.rows, size);
    let basis = ctx.basis;
    let hovered_row = level.hover.and_then(|i| level.row_rects.get(i).copied());
    let draw_pill = topmost && hovered_row.is_some();
    if topmost && hovered_row.is_none() {
        let mut pill = app.motion.popup_pill.get();
        pill.reset();
        app.motion.popup_pill.set(pill);
    }

    let list = ui::VisibleWindow::from_rects(&level.row_rects, clip)
        .build(|i| {
            let row = &level.rows[i];
            let row_h = level.row_rects[i].h;
            let (title, detail, subtitle, icon, checked, enabled, destructive, key, submenu, tag) =
                match row {
                    PopupRow::Heading(label) => {
                        return ui::hstack()
                            .w_full()
                            .h(row_h)
                            .flex_shrink(0.0)
                            .pl(WORKSPACE_INSET)
                            .items_center()
                            .child(
                                ui::text(label.as_str())
                                    .text_size(small)
                                    .color(p.text_dim)
                                    .flex_shrink(0.0),
                            );
                    }
                    PopupRow::Separator => {
                        return ui::box_()
                            .w_full()
                            .h(row_h)
                            .flex_shrink(0.0)
                            .px(ROW_INSET + 6.0)
                            .justify_center()
                            .child(ui::divider(p.separator));
                    }
                    PopupRow::Query(query) => {
                        let (placeholder, preedit) = search.unwrap_or(("", ""));
                        // 键入的文字：搜索图标放在打勾的一列，文字与各行的名称对齐，下面一条分隔线。
                        let search_slot = ui::custom(
                            (CHECK_COLUMN + icons, ROW.min(row_h - 1.0).max(0.0)),
                            move |frame, slot, clip| {
                                let cy = icon_center_y(app, slot, size);
                                icons::search(frame, (slot.x + 13.0, cy), 0.75, p.text_muted, clip);
                            },
                        );
                        let mut input_row = ui::hstack()
                            .w_full()
                            .flex_1()
                            .items_center()
                            .child(search_slot);
                        if query.is_empty() && preedit.is_empty() {
                            input_row = input_row.child(
                                ui::text(placeholder)
                                    .text_size(size)
                                    .color(p.text_dim)
                                    .flex_shrink(0.0),
                            );
                        } else {
                            input_row = input_row.child(
                                ui::text(query.as_str())
                                    .text_size(size)
                                    .color(p.text)
                                    .flex_shrink(0.0),
                            );
                            if !preedit.is_empty() {
                                input_row = input_row.child(
                                    ui::text(preedit)
                                        .text_size(size)
                                        .color(p.text_muted)
                                        .flex_shrink(0.0),
                                );
                            }
                        }
                        return ui::vstack()
                            .w_full()
                            .h(row_h)
                            .flex_shrink(0.0)
                            .child(input_row)
                            .child(
                                ui::box_()
                                    .w_full()
                                    .h(1.0)
                                    .px(ROW_INSET + 6.0)
                                    .flex_shrink(0.0)
                                    .child(ui::divider(p.separator)),
                            );
                    }
                    PopupRow::Item {
                        label,
                        icon,
                        key,
                        enabled,
                        checked,
                        tag,
                        destructive,
                    } => (
                        label.title.as_str(),
                        label.detail.as_deref().filter(|_| label.subtitle.is_none()),
                        label.subtitle.as_deref(),
                        *icon,
                        *checked,
                        *enabled,
                        *destructive,
                        if workspace { "" } else { key.as_str() },
                        false,
                        Some(*tag),
                    ),
                    PopupRow::Submenu {
                        label,
                        icon,
                        checked,
                        ..
                    } => (
                        label.title.as_str(),
                        None,
                        None,
                        *icon,
                        *checked,
                        true,
                        false,
                        "",
                        true,
                        None,
                    ),
                    PopupRow::Entry {
                        name, dir, checked, ..
                    } => {
                        let icon = if *dir {
                            MenuIcon::Folder
                        } else {
                            let (glyph, colors) = crate::theme::file_kind(name);
                            MenuIcon::File(glyph, colors)
                        };
                        (
                            name.as_str(),
                            None,
                            None,
                            Some(icon),
                            *checked,
                            true,
                            false,
                            "",
                            *dir,
                            None,
                        )
                    }
                };

            let delete = theme_delete_hit(app, row);
            let remove_idx = if workspace && !checked {
                tag.and_then(|tag| match MenuEntry::command_at(entries, tag) {
                    Some(MenuCommand::SwitchNotebookWorkspace(idx)) => Some(idx),
                    _ => None,
                })
            } else {
                None
            };

            let hovered = level.hover == Some(i);
            let add_folder_action = workspace
                && !hovered
                && icon == Some(MenuIcon::Anchor(crate::icons::UiIcon::FolderPlus));
            let (ink, dim) = if hovered && !workspace {
                band_ink(p)
            } else if hovered && enabled {
                let ink = p.popup_ui.controls.ghost.hover.foreground;
                (ink, ink)
            } else if add_folder_action {
                (p.text_muted, p.text_dim)
            } else if enabled && destructive {
                (p.error, p.text_dim)
            } else if enabled {
                (p.text, p.text_dim)
            } else {
                (p.text_dim, p.text_dim)
            };
            let title_h = if workspace { WORKSPACE_ROW } else { ROW };
            let leading_icon = icon;
            let lead_w = CHECK_COLUMN + icons;
            let right_pad = if workspace {
                WORKSPACE_INSET
            } else {
                RIGHT_PAD
            };
            let mut room = card.w - lead_w - right_pad;
            if !key.is_empty() {
                let w = frame.measure(FontKind::Ui, small, key);
                room -= w + KEY_GAP / 2.0;
            }
            if submenu {
                room -= KEY_GAP / 2.0;
            }
            let workspace_pinned = matches!(icon, Some(MenuIcon::Workspace { pinned: true, .. }));
            if remove_idx.is_some() || delete.is_some() {
                room -= 24.0;
            } else if workspace_pinned {
                room -= 18.0;
            }
            let shown_title = if workspace {
                truncate_end(frame, title, size, room.max(0.0)).into_owned()
            } else {
                ellipsize(frame, title, size, room.max(0.0)).into_owned()
            };
            let shown_subtitle =
                subtitle.map(|sub| ellipsize(frame, sub, small, room.max(0.0)).into_owned());

            let (muted_color, dim_color) = (p.text_muted, p.text_dim);
            let band_title_h = (title_h - 2.0).max(0.0);
            let lead_slot = ui::custom(
                ((lead_w - ROW_INSET).max(0.0), band_title_h),
                move |frame, slot, clip| {
                    let row_ref = Rect::new(slot.x - ROW_INSET, slot.y - 1.0, slot.w, title_h);
                    let cy = icon_center_y(app, row_ref, size);
                    if checked {
                        icons::check(frame, (row_ref.x + 13.0, cy), 9.0, ink, clip);
                    }
                    if let Some(icon) = leading_icon {
                        let (w, h) = icon.size();
                        let x = CHECK_COLUMN + (ICON_COLUMN - 6.0 - w) / 2.0;
                        let at = (row_ref.x + x, cy - h / 2.0);
                        icons::with_emphasized(hovered || checked, || {
                            if let MenuIcon::Anchor(icon) = icon {
                                let color = if hovered || (enabled && destructive) {
                                    ink
                                } else if enabled {
                                    muted_color
                                } else {
                                    dim_color
                                };
                                icons::ui(
                                    frame,
                                    icon,
                                    (at.0 + w / 2.0, at.1 + h / 2.0),
                                    14.0,
                                    color,
                                    clip,
                                );
                            } else if let MenuIcon::Callout(alert) = icon {
                                let color = if hovered {
                                    ink
                                } else if enabled {
                                    muted_color
                                } else {
                                    dim_color
                                };
                                crate::app::draw_callout_menu_icon(
                                    frame,
                                    alert,
                                    (at.0 + w / 2.0, at.1 + h / 2.0),
                                    color,
                                    clip,
                                );
                            } else {
                                app.draw_menu_icon(frame, icon, at, clip);
                            }
                        });
                    }
                },
            );

            let text_col = if let Some(shown_subtitle) = shown_subtitle {
                ui::vstack()
                    .flex_1()
                    .h_full()
                    .justify_center()
                    .child(
                        ui::hstack().w_full().h(ROW - 6.0).items_center().child(
                            ui::text(shown_title)
                                .text_size(size)
                                .color(ink)
                                .flex_shrink(0.0),
                        ),
                    )
                    .child(
                        ui::hstack().w_full().h(ROW - 8.0).items_center().child(
                            ui::text(shown_subtitle)
                                .text_size(small)
                                .color(dim)
                                .flex_shrink(0.0),
                        ),
                    )
            } else if let Some(detail) = detail {
                let left_w = (detail_col + DETAIL_GAP).min(room.max(0.0));
                let title_text =
                    ellipsize(frame, title, size, (left_w - DETAIL_GAP).max(0.0)).into_owned();
                let detail_text =
                    ellipsize(frame, detail, size, (room - left_w).max(0.0)).into_owned();
                ui::hstack()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .child(
                        ui::hstack()
                            .w(left_w)
                            .h_full()
                            .items_center()
                            .flex_shrink(0.0)
                            .child(
                                ui::text(title_text)
                                    .text_size(size)
                                    .color(ink)
                                    .flex_shrink(0.0),
                            ),
                    )
                    .child(
                        ui::text(detail_text)
                            .text_size(size)
                            .color(dim)
                            .flex_shrink(0.0),
                    )
            } else {
                ui::hstack()
                    .flex_1()
                    .min_w(0.0)
                    .h_full()
                    .items_center()
                    .child(ui::text(shown_title).min_w(0.0).text_size(size).color(ink))
            };

            let mut band = ui::hstack()
                .w_full()
                .h_full()
                .pr((right_pad - ROW_INSET).max(0.0))
                .rounded(RADIUS_ROW)
                .child(lead_slot)
                .child(text_col);
            if hovered && !draw_pill {
                band = band.bg(if workspace {
                    p.popup_ui.controls.ghost.hover.background
                } else {
                    p.popup_ui.controls.primary.normal.background
                });
            }
            if !key.is_empty() {
                band = band.child(
                    ui::hstack()
                        .h(band_title_h)
                        .items_center()
                        .flex_shrink(0.0)
                        .child(ui::text(key).text_size(small).color(dim).flex_shrink(0.0)),
                );
            }
            if submenu {
                band = band.child(ui::custom((8.0, band_title_h), move |frame, slot, clip| {
                    let row_ref = Rect::new(slot.x, slot.y - 1.0, slot.w, title_h);
                    let cy = icon_center_y(app, row_ref, size);
                    icons::chevron(
                        frame,
                        (slot.right() - 3.0, cy),
                        6.0,
                        Direction::Right,
                        dim,
                        clip,
                    );
                }));
            }
            if let Some(hit) = delete {
                let hot = level.hovered_hit == Some(hit);
                let color = if hovered { ink } else { p.text_muted };
                band = band.child(
                    ui::custom((24.0, band_title_h), move |frame, slot, clip| {
                        if hot {
                            frame.rect_clipped(slot.inset(1.0, 1.0), color.alpha(0.18), 5.0, clip);
                        }
                        icons::trash(frame, center(slot), color, clip);
                    })
                    .flex_shrink(0.0)
                    .hit(hit),
                );
            } else if let Some(idx) = remove_idx {
                let mut tail = ui::hstack()
                    .w(24.0)
                    .h_full()
                    .items_center()
                    .justify_end()
                    .flex_shrink(0.0);
                if workspace_pinned && !hovered {
                    tail = tail.child(ui::custom(
                        (16.0, band_title_h),
                        move |frame, slot, clip| {
                            let row_ref = Rect::new(slot.x, slot.y - 1.0, slot.w, title_h);
                            let cy = icon_center_y(app, row_ref, size);
                            icons::with_emphasized(true, || {
                                icons::ui(
                                    frame,
                                    crate::icons::UiIcon::Pin,
                                    (slot.right() - 7.0, cy),
                                    12.0,
                                    dim,
                                    clip,
                                );
                            });
                        },
                    ));
                } else {
                    let close_btn =
                        crate::ui::widgets::IconButton::close(PopupHit::RemoveWorkspace(idx))
                            .small()
                            .button_size(20.0)
                            .icon_size(6.5)
                            .visible_on_group_hover("folder-row")
                            .build(ctx);
                    tail = tail.child(close_btn);
                }
                band = band.child(tail);
            } else if workspace_pinned {
                band = band.child(ui::custom(
                    (16.0, band_title_h),
                    move |frame, slot, clip| {
                        let row_ref = Rect::new(slot.x, slot.y - 1.0, slot.w, title_h);
                        let cy = icon_center_y(app, row_ref, size);
                        icons::with_emphasized(true, || {
                            icons::ui(
                                frame,
                                crate::icons::UiIcon::Pin,
                                (slot.right() - 7.0, cy),
                                12.0,
                                dim,
                                clip,
                            );
                        });
                    },
                ));
            }

            let mut row_node = ui::box_()
                .w_full()
                .h(row_h)
                .flex_shrink(0.0)
                .px(ROW_INSET)
                .py(1.0)
                .child(band);
            if remove_idx.is_some() {
                row_node = row_node.group("folder-row");
            }
            row_node
        })
        .flex_1();

    draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);

    if let Some(target_row) = hovered_row.filter(|_| draw_pill) {
        let target = target_row.inset(ROW_INSET, 1.0);
        let key = (card.x.to_bits() as u64) ^ ((card.y.to_bits() as u64) << 20);
        let mut pill = app.motion.popup_pill.get();
        let (py, ph) = pill.step(
            key,
            target.y,
            target.h,
            app.motion_on(plinth_config::Motion::Highlight),
        );
        app.motion.popup_pill.set(pill);
        let pill_bg = if workspace {
            p.popup_ui.controls.ghost.hover.background
        } else {
            p.popup_ui.controls.primary.normal.background
        };
        frame.rect_clipped(
            Rect::new(target.x, py, target.w, ph),
            pill_bg,
            RADIUS_ROW,
            clip,
        );
    }

    let tree: Node<'_, PopupHit> = ui::vstack()
        .w(card.w)
        .h(card.h)
        .py(POPUP_PAD)
        .occlude()
        .child(list);
    ui::render_with_input(frame, basis, card, tree, app.ui_input())
}
