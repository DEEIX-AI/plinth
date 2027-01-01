//! 设置浮层（⌘,）的绘制：盖住整个窗口的模态卡片，左侧是分类栏，右侧是当前页。
//!
//! 分类、滚动位置和控件状态来自 `app::settings`；本模块按 [`SettingsLayout`] 给出的
//! 几何绘制，并记录当前页中各控件的可点击区域。

mod about;
mod extensions;
mod fonts;
mod form;
mod keys;
mod motion;
mod preview;
mod status_bar;
mod sync;
mod theme_studio;
mod themes;
mod widgets;

use form::SettingsForm;

use plinth_render::{FontKind, Frame, Rect};

use super::*;
use crate::app::Focus;
use crate::icons::Direction;
use crate::layout::{
    Setting, SettingControl, SettingRow, SettingsLayout, SettingsPage, SettingsPart, settings_thumb,
};
use plinth_i18n::t;

pub(super) use motion::{draw, draw_window};
pub(crate) use motion::{draw_cached, draw_scrolling};

/// 绘制设置卡片：两栏、标题和当前页的内容。
fn draw_dialog(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    // Clear here so direct draw_scrolling calls do not retain stale pre-scroll hit rects.
    app.hits.settings_parts.clear();
    let p = &app.palette;
    let canvas = widgets::canvas_bg(p);

    // 只有独立设置窗口的分类栏能透出系统模糊。浮层仍使用完整的圆角卡片。
    let nav_bg = p.settings_sidebar.background;
    let glass = app.settings.standalone && app.sidebar_vibrancy_active();
    if app.settings.standalone {
        // 设置窗口跳过了整窗预填。即使主题用了半透明编辑器底色，内容区也要完全覆盖旧帧。
        frame.rect(layout.card, canvas.over(p.frame_bg));
        if glass {
            frame.clear_rect(layout.nav, super::vibrancy_tint(app, nav_bg));
        } else {
            frame.rect(layout.nav, nav_bg);
        }
    } else {
        let r = p.popup_radius;
        frame.rounded(layout.card, canvas, r);
        frame.rect_corners(layout.nav, nav_bg, [r, 0.0, 0.0, r], layout.card);
    }
    frame.rect(
        Rect::new(layout.nav.right() - 1.0, layout.nav.y, 1.0, layout.nav.h),
        widgets::hairline(p),
    );

    let mut draw_sidebar = |frame: &mut Frame<'_>| {
        let mut search = std::mem::take(&mut app.settings.search);
        let caret = draw_search(app, frame, layout, &mut search);
        app.settings.search = search;
        draw_nav(app, frame, layout);
        caret
    };
    let search_caret = if glass {
        frame.with_translucent(draw_sidebar)
    } else {
        draw_sidebar(frame)
    };
    let mut header_hits = plinth_cpui::HitMap::new();
    draw_header(app, frame, layout, &mut header_hits);
    app.hits.settings_parts.merge(header_hits);

    // 滚动内容被限制在标题下方的区域内：滚到上方的行不会压在标题上，滚到下方的行不会绘制到
    // 卡片之外。「快捷键」页的搜索框在标题行中，由该页自行裁剪。
    let caret = if layout.page == SettingsPage::Keys && !layout.searching {
        keys::draw(app, frame, layout)
    } else if layout.page == SettingsPage::Extensions && !layout.searching {
        extensions::draw(app, frame, layout.body, layout.ext_search)
    } else {
        frame.within(layout.body, |frame| draw_body(app, frame, layout))
    };
    preview::draw(app, frame, layout);
    let caret = caret.or(search_caret);
    if caret.is_some() {
        app.ime.cursor = caret;
    }
}

/// 绘制分类栏顶部的搜索框，返回其中光标的矩形。
///
/// 样式与「快捷键」页的搜索框相同：编辑区底色，有焦点时外圈为强调色，没有焦点时一圈细边，
/// 左侧是放大镜图标。
fn draw_search(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    field: &mut TextField,
) -> Option<Rect> {
    let focused = app.focus == Focus::SettingsSearch;
    let clear = layout.search_clear;
    let placeholder = t!("settings-search-placeholder");
    widgets::search_field(
        app,
        frame,
        field,
        widgets::SearchField {
            palette: &app.palette,
            rect: layout.search,
            placeholder,
            focused,
            clear,
            trailing_limit: layout.search.right() - 8.0,
        },
    )
}

/// 绘制分类栏：支持可折叠的子分组、垂直缩进引导线与独立滚动条。
fn draw_nav(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let clip = layout.nav_list_clip;
    let active_section = layout.active_nav_section(app.settings.scroll);
    let guide_color = widgets::hairline(&app.palette);
    frame.within(clip, |frame| {
        for &(page, row) in &layout.pages {
            let opacity = match page {
                SettingsPage::Terminal => app
                    .motion
                    .module_fx
                    .terminal
                    .opacity(app.terminal_enabled()),
                _ => 1.0,
            };
            let full = Rect::new(row.x, row.y, row.w, layout.nav_row_height);
            frame.with_opacity(opacity, |frame| {
                draw_nav_row(app, frame, layout, page, NavRowRects { row, full, clip });
            });
        }
        let mut guide: Option<(SettingsPage, f32, f32, f32)> = None;
        for &(page, idx, ref title, row) in &layout.nav_sections {
            match &mut guide {
                Some((gp, _, _, y_end)) if *gp == page => *y_end = row.bottom(),
                Some((_, gx, y_start, y_end)) => {
                    frame.rect_clipped(
                        Rect::new(*gx, *y_start, 1.0, (*y_end - *y_start).max(0.0)),
                        guide_color,
                        0.0,
                        clip,
                    );
                    guide = Some((page, row.x + 14.0, row.y, row.bottom()));
                }
                None => guide = Some((page, row.x + 14.0, row.y, row.bottom())),
            }
            let selected = page == layout.page && active_section == Some(idx);
            let color = draw_nav_highlight(app, frame, row, clip, selected)
                .unwrap_or(app.palette.settings_sidebar.section_text);
            let room = (row.w - 34.0).max(0.0);
            let text = truncate_end(frame, title, app.fonts.ui, room);
            super::label(
                frame,
                app,
                app.fonts.ui,
                (row.x + 28.0, row),
                &text,
                color,
                clip,
            );
        }
        if let Some((_, gx, y_start, y_end)) = guide {
            frame.rect_clipped(
                Rect::new(gx, y_start, 1.0, (y_end - y_start).max(0.0)),
                guide_color,
                0.0,
                clip,
            );
        }
        let max_scroll = layout.nav_max_scroll();
        let thumb = settings_thumb(clip, app.settings.nav_scroll, max_scroll);
        let look = app.scrollbar_look(
            ScrollArea::SettingsNav,
            0,
            app.settings.nav_scroll,
            thumb.map(|_| clip),
        );
        if let Some(thumb) = thumb {
            let p = &app.palette;
            let color = look.color(p.scrollbar, p.scrollbar_active);
            frame.rounded(thumb, color, p.scrollbar_radius.unwrap_or(2.0));
        }
    });
}

fn draw_nav_highlight(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    selected: bool,
) -> Option<Color> {
    let nav = &app.palette.settings_sidebar;
    let pair = if selected {
        nav.selected
    } else if widgets::hovered_rect(app, row, clip, None) {
        nav.hover
    } else {
        return None;
    };
    frame.rect_clipped(
        row,
        pair.background,
        nav.radius.map_or(RADIUS_ROW, f32::from),
        clip,
    );
    Some(pair.foreground)
}

fn draw_beta_badge(app: &App, frame: &mut Frame<'_>, x: f32, row: Rect, clip: Rect) {
    let label = t!("settings-badge-beta");
    let text_w = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
    let h = 18.0_f32.min((row.h - 4.0).max(14.0));
    let w = text_w + 12.0;
    let rect = Rect::new(x, row.y + (row.h - h) / 2.0, w, h);
    if rect.right() > clip.right() {
        return;
    }
    widgets::badge(app, frame, rect, label, widgets::BadgeTone::Neutral, clip);
}

struct NavRowRects {
    row: Rect,
    full: Rect,
    clip: Rect,
}

/// 绘制分类栏中的一项：`row` 是该项当前占的区域（底色），`full` 是整行高度的区域（折叠箭头、文字）。
fn draw_nav_row(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    page: SettingsPage,
    rects: NavRowRects,
) {
    let NavRowRects { row, full, clip } = rects;
    let nav = &app.palette.settings_sidebar;
    let collapsible = layout.collapsible_pages.contains(&page);
    let expanded = !layout.searching && app.settings.is_nav_expanded(page) && collapsible;
    let current = page == layout.page
        && !layout.searching
        && (!expanded || !collapsible || layout.subpage_back.is_some());
    let highlight = draw_nav_highlight(app, frame, row, clip, current);
    let icon_color = highlight.unwrap_or(nav.icon);
    icons::with_emphasized(current, || {
        icons::ui(
            frame,
            page.icon(),
            (full.x + 14.0, full.y + full.h * 0.5),
            14.5,
            icon_color,
            clip,
        );
    });

    let beta_reserve = if page.is_beta() {
        layout.beta_space
    } else {
        0.0
    };
    let chevron_reserve = if collapsible { 18.0 } else { 0.0 };
    let room = (full.w - 34.0 - beta_reserve - chevron_reserve).max(0.0);
    let title = truncate_end(frame, page.title(), app.fonts.ui, room);
    let color = highlight.unwrap_or(nav.text);
    let end = ui_text(frame, app, full.x + 28.0, full, &title, color, clip);
    if page.is_beta() {
        draw_beta_badge(app, frame, end + 6.0, full, clip);
    }

    if collapsible {
        let toggle_hovered = matches!(
            app.settings.hover,
            Some(SettingsPart::NavToggle(t)) if t == page
        );
        icons::chevron(
            frame,
            (full.right() - 11.0, full.y + full.h * 0.5),
            5.0,
            if expanded {
                Direction::Down
            } else {
                Direction::Right
            },
            if toggle_hovered { color } else { icon_color },
            clip,
        );
    }
}

/// 绘制右栏顶部页面大标题（与右上角按钮/关闭按钮），标题下方不绘制分隔线。
fn draw_header(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    let p = &app.palette;
    let header = layout.header;
    let x = header.x + SETTINGS_PAD;
    if let (Some(sub_setting), Some(back)) = (
        layout
            .font_subpage
            .or(layout
                .theme_studio_layout
                .as_ref()
                .map(|_| Setting::ThemeStudio))
            .or(layout.detail_subpage),
        layout.subpage_back,
    ) && !layout.searching
    {
        let back_hovered = widgets::hovered_rect(app, back, header, None);
        if back_hovered {
            frame.rect_clipped(back, p.hover_fill(), RADIUS_ROW, header);
        }
        let icon_color = if back_hovered {
            widgets::title_color(p)
        } else {
            p.text_muted
        };
        icons::chevron(
            frame,
            (back.x + 11.0, back.y + back.h / 2.0),
            6.5,
            Direction::Left,
            icon_color,
            header,
        );
        let sub_size = (app.fonts.ui + 2.0).round();
        let sub_title = layout
            .subpage_title
            .as_deref()
            .unwrap_or_else(|| sub_setting.label());
        let end = widgets::label_bold(
            frame,
            app,
            sub_size,
            (back.x + 22.0, back),
            sub_title,
            widgets::title_color(p),
            header,
        );
        if layout.header_is_beta() {
            draw_beta_badge(
                app,
                frame,
                (back.right() + 6.0).max(end + 10.0),
                back,
                header,
            );
        }
        if let Some(rect) = layout.edit_theme {
            hits.merge(widgets::button_sized(
                app,
                frame,
                rect,
                widgets::ButtonStyle {
                    label: t!("settings-theme-edit-file-btn"),
                    font_size: app.fonts.ui_small,
                    role: ButtonRole::Normal,
                    enabled: true,
                    action: Some(SettingsPart::EditActiveTheme),
                },
                header,
            ));
        }
        if let Some(reset) = layout.status_bar_reset {
            widgets::reset_link(
                app,
                frame,
                reset,
                t!("settings-status-bar-reset"),
                !app.status_bar_is_default(),
                header,
            );
        }
        if let Some(reset) = layout.motion_reset {
            widgets::reset_link(
                app,
                frame,
                reset,
                t!("settings-motion-reset"),
                !app.motion_is_default(),
                header,
            );
        }
        if let Some(reset) = layout.source_diff_reset {
            widgets::reset_link(
                app,
                frame,
                reset,
                t!("settings-source-diff-reset"),
                !app.source_diff_is_default(),
                header,
            );
        }
        if !app.settings.standalone {
            hits.merge(widgets::close_button(
                app,
                frame,
                layout.close,
                7.0,
                layout.card,
                None,
                Some(SettingsPart::Close),
            ));
        }
        return;
    }

    let page = if layout.searching {
        t!("settings-search-results")
    } else {
        layout.page.title()
    };
    let title_size = (app.fonts.ui + 7.0).round();
    let end = widgets::label_semibold(
        frame,
        app,
        title_size,
        (x, header),
        page,
        widgets::title_color(p),
        header,
    );
    if layout.header_is_beta() {
        draw_beta_badge(app, frame, end + 10.0, header, header);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let enabled = !app.plugin_transfer_active();
        if let Some(rect) = layout.ext_install {
            let hovered = enabled && widgets::hovered_rect(app, rect, header, None);
            frame.rect_clipped(rect, widgets::pill_bg(p, hovered), p.control_radius, header);
            let color = if enabled { p.text } else { p.text_dim };
            ui_text_small(
                frame,
                app,
                rect.x + 10.,
                rect,
                t!("plugin-add"),
                color,
                header,
            );
            icons::chevron(
                frame,
                (rect.right() - 12., rect.y + rect.h * 0.5),
                7.,
                Direction::Down,
                color,
                header,
            );
        }
    }

    if !app.settings.standalone {
        let close_hits = widgets::close_button(
            app,
            frame,
            layout.close,
            7.0,
            layout.card,
            None,
            Some(SettingsPart::Close),
        );
        hits.merge(close_hits);
    }
}

/// 绘制标题下方的各组设置：组上方是小标题，每组一块圆角底色，行与行之间一条细线。
///
/// 返回输入框内光标的矩形（供输入法候选框定位）。
fn draw_body(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) -> Option<Rect> {
    if let Some(sub) = &layout.font_subpage_layout
        && !layout.searching
    {
        return fonts::draw(app, frame, layout, sub);
    }
    if let Some(sub) = &layout.theme_studio_layout
        && !layout.searching
    {
        return theme_studio::draw(app, frame, layout, sub);
    }
    if let Some(about) = &layout.about_layout
        && !layout.searching
    {
        let body = layout.body;
        about::draw(app, frame, about);
        if let Some((heading, row)) = &about.privacy {
            widgets::section_heading(app, frame, *heading, t!("settings-section-privacy"), body);
            widgets::card_surface(frame, &app.palette, row.row, body);
            let mut hits = plinth_cpui::HitMap::new();
            SettingsForm::new(app, layout, &mut None, &mut hits).row(frame, row);
            app.hits.settings_parts.merge(hits);
        }
        return None;
    }

    let p = &app.palette;
    let body = layout.body;

    // 没有匹配的设置项：在正文顶部说明，与组内名称左对齐。
    if layout.searching && layout.rows.is_empty() {
        let x = body.x + SETTINGS_PAD + SETTINGS_INSET;
        let line = Rect::new(x, body.y, body.w - 2. * (x - body.x), SETTINGS_ROW);
        crate::ui::widgets::Feedback::Empty(t!("settings-search-empty")).paint(
            frame,
            app.ui_ctx(p.cpui_theme()),
            line,
            body,
        );
        return None;
    }

    let mut editing = app.settings.editing.take();
    let mut hits = plinth_cpui::HitMap::new();
    let caret = SettingsForm::new(app, layout, &mut editing, &mut hits).draw(frame);
    app.settings.editing = editing;
    themes::draw(app, frame, layout, &mut hits);
    sync::draw(app, frame, layout, &mut hits);
    app.hits.settings_parts.merge(hits);

    // 窗口太矮、内容放不下时，右侧有一条细滚动条，滚动时或鼠标移到右边缘时显示。
    let page = layout.page as u64;
    let thumb = settings_thumb(body, app.settings.scroll, layout.max_scroll());
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        page,
        app.settings.scroll,
        thumb.map(|_| body),
    );
    if let Some(thumb) = thumb {
        let color = look.color(app.palette.scrollbar, app.palette.scrollbar_active);
        frame.rounded(thumb, color, 2.0);
    }

    caret
}
