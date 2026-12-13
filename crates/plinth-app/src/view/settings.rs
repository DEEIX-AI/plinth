//! 设置浮层（⌘,）的绘制：盖住整个窗口的模态卡片，左侧是分类栏，右侧是当前页。
//!
//! 分类、滚动位置和控件状态来自 `app::settings`；本模块按 [`SettingsLayout`] 给出的
//! 几何绘制，并记录当前页中各控件的可点击区域。

pub(crate) mod agent;
pub(crate) mod demo;
mod extensions;
mod fonts;
mod keys;
mod sync;
mod theme_studio;
mod themes;
mod widgets;

use std::borrow::Cow;

use plinth_render::{FontKind, Frame, Rect};

use super::*;
use crate::app::DialogCache;
use crate::app::Focus;
use crate::icons::Direction;
use crate::layout::{
    Setting, SettingControl, SettingRow, SettingsLayout, SettingsPage, SettingsPart, settings_thumb,
};
use plinth_config::ThemeChoice;
use plinth_i18n::t;

/// 返回设置浮层的布局：绘制期间渲染器不在 `App` 中，文字改用 `frame` 量宽度。
fn layout(app: &App, frame: &mut Frame<'_>) -> SettingsLayout {
    app.settings_layout_with(&mut |size, text| frame.measure(FontKind::Ui, size, text))
}

/// 绘制设置浮层：遮罩、卡片、分类栏、标题和当前页的内容。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let layout = layout(app, frame);
    if app.settings.motion.is_some() {
        // 动画开头：底下的窗口已绘制完成，保存为快照；再绘制一张原大、不透明的卡片并保存，
        // 之后恢复底下的窗口。后续每帧直接用这两张快照（`draw_cached`），不必每帧重绘整个窗口
        // 和整张卡片（在 2× 缩放的屏幕上每帧需要二三十毫秒，动画只有几帧，会明显掉帧）。
        let base = frame.snapshot(frame.bounds());
        draw_dialog(app, frame, &layout);
        let card = frame.snapshot(layout.card);
        app.settings.cache = Some(DialogCache { base, card });
        draw_motion(app, frame, &layout);
        return;
    }

    // 遮罩颜色很淡，只略微压暗下层内容，卡片自身靠阴影浮起。遮罩铺满整个窗口（与动画途中相同），
    // 卡片移到哪里，下方都已压暗。
    let p = &app.palette;
    frame.rect(app.layout.window, p.scrim);
    // 开始滚动或拖动时保存已绘制的窗口和遮罩，期间不再重绘（`draw_scrolling`）。
    if app.settings.scrolled_at.is_some() && app.settings.scroll_base.is_none() {
        app.settings.scroll_base = Some(frame.snapshot(frame.bounds()));
    }
    super::draw_card_frame(frame, p, layout.card, RADIUS_CARD);
    draw_dialog(app, frame, &layout);
}

/// 绘制设置页滚动或拖动期间的一帧：恢复保存的窗口画面（含遮罩），只重绘卡片，返回 `true`。
///
/// 没有快照，或窗口尺寸、缩放比例已变化时返回 `false`，由调用方完整绘制并重新保存快照。
pub(crate) fn draw_scrolling(app: &mut App, frame: &mut Frame<'_>) -> bool {
    if !app.settings_reuses_base(frame.bounds(), frame.scale()) {
        return false;
    }
    let Some(base) = app.settings.scroll_base.take() else {
        return false;
    };
    // `tint` 全透明时 `restore_tinted` 原样恢复快照。
    frame.restore_tinted(&base, app.palette.scrim.alpha(0.0));
    app.settings.scroll_base = Some(base);
    let layout = layout(app, frame);
    super::draw_card_frame(frame, &app.palette, layout.card, RADIUS_CARD);
    draw_dialog(app, frame, &layout);
    true
}

/// 设置浮层出现、消失的动画途中：有开头存下的快照时，直接拿来绘制这一帧，返回 `true`；没有
/// 快照或窗口尺寸、缩放倍数变化时返回 `false`，照常绘制（绘制时重新保存快照）。
pub(crate) fn draw_cached(app: &mut App, frame: &mut Frame<'_>) -> bool {
    if app.settings.motion.is_none() {
        return false;
    }
    let layout = layout(app, frame);
    let scale = frame.scale();
    let fresh =
        app.settings.cache.as_ref().is_some_and(|c| {
            c.base.covers(frame.bounds(), scale) && c.card.covers(layout.card, scale)
        });
    if !fresh {
        return false;
    }
    draw_motion(app, frame, &layout);
    true
}

/// 绘制动画途中的一帧：恢复底下的窗口、压上淡入淡出的遮罩（一次绘制完成）；卡片当作一个图层叠
/// 上去，与 `⌘P` 面板、输入条用同一套方式（`super::blend_card`、`dialog_curve`）。
fn draw_motion(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let p = &app.palette;
    let curve = match app.settings.motion {
        Some((opening, clock)) => crate::app::animation::dialog_curve(opening, clock),
        None => (1.0, 1.0),
    };
    let Some(cache) = &app.settings.cache else {
        return;
    };
    // 卡片半透明时，透过卡片看到的下层也该压暗：遮罩铺满整个窗口。
    frame.with_opacity(curve.0, |frame| frame.restore_tinted(&cache.base, p.scrim));
    super::blend_card(frame, p, (layout.card, &cache.card), RADIUS_CARD, curve);
}

/// Draw the same settings controls directly into their native window.
pub(super) fn draw_window(app: &mut App, frame: &mut Frame<'_>) {
    let layout = layout(app, frame);
    draw_dialog(app, frame, &layout);
}

/// 绘制设置卡片：两栏、标题和当前页的内容。
fn draw_dialog(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let p = &app.palette;
    let canvas = widgets::canvas_bg(p);

    // 分为两栏：左侧用微冷导航灰底色，右侧用轻量纸面画布底色，使纯白设置卡片清晰浮起。
    let nav_bg = widgets::sidebar_bg(p);
    if app.settings.standalone {
        frame.rect(layout.card, canvas);
        frame.rect(layout.nav, nav_bg);
        frame.rect(
            Rect::new(layout.nav.right() - 1.0, layout.nav.y, 1.0, layout.nav.h),
            widgets::hairline(p),
        );
    } else {
        frame.rounded(layout.card, canvas, RADIUS_CARD);
        let r = RADIUS_CARD;
        frame.rect_corners(layout.nav, nav_bg, [r, 0.0, 0.0, r], layout.card);
        frame.rect(
            Rect::new(layout.nav.right() - 1.0, layout.nav.y, 1.0, layout.nav.h),
            widgets::hairline(p),
        );
    }

    let search_caret = draw_search(app, frame, layout);
    draw_nav(app, frame, layout);
    draw_header(app, frame, layout);

    // 滚动内容被限制在标题下方的区域内：滚到上方的行不会压在标题上，滚到下方的行不会绘制到
    // 卡片之外。「快捷键」页的搜索框在标题行中，由该页自行裁剪。
    let caret = if layout.page == SettingsPage::Keys && !layout.searching {
        keys::draw(app, frame, layout)
    } else if layout.page == SettingsPage::Agent && !layout.searching {
        frame.within(layout.body, |frame| agent::draw(app, frame, layout.body))
    } else if layout.page == SettingsPage::Extensions && !layout.searching {
        frame.within(layout.body, |frame| {
            extensions::draw(app, frame, layout.body)
        })
    } else {
        frame.within(layout.body, |frame| draw_body(app, frame, layout))
    };
    let caret = caret.or(search_caret);
    if caret.is_some() {
        app.ime.cursor = caret;
    }
}

/// 绘制分类栏顶部的搜索框，返回其中光标的矩形。
///
/// 样式与「快捷键」页的搜索框相同：编辑区底色，有焦点时外圈为强调色，没有焦点时一圈细边，
/// 左侧是放大镜图标。
fn draw_search(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) -> Option<Rect> {
    let focused = app.focus == Focus::SettingsSearch;
    let clear = layout.search_clear;
    let clear_hovered = app.settings.hover == Some(SettingsPart::SearchClear);
    let placeholder = t!("settings-search-placeholder");
    let mut field = std::mem::take(&mut app.settings.search);
    let caret = widgets::search_field(
        app,
        frame,
        layout.search,
        &mut field,
        placeholder,
        focused,
        clear,
        clear_hovered,
        layout.search.right() - 8.0,
    );
    app.settings.search = field;
    caret
}

/// 绘制分类栏：每项一个图标加名称，行样式与文件树的行相同：当前页铺选中底色，悬停的项铺淡底色。
fn draw_nav(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    for &(page, row) in &layout.pages {
        // 「终端」一项随模块开关淡入淡出（`App::track_modules`），高度在布局中按显示比例收放；
        // 图标和文字仍按整行的高度居中，不随高度挤压。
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
            draw_nav_row(app, frame, layout, page, row, full);
        });
    }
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

/// 绘制分类栏中的一项：`row` 是该项当前占的区域（底色），`full` 是整行高度的区域（图标、文字）。
fn draw_nav_row(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    page: SettingsPage,
    row: Rect,
    full: Rect,
) {
    let p = &app.palette;
    // 搜索时正文是各页的结果，不标出当前页。
    let current = page == layout.page && !layout.searching;
    let hovered = app.settings.hover == Some(SettingsPart::Page(page));
    if current {
        let active_bg = if p.dark {
            Color::hex(0xFFFFFF).alpha(0.105)
        } else {
            Color::hex(0x000000).alpha(0.068)
        };
        frame.rect_clipped(row, active_bg, RADIUS_ROW, layout.nav);
    } else if hovered {
        let hover_bg = if p.dark {
            Color::hex(0xFFFFFF).alpha(0.055)
        } else {
            Color::hex(0x000000).alpha(0.038)
        };
        frame.rect_clipped(row, hover_bg, RADIUS_ROW, layout.nav);
    }

    let icon_color = widgets::nav_icon_color(p, current);
    let icon = (full.x + 16.0, full.y + full.h / 2.0);
    match page {
        SettingsPage::General => icons::gear(frame, icon, icon_color, layout.nav),
        SettingsPage::Appearance => icons::appearance(frame, icon, icon_color, layout.nav),
        SettingsPage::Editor => icons::pencil(frame, icon, icon_color, layout.nav),
        SettingsPage::Markdown => icons::markdown(frame, icon, icon_color, layout.nav),
        SettingsPage::Workspace => icons::folder_small(frame, icon, icon_color, layout.nav),
        SettingsPage::Images => icons::image(frame, icon, icon_color, layout.nav),
        SettingsPage::Sync => icons::cloud_outline(frame, icon, icon_color, layout.nav),
        SettingsPage::ImportExport => icons::import_export(frame, icon, icon_color, layout.nav),
        SettingsPage::Keys => icons::keyboard(frame, icon, icon_color, layout.nav),
        SettingsPage::Agent => icons::brackets(frame, icon, icon_color, layout.nav),
        SettingsPage::Extensions => icons::puzzle(frame, icon, icon_color, layout.nav),
        SettingsPage::Terminal => icons::console(frame, icon, icon_color, layout.nav),
        SettingsPage::About => icons::info(frame, icon, icon_color, layout.nav),
    }
    let beta_reserve = if page.is_beta() {
        frame.measure(FontKind::Ui, app.fonts.ui_small, t!("settings-badge-beta")) + 20.0
    } else {
        0.0
    };
    let room = (full.w - 38.0 - beta_reserve).max(0.0);
    let end = if current {
        let title = widgets::truncate_medium_end(frame, page.title(), app.fonts.ui, room);
        widgets::ui_text_medium(
            frame,
            app,
            full.x + 32.0,
            full,
            &title,
            widgets::title_color(p),
            layout.nav,
        )
    } else {
        let title = truncate_end(frame, page.title(), app.fonts.ui, room);
        ui_text(
            frame,
            app,
            full.x + 32.0,
            full,
            &title,
            widgets::nav_label_color(p),
            layout.nav,
        )
    };
    if page.is_beta() {
        draw_beta_badge(app, frame, end + 6.0, full, layout.nav);
    }
}

/// 绘制右栏顶部页面大标题（与右上角关闭按钮）；静止时不画底部分隔线，仅在内容滚动后补一条发丝细线。
fn draw_header(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let p = &app.palette;
    let header = layout.header;
    let x = header.x + SETTINGS_PAD;
    if let (Some(sub_setting), Some(back)) = (
        layout.font_subpage.or(layout.detail_subpage),
        layout.subpage_back,
    ) && !layout.searching
    {
        let back_hovered = app.settings.hover == Some(SettingsPart::SubpageBack);
        if back_hovered {
            frame.rect_clipped(back, p.hover, RADIUS_ROW, header);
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
        widgets::label_bold(
            frame,
            app,
            sub_size,
            (back.x + 22.0, back),
            sub_title,
            widgets::title_color(p),
            header,
        );
        if !app.settings.standalone {
            let close = layout.close;
            let hovered = app.settings.hover == Some(SettingsPart::Close);
            draw_button(frame, p, close, layout.card, hovered, false);
            icons::close(frame, center(close), 7.0, p.text_muted, close);
        }
        if app.settings.scroll > 2.0 {
            frame.rect(
                Rect::new(header.x, header.bottom() - 1.0, header.w, 1.0),
                widgets::hairline(p),
            );
        }
        return;
    }

    let page = if layout.searching {
        t!("settings-search-results")
    } else {
        layout.page.title()
    };
    let title_size = (app.fonts.ui + 5.0).round();
    let end = widgets::label_bold(
        frame,
        app,
        title_size,
        (x, header),
        page,
        widgets::title_color(p),
        header,
    );
    if !layout.searching && layout.page.is_beta() {
        draw_beta_badge(app, frame, end + 10.0, header, header);
    }

    if !app.settings.standalone {
        let close = layout.close;
        let hovered = app.settings.hover == Some(SettingsPart::Close);
        draw_button(frame, p, close, layout.card, hovered, false);
        icons::close(frame, center(close), 7.0, p.text_muted, close);
    }
    if app.settings.scroll > 2.0 {
        frame.rect(
            Rect::new(header.x, header.bottom() - 1.0, header.w, 1.0),
            widgets::hairline(p),
        );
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

    let p = &{ app.palette };
    let body = layout.body;

    // 没有匹配的设置项：在正文顶部说明，与组内名称左对齐。
    if layout.searching && layout.rows.is_empty() {
        let x = body.x + SETTINGS_PAD + SETTINGS_INSET;
        let line = Rect::new(x, body.y, body.w, SETTINGS_ROW);
        let text = t!("settings-search-empty");
        ui_text(frame, app, x, line, text, p.text_muted, body);
        return None;
    }

    // 组标题使用小字号和淡色，避免与设置项争夺视觉重心。
    for (rect, title) in &layout.headings {
        widgets::section_heading(app, frame, *rect, title, body);
    }
    for &group in &layout.groups {
        widgets::card_surface(frame, p, group, body);
    }
    let divider = widgets::row_divider(p);
    for &line in &layout.separators {
        frame.rect_clipped(line, divider, 0.0, body);
    }

    let mut caret = None;
    for row in &layout.rows {
        if row.row.bottom() < body.y || row.row.y > body.bottom() {
            continue;
        }
        caret = caret.or(draw_row(app, frame, layout, row, body));
    }
    themes::draw(app, frame, layout);
    sync::draw(app, frame, layout);
    demo::draw(app, frame, layout);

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
#[cfg(not(target_arch = "wasm32"))]
fn matches_theme_directory(setting: Setting) -> bool {
    setting == Setting::ThemesDirectory
}

#[cfg(target_arch = "wasm32")]
fn matches_theme_directory(_: Setting) -> bool {
    false
}

fn draw_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    row: &SettingRow,
    clip: Rect,
) -> Option<Rect> {
    let p = &app.palette;
    let selected = app.settings.keyboard
        && app.settings.selected == row.setting
        && matches!(app.focus, Focus::Settings | Focus::Setting);
    let hovered = app.settings.hover == Some(SettingsPart::Action(row.setting));
    if row.setting.is_theme_action() && !app.settings_searching() {
        let label = if matches_theme_directory(row.setting) {
            t!("settings-themes-open")
        } else {
            row.setting.label()
        };
        widgets::button(
            app,
            frame,
            row.control,
            label,
            ButtonRole::Normal,
            true,
            hovered || selected,
            clip,
        );
        return None;
    }
    let status_subpage_entry = row.setting == Setting::StatusBar
        && app.switch_on(Setting::StatusBar)
        && !app.settings_searching();
    let entry_hovered = status_subpage_entry
        && app.settings.hover == Some(SettingsPart::SubpageEntry(Setting::StatusBar));
    if selected {
        // 内缩 4 逻辑像素，使圆角在组的底色上清晰可见。
        frame.rect_clipped(
            row.row.inset(4.0, 4.0),
            p.selected_inactive,
            RADIUS_ROW,
            clip,
        );
    } else if entry_hovered {
        frame.rect_clipped(row.row.inset(4.0, 4.0), p.hover, RADIUS_ROW, clip);
    }

    let x = row.row.x + SETTINGS_INSET;
    let dimmed = app.setting_dimmed(row.setting);
    let label_color = if app.settings.hover == Some(SettingsPart::Result(row.setting)) {
        p.accent
    } else if dimmed {
        p.text_muted
    } else {
        widgets::title_color(p)
    };
    let editing = matches!(&app.settings.editing, Some((s, _)) if *s == row.setting);
    let accent_swatch_pad = if row.setting == Setting::AccentColor && !editing {
        18.0
    } else if row.setting.opens_font_subpage() {
        30.0
    } else if status_subpage_entry {
        frame.measure(
            FontKind::Ui,
            app.fonts.ui_small,
            t!("settings-status-bar-customize"),
        ) + 26.0
    } else {
        0.0
    };
    let room = (crate::layout::description_room(row.row, row.control) - accent_swatch_pad).max(0.0);
    let is_beta_setting = row.setting == Setting::ExperimentalExtensions;
    let badge_reserve = if is_beta_setting {
        frame.measure(FontKind::Ui, app.fonts.ui_small, t!("settings-badge-beta")) + 20.0
    } else {
        0.0
    };
    let max_label_width = if row.setting == Setting::KeySearch {
        (row.row.w - SETTINGS_INSET * 2.0 - 20.0).max(0.0)
    } else {
        (room - badge_reserve).max(0.0)
    };
    let label =
        widgets::truncate_medium_end(frame, row.setting.label(), app.fonts.ui, max_label_width);
    // 字体名无法识别时，用红色小字写在输入框左侧。
    let error = match &app.settings.error {
        Some((setting, error)) if *setting == row.setting => Some(error.clone()),
        _ => None,
    };
    let tall = row.row.h >= SETTINGS_ROW_TALL;
    match row.setting.control() {
        _ if tall => {
            let (top, bottom) = two_lines(row.row);
            let end = widgets::ui_text_medium(frame, app, x, top, &label, label_color, clip);
            if is_beta_setting {
                draw_beta_badge(app, frame, end + 8.0, top, clip);
            } else if let Some(error) = error {
                let err_room = (row.control.x - 12.0 - end - 16.0).max(0.0);
                let error = ellipsize(frame, &error, app.fonts.ui_small, err_room);
                let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &error);
                let at = row.control.x - 12.0 - w;
                ui_text_small(frame, app, at, top, &error, p.error, clip);
            }
            let bottom = Rect::new(x, bottom.y, room, bottom.h);
            match row.setting {
                // 更新：说明换成当前的状态，找到新版本时用强调色。
                Setting::Updates => {
                    let (text, color) = super::status::update_status(app);
                    let text = ellipsize(frame, &text, app.fonts.ui_small, room);
                    ui_text_small(frame, app, x, bottom, &text, color, clip);
                }
                // 说明按布局时的宽度折行，最后一行仍放不下时在末尾截短。
                setting => {
                    let text = match setting {
                        Setting::AgentInstallCli => {
                            if crate::shell_command::agent_cli_installed() {
                                t!("settings-agent-install-cli-done")
                            } else if crate::shell_command::bundled_agent_cli().is_some() {
                                t!("settings-agent-install-cli-desc")
                            } else {
                                t!("settings-agent-install-cli-missing")
                            }
                        }
                        Setting::WorkspaceImageFolder if app.workspace_config_root().is_none() => {
                            t!("settings-workspace-image-folder-no-workspace")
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
                        Setting::ShellCommand => match crate::shell_command::placement() {
                            Some(placement) if crate::shell_command::is_installed(&placement) => {
                                t!("settings-shell-command-installed")
                            }
                            Some(_) => t!("settings-shell-command-desc"),
                            None if cfg!(target_os = "macos") => {
                                t!("settings-shell-command-unbundled")
                            }
                            None => t!("settings-shell-command-managed"),
                        },
                        _ => setting.description().unwrap_or_default(),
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
                        let at =
                            Rect::new(x, bottom.y + i as f32 * SETTINGS_DESC_LINE, room, bottom.h);
                        let desc_color = widgets::desc_color(p);
                        ui_text_small(frame, app, x, at, &line, desc_color, clip);
                    }
                }
            }
        }
        _ => {
            let end = widgets::ui_text_medium(frame, app, x, row.row, &label, label_color, clip);
            if let Some(error) = error {
                let right_edge = row.control.x - 12.0 - accent_swatch_pad;
                let room = (right_edge - end - 16.0).max(0.0);
                let error = ellipsize(frame, &error, app.fonts.ui_small, room);
                let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &error);
                let at = right_edge - w;
                ui_text_small(frame, app, at, row.row, &error, p.error, clip);
            }
        }
    }

    match row.setting.control() {
        SettingControl::Font | SettingControl::Text => draw_field(app, frame, row, clip),
        SettingControl::Command if editing => draw_field(app, frame, row, clip),
        SettingControl::Command | SettingControl::Choice => {
            if row.setting == Setting::AccentColor {
                let swatch = Rect::new(
                    row.control.x - 20.0,
                    row.control.y + (row.control.h - 12.0) / 2.0,
                    12.0,
                    12.0,
                );
                frame.rect_clipped(swatch, p.control_border, 6.0, clip);
                frame.rect_clipped(swatch.inset(1.0, 1.0), p.accent, 5.0, clip);
            }
            let text = app.settings_popup_label(row.setting);
            let enabled = !matches!(
                (row.setting, app.theme_choice),
                (Setting::LightTheme, ThemeChoice::Dark) | (Setting::DarkTheme, ThemeChoice::Light)
            );
            let hovered = hovered || app.settings.hover == Some(SettingsPart::Field(row.setting));
            if row.setting.opens_font_subpage() {
                draw_font_kind_chip(app, frame, row.setting, row.control, clip);
                widgets::subpage_trigger(app, frame, row.control, &text, enabled, hovered, clip);
            } else {
                let open = app.settings_menu_open(row.setting);
                widgets::select(app, frame, row.control, &text, enabled, hovered, open, clip);
            }
            None
        }
        SettingControl::Switch => {
            if status_subpage_entry {
                let cue = t!("settings-status-bar-customize");
                let cue_w = frame.measure(FontKind::Ui, app.fonts.ui_small, cue);
                let chevron_x = row.control.x - 14.0;
                let cy = row.row.y + row.row.h / 2.0;
                let cue_color = if entry_hovered {
                    p.accent
                } else {
                    p.text_muted
                };
                let chevron_color = if entry_hovered { p.accent } else { p.text_dim };
                ui_text_small(
                    frame,
                    app,
                    chevron_x - 8.0 - cue_w,
                    row.row,
                    cue,
                    cue_color,
                    clip,
                );
                icons::chevron(
                    frame,
                    (chevron_x, cy),
                    6.0,
                    Direction::Right,
                    chevron_color,
                    clip,
                );
            }
            let hovered = app.settings.hover == Some(SettingsPart::Switch(row.setting));
            let on = app.switch_on(row.setting);
            widgets::switch(
                app,
                frame,
                row.control,
                Some(row.setting),
                on,
                hovered,
                !app.setting_dimmed(row.setting)
                    && !(row.setting.is_sync_form_input() && !app.sync_form_can_edit()),
                clip,
            );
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
                widgets::button(
                    app,
                    frame,
                    row.control,
                    spec.label,
                    spec.role,
                    spec.enabled,
                    hovered,
                    clip,
                );
            }
            None
        }
        SettingControl::Stepper => {
            widgets::stepper(app, frame, row.control, row.setting, clip);
            None
        }
        SettingControl::Segmented => {
            widgets::segmented(app, frame, row.setting, row.control, layout, clip);
            None
        }
    }
}

/// 绘制「关于」页的链接：右对齐的显示名后跟外链箭头；在应用内打开的更新日志后跟朝右的箭头。
///
/// 悬停时只在内容处铺悬停底色（[`crate::layout::value_area`]），点击范围与之相同。
fn draw_link(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &app.palette;
    let text = app.settings_copy_text(row.setting).unwrap_or_default();
    let text_w = frame.measure(FontKind::Ui, app.fonts.ui, &text);
    let icon_w = crate::layout::LINK_ICON_W;
    let area = crate::layout::value_area(row.control, text_w + icon_w);
    if matches!(app.settings.hover, Some(SettingsPart::Link(setting) | SettingsPart::Copy(setting)) if setting == row.setting)
    {
        frame.rect_clipped(area, p.hover, RADIUS_ROW, clip);
    }
    let right = area.right() - SETTINGS_GLYPH_PAD;
    let center = (right - 4.5, area.y + area.h / 2.0);
    match row.setting {
        Setting::Version | Setting::SyncStatusOverview | Setting::SyncFormWorkspace => {
            icons::copy(frame, center, p.text_dim, clip)
        }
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
    let top = Rect::new(row.x, row.y + 7.0, row.w, 24.0);
    let bottom = Rect::new(row.x, top.bottom(), row.w, 20.0);
    (top, bottom)
}

fn draw_field(app: &mut App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) -> Option<Rect> {
    let editing = matches!(&app.settings.editing, Some((s, _)) if *s == row.setting);
    let hovered = app.settings.hover == Some(SettingsPart::Field(row.setting));
    let font_combo = row.setting.control() == SettingControl::Font;
    let menu_hovered =
        font_combo && app.settings.hover == Some(SettingsPart::FontMenu(row.setting));
    let enabled = !(row.setting == Setting::WorkspaceImageFolder
        && app.workspace_config_root().is_none())
        && !(row.setting.is_sync_form_input() && !app.sync_form_can_edit());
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
        Setting::AccentColor => (None, t!("settings-accent-color-placeholder")),
        Setting::WorkspaceImageFolder => (
            app.panels.project_image_folder.clone(),
            t!("settings-workspace-image-folder-placeholder"),
        ),
        Setting::ImageFolder => (app.config.markdown_image_folder.clone(), "."),
        Setting::ImageName => (app.config.markdown_image_name.clone(), "image"),
        Setting::FilesExclude => (
            (!app.config.files_exclude.is_empty()).then(|| app.config.files_exclude.join(", ")),
            t!("settings-files-exclude-placeholder"),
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
        Setting::ExportPandocPath => (
            app.config.export_pandoc_path.clone(),
            t!("settings-export-pandoc-placeholder"),
        ),
        Setting::ExportSubpageName
        | Setting::SyncFormRemoteUrl
        | Setting::SyncFormBucketOrRepo
        | Setting::SyncFormPrefixOrBranch
        | Setting::SyncFormRegion => app.detail_subpage_field_display(row.setting),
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
            hovered,
            menu_hovered,
            menu_open,
            has_error,
        },
        clip,
    )
}

/// 在外观 → 字体触发器左侧绘制 24×20 实时字体字形徽标（Aa / 永 / H1 / {}）。
fn draw_font_kind_chip(
    app: &App,
    frame: &mut Frame<'_>,
    setting: Setting,
    control: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let chip = Rect::new(
        control.x - 30.0,
        control.y + (control.h - 20.0) / 2.0,
        24.0,
        20.0,
    );
    if chip.right() < clip.x || chip.x > clip.right() {
        return;
    }
    frame.rect_clipped(chip, widgets::pill_bg(p, false), RADIUS_ROW + 1.0, clip);

    let (kind, glyph, bold) = match setting {
        Setting::UiFont => (FontKind::Ui, "Aa", false),
        Setting::BodyFont => (FontKind::Body, "永", false),
        Setting::HeadingFont => (FontKind::Heading, "H1", true),
        _ => (FontKind::Mono, "{}", false),
    };
    let size = app.fonts.ui_small;
    let w = frame.measure(kind, size, glyph);
    let metrics = frame.metrics(kind, size);
    let x = chip.x + ((chip.w - w) / 2.0).max(0.0);
    let y = baseline_in(chip, metrics.ascent, metrics.descent);
    frame.text_faux(
        kind,
        crate::view::Faux {
            bold,
            italic: false,
            weight: None,
        },
        size,
        x,
        y,
        glyph,
        p.text_dim,
        chip.intersect(clip),
    );
}
