//! 设置浮层（⌘,）的绘制：盖住整个窗口的模态卡片，左侧是分类栏，右侧是当前页。
//!
//! 分类、滚动位置和控件状态来自 `app::settings`；本模块按 [`SettingsLayout`] 给出的
//! 几何绘制，并记录当前页中各控件的可点击区域。

mod about;
mod extensions;
mod fonts;
mod keys;
mod modified;
mod motion;
mod preview;
mod status_bar;
mod sync;
mod theme_studio;
mod themes;
mod widgets;

use std::borrow::Cow;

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

/// 设置分类栏只取当前明暗模式的中性配色，右栏仍展示工作区主题。
struct SettingsNavStyle {
    palette: &'static Palette,
    active: Color,
    hover: Color,
}

impl SettingsNavStyle {
    fn for_dark(dark: bool) -> Self {
        let ink = if dark {
            Color::hex(0xffffff)
        } else {
            Color::hex(0)
        };
        Self {
            palette: Palette::for_dark(dark),
            active: ink.alpha(if dark { 0.105 } else { 0.068 }),
            hover: ink.alpha(if dark { 0.055 } else { 0.038 }),
        }
    }
}

/// 绘制设置卡片：两栏、标题和当前页的内容。
fn draw_dialog(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    // Clear here so direct draw_scrolling calls do not retain stale pre-scroll hit rects.
    app.hits.settings_parts.clear();
    let p = &app.palette;
    let canvas = widgets::canvas_bg(p);

    // 只有独立设置窗口的分类栏能透出系统模糊。浮层仍使用完整的圆角卡片。
    let nav = SettingsNavStyle::for_dark(p.dark);
    let nav_bg = widgets::sidebar_bg(nav.palette);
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
        frame.rounded(layout.card, canvas, RADIUS_CARD);
        let r = RADIUS_CARD;
        frame.rect_corners(layout.nav, nav_bg, [r, 0.0, 0.0, r], layout.card);
    }
    frame.rect(
        Rect::new(layout.nav.right() - 1.0, layout.nav.y, 1.0, layout.nav.h),
        widgets::hairline(nav.palette),
    );

    let mut draw_sidebar = |frame: &mut Frame<'_>| {
        let mut search = std::mem::take(&mut app.settings.search);
        let caret = draw_search(app, frame, layout, &nav, &mut search);
        app.settings.search = search;
        draw_nav(app, frame, layout, &nav);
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
        frame.within(layout.body, |frame| {
            extensions::draw(app, frame, layout.body)
        })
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
    nav: &SettingsNavStyle,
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
            palette: nav.palette,
            rect: layout.search,
            placeholder,
            focused,
            clear,
            trailing_limit: layout.search.right() - 8.0,
        },
    )
}

/// 绘制分类栏：支持可折叠的子分组、垂直缩进引导线与独立滚动条。
fn draw_nav(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout, nav: &SettingsNavStyle) {
    modified::actions(app, frame, layout, nav);
    let clip = layout.nav_list_clip;
    let active_section = layout.active_nav_section(app.settings.scroll);
    let guide_color = widgets::hairline(nav.palette);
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
                draw_nav_row(
                    app,
                    frame,
                    layout,
                    page,
                    NavRowRects { row, full, clip },
                    nav,
                );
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
                    guide = Some((page, row.x + 11.0, row.y, row.bottom()));
                }
                None => guide = Some((page, row.x + 11.0, row.y, row.bottom())),
            }
            let selected = page == layout.page && active_section == Some(idx);
            let hovered = widgets::hovered_rect(app, row, clip, None);
            if selected {
                frame.rect_clipped(row, nav.active, RADIUS_ROW, clip);
            } else if hovered {
                frame.rect_clipped(row, nav.hover, RADIUS_ROW, clip);
            }
            let room = (row.w - 32.0).max(0.0);
            let text = truncate_end(frame, title, app.fonts.ui, room);
            let color = if selected {
                widgets::title_color(nav.palette)
            } else {
                nav.palette.text_muted
            };
            super::label(
                frame,
                app,
                app.fonts.ui,
                (row.x + 26.0, row),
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
            let color = look.color(nav.palette.scrollbar, nav.palette.scrollbar_active);
            frame.rounded(thumb, color, 2.0);
        }
    });
}

fn draw_beta_badge(
    app: &App,
    palette: &Palette,
    frame: &mut Frame<'_>,
    x: f32,
    row: Rect,
    clip: Rect,
) {
    let label = t!("settings-badge-beta");
    let text_w = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
    let h = 18.0_f32.min((row.h - 4.0).max(14.0));
    let w = text_w + 12.0;
    let rect = Rect::new(x, row.y + (row.h - h) / 2.0, w, h);
    if rect.right() > clip.right() {
        return;
    }
    widgets::badge_with_palette(
        app,
        palette,
        frame,
        rect,
        label,
        widgets::BadgeTone::Neutral,
        clip,
    );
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
    nav: &SettingsNavStyle,
) {
    let NavRowRects { row, full, clip } = rects;
    let p = nav.palette;
    let collapsible = layout.collapsible_pages.contains(&page);
    let expanded = !layout.searching && app.settings.is_nav_expanded(page) && collapsible;
    let current = app.settings.modified.page == Some(page)
        || page == layout.page
            && !layout.searching
            && (!expanded || !collapsible || layout.subpage_back.is_some());
    let hovered = widgets::hovered_rect(app, row, clip, None);
    if current {
        frame.rect_clipped(row, nav.active, RADIUS_ROW, clip);
    } else if hovered {
        frame.rect_clipped(row, nav.hover, RADIUS_ROW, clip);
    }

    if collapsible {
        let toggle_hovered = matches!(
            app.settings.hover,
            Some(SettingsPart::NavToggle(t)) if t == page
        );
        icons::chevron(
            frame,
            (full.x + 11.0, full.y + full.h / 2.0),
            5.0,
            if expanded {
                Direction::Down
            } else {
                Direction::Right
            },
            if toggle_hovered {
                widgets::title_color(p)
            } else {
                p.text_dim
            },
            clip,
        );
    }

    let beta_reserve = if page.is_beta() {
        layout.beta_space
    } else {
        0.0
    };
    let room = (full.w - 32.0 - beta_reserve).max(0.0);
    let title = truncate_end(frame, page.title(), app.fonts.ui, room);
    let color = if current {
        widgets::title_color(p)
    } else {
        widgets::nav_label_color(p)
    };
    let end = ui_text(frame, app, full.x + 26.0, full, &title, color, clip);
    if page.is_beta() {
        draw_beta_badge(app, nav.palette, frame, end + 6.0, full, clip);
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
            draw_beta_badge(app, p, frame, end + 10.0, back, header);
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

    let page = if app.settings.modified.previewing() {
        t!("settings-modified-preview")
    } else if let Some(page) = app.settings.modified.page {
        page.title()
    } else if layout.modified {
        t!("settings-modified-title")
    } else if layout.searching {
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
        draw_beta_badge(app, &app.palette, frame, end + 10.0, header, header);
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
    #[cfg(not(target_arch = "wasm32"))]
    {
        let enabled = !app.plugin_transfer_active();
        if let Some(rect) = layout.ext_install {
            hits.merge(widgets::button_sized(
                app,
                frame,
                rect,
                widgets::ButtonStyle {
                    label: t!("plugin-choose-install"),
                    font_size: app.fonts.ui_small,
                    role: ButtonRole::Normal,
                    enabled,
                    action: Some(SettingsPart::Plugin(crate::layout::PluginAction::Install)),
                },
                header,
            ));
        }
        if let Some(rect) = layout.ext_menu {
            let hovered = enabled && widgets::hovered_rect(app, rect, header, None);
            if hovered {
                frame.rect_clipped(rect, widgets::pill_bg(p, true), 6.0, header);
            }
            let color = if enabled {
                if hovered { p.text } else { p.text_muted }
            } else {
                p.text_dim
            };
            icons::ui(
                frame,
                icons::UiIcon::Ellipsis,
                (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5),
                14.0,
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
        about::draw(app, frame, about);
        return None;
    }

    let p = &app.palette.clone();
    let body = layout.body;

    // 没有匹配的设置项：在正文顶部说明，与组内名称左对齐。
    if layout.searching && layout.rows.is_empty() {
        let x = body.x + SETTINGS_PAD + SETTINGS_INSET;
        let line = Rect::new(x, body.y, body.w, SETTINGS_ROW);
        let text = if layout.modified {
            if app.settings.search.text().trim().is_empty() && app.settings.modified.page.is_none()
            {
                t!("settings-modified-empty")
            } else {
                t!("settings-modified-no-match")
            }
        } else {
            t!("settings-search-empty")
        };
        ui_text(frame, app, x, line, text, p.text_muted, body);
        return None;
    }

    // 组标题使用小字号和淡色，避免与设置项争夺视觉重心。
    for heading in &layout.headings {
        let end = widgets::section_heading(app, frame, heading.rect, &heading.title, body);
        if heading.beta {
            draw_beta_badge(app, p, frame, end + 8.0, heading.rect, body);
        }
    }
    if let Some(reset) = layout.motion_reset
        && reset.bottom() >= body.y
        && reset.y <= body.bottom()
    {
        widgets::reset_link(
            app,
            frame,
            reset,
            t!("settings-motion-reset"),
            !app.motion_is_default(),
            body,
        );
    }
    if let Some(reset) = layout.typography_reset
        && reset.bottom() >= body.y
        && reset.y <= body.bottom()
    {
        let is_default = app.typography_is_default();
        widgets::reset_link(
            app,
            frame,
            reset,
            t!("settings-typography-reset"),
            !is_default,
            body,
        );
    }
    if let Some(reset) = layout.source_diff_reset
        && reset.bottom() >= body.y
        && reset.y <= body.bottom()
    {
        widgets::reset_link(
            app,
            frame,
            reset,
            t!("settings-source-diff-reset"),
            !app.source_diff_is_default(),
            body,
        );
    }
    for &group in &layout.groups {
        widgets::card_surface(frame, p, group, body);
    }
    let divider = widgets::row_divider(p);
    for &line in &layout.separators {
        frame.rect_clipped(line, divider, 0.0, body);
    }

    let hover = &app.settings.preview_hover;
    let hovered_group = widgets::pointer_in(app, body, None)
        .and(hover.group)
        .and_then(|i| layout.groups.get(i).copied());
    let mut editing = app.settings.editing.take();
    let mut hits = plinth_cpui::HitMap::new();
    let mut caret = None;
    for row in &layout.rows {
        if row.row.bottom() < body.y || row.row.y > body.bottom() {
            continue;
        }
        caret = caret.or(draw_row(
            app,
            frame,
            layout,
            row,
            body,
            &mut editing,
            &mut hits,
        ));
        preview::draw_trigger(app, frame, row, hovered_group, body);
    }
    app.settings.editing = editing;
    themes::draw(app, frame, layout, &mut hits);
    if let Some(reset) = layout.status_bar_reset {
        widgets::reset_link(
            app,
            frame,
            reset,
            t!("settings-status-bar-reset"),
            !app.status_bar_is_default(),
            body,
        );
    }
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
        let color = look.color(p.scrollbar, p.scrollbar_active);
        frame.rounded(thumb, color, 2.0);
    }

    caret
}

/// 绘制一行设置：名称在左，控件靠右；较高的行在名称下方还有一行说明。
///
/// 用键盘移动时，选中的行铺一层圆角底色。分组下方的文字按钮（「添加语言…」）前有一个加号，
/// 使用强调色，悬停时铺淡底色。返回正在编辑的输入框的光标矩形。
fn draw_row(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    row: &SettingRow,
    clip: Rect,
    editing_state: &mut Option<(Setting, TextField)>,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) -> Option<Rect> {
    let p = &app.palette;
    let selected = app.settings.keyboard
        && !app.settings.preview_focus
        && app.settings.preview.is_none()
        && app.settings.selected == row.setting
        && matches!(app.focus, Focus::Settings | Focus::Setting);
    if selected {
        // 内缩 4 逻辑像素，使圆角在组的底色上清晰可见。
        frame.rect_clipped(
            row.row.inset(4.0, 4.0),
            p.selected_inactive,
            RADIUS_ROW,
            clip,
        );
    }

    if layout.modified {
        modified::row(app, frame, row, clip);
        return None;
    }
    for workspace in [true, false] {
        if let Some(rect) = app.reset_rect(row, workspace) {
            let hover = widgets::hovered_rect(app, rect, clip, None);
            if hover || selected {
                ui_text_small(frame, app, rect.x + 6., rect, "↶", p.accent, clip);
            } else {
                frame.rounded(Rect::new(rect.x + 9., rect.y + 8., 5., 5.), p.accent, 2.5);
            }
        }
    }
    let x = row.row.x + SETTINGS_INSET;
    if let Setting::ThemePalette { dark } = row.setting {
        if let Some(parts) = layout.colorways[dark as usize] {
            themes::draw_colorways(app, frame, row, dark, parts, clip);
        }
        return None;
    }
    if row.setting == Setting::StatusBarMode && !layout.searching {
        status_bar::draw_styles(app, frame, layout, clip);
        return None;
    }
    if row.setting == Setting::Version && !layout.searching {
        draw_version_row(app, frame, row, clip);
        return None;
    }
    let dimmed = app.setting_dimmed(row.setting);
    let result_hovered = layout.searching
        && app.settings.preview.is_none()
        && widgets::pointer_in(app, clip, None).is_some_and(|(px, py)| {
            row.row.contains(px, py)
                && !row.preview.is_some_and(|r| r.contains(px, py))
                && (!row.control.contains(px, py)
                    || row.setting == Setting::KeySearch
                    || row.setting.detail_parent().is_some())
        });
    let label_color = if result_hovered {
        p.accent
    } else if dimmed {
        p.text_muted
    } else {
        widgets::title_color(p)
    };
    let editing = matches!(editing_state, Some((s, _)) if *s == row.setting);
    let room = row.text.w;
    if let Some(handled) = draw_special_row(
        app,
        frame,
        SpecialRowCtx {
            row,
            searching: layout.searching,
            x,
            room,
            label_color,
            clip,
        },
        hits,
        editing_state,
    ) {
        return handled;
    }
    let max_label_width = if row.setting == Setting::KeySearch {
        (row.row.w - SETTINGS_INSET * 2.0 - 20.0).max(0.0)
    } else {
        // 未悬停时也预留按钮宽度，避免鼠标移入后长标题突然重新截断。
        row.preview.map_or(room, |r| r.x - x - 4.0).max(0.0)
    };
    #[cfg(not(target_arch = "wasm32"))]
    let current_theme;
    let title_text = match row.setting {
        #[cfg(not(target_arch = "wasm32"))]
        Setting::Desktop(crate::layout::DesktopSetting::ThemeBuilder) => {
            current_theme = format!("{} · {}", row.setting.label(), app.theme.active.meta.name);
            &current_theme
        }
        Setting::ThemeGroup { index, .. } => app.theme_group_title(index),
        other => other.label(),
    };
    let label = widgets::truncate_medium_end(frame, title_text, app.fonts.ui, max_label_width);
    // 字体名无法识别时，用红色小字写在输入框左侧。
    let error = match &app.settings.error {
        Some((setting, error)) if *setting == row.setting => Some(error.clone()),
        _ => None,
    };
    let tall = row.text.h >= SETTINGS_ROW_TALL;
    match row.setting.control() {
        _ if tall => {
            let (top, bottom) = two_lines(row.text);
            let end = widgets::ui_text_medium(frame, app, x, top, &label, label_color, clip);
            if let Some(error) = error {
                let err_room = (row.control.x - 12.0 - end - 16.0).max(0.0);
                let error = ellipsize(frame, &error, app.fonts.ui_small, err_room);
                let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &error);
                let at = row.control.x - 12.0 - w;
                ui_text_small(frame, app, at, top, &error, p.error, clip);
            }
            let bottom = Rect::new(x, bottom.y, room, bottom.h);
            draw_row_description(app, frame, row.setting, bottom, clip);
        }
        _ => {
            let end = widgets::ui_text_medium(frame, app, x, row.text, &label, label_color, clip);
            if let Some(error) = error {
                let right_edge = row.control.x - 12.0;
                let room = (right_edge - end - 16.0).max(0.0);
                let error = ellipsize(frame, &error, app.fonts.ui_small, room);
                let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &error);
                let at = right_edge - w;
                ui_text_small(frame, app, at, row.row, &error, p.error, clip);
            }
        }
    }

    match row.setting.control() {
        SettingControl::Font | SettingControl::Text => {
            draw_field(app, frame, row, clip, editing_state)
        }
        SettingControl::Command if editing => draw_field(app, frame, row, clip, editing_state),
        SettingControl::Command | SettingControl::Choice => {
            let text = app.settings_popup_label(row.setting);
            let enabled = true;
            let part = Some(if row.setting.control() == SettingControl::Command {
                SettingsPart::Field(row.setting)
            } else {
                SettingsPart::Action(row.setting)
            });
            let map = if row.setting.opens_font_subpage() || row.setting.opens_detail_subpage() {
                widgets::subpage_trigger(app, frame, row.control, &text, enabled, part, clip)
            } else {
                widgets::select(
                    app,
                    frame,
                    row.control,
                    &text,
                    widgets::SelectState {
                        enabled,
                        open: app.settings_menu_open(row.setting),
                        part,
                    },
                    clip,
                )
            };
            hits.merge(map);
            None
        }
        SettingControl::Switch => {
            let on = app.switch_on(row.setting);
            hits.merge(widgets::switch(
                app,
                frame,
                row.control,
                widgets::SwitchState {
                    setting: Some(row.setting),
                    part: None,
                    on,
                    enabled: !app.setting_dimmed(row.setting),
                },
                clip,
            ));
            None
        }
        SettingControl::Search => {
            let icon = (row.row.right() - SETTINGS_INSET - 4.0, center(row.row).1);
            icons::chevron(frame, icon, 7.0, Direction::Right, p.text_dim, clip);
            None
        }
        SettingControl::Link | SettingControl::CopyValue => {
            draw_link(app, frame, row, clip);
            None
        }
        SettingControl::Button => {
            if let Some(spec) = app.settings_button_spec(row.setting) {
                hits.merge(widgets::button_sized(
                    app,
                    frame,
                    row.control,
                    widgets::ButtonStyle {
                        label: spec.label,
                        font_size: app.fonts.ui,
                        role: spec.role,
                        enabled: spec.enabled,
                        action: Some(SettingsPart::Action(row.setting)),
                    },
                    clip,
                ));
            }
            None
        }
        SettingControl::Slider => {
            if row.setting == Setting::SidebarTransparency {
                frame.with_opacity(if dimmed { 0.42 } else { 1.0 }, |frame| {
                    widgets::transparency_slider(app, frame, row.control, clip);
                });
                None
            } else {
                widgets::tick_slider(app, frame, row.control, row.setting, clip, editing_state)
            }
        }
        SettingControl::Stepper => {
            let (caret, map) =
                widgets::stepper(app, frame, row.control, row.setting, clip, editing_state);
            hits.merge(map);
            caret
        }
        SettingControl::Segmented => {
            widgets::segmented(app, frame, row.setting, row.control, layout, clip);
            None
        }
    }
}

struct SpecialRowCtx<'a> {
    row: &'a SettingRow,
    searching: bool,
    x: f32,
    room: f32,
    label_color: Color,
    clip: Rect,
}

fn draw_special_row(
    app: &App,
    frame: &mut Frame<'_>,
    ctx: SpecialRowCtx<'_>,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
    editing_state: &mut Option<(Setting, TextField)>,
) -> Option<Option<Rect>> {
    let SpecialRowCtx {
        row,
        searching,
        x,
        room,
        label_color,
        clip,
    } = ctx;
    let p = &app.palette;
    if searching && row.setting.detail_parent().is_some() {
        let label = widgets::truncate_medium_end(
            frame,
            row.setting.label(),
            app.fonts.ui,
            (room - 24.).max(0.),
        );
        widgets::ui_text_medium(frame, app, x, row.text, &label, label_color, clip);
        icons::chevron(
            frame,
            (row.text.right() - 5., center(row.row).1),
            7.,
            Direction::Right,
            p.text_dim,
            clip,
        );
        return Some(None);
    }
    if let Setting::ImageBase(location) = row.setting {
        let selected = location == app.image_location();
        let dot = Rect::new(x, center(row.row).1 - 7., 14., 14.);
        frame.rect_clipped(
            dot,
            if selected { p.accent_fill } else { p.text_dim },
            7.,
            clip,
        );
        let inset = if selected { 4. } else { 1. };
        frame.rect_clipped(
            dot.inset(inset, inset),
            if selected {
                p.text_on_accent
            } else {
                p.group_bg
            },
            7. - inset,
            clip,
        );
        let label = widgets::truncate_medium_end(
            frame,
            row.setting.label(),
            app.fonts.ui,
            (room - 2. * SETTINGS_INSET - 23.).max(0.),
        );
        widgets::ui_text_medium(frame, app, x + 23., row.text, &label, label_color, clip);
        return Some(None);
    }
    if row.setting == Setting::ImageSavePreview
        && let Some((Setting::ImageLocation, error)) = &app.settings.error
    {
        let text = ellipsize(
            frame,
            error,
            app.fonts.ui_small,
            (row.row.w - 2. * SETTINGS_INSET).max(0.),
        );
        ui_text_small(frame, app, x, row.row, &text, p.error, clip);
        return Some(None);
    }
    if row.setting == Setting::ImageFolder {
        let (hint, color) = match &app.settings.error {
            Some((Setting::ImageFolder, error)) => (error.as_str(), p.error),
            _ => (app.image_folder_hint(), widgets::desc_color(p)),
        };
        let hint = ellipsize(frame, hint, app.fonts.ui_small, room);
        ui_text_small(frame, app, row.text.x, row.text, &hint, color, clip);
        return Some(draw_field(app, frame, row, clip, editing_state));
    }
    if row.setting == Setting::ImageBrowse {
        if let Some(spec) = app.settings_button_spec(row.setting) {
            hits.merge(widgets::button_sized(
                app,
                frame,
                row.control,
                widgets::ButtonStyle {
                    label: spec.label,
                    font_size: app.fonts.ui,
                    role: spec.role,
                    enabled: spec.enabled,
                    action: Some(SettingsPart::Action(row.setting)),
                },
                clip,
            ));
        }
        return Some(None);
    }
    None
}

fn draw_version_row(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &app.palette;
    let x = row.row.x + SETTINGS_INSET;
    let center = row.row.y + row.row.h / 2.0;
    let tile = Rect::new(x, center - 22.0, 44.0, 44.0);
    super::workspace::start::draw_app_icon(frame, tile, clip);
    let left = tile.right() + 14.0;
    let title = Rect::new(left, center - 24.0, row.row.w, 26.0);
    let subtitle = Rect::new(left, center + 3.0, row.row.w, 20.0);
    widgets::label_bold(
        frame,
        app,
        app.fonts.ui + 7.0,
        (left, title),
        crate::layout::PRODUCT_NAME,
        p.text,
        clip,
    );
    label(
        frame,
        app,
        app.fonts.ui_small,
        (left, subtitle),
        &crate::layout::platform_label(),
        p.text_muted,
        clip,
    );
    draw_link(app, frame, row, clip);
}

fn draw_row_description(
    app: &App,
    frame: &mut Frame<'_>,
    setting: Setting,
    bottom: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let (x, room) = (bottom.x, bottom.w);
    match setting {
        // 更新：说明换成当前的状态，找到新版本时用强调色。
        Setting::ImageLocation if !app.settings_searching() => {
            let text = ellipsize(
                frame,
                t!("settings-image-workspace-controlled"),
                app.fonts.ui_small,
                room,
            );
            ui_text_small(frame, app, x, bottom, &text, p.text_muted, clip);
        }
        Setting::Updates => {
            let (text, color) = super::status::update_status(app);
            let text = ellipsize(frame, &text, app.fonts.ui_small, room);
            ui_text_small(frame, app, x, bottom, &text, color, clip);
        }
        // 说明按布局时的宽度折行，最后一行仍放不下时在末尾截短。
        setting => {
            let text = match setting {
                s if app.workspace_controls_attachment(s) => {
                    t!("settings-image-workspace-controlled")
                }
                Setting::ImageName if app.panels.project_markdown.image_name.is_some() => {
                    t!("settings-image-workspace-name")
                }
                Setting::FilesExclude
                    if app.config.files_visibility
                        == Some(plinth_config::FileTreeVisibility::All) =>
                {
                    t!("settings-files-exclude-paused")
                }
                Setting::WorkspaceConfig if app.settings_workspace_config().is_none() => {
                    t!("settings-workspace-config-no-folder")
                }
                Setting::DefaultMarkdownApp => match app.settings.default_markdown_status {
                    crate::app::DefaultMarkdownStatus::Default => {
                        t!("settings-default-markdown-app-done")
                    }
                    crate::app::DefaultMarkdownStatus::Available => {
                        t!("settings-default-markdown-app-desc")
                    }
                    crate::app::DefaultMarkdownStatus::Unavailable => {
                        t!("settings-default-markdown-app-missing")
                    }
                },
                #[cfg(not(target_arch = "wasm32"))]
                Setting::Desktop(crate::layout::DesktopSetting::ShellCommand) => {
                    match app.settings.shell_command_status {
                        crate::app::settings::ShellCommandStatus::Installed => {
                            t!("settings-shell-command-installed")
                        }
                        crate::app::settings::ShellCommandStatus::NotInstalled => {
                            t!("settings-shell-command-desc")
                        }
                        crate::app::settings::ShellCommandStatus::Unavailable
                            if cfg!(target_os = "macos") =>
                        {
                            t!("settings-shell-command-unbundled")
                        }
                        crate::app::settings::ShellCommandStatus::Unavailable => {
                            t!("settings-shell-command-managed")
                        }
                    }
                }
                _ => setting
                    .description(app.extensions_enabled())
                    .unwrap_or_default(),
            };
            let size = app.fonts.ui_small;
            let mut measure = |s: &str| frame.measure(FontKind::Ui, size, s);
            let lines = crate::layout::description_lines(setting, text, room, &mut measure);
            let last = lines.len().saturating_sub(1);
            for (i, line) in lines.into_iter().enumerate() {
                let line = if i == last {
                    truncate_end(frame, line, size, room)
                } else {
                    Cow::Borrowed(line)
                };
                let at = Rect::new(x, bottom.y + i as f32 * SETTINGS_DESC_LINE, room, bottom.h);
                let desc_color = widgets::desc_color(p);
                ui_text_small(frame, app, x, at, &line, desc_color, clip);
            }
        }
    }
}

/// 绘制「关于」页的链接：右对齐的显示名后跟外链箭头；在应用内打开的更新日志后跟朝右的箭头。
///
/// 悬停时只在内容处铺悬停底色（[`crate::layout::value_area`]），点击范围与之相同。
fn draw_link(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &app.palette;
    let Some(text) = app.settings_copy_text(row.setting) else {
        if matches!(
            row.setting,
            Setting::ImageSavePreview | Setting::ImageLinkPreview
        ) {
            let hint = t!("settings-image-preview-incomplete");
            let width = frame.measure(FontKind::Ui, app.fonts.ui_small, hint);
            ui_text_small(
                frame,
                app,
                row.control.right() - width,
                row.control,
                hint,
                p.text_muted,
                clip,
            );
        }
        return;
    };
    let icon_w = crate::layout::LINK_ICON_W;
    let text = if matches!(
        row.setting,
        Setting::ImageSavePreview | Setting::ImageLinkPreview
    ) {
        let room = (row.control.w - icon_w - crate::layout::VALUE_PADDING).max(0.0);
        ellipsize(frame, &text, app.fonts.ui, room)
    } else if row.setting == Setting::Version {
        let room = (row.control.w - icon_w - crate::layout::VALUE_PADDING).max(0.0);
        truncate_end(frame, &text, app.fonts.ui, room)
    } else {
        Cow::Borrowed(text.as_str())
    };
    let text_w = frame.measure(FontKind::Ui, app.fonts.ui, &text);
    let area = crate::layout::value_area(row.control, text_w + icon_w);
    if widgets::hovered_rect(app, area, clip, None) {
        frame.rect_clipped(area, p.hover_fill(), RADIUS_ROW, clip);
    }
    let right = area.right() - SETTINGS_GLYPH_PAD;
    let center = (right - 4.5, area.y + area.h / 2.0);
    match row.setting {
        Setting::ImageSavePreview
        | Setting::ImageLinkPreview
        | Setting::Version
        | Setting::SyncStatusOverview
        | Setting::SyncFormWorkspace => icons::copy(frame, center, p.text_dim, clip),
        Setting::ReleaseNotes => {
            icons::chevron(frame, center, 6.5, Direction::Right, p.text_dim, clip)
        }
        _ => icons::external(frame, center, p.text_dim, clip),
    }
    ui_text(
        frame,
        app,
        right - icon_w - text_w,
        area,
        &text,
        p.text_muted,
        clip,
    );
}

/// 返回两行高的设置行中，名称所在的行和下方说明所在的行。
fn two_lines(row: Rect) -> (Rect, Rect) {
    let top = Rect::new(row.x, row.y + 11.0, row.w, 20.0);
    let bottom = Rect::new(row.x, top.bottom() + 2.0, row.w, 18.0);
    (top, bottom)
}

fn draw_field(
    app: &App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    clip: Rect,
    editing_state: &mut Option<(Setting, TextField)>,
) -> Option<Rect> {
    let editing = matches!(editing_state, Some((s, _)) if *s == row.setting);
    let font_combo = row.setting.control() == SettingControl::Font;
    #[cfg(feature = "experimental-modules")]
    let enabled = !(row.setting.is_sync_form_input() && !app.sync_form_can_edit());
    #[cfg(not(feature = "experimental-modules"))]
    let enabled = true;
    let has_error = matches!(&app.settings.error, Some((s, _)) if *s == row.setting);
    let menu_open = app.settings_menu_open(row.setting);

    let (configured, placeholder) = match row.setting {
        Setting::TerminalFont => (
            app.config.terminal_font.clone(),
            t!("settings-terminal-font-default"),
        ),
        Setting::MarkdownFontSize
        | Setting::LineHeight
        | Setting::LetterSpacing
        | Setting::ContentWidth
        | Setting::ParagraphSpacing => (None, t!("settings-follow-theme")),
        Setting::TerminalShell => (None, t!("settings-terminal-shell-placeholder")),
        Setting::NetworkProxy => (None, t!("settings-network-proxy-placeholder")),
        Setting::ImageFolder => {
            let hint = if app.image_location() == plinth_editor::paste::ImageLocation::Custom {
                "../assets"
            } else {
                "assets"
            };
            (Some(app.image_folder_input().to_owned()), hint)
        }
        Setting::ImageHost(field) => (
            Some(app.host_value(field)).filter(|s| !s.is_empty()),
            field.hint(app.host_summary().0),
        ),
        s if s.is_image_upload_port() => (app.host_port().map(|port| port.to_string()), "36677"),
        Setting::ImageName => (app.effective_image_name().map(str::to_owned), "image"),
        Setting::FilesExclude => (
            (!app.config.files_exclude.is_empty()).then(|| app.config.files_exclude.join(", ")),
            t!("settings-files-exclude-placeholder"),
        ),
        Setting::FilesCustomFormats => (
            (!app.config.files_custom_formats.is_empty())
                .then(|| app.config.files_custom_formats.join(", ")),
            t!("settings-files-custom-formats-placeholder"),
        ),
        Setting::TemplatesFolder => (
            app.config.templates_folder.clone(),
            t!("settings-templates-folder-placeholder"),
        ),
        Setting::TemplateDateFormat => (
            app.config.template_date_format.clone(),
            crate::app::workspace::templates::DEFAULT_DATE_FORMAT,
        ),
        Setting::TemplateTimeFormat => (
            app.config.template_time_format.clone(),
            crate::app::workspace::templates::DEFAULT_TIME_FORMAT,
        ),
        Setting::SpellCheckDictionary => (
            app.config
                .markdown_spell_check_dictionary
                .as_ref()
                .filter(|v| !v.is_empty())
                .map(|v| v.join(", ")),
            t!("settings-spell-dict-placeholder"),
        ),
        #[cfg(not(target_arch = "wasm32"))]
        Setting::Desktop(crate::layout::DesktopSetting::ExportPandocPath) => (
            app.config.export_pandoc_path.clone(),
            t!("settings-export-pandoc-placeholder"),
        ),
        Setting::ExportSubpageName => app.export_subpage_field_display(),
        #[cfg(feature = "experimental-modules")]
        Setting::SyncFormRemoteUrl
        | Setting::SyncFormBucketOrRepo
        | Setting::SyncFormPrefixOrBranch
        | Setting::SyncFormRegion => app.sync_subpage_field_display(row.setting),
        _ => (app.config.editor_font.clone(), t!("settings-font-default")),
    };

    widgets::text_input(
        app,
        frame,
        row.control,
        widgets::InputState {
            placeholder,
            configured,
            font_combo,
            enabled,
            editing,
            menu_open,
            has_error,
        },
        clip,
        editing_state,
    )
}
