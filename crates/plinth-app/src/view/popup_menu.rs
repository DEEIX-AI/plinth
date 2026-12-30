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
pub(super) const ROW: f32 = 25.0;
/// 标题下面还有一行小字时，一行的高度（逻辑像素）。
const ROW_TALL: f32 = 40.0;
const WORKSPACE_ROW: f32 = 28.0;
const WORKSPACE_PAD_X: f32 = 10.0;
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
pub(super) const ROW_INSET: f32 = 5.0;
/// 选择器面板（字体、主题）左侧统一的勾选列宽与文字起始偏移（逻辑像素）。
const PICKER_LEAD_X: f32 = 26.0;
/// 选择器与常规菜单中左侧勾选标记中心 X 偏移（相对行左缘，逻辑像素）。
const CHECK_CENTER_X: f32 = 15.5;
/// 选择器与常规菜单中左侧勾选标记尺寸（逻辑像素）。
const CHECK_SIZE: f32 = 8.5;
/// 选中底色上的文字颜色和次要文字颜色。
pub(super) fn band_ink(p: &Palette) -> (Color, Color) {
    let ink = p.popup_ui.controls.primary.normal.foreground;
    (ink, ink)
}

#[derive(Clone, Copy)]
struct MenuRowColors {
    bg: Option<Color>,
    ink: Color,
    secondary: Color,
    check: Color,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuRowRole {
    Normal,
    Destructive,
}

#[derive(Clone, Copy)]
struct MenuRowState {
    enabled: bool,
    hovered: bool,
    role: MenuRowRole,
}

/// 遵循 macOS 菜单 HIG：悬停/聚焦行使用强调色（危险操作使用错误色）实心高亮并反白文字与勾选；
/// 常态勾选与正文保持同色，避免蓝色勾选抢占焦点。
fn menu_row_colors(p: &Palette, state: MenuRowState) -> MenuRowColors {
    if !state.enabled {
        return MenuRowColors {
            bg: None,
            ink: p.text_dim,
            secondary: p.text_dim,
            check: p.text_dim,
        };
    }
    let destructive = state.role == MenuRowRole::Destructive;
    if state.hovered {
        if destructive {
            let fg = plinth_theme::ColorPair::on(
                p.error,
                Color::hex(0).alpha(0.0),
                Color::hex(0xFFFFFF),
            )
            .foreground;
            MenuRowColors {
                bg: Some(p.error),
                ink: fg,
                secondary: fg.alpha(0.86),
                check: fg,
            }
        } else {
            let fg = p.popup_ui.controls.primary.normal.foreground;
            MenuRowColors {
                bg: Some(p.accent),
                ink: fg,
                secondary: fg.alpha(0.84),
                check: fg,
            }
        }
    } else if destructive {
        MenuRowColors {
            bg: None,
            ink: p.error,
            secondary: p.text_muted,
            check: p.error,
        }
    } else {
        MenuRowColors {
            bg: None,
            ink: p.text,
            secondary: p.text_muted,
            check: p.text,
        }
    }
}

/// 绘制窗口内的菜单（打开着时），并把各级菜单的位置记回菜单。
pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    popup: &mut crate::app::PopupMenu,
) -> Option<Rect> {
    let workspace =
        app.notebook_menu_open(crate::app::workspace::notebook::SidebarTarget::FolderMenu);
    let target = app.overlays.context_menu.as_ref().map(|m| &m.target);
    let lang_menu = matches!(target, Some(crate::app::MenuTarget::SettingsLanguage));
    let row_base = if workspace { WORKSPACE_ROW } else { ROW };
    let window = app.layout.window;
    let avail_h = (window.h - MARGIN * 2.0).max(64.0);

    if popup.picker_style {
        let mut pill = app.motion.popup_pill.get();
        pill.reset();
        app.motion.popup_pill.set(pill);
        let (hits, caret) = draw_picker(app, frame, popup, window);
        if let Some(level) = popup.levels.get_mut(0) {
            level.hits = hits;
        }
        return caret;
    }

    let level_count = popup.levels.len();
    let mut query_caret = None;
    for l in 0..level_count {
        let search = (l == 0)
            .then_some((
                popup.search_placeholder.as_deref().unwrap_or(""),
                popup.preedit.as_str(),
            ))
            .filter(|(placeholder, pre)| !placeholder.is_empty() || !pre.is_empty());
        let (w, content) = measure(
            app,
            frame,
            &popup.levels[l].rows,
            MeasureOptions {
                row_base,
                search,
                workspace,
                lang_menu,
            },
        );
        let w = if l == 0 { w.max(popup.min_width) } else { w };
        let card_h = if l == 0 {
            popup
                .max_height
                .map_or(content, |max| content.min(max))
                .min(avail_h)
        } else {
            content.min(avail_h)
        };
        let rect = if l == 0 {
            let below_space = (window.bottom() - MARGIN - popup.at.1).max(0.0);
            let above_space = (popup.at.1 - (window.y + MARGIN)).max(0.0);
            let sidebar_new =
                app.notebook_menu_open(crate::app::workspace::notebook::SidebarTarget::NewMenu);
            let anchor_y_offset = if popup.at_checked {
                checked_offset(&popup.levels[0].rows, row_base).unwrap_or(0.0)
            } else if (sidebar_new && popup.at.1 > window.h * 0.5)
                || (workspace && popup.at.1 > window.h * 0.5)
                || (card_h > below_space && above_space > below_space)
            {
                card_h
            } else {
                0.0
            };
            crate::ui::place_at_point(
                window,
                (w, card_h),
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
        level.scroll_viewport_h = rect.h;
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
            LevelOptions {
                topmost: l + 1 == level_count,
                workspace,
                lang_menu,
                entries,
                search,
            },
        );
        level.hits = hits;
        if l == 0
            && matches!(popup.levels[0].rows.first(), Some(PopupRow::Query(_)))
            && let Some(row_rect) = popup.levels[0].row_rects.first().copied()
        {
            let check_col = if workspace {
                WORKSPACE_PAD_X
            } else {
                check_column(&popup.levels[0].rows)
            };
            let icons = if lang_menu {
                0.0
            } else {
                icon_column(&popup.levels[0].rows)
            };
            let lead_w = check_col + icons;
            let text_x = row_rect.x + lead_w;
            let text_rect = Rect::new(
                text_x,
                row_rect.y,
                (row_rect.right() - RIGHT_PAD - text_x).max(0.0),
                ROW.min(row_rect.h - 1.0).max(0.0),
            );
            let placeholder = popup.search_placeholder.as_deref().unwrap_or("");
            query_caret = super::fields::draw_bar_field_sized(
                app,
                frame,
                text_rect,
                &mut popup.query_field,
                placeholder,
                app.window.focused,
                app.fonts.ui,
            );
        }
    }
    query_caret
}

/// 顶部带 macOS Spotlight / `NSSearchField` 风格搜索栏的下拉面板（字体、主题选择器）。
fn draw_picker(
    app: &App,
    frame: &mut Frame<'_>,
    popup: &mut crate::app::PopupMenu,
    window: Rect,
) -> (HitMap<PopupHit>, Option<Rect>) {
    const HEADER_H: f32 = 34.0;
    const GROUP_H: f32 = 22.0;
    const ROW_H: f32 = 26.0;
    const LIST_PAD_Y: f32 = 4.0;
    const ROW_PAD_X: f32 = ROW_INSET;
    const SEP_H: f32 = 9.0;
    const FOOTER_H: f32 = 32.0;

    let font_picker = matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(crate::app::MenuTarget::Font(_))
    );
    let size = app.fonts.ui;
    let small = app.fonts.ui_small;
    let placeholder = popup.search_placeholder.as_deref().unwrap_or("");
    let preedit = popup.preedit.as_str();
    let footer_label = popup.footer_action.clone();
    let installed_fonts = font_picker.then(plinth_render::installed_fonts);

    let Some(level) = popup.levels.first() else {
        return (HitMap::default(), None);
    };
    let mut rows_h = 0.0_f32;
    let mut row_heights = Vec::with_capacity(level.rows.len());
    let mut w = if font_picker {
        popup.min_width.max(248.0)
    } else {
        popup.min_width.max(180.0)
    };
    for (i, row) in level.rows.iter().enumerate() {
        match row {
            PopupRow::Query(q) if i == 0 => {
                row_heights.push(HEADER_H);
                let text = if q.is_empty() && preedit.is_empty() {
                    placeholder
                } else {
                    q.as_str()
                };
                let pre_w = if preedit.is_empty() {
                    0.0
                } else {
                    frame.measure(FontKind::Ui, size, preedit)
                };
                w = w.max(PICKER_LEAD_X + frame.measure(FontKind::Ui, size, text) + pre_w + 28.0);
            }
            PopupRow::Heading(_) => {
                row_heights.push(GROUP_H);
                rows_h += GROUP_H;
            }
            PopupRow::Separator => {
                row_heights.push(SEP_H);
                rows_h += SEP_H;
            }
            PopupRow::Item { label, .. } => {
                row_heights.push(ROW_H);
                rows_h += ROW_H;
                if font_picker {
                    let detail_w = label
                        .detail
                        .as_deref()
                        .filter(|d| !d.is_empty() && *d != label.title)
                        .map_or(0.0, |d| frame.measure(FontKind::Ui, small, d) + 12.0);
                    w = w.max(
                        PICKER_LEAD_X
                            + frame.measure(FontKind::Ui, size, &label.title)
                            + detail_w
                            + 20.0,
                    );
                } else {
                    let tail = if theme_delete_hit(app, row).is_some() {
                        26.0
                    } else {
                        0.0
                    };
                    w = w.max(
                        PICKER_LEAD_X
                            + frame.measure(FontKind::Ui, size, &label.title)
                            + tail
                            + 16.0,
                    );
                }
            }
            _ => {
                row_heights.push(ROW_H);
                rows_h += ROW_H;
            }
        }
    }
    if let Some(footer) = footer_label.as_deref() {
        w = w.max(PICKER_LEAD_X + frame.measure(FontKind::Ui, small, footer) + 26.0);
    }
    w = if font_picker {
        w.clamp(popup.min_width.clamp(248.0, 320.0), 320.0)
    } else {
        w.clamp(180.0, 260.0)
    };

    let items_h = LIST_PAD_Y * 2.0 + rows_h;
    let footer_h = if footer_label.is_some() {
        FOOTER_H
    } else {
        0.0
    };
    let avail_h = (window.h - MARGIN * 2.0).max(96.0);
    let total_h = HEADER_H + items_h + footer_h;
    let card_h = popup
        .max_height
        .map_or(total_h, |max| total_h.min(max))
        .min(avail_h);
    let below_space = (window.bottom() - MARGIN - popup.at.1).max(0.0);
    let above_space = (popup.at.1 - (window.y + MARGIN)).max(0.0);
    let trigger_h = app
        .overlays
        .context_menu
        .as_ref()
        .and_then(|m| App::menu_setting_anchor(&m.target))
        .and_then(|s| app.settings_layout().row(s).map(|r| r.control.h))
        .unwrap_or(0.0);
    if popup.flipped_above_trigger_h.is_none() && card_h > below_space && above_space > below_space
    {
        popup.flipped_above_trigger_h = Some(trigger_h);
    }
    let anchor_y_offset = match popup.flipped_above_trigger_h {
        Some(th) => card_h + th + 8.0,
        None => 0.0,
    };
    let rect = crate::ui::place_at_point(
        window,
        (w, card_h),
        crate::ui::PointPlacement {
            point: popup.at,
            margin: MARGIN,
            right_aligned: popup.right_aligned,
            anchor_y_offset,
        },
    );
    let search_rect = Rect::new(rect.x, rect.y, rect.w, HEADER_H);
    let list_y = search_rect.bottom();
    let list_bottom = rect.bottom() - footer_h;
    let list_clip = Rect::new(rect.x, list_y, rect.w, (list_bottom - list_y).max(0.0));
    let max_scroll = (items_h - list_clip.h).max(0.0);

    let reveal_initial_hover = popup.reveal_initial_hover;
    popup.reveal_initial_hover = false;
    let level = match popup.levels.get_mut(0) {
        Some(level) => level,
        None => return (HitMap::default(), None),
    };
    let query_field = &mut popup.query_field;
    if reveal_initial_hover && let Some(target_idx) = level.hover.filter(|&i| i > 0) {
        let mut offset = LIST_PAD_Y;
        for &h in row_heights.iter().take(target_idx).skip(1) {
            offset += h;
        }
        let target_h = row_heights.get(target_idx).copied().unwrap_or(ROW_H);
        level.scroll = (offset + target_h * 0.5 - list_clip.h * 0.5).clamp(0.0, max_scroll);
    }
    level.rect = rect;
    level.content = items_h;
    level.scroll_viewport_h = list_clip.h;
    level.list_clip = list_clip;
    level.scroll = level.scroll.clamp(0.0, max_scroll);
    let mut top = list_clip.y + LIST_PAD_Y - drawn_scroll(level.scroll);
    level.row_rects = row_heights
        .iter()
        .enumerate()
        .map(|(i, &h)| {
            if i == 0 {
                search_rect
            } else {
                let r = Rect::new(rect.x, top, rect.w, h);
                top += h;
                r
            }
        })
        .collect();

    let p = &app.palette;
    let mut hits = HitMap::default();
    let card_radius = p.nested_radius(p.popup_ui.row_radius, ROW_PAD_X);
    draw_card(frame, p, rect, card_radius, p.popup_bg);

    let caret_rect = draw_picker_search_header(
        app,
        frame,
        (rect, search_rect),
        level,
        query_field,
        (placeholder, size),
        &mut hits,
    );

    frame.rect_clipped(
        Rect::new(rect.x, (list_y - 1.0).round(), rect.w, 1.0),
        p.separator,
        0.0,
        rect,
    );

    // 列表区域（仅绘制可见行，字体选择器零 measure_family，统一左侧勾选列与强调色高亮）。
    let row_right_inset = ROW_PAD_X + if max_scroll > 0.0 { 4.0 } else { 0.0 };
    let list_ctx = PickerListCtx {
        rect,
        list_clip,
        size,
        small,
        max_scroll,
        row_right_inset,
        font_picker,
        installed_fonts: installed_fonts.as_deref(),
    };
    draw_picker_rows(app, frame, level, &list_ctx, &mut hits);

    // 底部操作行（例如「高级设置…」），右侧附 `›` 指示跳转二级设置页。
    if let Some(footer_text) = footer_label.as_deref() {
        let hovered = level.hovered_hit == Some(PopupHit::FooterAction);
        draw_picker_footer(
            app,
            frame,
            rect,
            footer_text,
            PickerFooterStyle {
                height: FOOTER_H,
                row_pad_x: ROW_PAD_X,
                text_x: PICKER_LEAD_X,
                radius: p.popup_ui.row_radius,
                hovered,
            },
            &mut hits,
        );
    }

    (hits, Some(caret_rect))
}

/// 绘制 Picker 顶部 macOS Spotlight / `NSSearchField` 风格搜索栏（前置放大镜、实心小圆叉清除按钮）。
fn draw_picker_search_header(
    app: &App,
    frame: &mut Frame<'_>,
    (rect, search_rect): (Rect, Rect),
    level: &PopupLevel,
    query_field: &mut TextField,
    (placeholder, size): (&str, f32),
    hits: &mut HitMap<PopupHit>,
) -> Rect {
    let p = &app.palette;
    icons::search(
        frame,
        (search_rect.x + 15.0, center(search_rect).1),
        0.78,
        p.text_muted,
        rect,
    );
    let clear_rect = (!query_field.text().is_empty()).then(|| {
        Rect::new(
            search_rect.right() - 26.0,
            search_rect.y + (search_rect.h - 20.0) * 0.5,
            20.0,
            20.0,
        )
    });
    if let Some(clear) = clear_rect {
        let hovered = level.hovered_hit == Some(PopupHit::ClearSearch);
        let disc = Rect::new(clear.x + 3.0, clear.y + 3.0, 14.0, 14.0);
        frame.rect_clipped(
            disc,
            p.text_muted.alpha(if hovered { 0.34 } else { 0.20 }),
            7.0,
            rect,
        );
        let icon_color = if hovered { p.text } else { p.popup_bg };
        icons::close(frame, center(disc), 6.0, icon_color, rect);
        hits.push(clear, PopupHit::ClearSearch);
    }

    let search_text_x = search_rect.x + PICKER_LEAD_X;
    let search_right = clear_rect.map_or(search_rect.right() - 10.0, |r| r.x - 4.0);
    let search_clip = Rect::new(
        search_text_x,
        search_rect.y,
        (search_right - search_text_x).max(0.0),
        search_rect.h,
    );
    let caret = super::fields::draw_bar_field_sized(
        app,
        frame,
        search_clip,
        query_field,
        placeholder,
        app.window.focused,
        size,
    );
    caret.unwrap_or_else(|| {
        let caret_h = (size + 2.0).min(search_rect.h - 12.0).max(12.0);
        Rect::new(
            search_text_x,
            search_rect.y + (search_rect.h - caret_h) / 2.0,
            1.5,
            caret_h,
        )
    })
}

struct PickerListCtx<'a> {
    rect: Rect,
    list_clip: Rect,
    size: f32,
    small: f32,
    max_scroll: f32,
    row_right_inset: f32,
    font_picker: bool,
    installed_fonts: Option<&'a [plinth_render::FontFamily]>,
}

fn draw_picker_rows(
    app: &App,
    frame: &mut Frame<'_>,
    level: &PopupLevel,
    ctx: &PickerListCtx<'_>,
    hits: &mut HitMap<PopupHit>,
) {
    const ROW_PAD_X: f32 = ROW_INSET;
    let p = &app.palette;
    let row_radius = p.popup_ui.row_radius;
    let list_clip = ctx.list_clip;
    let size = ctx.size;
    let small = ctx.small;
    let text_metrics = frame.metrics(FontKind::Ui, size);
    let heading_color =
        plinth_theme::ColorPair::on(p.popup_bg, Color::hex(0).alpha(0.0), p.text_muted).foreground;
    let visible_deletes: Vec<(usize, PopupHit)> = if ctx.font_picker {
        Vec::new()
    } else {
        (1..level.rows.len())
            .filter_map(|i| {
                let row_rect = level.row_rects[i];
                if row_rect.bottom() < list_clip.y || row_rect.y > list_clip.bottom() {
                    return None;
                }
                theme_delete_hit(app, &level.rows[i]).map(|hit| (i, hit))
            })
            .collect()
    };
    let _ = ctx.rect;
    frame.within(list_clip, |frame| {
        for i in 1..level.rows.len() {
            let row_rect = level.row_rects[i];
            if row_rect.bottom() < list_clip.y || row_rect.y > list_clip.bottom() {
                continue;
            }
            match &level.rows[i] {
                PopupRow::Heading(label) => {
                    let text_x = row_rect.x + PICKER_LEAD_X;
                    let room = (row_rect.w - PICKER_LEAD_X - 12.0).max(0.0);
                    let clip = Rect::new(text_x, row_rect.y, room, row_rect.h).intersect(list_clip);
                    let shown = truncate_end(frame, label, small, room);
                    let shifted = Rect::new(
                        row_rect.x,
                        row_rect.y + 3.0,
                        row_rect.w,
                        (row_rect.h - 3.0).max(0.0),
                    );
                    ui_text_small(frame, app, text_x, shifted, &shown, heading_color, clip);
                }
                PopupRow::Separator => {
                    let line_y = (row_rect.y + row_rect.h * 0.5).round();
                    let pad = ROW_PAD_X + 7.0;
                    frame.rect_clipped(
                        Rect::new(
                            row_rect.x + pad,
                            line_y,
                            (row_rect.w - pad * 2.0).max(0.0),
                            1.0,
                        ),
                        p.separator,
                        0.0,
                        list_clip,
                    );
                }
                PopupRow::Item {
                    label,
                    enabled,
                    checked,
                    preview_font,
                    destructive,
                    ..
                } => {
                    let pill = Rect::new(
                        row_rect.x + ROW_PAD_X,
                        row_rect.y + 1.0,
                        (row_rect.w - ROW_PAD_X - ctx.row_right_inset).max(0.0),
                        (row_rect.h - 2.0).max(0.0),
                    );
                    let hovered = level.hover == Some(i);
                    let colors = menu_row_colors(
                        p,
                        MenuRowState {
                            enabled: *enabled,
                            hovered,
                            role: if *destructive {
                                MenuRowRole::Destructive
                            } else {
                                MenuRowRole::Normal
                            },
                        },
                    );
                    if let Some(bg) = colors.bg {
                        frame.rect_clipped(pill, bg, row_radius, list_clip);
                    }
                    if *checked {
                        icons::check(
                            frame,
                            (row_rect.x + CHECK_CENTER_X, center(row_rect).1),
                            CHECK_SIZE,
                            colors.check,
                            list_clip,
                        );
                    }

                    let mut right_edge = pill.right() - 8.0;

                    if let Some(&(_, hit)) = visible_deletes.iter().find(|(idx, _)| *idx == i) {
                        let slot = Rect::new(
                            pill.right() - 23.0,
                            pill.y + (pill.h - 22.0) * 0.5,
                            22.0,
                            22.0,
                        );
                        let hot = level.hovered_hit == Some(hit);
                        let icon_color = if hot || hovered {
                            colors.ink
                        } else {
                            p.text_muted.alpha(0.55)
                        };
                        if hot {
                            frame.rect_clipped(
                                slot.inset(1.0, 1.0),
                                colors.ink.alpha(0.18),
                                4.0,
                                list_clip,
                            );
                        }
                        icons::trash(frame, center(slot), icon_color, list_clip);
                        hits.push(slot, hit);
                        right_edge = slot.x - 4.0;
                    } else if ctx.font_picker
                        && let Some(detail) = label
                            .detail
                            .as_deref()
                            .filter(|d| !d.is_empty() && *d != label.title)
                    {
                        let detail_max = 88.0_f32.min((row_rect.w * 0.34).max(32.0));
                        let detail_shown = truncate_end(frame, detail, small, detail_max);
                        let detail_w = frame.measure(FontKind::Ui, small, &detail_shown);
                        let detail_x =
                            (right_edge - detail_w).max(row_rect.x + PICKER_LEAD_X + 72.0);
                        ui_text_small(
                            frame,
                            app,
                            detail_x,
                            row_rect,
                            &detail_shown,
                            colors.secondary,
                            list_clip,
                        );
                        right_edge = detail_x - 8.0;
                    }

                    let title_x = row_rect.x + PICKER_LEAD_X;
                    let room = (right_edge - title_x).max(0.0);
                    let text_clip =
                        Rect::new(title_x, row_rect.y, room, row_rect.h).intersect(list_clip);
                    if let Some(family) = ctx
                        .font_picker
                        .then_some(*preview_font)
                        .flatten()
                        .and_then(|idx| ctx.installed_fonts.and_then(|list| list.get(idx)))
                    {
                        let shown = truncate_end(frame, &label.title, size, room);
                        let baseline =
                            baseline_in(row_rect, text_metrics.ascent, text_metrics.descent);
                        frame.text_family(
                            &family.name,
                            size,
                            title_x,
                            baseline,
                            &shown,
                            colors.ink,
                            text_clip,
                        );
                    } else {
                        let shown = truncate_end(frame, &label.title, size, room);
                        ui_text(frame, app, title_x, row_rect, &shown, colors.ink, text_clip);
                    }
                }
                PopupRow::MoreToggle {
                    label, expanded, ..
                } => {
                    let pill = Rect::new(
                        row_rect.x + ROW_PAD_X,
                        row_rect.y + 1.0,
                        (row_rect.w - ROW_PAD_X - ctx.row_right_inset).max(0.0),
                        (row_rect.h - 2.0).max(0.0),
                    );
                    let hovered = level.hover == Some(i);
                    let colors = menu_row_colors(
                        p,
                        MenuRowState {
                            enabled: true,
                            hovered,
                            role: MenuRowRole::Normal,
                        },
                    );
                    if let Some(bg) = colors.bg {
                        frame.rect_clipped(pill, bg, row_radius, list_clip);
                    }
                    let color = if hovered { colors.ink } else { p.text_muted };
                    let text_x = row_rect.x + PICKER_LEAD_X;
                    let room = (pill.right() - 26.0 - text_x).max(0.0);
                    let text_clip =
                        Rect::new(text_x, row_rect.y, room, row_rect.h).intersect(list_clip);
                    let shown = truncate_end(frame, label, small, room);
                    ui_text_small(frame, app, text_x, row_rect, &shown, color, text_clip);
                    let chevron = Rect::new(
                        pill.right() - 20.0,
                        row_rect.y + (row_rect.h - 14.0) * 0.5,
                        14.0,
                        14.0,
                    );
                    icons::chevron(
                        frame,
                        center(chevron),
                        7.0,
                        if *expanded {
                            Direction::Up
                        } else {
                            Direction::Down
                        },
                        color,
                        list_clip,
                    );
                }
                _ => {}
            }
        }
        if let Some(mut thumb) =
            crate::layout::settings_thumb(list_clip, level.scroll, ctx.max_scroll)
        {
            thumb.w = 3.0;
            thumb.x = list_clip.right() - 5.0;
            frame.rounded(thumb, p.scrollbar, 1.5);
        }
    });
}

struct PickerFooterStyle {
    height: f32,
    row_pad_x: f32,
    text_x: f32,
    radius: f32,
    hovered: bool,
}

fn draw_picker_footer(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    footer_text: &str,
    style: PickerFooterStyle,
    hits: &mut HitMap<PopupHit>,
) {
    let p = &app.palette;
    let sep_y = (rect.bottom() - style.height).round();
    frame.rect_clipped(
        Rect::new(rect.x, sep_y, rect.w, 1.0),
        p.separator,
        0.0,
        rect,
    );
    let footer_rect = Rect::new(
        rect.x + style.row_pad_x,
        rect.bottom() - style.height + 3.0,
        (rect.w - style.row_pad_x * 2.0).max(0.0),
        style.height - 6.0,
    );
    let colors = menu_row_colors(
        p,
        MenuRowState {
            enabled: true,
            hovered: style.hovered,
            role: MenuRowRole::Normal,
        },
    );
    if let Some(bg) = colors.bg {
        frame.rect_clipped(footer_rect, bg, style.radius, rect);
    }
    let label_color = if style.hovered {
        colors.ink
    } else {
        p.text_muted
    };
    let room = (footer_rect.right() - 20.0 - (rect.x + style.text_x)).max(0.0);
    let clip = Rect::new(rect.x + style.text_x, footer_rect.y, room, footer_rect.h);
    let shown = truncate_end(frame, footer_text, app.fonts.ui_small, room);
    ui_text_small(
        frame,
        app,
        rect.x + style.text_x,
        footer_rect,
        &shown,
        label_color,
        clip,
    );
    icons::chevron(
        frame,
        (footer_rect.right() - 10.0, center(footer_rect).1),
        6.0,
        Direction::Right,
        if style.hovered {
            colors.ink
        } else {
            p.text_dim
        },
        rect,
    );
    hits.push(footer_rect, PopupHit::FooterAction);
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
        && app.theme.registry.is_user_theme_index(i)
    {
        return Some(PopupHit::RemoveTheme(i));
    }
    None
}

struct MeasureOptions<'a> {
    row_base: f32,
    search: Option<(&'a str, &'a str)>,
    workspace: bool,
    lang_menu: bool,
}

/// 一级菜单需要的宽度和内容高度（逻辑像素）。
fn measure(
    app: &App,
    frame: &mut Frame<'_>,
    rows: &[PopupRow],
    options: MeasureOptions<'_>,
) -> (f32, f32) {
    let MeasureOptions {
        row_base,
        search,
        workspace,
        lang_menu,
    } = options;
    let size = app.fonts.ui;
    let small = app.fonts.ui_small;
    let detail_col = detail_title_column(frame, rows, size);
    let mut w: f32 = 0.0;
    let mut h = 2.0 * POPUP_PAD;
    let check_col = if workspace {
        WORKSPACE_PAD_X
    } else {
        check_column(rows)
    };
    let right_pad = if workspace {
        WORKSPACE_PAD_X
    } else {
        RIGHT_PAD
    };
    let lead = check_col + if lang_menu { 0.0 } else { icon_column(rows) };
    for row in rows {
        h += row_height(row, row_base);
        let text = match row {
            PopupRow::Separator => continue,
            PopupRow::Heading(text) => frame.measure(FontKind::Ui, small, text),
            PopupRow::Item {
                label,
                icon,
                key,
                checked,
                ..
            } => {
                let key = if workspace || key.is_empty() {
                    0.0
                } else {
                    KEY_GAP + frame.measure(FontKind::Ui, small, key)
                };
                let tail = if theme_delete_hit(app, row).is_some() {
                    24.0
                } else if (lang_menu
                    && matches!(icon, Some(MenuIcon::Anchor(crate::icons::UiIcon::Download))))
                    || (workspace && (*checked || matches!(icon, Some(MenuIcon::Workspace { .. }))))
                {
                    22.0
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
            PopupRow::MoreToggle { label, .. } => {
                frame.measure(FontKind::Ui, small, label) + KEY_GAP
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
            PopupRow::TextWidth(_) => {
                let title_w = frame.measure(FontKind::Ui, size, plinth_i18n::t!("menu-text-width"));
                let labels = crate::layout::Setting::ContentWidth
                    .segmented_labels()
                    .unwrap_or(&[]);
                let medium = Faux {
                    bold: false,
                    italic: false,
                    weight: Some(500),
                };
                let segs_w: f32 = labels
                    .iter()
                    .map(|l| frame.measure_faux(FontKind::Ui, medium, small, l()) + 14.0)
                    .sum::<f32>()
                    + labels.len().saturating_sub(1) as f32 * 2.0
                    + 4.0;
                title_w + 14.0 + segs_w
            }
        };
        w = w.max(lead + text + right_pad);
    }
    let has_text_width = rows.iter().any(|r| matches!(r, PopupRow::TextWidth(_)));
    let (min_w, max_w) = if search.is_some() {
        WIDTH
    } else if workspace {
        let cap = if app.layout.sidebar.w > 0.0 {
            (app.layout.sidebar.w - 16.0).clamp(184.0, 224.0)
        } else {
            216.0
        };
        (168.0, cap)
    } else if has_text_width {
        (136.0, 368.0)
    } else {
        (136.0, 260.0)
    };
    (w.clamp(min_w, max_w), h)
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

/// 打勾那一列的宽度：菜单中存在勾选行或搜索行时预留 [`CHECK_COLUMN`]，否则收敛为左内边距。
fn check_column(rows: &[PopupRow]) -> f32 {
    let any = rows.iter().any(|row| {
        matches!(
            row,
            PopupRow::Query(_)
                | PopupRow::Item { checked: true, .. }
                | PopupRow::Submenu { checked: true, .. }
                | PopupRow::Entry { checked: true, .. }
        )
    });
    if any { CHECK_COLUMN } else { 12.0 }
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
        PopupRow::TextWidth(_) => 32.0,
        PopupRow::Item { label, .. } if label.subtitle.is_some() => ROW_TALL,
        _ => row_base,
    }
}

/// 打勾的那一行的中线离菜单顶边的距离；没有打勾的行时为 `None`。
fn checked_offset(rows: &[PopupRow], row_base: f32) -> Option<f32> {
    let mut top = POPUP_PAD;
    for row in rows {
        if matches!(
            row,
            PopupRow::Item { checked: true, .. } | PopupRow::Entry { checked: true, .. }
        ) {
            return Some(top + row_height(row, row_base) / 2.0);
        }
        top += row_height(row, row_base);
    }
    None
}

struct LevelOptions<'a> {
    topmost: bool,
    workspace: bool,
    lang_menu: bool,
    entries: &'a [MenuEntry],
    search: Option<(&'a str, &'a str)>,
}

/// 使用 [`crate::ui`] 声明式布局绘制一级菜单：卡片、可见行切片、悬停底色、勾、文字、快捷键和子菜单箭头。
fn draw_level(
    app: &App,
    frame: &mut Frame<'_>,
    level: &PopupLevel,
    options: LevelOptions<'_>,
) -> HitMap<PopupHit> {
    let LevelOptions {
        topmost,
        workspace,
        lang_menu,
        entries,
        search,
    } = options;
    let p = &app.palette;
    let theme = p.cpui_theme();
    let ctx = app.ui_ctx(theme);
    let card = level.rect;
    let clip = card.inset(0.0, POPUP_PAD);
    let check_col = if workspace {
        WORKSPACE_PAD_X
    } else {
        check_column(&level.rows)
    };
    let icons = if lang_menu {
        0.0
    } else {
        icon_column(&level.rows)
    };
    let (size, small) = (app.fonts.ui, app.fonts.ui_small);
    let detail_col = detail_title_column(frame, &level.rows, size);
    let basis = ctx.basis;
    if topmost {
        let mut pill = app.motion.popup_pill.get();
        pill.reset();
        app.motion.popup_pill.set(pill);
    }

    let list =
        ui::VisibleWindow::from_rects(&level.row_rects, clip)
            .build(|i| {
                let row = &level.rows[i];
                let row_h = level.row_rects[i].h;
                let right_pad = if workspace {
                    WORKSPACE_PAD_X
                } else {
                    RIGHT_PAD
                };
                if let Some(node) = build_special_level_row(
                    app,
                    level,
                    i,
                    SpecialRowSpec {
                        row,
                        row_h,
                        lead_w: check_col + icons,
                        right_pad,
                        size,
                        small,
                        search,
                    },
                ) {
                    return node;
                }
                let (
                    title,
                    detail,
                    subtitle,
                    icon,
                    checked,
                    enabled,
                    destructive,
                    key,
                    submenu,
                    tag,
                ) = {
                    let parts = resolve_level_item(app, row, workspace);
                    (
                        parts.title,
                        parts.detail,
                        parts.subtitle,
                        parts.icon,
                        parts.checked,
                        parts.enabled,
                        parts.destructive,
                        parts.key,
                        parts.submenu,
                        parts.tag,
                    )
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
                let colors = menu_row_colors(
                    p,
                    MenuRowState {
                        enabled,
                        hovered,
                        role: if destructive {
                            MenuRowRole::Destructive
                        } else {
                            MenuRowRole::Normal
                        },
                    },
                );
                let (ink, dim, check_color) = (colors.ink, colors.secondary, colors.check);
                let title_h = if workspace { WORKSPACE_ROW } else { ROW };
                let tail_download = lang_menu
                    && matches!(icon, Some(MenuIcon::Anchor(crate::icons::UiIcon::Download)));
                let leading_icon = if tail_download { None } else { icon };
                let lead_w = check_col + icons;
                let right_pad = if workspace {
                    WORKSPACE_PAD_X
                } else {
                    RIGHT_PAD
                };
                let workspace_check = workspace && checked;
                let mut room = card.w - lead_w - right_pad;
                if !key.is_empty() {
                    let w = frame.measure(FontKind::Ui, small, key);
                    room -= w + KEY_GAP / 2.0;
                }
                if submenu {
                    room -= KEY_GAP / 2.0;
                }
                let workspace_pinned =
                    matches!(icon, Some(MenuIcon::Workspace { pinned: true, .. }));
                if remove_idx.is_some() || delete.is_some() {
                    room -= 24.0;
                } else if tail_download || workspace_check {
                    room -= 22.0;
                } else if workspace_pinned {
                    room -= 18.0;
                }
                let shown_title = truncate_end(frame, title, size, room.max(0.0)).into_owned();
                let shown_subtitle =
                    subtitle.map(|sub| truncate_end(frame, sub, small, room.max(0.0)).into_owned());

                let band_title_h = (title_h - 2.0).max(0.0);
                let lead_slot = build_level_lead_slot(
                    app,
                    LevelLeadSpec {
                        lead_w,
                        band_title_h,
                        title_h,
                        check_col,
                        size,
                        checked,
                        left_check: checked && !workspace,
                        hovered,
                        enabled,
                        destructive,
                        ink,
                        check_color,
                        leading_icon,
                    },
                );

                let text_col = build_level_text_col(
                    frame,
                    LevelTextColSpec {
                        title,
                        detail,
                        shown_title,
                        shown_subtitle,
                        detail_col,
                        room,
                        size,
                        small,
                        ink,
                        dim,
                    },
                );

                let mut band = ui::hstack()
                    .w_full()
                    .h_full()
                    .pr((right_pad - ROW_INSET).max(0.0))
                    .rounded(p.popup_ui.row_radius)
                    .child(lead_slot)
                    .child(text_col);
                if let Some(bg) = colors.bg {
                    band = band.bg(bg);
                } else if workspace_check {
                    band = band.bg(p.text.alpha(0.045));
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
                    let chev_color = if hovered && enabled { ink } else { p.text_dim };
                    band = band.child(ui::custom((8.0, band_title_h), move |frame, slot, clip| {
                        let row_ref = Rect::new(slot.x, slot.y - 1.0, slot.w, title_h);
                        let cy = icon_center_y(app, row_ref, size);
                        icons::chevron(
                            frame,
                            (slot.right() - 3.0, cy),
                            6.0,
                            Direction::Right,
                            chev_color,
                            clip,
                        );
                    }));
                }
                band = append_level_trailing(
                    app,
                    ctx,
                    band,
                    LevelTrailingSpec {
                        level,
                        delete,
                        remove_idx,
                        tail_download,
                        workspace_check,
                        workspace_pinned,
                        hovered,
                        band_title_h,
                        title_h,
                        size,
                        ink,
                        dim,
                        check_color,
                    },
                );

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

    draw_card(
        frame,
        p,
        card,
        p.nested_radius(p.popup_ui.row_radius, ROW_INSET),
        p.popup_bg,
    );

    let tree: Node<'_, PopupHit> = ui::vstack()
        .w(card.w)
        .h(card.h)
        .py(POPUP_PAD)
        .occlude()
        .child(list);
    let hits = ui::render_with_input(frame, basis, card, tree, app.ui_input());
    if level.content > card.h {
        let max_scroll = (level.content - card.h).max(0.0);
        if let Some(thumb) = crate::layout::settings_thumb(clip, level.scroll, max_scroll) {
            frame.rounded(thumb, p.scrollbar, 2.0);
        }
    }
    hits
}

#[derive(Clone, Copy)]
struct SpecialRowSpec<'a> {
    row: &'a PopupRow,
    row_h: f32,
    lead_w: f32,
    right_pad: f32,
    size: f32,
    small: f32,
    search: Option<(&'a str, &'a str)>,
}

#[derive(Clone, Copy)]
struct TextWidthRowSpec {
    index: usize,
    enabled: bool,
    row_h: f32,
    lead_w: f32,
    right_pad: f32,
    size: f32,
    small: f32,
}

fn build_special_level_row<'a>(
    app: &'a App,
    level: &'a PopupLevel,
    index: usize,
    spec: SpecialRowSpec<'a>,
) -> Option<Node<'a, PopupHit>> {
    let p = &app.palette;
    match spec.row {
        PopupRow::Heading(label) => Some(
            ui::hstack()
                .w_full()
                .h(spec.row_h)
                .flex_shrink(0.0)
                .pl(spec.lead_w.max(12.0))
                .items_center()
                .child(
                    ui::text(label.as_str())
                        .text_size(spec.small)
                        .color(p.text_muted)
                        .faux(Faux {
                            bold: false,
                            italic: false,
                            weight: Some(500),
                        })
                        .flex_shrink(0.0),
                ),
        ),
        PopupRow::Separator => Some(
            ui::box_()
                .w_full()
                .h(spec.row_h)
                .flex_shrink(0.0)
                .px(ROW_INSET + 7.0)
                .justify_center()
                .child(ui::divider(p.separator)),
        ),
        PopupRow::Query(query) => Some(build_level_query_row(
            app,
            query,
            spec.search,
            (spec.lead_w, spec.row_h, spec.size),
        )),
        PopupRow::TextWidth(enabled) => Some(build_text_width_row(
            app,
            level,
            TextWidthRowSpec {
                index,
                enabled: *enabled,
                row_h: spec.row_h,
                lead_w: spec.lead_w,
                right_pad: spec.right_pad,
                size: spec.size,
                small: spec.small,
            },
        )),
        _ => None,
    }
}

fn build_text_width_row(
    app: &App,
    level: &PopupLevel,
    spec: TextWidthRowSpec,
) -> Node<'static, PopupHit> {
    let TextWidthRowSpec {
        index,
        enabled,
        row_h,
        lead_w,
        right_pad,
        size,
        small,
    } = spec;
    let p = &app.palette;
    let hovered = enabled && level.hover == Some(index);
    let active_idx = app.segmented_index(crate::layout::Setting::ContentWidth);
    let labels = crate::layout::Setting::ContentWidth
        .segmented_labels()
        .unwrap_or(&[]);
    let track_bg = p.text.alpha(if p.dark {
        if enabled { 0.08 } else { 0.04 }
    } else if enabled {
        0.055
    } else {
        0.03
    });
    let active_bg = if p.dark {
        p.text.alpha(if enabled { 0.18 } else { 0.09 })
    } else {
        Color::hex(0xffffff).alpha(if enabled { 1.0 } else { 0.55 })
    };
    let inactive_ink =
        plinth_theme::ColorPair::on(p.popup_bg, Color::hex(0).alpha(0.0), p.text_muted).foreground;
    let seg_radius = (p.popup_ui.row_radius - 1.5).max(3.0);

    let mut capsule = ui::hstack()
        .h(22.0)
        .p(2.0)
        .gap(2.0)
        .items_center()
        .rounded(p.popup_ui.row_radius)
        .bg(track_bg)
        .flex_shrink(0.0);
    for (seg_idx, choice) in plinth_config::TextWidth::ALL.into_iter().enumerate() {
        let label = labels.get(seg_idx).map_or("", |f| f());
        let selected = seg_idx == active_idx;
        let seg_hovered = enabled && level.hovered_hit == Some(PopupHit::TextWidth(choice));
        let mut seg = ui::hstack()
            .h_full()
            .px(7.0)
            .items_center()
            .justify_center()
            .rounded(seg_radius);
        if enabled {
            seg = seg.hit(PopupHit::TextWidth(choice));
        }
        if selected {
            seg = seg.bg(active_bg);
        } else if seg_hovered {
            seg = seg.bg(p.popup_ui.controls.ghost.hover.background);
        }
        let color = if !enabled {
            p.text_dim
        } else if selected || seg_hovered {
            p.text
        } else {
            inactive_ink
        };
        let mut text = ui::text(label)
            .text_size(small)
            .color(color)
            .flex_shrink(0.0);
        if selected {
            text = text.faux(Faux {
                bold: false,
                italic: false,
                weight: Some(500),
            });
        }
        capsule = capsule.child(seg.child(text));
    }

    let mut band = ui::hstack()
        .w_full()
        .h_full()
        .pr((right_pad - ROW_INSET).max(0.0))
        .items_center()
        .rounded(p.popup_ui.row_radius)
        .child(
            ui::box_()
                .w((lead_w - ROW_INSET).max(0.0))
                .h_full()
                .flex_shrink(0.0),
        )
        .child(
            ui::text(plinth_i18n::t!("menu-text-width"))
                .text_size(size)
                .color(if enabled { p.text } else { p.text_dim })
                .flex_shrink(0.0),
        )
        .child(ui::box_().min_w(12.0).flex_1())
        .child(capsule);
    if hovered {
        band = band.bg(p.popup_ui.controls.ghost.hover.background);
    }
    ui::box_()
        .w_full()
        .h(row_h)
        .flex_shrink(0.0)
        .px(ROW_INSET)
        .py(1.0)
        .child(band)
}

struct LevelRowParts<'a> {
    title: &'a str,
    detail: Option<&'a str>,
    subtitle: Option<&'a str>,
    icon: Option<MenuIcon>,
    checked: bool,
    enabled: bool,
    destructive: bool,
    key: &'a str,
    submenu: bool,
    tag: Option<isize>,
}

fn resolve_level_item<'a>(app: &App, row: &'a PopupRow, workspace: bool) -> LevelRowParts<'a> {
    match row {
        PopupRow::Item {
            label,
            icon,
            key,
            enabled,
            checked,
            tag,
            destructive,
            ..
        } => LevelRowParts {
            title: label.title.as_str(),
            detail: label.detail.as_deref().filter(|_| label.subtitle.is_none()),
            subtitle: label.subtitle.as_deref(),
            icon: *icon,
            checked: *checked,
            enabled: *enabled,
            destructive: *destructive,
            key: if workspace { "" } else { key.as_str() },
            submenu: false,
            tag: Some(*tag),
        },
        PopupRow::Submenu {
            label,
            icon,
            checked,
            ..
        } => LevelRowParts {
            title: label.title.as_str(),
            detail: None,
            subtitle: None,
            icon: *icon,
            checked: *checked,
            enabled: true,
            destructive: false,
            key: "",
            submenu: true,
            tag: None,
        },
        PopupRow::Entry {
            name, dir, checked, ..
        } => {
            let icon = app.show_file_icons().then(|| {
                if *dir {
                    MenuIcon::Folder
                } else {
                    let (glyph, colors) = crate::theme::file_kind(name);
                    MenuIcon::File(glyph, colors)
                }
            });
            LevelRowParts {
                title: name.as_str(),
                detail: None,
                subtitle: None,
                icon,
                checked: *checked,
                enabled: true,
                destructive: false,
                key: "",
                submenu: *dir,
                tag: None,
            }
        }
        _ => unreachable!("heading, separator, and query handled before resolve_level_item"),
    }
}

fn build_level_query_row<'a>(
    app: &'a App,
    _query: &'a str,
    _search: Option<(&'a str, &'a str)>,
    (lead_w, row_h, size): (f32, f32, f32),
) -> Node<'a, PopupHit> {
    let p = &app.palette;
    // 键入的文字：搜索图标放在打勾的一列，输入框由 draw_bar_field_sized 覆盖绘制，下面一条分隔线。
    let search_slot = ui::custom(
        (lead_w, ROW.min(row_h - 1.0).max(0.0)),
        move |frame, slot, clip| {
            let cy = icon_center_y(app, slot, size);
            icons::search(frame, (slot.x + 13.0, cy), 0.75, p.text_muted, clip);
        },
    );
    let input_row = ui::hstack()
        .w_full()
        .flex_1()
        .items_center()
        .child(search_slot);
    ui::vstack()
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
        )
}

struct LevelLeadSpec {
    lead_w: f32,
    band_title_h: f32,
    title_h: f32,
    check_col: f32,
    size: f32,
    checked: bool,
    left_check: bool,
    hovered: bool,
    enabled: bool,
    destructive: bool,
    ink: Color,
    check_color: Color,
    leading_icon: Option<MenuIcon>,
}

fn build_level_lead_slot<'a>(app: &'a App, spec: LevelLeadSpec) -> Node<'a, PopupHit> {
    let p = &app.palette;
    let (muted_color, dim_color) = (p.text_muted, p.text_dim);
    ui::custom(
        ((spec.lead_w - ROW_INSET).max(0.0), spec.band_title_h),
        move |frame, slot, clip| {
            let row_ref = Rect::new(slot.x - ROW_INSET, slot.y - 1.0, slot.w, spec.title_h);
            let cy = icon_center_y(app, row_ref, spec.size);
            if spec.left_check {
                icons::check(
                    frame,
                    (row_ref.x + CHECK_CENTER_X, cy),
                    CHECK_SIZE,
                    spec.check_color,
                    clip,
                );
            }
            if let Some(icon) = spec.leading_icon {
                let (w, h) = icon.size();
                let x = spec.check_col + (ICON_COLUMN - 6.0 - w) / 2.0;
                let at = (row_ref.x + x, cy - h / 2.0);
                icons::with_emphasized(spec.hovered || spec.checked, || {
                    if let MenuIcon::Anchor(icon) = icon {
                        let color = if spec.hovered || (spec.enabled && spec.destructive) {
                            spec.ink
                        } else if spec.enabled {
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
                        let color = if spec.hovered {
                            spec.ink
                        } else if spec.enabled {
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
    )
}

struct LevelTrailingSpec<'a> {
    level: &'a PopupLevel,
    delete: Option<PopupHit>,
    remove_idx: Option<usize>,
    tail_download: bool,
    workspace_check: bool,
    workspace_pinned: bool,
    hovered: bool,
    band_title_h: f32,
    title_h: f32,
    size: f32,
    ink: Color,
    dim: Color,
    check_color: Color,
}

struct LevelTextColSpec<'a> {
    title: &'a str,
    detail: Option<&'a str>,
    shown_title: String,
    shown_subtitle: Option<String>,
    detail_col: f32,
    room: f32,
    size: f32,
    small: f32,
    ink: Color,
    dim: Color,
}

fn build_level_text_col<'a>(
    frame: &mut Frame<'_>,
    spec: LevelTextColSpec<'a>,
) -> Node<'a, PopupHit> {
    if let Some(shown_subtitle) = spec.shown_subtitle {
        ui::vstack()
            .flex_1()
            .h_full()
            .justify_center()
            .child(
                ui::hstack().w_full().h(ROW - 6.0).items_center().child(
                    ui::text(spec.shown_title)
                        .text_size(spec.size)
                        .color(spec.ink)
                        .flex_shrink(0.0),
                ),
            )
            .child(
                ui::hstack().w_full().h(ROW - 8.0).items_center().child(
                    ui::text(shown_subtitle)
                        .text_size(spec.small)
                        .color(spec.dim)
                        .flex_shrink(0.0),
                ),
            )
    } else if let Some(detail) = spec.detail {
        let left_w = (spec.detail_col + DETAIL_GAP).min(spec.room.max(0.0));
        let title_text =
            truncate_end(frame, spec.title, spec.size, (left_w - DETAIL_GAP).max(0.0)).into_owned();
        let detail_text =
            truncate_end(frame, detail, spec.size, (spec.room - left_w).max(0.0)).into_owned();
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
                            .text_size(spec.size)
                            .color(spec.ink)
                            .flex_shrink(0.0),
                    ),
            )
            .child(
                ui::text(detail_text)
                    .text_size(spec.size)
                    .color(spec.dim)
                    .flex_shrink(0.0),
            )
    } else {
        ui::hstack()
            .flex_1()
            .min_w(0.0)
            .h_full()
            .items_center()
            .child(
                ui::text(spec.shown_title)
                    .min_w(0.0)
                    .text_size(spec.size)
                    .color(spec.ink),
            )
    }
}

fn append_level_trailing<'a>(
    app: &'a App,
    ctx: crate::ui::UiCtx<'a>,
    mut band: Node<'a, PopupHit>,
    spec: LevelTrailingSpec<'a>,
) -> Node<'a, PopupHit> {
    let p = &app.palette;
    if let Some(hit) = spec.delete {
        let hot = spec.level.hovered_hit == Some(hit);
        let color = if spec.hovered { spec.ink } else { p.text_muted };
        band = band.child(
            ui::custom((24.0, spec.band_title_h), move |frame, slot, clip| {
                if hot {
                    frame.rect_clipped(
                        slot.inset(1.0, 1.0),
                        color.alpha(0.18),
                        p.inner_radius(p.popup_ui.row_radius, 1.0),
                        clip,
                    );
                }
                icons::trash(frame, center(slot), color, clip);
            })
            .flex_shrink(0.0)
            .hit(hit),
        );
    } else if let Some(idx) = spec.remove_idx {
        let mut tail = ui::hstack()
            .w(24.0)
            .h_full()
            .items_center()
            .justify_end()
            .flex_shrink(0.0);
        if spec.workspace_pinned && !spec.hovered {
            tail = tail.child(ui::custom(
                (16.0, spec.band_title_h),
                move |frame, slot, clip| {
                    let row_ref = Rect::new(slot.x, slot.y - 1.0, slot.w, spec.title_h);
                    let cy = icon_center_y(app, row_ref, spec.size);
                    icons::with_emphasized(true, || {
                        icons::ui(
                            frame,
                            crate::icons::UiIcon::Pin,
                            (slot.right() - 7.0, cy),
                            12.0,
                            spec.dim,
                            clip,
                        );
                    });
                },
            ));
        } else {
            let close_btn = crate::ui::widgets::IconButton::close(PopupHit::RemoveWorkspace(idx))
                .small()
                .button_size(20.0)
                .icon_size(6.5)
                .visible_on_group_hover("folder-row")
                .build(ctx);
            tail = tail.child(close_btn);
        }
        band = band.child(tail);
    } else if spec.tail_download {
        let dl_color = if spec.hovered { spec.ink } else { p.text_muted };
        band = band.child(ui::custom(
            (18.0, spec.band_title_h),
            move |frame, slot, clip| {
                let row_ref = Rect::new(slot.x, slot.y - 1.0, slot.w, spec.title_h);
                let cy = icon_center_y(app, row_ref, spec.size);
                icons::ui(
                    frame,
                    crate::icons::UiIcon::Download,
                    (slot.right() - 7.0, cy),
                    13.0,
                    dl_color,
                    clip,
                );
            },
        ));
    } else if spec.workspace_check {
        band = band.child(ui::custom(
            (18.0, spec.band_title_h),
            move |frame, slot, clip| {
                let row_ref = Rect::new(slot.x, slot.y - 1.0, slot.w, spec.title_h);
                let cy = icon_center_y(app, row_ref, spec.size);
                icons::check(
                    frame,
                    (slot.right() - 8.0, cy),
                    CHECK_SIZE,
                    spec.check_color,
                    clip,
                );
            },
        ));
    } else if spec.workspace_pinned {
        band = band.child(ui::custom(
            (16.0, spec.band_title_h),
            move |frame, slot, clip| {
                let row_ref = Rect::new(slot.x, slot.y - 1.0, slot.w, spec.title_h);
                let cy = icon_center_y(app, row_ref, spec.size);
                icons::with_emphasized(true, || {
                    icons::ui(
                        frame,
                        crate::icons::UiIcon::Pin,
                        (slot.right() - 7.0, cy),
                        12.0,
                        spec.dim,
                        clip,
                    );
                });
            },
        ));
    }
    band
}
