//! 设置浮层（⌘,）的绘制：盖住整个窗口的模态卡片，左侧是分类栏，右侧是当前页。
//!
//! 分类、滚动位置和控件状态来自 `app::settings`；本模块按 [`SettingsLayout`] 给出的
//! 几何绘制，并记录当前页中各控件的可点击区域。

pub(crate) mod agent;
mod extensions;
mod keys;
mod sound;
mod sync;
mod themes;

use std::borrow::Cow;

use plinth_render::{Color, FontKind, Frame, Rect};

use super::*;
use crate::app::DialogCache;
use crate::app::Focus;
use crate::icons::Direction;
use crate::layout::{
    Setting, SettingControl, SettingRow, SettingsLayout, SettingsPage, SettingsPart, StepperParts,
    THEME_CHOICES, settings_thumb, theme_segment,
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

    // 分为两栏：左侧用窗口底色，右侧用编辑区底色，中间不绘制分隔线。阴影和细边另行绘制。
    if app.settings.standalone {
        frame.rect(layout.card, p.editor_bg);
        frame.rect(layout.nav, p.frame_bg);
        frame.rect(
            Rect::new(layout.nav.right() - 1.0, layout.nav.y, 1.0, layout.nav.h),
            p.separator,
        );
    } else {
        frame.rounded(layout.card, p.editor_bg, RADIUS_CARD);
        let r = RADIUS_CARD;
        frame.rect_corners(layout.nav, p.frame_bg, [r, 0.0, 0.0, r], layout.card);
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
    } else if layout.page == SettingsPage::Sound && !layout.searching {
        frame.within(layout.body, |frame| sound::draw(app, frame, layout.body))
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
    let p = &app.palette;
    let search = layout.search;
    let focused = app.focus == Focus::SettingsSearch;
    if focused {
        frame.rounded(search.inset(-1.5, -1.5), p.accent, RADIUS_ROW + 1.5);
    }
    frame.rounded(search, p.editor_bg, RADIUS_ROW);
    if !focused {
        keys::outline(frame, p.border, search);
    }
    let cy = search.y + search.h / 2.0;
    icons::magnifier(frame, (search.x + 14.0, cy), p.text_dim, search);
    let x = search.x + 26.0;
    let area = Rect::new(x, search.y, (search.right() - 8.0 - x).max(0.0), search.h);
    let placeholder = t!("settings-search-placeholder");
    let mut field = std::mem::take(&mut app.settings.search);
    let caret = crate::view::draw_bar_field(app, frame, area, &mut field, placeholder, focused);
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
            SettingsPage::Agent => app.motion.module_fx.agent.opacity(app.agent_enabled()),
            SettingsPage::Extensions => app
                .motion
                .module_fx
                .extensions
                .opacity(app.extensions_enabled()),
            _ => 1.0,
        };
        let full = Rect::new(row.x, row.y, row.w, layout.nav_row_height);
        frame.with_opacity(opacity, |frame| {
            draw_nav_row(app, frame, layout, page, row, full);
        });
    }
}

fn draw_beta_badge(app: &App, frame: &mut Frame<'_>, x: f32, row: Rect, clip: Rect) {
    let p = &app.palette;
    let label = t!("settings-badge-beta");
    let text_w = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
    let h = 18.0_f32.min((row.h - 4.0).max(14.0));
    let w = text_w + 12.0;
    let rect = Rect::new(x, row.y + (row.h - h) / 2.0, w, h);
    if rect.right() > clip.right() {
        return;
    }
    frame.rect_clipped(rect, p.group_bg, h / 2.0, clip);
    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, h / 2.0);
    frame.stroke(&outline, 1.0, p.border, clip);
    ui_text_small(frame, app, rect.x + 6.0, rect, label, p.text_muted, clip);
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
    // 当前分类使用与顶栏视图切换相同的选中样式：凸起底色（深色配色亮一档）加一圈细边；
    // 悬停只铺浅色。两者仅靠底色深浅区分时难以辨认当前页，因此选中项额外加细边。
    if current {
        let (raised, edge) = super::controls::segment_colors(p, p.sidebar_bg);
        frame.rect_clipped(row, edge, RADIUS_ROW, layout.nav);
        frame.rect_clipped(row.inset(0.5, 0.5), raised, RADIUS_ROW - 0.5, layout.nav);
    } else if hovered {
        frame.rect_clipped(row, p.hover, RADIUS_ROW, layout.nav);
    }

    let icon = (full.x + 16.0, full.y + full.h / 2.0);
    match page {
        SettingsPage::Appearance => icons::appearance(frame, icon, p.text_muted, layout.nav),
        SettingsPage::Editor => icons::code(frame, icon, p.text_muted, layout.nav),
        SettingsPage::Sound => icons::sound(frame, icon, p.text_muted, layout.nav),
        SettingsPage::Agent => icons::brackets(frame, icon, p.text_muted, layout.nav),
        SettingsPage::Extensions => icons::code(frame, icon, p.text_muted, layout.nav),
        SettingsPage::Terminal => icons::console(frame, icon, p.text_muted, layout.nav),
        SettingsPage::Keys => icons::keyboard(frame, icon, p.text_muted, layout.nav),
        SettingsPage::General => icons::gear(frame, icon, p.text_muted, layout.nav),
        SettingsPage::Workspace => icons::folder_small(frame, icon, p.text_muted, layout.nav),
        SettingsPage::ImportExport => icons::import_export(frame, icon, p.text_muted, layout.nav),
    }
    let color = if current { p.text } else { p.text_muted };
    let beta_reserve = if page == SettingsPage::Agent {
        frame.measure(FontKind::Ui, app.fonts.ui_small, t!("settings-badge-beta")) + 20.0
    } else {
        0.0
    };
    let title = truncate_end(
        frame,
        page.title(),
        app.fonts.ui,
        (full.w - 38.0 - beta_reserve).max(0.0),
    );
    let end = ui_text(frame, app, full.x + 32.0, full, &title, color, layout.nav);
    if page == SettingsPage::Agent {
        draw_beta_badge(app, frame, end + 6.0, full, layout.nav);
    }
}

/// 绘制标题「设置 › 外观」和右上角的关闭按钮；标题各段之间用箭头隔开，与状态栏中的路径样式相同。
///
/// 标题下方不画分隔线：内容滚到标题下面时直接被裁去。
fn draw_header(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let p = &app.palette;
    let header = layout.header;
    let x = header.x + SETTINGS_PAD;
    let page = if layout.searching {
        t!("settings-search-results")
    } else {
        layout.page.title()
    };
    if app.settings.standalone {
        let size = (app.fonts.ui * 1.85).clamp(20.0, 29.0);
        let metrics = frame.metrics(FontKind::Ui, size);
        let y = baseline_in(header, metrics.ascent, metrics.descent);
        frame.text_faux(
            FontKind::Ui,
            Faux {
                bold: true,
                italic: false,
                weight: None,
            },
            size,
            x,
            y,
            page,
            p.text,
            header,
        );
        if !layout.searching && layout.page == SettingsPage::Agent {
            let page_w = frame.measure(FontKind::Ui, size, page);
            draw_beta_badge(app, frame, x + page_w + 10.0, header, header);
        }
        return;
    }
    let title = t!("settings-title");
    let x = ui_text(frame, app, x, header, title, p.text_muted, header);
    let arrow = (x + 10.0, header.y + header.h / 2.0);
    icons::chevron(frame, arrow, 6.5, Direction::Right, p.text_dim, header);
    let end = ui_text(frame, app, x + 20.0, header, page, p.text, header);
    if !layout.searching && layout.page == SettingsPage::Agent {
        draw_beta_badge(app, frame, end + 8.0, header, header);
    }

    let close = layout.close;
    let hovered = app.settings.hover == Some(SettingsPart::Close);
    draw_button(frame, p, close, layout.card, hovered, false);
    icons::close(frame, center(close), 7.0, p.text_muted, close);
}

/// 绘制标题下方的各组设置：组上方是小标题，每组一块圆角底色，行与行之间一条细线。
///
/// 返回输入框内光标的矩形（供输入法候选框定位）。
fn draw_body(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) -> Option<Rect> {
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
        let label = truncate_end(frame, title, app.fonts.ui_small, rect.w);
        ui_text_small(frame, app, rect.x, *rect, &label, p.text_muted, body);
    }
    for &group in &layout.groups {
        frame.rect_clipped(group, p.group_bg, RADIUS_BAR, body);
    }
    for &line in &layout.separators {
        frame.rect_clipped(line, p.separator, 0.0, body);
    }

    let mut caret = None;
    for row in &layout.rows {
        if row.row.bottom() < body.y || row.row.y > body.bottom() {
            continue;
        }
        caret = caret.or(draw_row(app, frame, row, body));
    }
    themes::draw(app, frame, layout);
    sync::draw(app, frame, layout);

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

fn draw_row(app: &mut App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) -> Option<Rect> {
    let p = &app.palette;
    let selected = app.settings.keyboard
        && app.settings.selected == row.setting
        && matches!(app.focus, Focus::Settings | Focus::Setting);
    let action = row.setting.control() == SettingControl::Action;
    let hovered = app.settings.hover == Some(SettingsPart::Action(row.setting));
    if row.setting.is_theme_action() && !app.settings_searching() {
        let label = if matches_theme_directory(row.setting) {
            t!("settings-themes-open")
        } else {
            row.setting.label()
        };
        frame.within(clip, |frame| {
            draw_action_button(
                app,
                frame,
                row.control,
                label,
                ButtonRole::Normal,
                true,
                hovered || selected,
            );
        });
        return None;
    }
    if action && (hovered || selected) {
        let color = if selected {
            p.selected_inactive
        } else {
            p.hover
        };
        frame.rect_clipped(row.row, color, RADIUS_ROW, clip);
    } else if selected {
        // 内缩 4 逻辑像素，使圆角在组的底色上清晰可见。
        frame.rect_clipped(
            row.row.inset(4.0, 4.0),
            p.selected_inactive,
            RADIUS_ROW,
            clip,
        );
    }

    if action {
        let icon = (row.row.x + 14.0, icon_center_y(app, row.row, app.fonts.ui));
        icons::plus(frame, icon, 9.0, p.accent, clip);
        let text = row.setting.label();
        ui_text(frame, app, row.row.x + 26.0, row.row, text, p.accent, clip);
        return None;
    }

    let x = row.row.x + SETTINGS_INSET;
    let label_color = if app.settings.hover == Some(SettingsPart::Result(row.setting)) {
        p.accent
    } else {
        p.text
    };
    let room = crate::layout::description_room(row.row, row.control);
    let badge_reserve = if row.setting == Setting::ExperimentalAgent {
        frame.measure(FontKind::Ui, app.fonts.ui_small, t!("settings-badge-beta")) + 20.0
    } else {
        0.0
    };
    let max_label_width = if row.setting == Setting::KeySearch {
        (row.row.w - SETTINGS_INSET * 2.0 - 20.0).max(0.0)
    } else {
        (room - badge_reserve).max(0.0)
    };
    let label = truncate_end(frame, row.setting.label(), app.fonts.ui, max_label_width);
    let editing = matches!(&app.settings.editing, Some((s, _)) if *s == row.setting);
    // 字体名无法识别时，用红色小字写在输入框左侧。
    let error = match &app.settings.error {
        Some((setting, error)) if *setting == row.setting => Some(error.clone()),
        _ => None,
    };
    let tall = row.row.h >= SETTINGS_ROW_TALL;
    match row.setting.control() {
        _ if tall => {
            let (top, bottom) = two_lines(row.row);
            let end = ui_text(frame, app, x, top, &label, label_color, clip);
            if row.setting == Setting::ExperimentalAgent {
                draw_beta_badge(app, frame, end + 8.0, top, clip);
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
                    let text = if setting == Setting::AgentInstallCli {
                        if crate::shell_command::agent_cli_installed() {
                            t!("settings-agent-install-cli-done")
                        } else if crate::shell_command::bundled_agent_cli().is_some() {
                            t!("settings-agent-install-cli-desc")
                        } else {
                            t!("settings-agent-install-cli-missing")
                        }
                    } else if setting == Setting::WorkspaceImageFolder
                        && app.workspace_config_root().is_none()
                    {
                        t!("settings-workspace-image-folder-no-workspace")
                    } else if setting == Setting::WorkspaceConfig
                        && app.settings_workspace_config().is_none()
                    {
                        t!("settings-workspace-config-no-folder")
                    } else if setting == Setting::DefaultMarkdownApp {
                        match app.settings.default_markdown_status {
                            crate::app::DefaultMarkdownStatus::Default => {
                                t!("settings-default-markdown-app-done")
                            }
                            crate::app::DefaultMarkdownStatus::Available => {
                                t!("settings-default-markdown-app-desc")
                            }
                            crate::app::DefaultMarkdownStatus::Unavailable => {
                                t!("settings-default-markdown-app-missing")
                            }
                        }
                    } else {
                        setting.description().unwrap_or_default()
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
                        ui_text_small(frame, app, x, at, &line, p.text_muted, clip);
                    }
                }
            }
        }
        _ => {
            let end = ui_text(frame, app, x, row.row, &label, label_color, clip);
            if let Some(error) = error {
                let room = (row.control.x - 12.0 - end - 16.0).max(0.0);
                let error = ellipsize(frame, &error, app.fonts.ui_small, room);
                let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &error);
                let at = row.control.x - 12.0 - w;
                ui_text_small(frame, app, at, row.row, &error, p.error, clip);
            }
        }
    }

    match row.setting.control() {
        SettingControl::Font | SettingControl::Text => draw_field(app, frame, row, clip),
        SettingControl::Number => draw_number_field(app, frame, row, clip),
        SettingControl::Command if editing => draw_field(app, frame, row, clip),
        SettingControl::Command | SettingControl::Choice => {
            let text = app.settings_popup_label(row.setting);
            let dim = matches!(
                (row.setting, app.theme_choice),
                (Setting::LightTheme, ThemeChoice::Dark) | (Setting::DarkTheme, ThemeChoice::Light)
            );
            let hovered = hovered || app.settings.hover == Some(SettingsPart::Field(row.setting));
            super::controls::popup_value(
                app,
                frame,
                row.control,
                &text,
                dim,
                hovered && !dim,
                clip,
            );
            None
        }
        SettingControl::Switch => {
            draw_switch(app, frame, row, clip);
            None
        }
        SettingControl::Search => {
            let icon = (row.row.right() - SETTINGS_INSET - 4.0, center(row.row).1);
            icons::chevron(frame, icon, 7.0, Direction::Right, p.text_dim, clip);
            None
        }
        SettingControl::Action => None,
        SettingControl::Link | SettingControl::CopyValue => {
            draw_link(app, frame, row, clip);
            None
        }
        SettingControl::Button => {
            match row.setting {
                #[cfg(not(target_arch = "wasm32"))]
                Setting::ThemesDirectory | Setting::InstallTheme => {
                    let label = match row.setting {
                        Setting::InstallTheme => t!("settings-install-theme"),
                        _ => t!("settings-themes-open"),
                    };
                    draw_action_button(
                        app,
                        frame,
                        row.control,
                        label,
                        ButtonRole::Normal,
                        true,
                        hovered,
                    );
                }
                // 不支持应用内更新时说明行已写明原因，不显示按钮；正在检查、下载时按钮变淡。
                Setting::Updates => {
                    if app.updates_supported() {
                        let update = app.settings_update_action();
                        let enabled = update.is_some() || app.can_check_updates();
                        let label = update.unwrap_or_else(|| t!("settings-check-now"));
                        let role = ButtonRole::Normal;
                        draw_action_button(app, frame, row.control, label, role, enabled, hovered);
                    }
                }
                Setting::AgentInstallCli => {
                    let installed = crate::shell_command::agent_cli_installed();
                    let bundled = crate::shell_command::bundled_agent_cli().is_some();
                    let label = if installed {
                        t!("settings-cli-installed")
                    } else {
                        t!("settings-install-cli")
                    };
                    let enabled = !installed && bundled;
                    draw_action_button(
                        app,
                        frame,
                        row.control,
                        label,
                        ButtonRole::Normal,
                        enabled,
                        hovered,
                    );
                }
                Setting::ExtensionsDirectory => {
                    #[cfg(not(target_arch = "wasm32"))]
                    draw_action_button(
                        app,
                        frame,
                        row.control,
                        t!("settings-extensions-open-dir"),
                        ButtonRole::Normal,
                        true,
                        hovered,
                    );
                }
                Setting::ExtensionsReload => {
                    draw_action_button(
                        app,
                        frame,
                        row.control,
                        t!("settings-extensions-reload"),
                        ButtonRole::Normal,
                        true,
                        hovered,
                    );
                }
                Setting::WorkspaceConfig => {
                    draw_action_button(
                        app,
                        frame,
                        row.control,
                        t!("settings-workspace-config-open"),
                        ButtonRole::Normal,
                        app.settings_workspace_config().is_some(),
                        hovered,
                    );
                }
                Setting::DefaultMarkdownApp => {
                    let status = app.settings.default_markdown_status;
                    let label = if status == crate::app::DefaultMarkdownStatus::Default {
                        t!("settings-is-default")
                    } else {
                        t!("settings-set-default")
                    };
                    let enabled = status == crate::app::DefaultMarkdownStatus::Available;
                    draw_action_button(
                        app,
                        frame,
                        row.control,
                        label,
                        ButtonRole::Normal,
                        enabled,
                        hovered,
                    );
                }
                #[cfg(not(target_arch = "wasm32"))]
                Setting::SyncAddICloudFolder
                | Setting::SyncAddFolder
                | Setting::SyncNow
                | Setting::SyncProfilesFile
                | Setting::ExportPresetsFile => {
                    let label = match row.setting {
                        Setting::SyncAddICloudFolder => t!("settings-sync-add-icloud-btn"),
                        Setting::SyncNow => t!("settings-sync-now-btn"),
                        Setting::SyncProfilesFile => t!("settings-sync-profiles-file-btn"),
                        Setting::ExportPresetsFile => t!("settings-export-presets-file-btn"),
                        _ => t!("settings-sync-add-folder-btn"),
                    };
                    draw_action_button(
                        app,
                        frame,
                        row.control,
                        label,
                        ButtonRole::Normal,
                        true,
                        hovered,
                    );
                }
                Setting::AgentInstallSkill
                | Setting::AgentSetupPrompt
                | Setting::AgentCliExamples
                | Setting::AgentHookCommand => {
                    draw_action_button(
                        app,
                        frame,
                        row.control,
                        t!("settings-copy"),
                        ButtonRole::Normal,
                        true,
                        hovered,
                    );
                }
                Setting::TypingSoundImport | Setting::TypingSoundDirectory => {
                    let label = if row.setting == Setting::TypingSoundImport {
                        t!("settings-sound-import-btn")
                    } else {
                        t!("settings-sound-open-dir-btn")
                    };
                    draw_action_button(
                        app,
                        frame,
                        row.control,
                        label,
                        ButtonRole::Normal,
                        true,
                        hovered,
                    );
                }
                _ => {}
            }
            None
        }
        SettingControl::Stepper => {
            draw_stepper(app, frame, row, clip);
            None
        }
        SettingControl::Themes => {
            draw_mode(app, frame, row, clip);
            None
        }
    }
}

/// 绘制「关于」页的链接：右对齐的显示名后跟外链箭头；在应用内打开的更新日志后跟朝右的箭头。
///
/// 悬停时只在内容处铺悬停底色（[`crate::layout::value_area`]），点击范围与之相同。
fn draw_link(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &app.palette;
    let text = crate::layout::about_value(row.setting).unwrap_or_default();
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
        Setting::Version => icons::copy(frame, center, p.text_dim, clip),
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
    let top = Rect::new(row.x, row.y + 5.0, row.w, 26.0);
    let bottom = Rect::new(row.x, top.bottom() - 2.0, row.w, 20.0);
    (top, bottom)
}

/// 绘制紧凑数字输入框（如「编辑器字体大小」）：平时为圆角胶囊底色加居中数字，
/// 点击进入编辑后显示强调色外框与光标。
fn draw_number_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    clip: Rect,
) -> Option<Rect> {
    let p = &app.palette;
    let rect = row.control;
    let radius = rect.h / 2.0;
    let editing = matches!(&app.settings.editing, Some((s, _)) if *s == row.setting);
    let hovered = app.settings.hover == Some(SettingsPart::Field(row.setting));

    if editing {
        frame.rect_clipped(rect.inset(-1.5, -1.5), p.accent, radius + 1.5, clip);
        frame.rect_clipped(rect, p.editor_bg, radius, clip);
        let area = rect.inset(10.0, 0.0);
        let focused = app.focus == Focus::Setting;
        let (setting, mut field) = app.settings.editing.take().expect("刚刚判断过在编辑");
        let caret = draw_bar_field(app, frame, area, &mut field, "16", focused);
        app.settings.editing = Some((setting, field));
        return caret;
    }

    let bg = if hovered {
        p.selected_inactive
    } else {
        p.hover
    };
    frame.rect_clipped(rect, bg, radius, clip);
    let (value, _, _) = app.setting_value(row.setting);
    let w = frame.measure(FontKind::Ui, app.fonts.ui, &value);
    let x = (rect.x + (rect.w - w) / 2.0).round();
    caps_label(frame, app, app.fonts.ui, (x, rect), &value, p.text, clip);
    None
}

/// 绘制字体名和正在输入的命令：平时是右对齐的一段文本（未设置时显示「系统默认」），
/// 悬停时铺输入框底色，点击后变成输入框，外圈为强调色（字体名无效时为错误色）。
///
/// 正在编辑时返回光标矩形，否则返回 `None`。
fn draw_field(app: &mut App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) -> Option<Rect> {
    let p = &app.palette;
    let rect = row.control;
    let editing = matches!(&app.settings.editing, Some((s, _)) if *s == row.setting);
    let hovered = app.settings.hover == Some(SettingsPart::Field(row.setting));
    let font = row.setting.control() == SettingControl::Font;
    let on_menu = font && app.settings.hover == Some(SettingsPart::FontMenu(row.setting));
    let hovered = hovered || on_menu;
    let (configured, placeholder) = match row.setting {
        Setting::TerminalFont => (
            app.config.terminal_font.clone(),
            t!("settings-terminal-font-default"),
        ),
        Setting::TerminalShell => (None, t!("settings-terminal-shell-placeholder")),
        Setting::WorkspaceImageFolder => (
            app.panels.project_image_folder.clone(),
            t!("settings-workspace-image-folder-placeholder"),
        ),
        Setting::ImageFolder => (app.config.markdown_image_folder.clone(), "."),
        Setting::ImageName => (app.config.markdown_image_name.clone(), "image"),
        #[cfg(not(target_arch = "wasm32"))]
        Setting::ExportPandocPath => (
            app.config.export_pandoc_path.clone(),
            t!("settings-export-pandoc-placeholder"),
        ),
        _ => (app.config.editor_font.clone(), t!("settings-font-default")),
    };
    // 字体输入框的文字不进入右端的下拉按钮。
    let area = if font {
        let button = crate::layout::font_menu_button(rect);
        Rect::new(
            rect.x + 10.0,
            rect.y,
            (button.x - rect.x - 10.0).max(0.0),
            rect.h,
        )
    } else {
        rect.inset(10.0, 0.0)
    };
    let draw_arrows = |app: &App, frame: &mut Frame<'_>| {
        if font {
            let arrows = (
                rect.right() - SETTINGS_GLYPH_PAD - 3.0,
                rect.y + rect.h / 2.0,
            );
            icons::up_down(frame, arrows, app.palette.text_dim, clip);
        }
    };

    if editing {
        let ring = if matches!(&app.settings.error, Some((s, _)) if *s == row.setting) {
            p.error
        } else {
            p.accent
        };
        frame.rect_clipped(rect.inset(-1.5, -1.5), ring, RADIUS_ROW + 1.5, clip);
        frame.rect_clipped(rect, p.editor_bg, RADIUS_ROW, clip);

        let focused = app.focus == Focus::Setting;
        let (setting, mut field) = app.settings.editing.take().expect("刚刚判断过在编辑");
        let caret = draw_bar_field(app, frame, area, &mut field, placeholder, focused);
        app.settings.editing = Some((setting, field));
        if on_menu {
            let button = crate::layout::font_menu_button(rect);
            frame.rect_clipped(button, p.hover, RADIUS_ROW, clip);
        }
        draw_arrows(app, frame);
        return caret;
    }

    if hovered {
        frame.rect_clipped(rect, p.hover, RADIUS_ROW, clip);
    }

    // 未设置时显示的「系统默认」「跟随编辑器」是菜单中的一项，与其他取值同色。
    let text = configured.map_or(Cow::Borrowed(placeholder), Cow::Owned);
    let color = p.text_muted;
    let size = app.fonts.ui;
    // 字体列表只写第一个字体，其后的后备字体以淡色的「+N」计数；字体名放不下时截去末尾，文件
    // 路径从中间截短以保留文件名。
    let list = if font {
        plinth_config::font_list(Some(&text))
    } else {
        Vec::new()
    };
    let (main, more) = match list.split_first() {
        Some((first, rest)) if !rest.is_empty() => (*first, format!(" +{}", rest.len())),
        Some((first, _)) => (*first, String::new()),
        None => (text.as_ref(), String::new()),
    };
    let more_w = frame.measure(FontKind::Ui, size, &more);
    let room = (area.w - more_w).max(0.0);
    let path = main.contains(['/', '\\']);
    let main = if font && !path {
        truncate_end(frame, main, size, room)
    } else {
        ellipsize(frame, main, size, room)
    };
    let w = frame.measure(FontKind::Ui, size, &main) + more_w;
    // 没有下拉按钮时文字的右缘与组内分隔线的右端对齐。
    let (right, area) = if font {
        (area.right(), area)
    } else {
        (rect.right() - SETTINGS_GLYPH_PAD, rect)
    };
    let x = right - w;
    let end = ui_text(frame, app, x, area, &main, color, area);
    if !more.is_empty() {
        ui_text(frame, app, end, area, &more, p.text_dim, area);
    }
    draw_arrows(app, frame);
    None
}

/// 绘制开关：圆角底色，开启时为强调色、圆钮在右侧，关闭时为灰色、圆钮在左侧。
///
/// 刚切换时圆钮滑到另一侧，强调色随之淡入或淡出。
fn draw_switch(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &app.palette;
    let track = row.control;
    let on = if app.switch_on(row.setting) { 1.0 } else { 0.0 };
    // 开启程度：0 为关闭，1 为开启，切换途中从原状态过渡到新状态。
    let t = match app.settings.switch_slide {
        Some((setting, clock)) if setting == row.setting => clock.between(1.0 - on, on),
        _ => on,
    };
    super::controls::switch(frame, p, track, t, clip);
}

/// 绘制数值步进控件：「− 13 ＋」。
///
/// 按钮平时没有底色，悬停时才有；到达可调范围的上下限时，对应一侧的按钮变淡。
fn draw_stepper(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &app.palette;
    let parts = StepperParts::new(row.control);
    let (value, at_min, at_max) = app.setting_value(row.setting);

    for (button, part, enabled) in [
        (parts.minus, SettingsPart::Decrease(row.setting), !at_min),
        (parts.plus, SettingsPart::Increase(row.setting), !at_max),
    ] {
        let hovered = enabled && app.settings.hover == Some(part);
        draw_button(frame, p, button, clip, hovered, false);

        let color = if enabled {
            p.text_muted
        } else {
            p.text_dim.alpha(p.text_dim.a * 0.5)
        };
        let c = center(button);
        match part {
            SettingsPart::Decrease(_) => icons::minus(frame, c, 8.0, color, clip),
            _ => icons::plus(frame, c, 8.0, color, clip),
        }
    }

    let w = frame.measure(FontKind::Ui, app.fonts.ui, &value);
    let x = (parts.value.x + (parts.value.w - w) / 2.0).round();
    caps_label(
        frame,
        app,
        app.fonts.ui,
        (x, parts.value),
        &value,
        p.text,
        clip,
    );
}

/// 绘制「模式」：跟随系统、浅色、深色三段的分段控件，样式与顶栏的视图切换相同——一条底槽，
/// 选中的那一段凸起，悬停的那一段铺浅色。
fn draw_mode(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &app.palette;
    let track = row.control;
    // 凸起的那一段：换了模式时从原来那一段滑过来（宽度也跟着变），先绘制，字压在上面。
    let index = |choice: ThemeChoice| THEME_CHOICES.iter().position(|c| c.0 == choice);
    let slot = index(app.theme_choice)
        .map(|i| theme_segment(track, i))
        .map(|to| match app.settings.mode_slide {
            Some((from, clock)) => match index(from).map(|i| theme_segment(track, i)) {
                Some(from) => Rect::new(
                    clock.between(from.x, to.x),
                    to.y,
                    clock.between(from.w, to.w),
                    to.h,
                ),
                None => to,
            },
            None => to,
        });
    super::controls::segment_track(frame, p, track, p.group_bg, slot, clip);
    for (i, &(choice, label)) in THEME_CHOICES.iter().enumerate() {
        let label = label();
        let segment = theme_segment(track, i);
        let selected = app.theme_choice == choice;
        let hovered = app.settings.hover == Some(SettingsPart::Theme(choice));
        if hovered && !selected {
            frame.rect_clipped(segment, p.hover, RADIUS_ROW, clip);
        }
        let color = if selected || hovered {
            p.text
        } else {
            p.text_muted
        };
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
        let x = (segment.x + (segment.w - w) / 2.0).round();
        ui_text_small(frame, app, x, segment, label, color, clip);
    }
}
