//! 开始页的操作和最近项目。

use plinth_i18n::t;
use plinth_render::{Faux, FontKind, Frame, Rect};

use super::*;
use crate::app::OverlayHover;
use crate::app::StartAction;

mod setup;

const WIDTH: f32 = 404.0;
const HEADER_H: f32 = 44.0;
const SECTION_TITLE: f32 = 26.0;
const RECENT_ROW: f32 = 46.0;
const PREVIEW_SHOWN: usize = 3;
const MORE_ROW: f32 = 28.0;
const MAX_SHOWN: usize = 8;

/// 应用主图标 SVG，启动页仅在首次绘制时按 128×128 栅格化并复用。
const APP_ICON_SVG: &str = include_str!("../../../assets/icon.svg");

fn app_icon() -> Option<&'static plinth_preview::image::Pixels> {
    static ICON: std::sync::LazyLock<Option<plinth_preview::image::Pixels>> =
        std::sync::LazyLock::new(|| plinth_preview::svg::thumbnail(APP_ICON_SVG, None, 128).ok());
    ICON.as_ref()
}

fn actions() -> [(StartAction, Action, &'static str); 4] {
    [
        (
            StartAction::QuickOpen,
            Action::QuickOpen,
            t!("workspace-start-quick-open"),
        ),
        (
            StartAction::NewFile,
            Action::NewFile,
            t!("workspace-start-new-file"),
        ),
        (
            StartAction::OpenFolder,
            Action::OpenFolder,
            t!("workspace-start-open-folder"),
        ),
        (
            StartAction::Settings,
            Action::Settings,
            t!("workspace-start-settings"),
        ),
    ]
}

/// 只预留一行最近项目的高度，展开和折叠时上方按钮不移动。
pub(in crate::view) fn draw(app: &App, frame: &mut Frame<'_>) -> plinth_cpui::HitMap<StartAction> {
    if let Some(page) = app.setup_page() {
        let opacity = app.motion.setup_intro.map_or(1., |clock| clock.progress());
        return frame.with_opacity(opacity, |frame| setup::draw(app, frame, page));
    }
    let editor = app.layout.editor;
    let width = (editor.w - 40.0).clamp(0.0, WIDTH);
    if width == 0.0 {
        return plinth_cpui::HitMap::new();
    }
    let mut hits = plinth_cpui::HitMap::new();
    let compact = editor.h < 350.0;
    let row_h = if compact { 28.0 } else { 34.0 };
    let quick_h = row_h + 6.0;
    let gap = if compact { 8.0 } else { 18.0 };
    let actions = actions();
    let actions_h = quick_h + gap + (actions.len() - 1) as f32 * row_h;
    let show_recent = app.config.remember_recent_files != Some(false)
        && !(!app.notebook_sidebar() && (app.sidebar_open() || app.panels.sidebar.peek));
    let recent_h = if show_recent {
        gap + SECTION_TITLE + RECENT_ROW
    } else {
        0.0
    };
    let header_h = HEADER_H + if compact { 10.0 } else { 26.0 };
    let show_brand = editor.h >= actions_h + recent_h + header_h + 8.0;
    let height = actions_h + recent_h + if show_brand { header_h } else { 0.0 };
    let x = (editor.x + (editor.w - width) * 0.5).round();
    let mut y = (editor.y + ((editor.h - height) * 0.40).max(4.0)).round();
    if show_brand {
        draw_brand_header(app, frame, x + 6.0, y, width - 6.0, editor);
        y += header_h;
    }

    let p = &app.palette;
    for (action, key, label) in actions {
        let quick = action == StartAction::QuickOpen;
        let row = Rect::new(x, y, width, if quick { quick_h } else { row_h });
        let hovered = app.shell_hovered(row, editor)
            && !matches!(
                app.pointer.hover,
                crate::app::Hover::Overlay(OverlayHover::Start(StartAction::Update(_)))
            );
        if quick {
            let tier = if hovered {
                TintTier::Hover
            } else {
                TintTier::Subtle
            };
            frame.rect_clipped(row, p.tint_neutral(tier), p.bar_radius, editor);
        } else if hovered {
            frame.rect_clipped(row, p.hover_fill(), p.tab_radius, editor);
        }
        let icon_box = Rect::new(x + 12.0, y, 16.0, row.h);
        action_icon(
            app,
            frame,
            action,
            icon_box,
            if hovered { p.text } else { p.text_muted },
        );
        let text_x = x + 38.0;
        let mut right = row.right() - 12.0;
        let mut update_hit = None;
        if action == StartAction::Settings
            && !app.sidebar_footer_present()
            && let Some(update) = app.window_update()
        {
            let w = frame
                .measure(FontKind::Ui, app.fonts.ui_small, update.title())
                .ceil()
                + 34.0;
            let w = if right - text_x >= w + 74.0 { w } else { 26.0 };
            let button = Rect::new(right - w, row.y + (row.h - 24.0) / 2.0, w, 24.0);
            crate::view::status::draw_update_entry(app, frame, button, update);
            update_hit = Some((button, update));
            right -= w + 12.0;
        } else if let Some(shortcut) = keymap::shortcut(key) {
            let key_width = frame.measure(FontKind::Ui, app.fonts.ui_small, &shortcut) + 14.0;
            if right - text_x >= key_width + 68.0 {
                crate::view::editor::draw_keycap(
                    app,
                    frame,
                    row.inset(12.0, 0.0),
                    &shortcut,
                    editor,
                );
                right -= key_width + 12.0;
            }
        }
        let title = ellipsize(frame, label, app.fonts.ui, (right - text_x).max(0.0));
        ui_text(frame, app, text_x, row, &title, p.text, editor);
        hits.push(row.intersect(editor), action);
        // 更新按钮压在设置行之上，后追加以确保 `HitMap::at` 逆序查找时优先命中。
        if let Some((button, update)) = update_hit {
            hits.push(button, StartAction::Update(update));
        }
        y = row.bottom() + if quick { gap } else { 0.0 };
    }
    if show_recent {
        draw_recent(app, frame, x, y + gap, width, editor, &mut hits);
    }
    hits
}

fn draw_recent(
    app: &App,
    frame: &mut Frame<'_>,
    x: f32,
    mut y: f32,
    w: f32,
    editor: Rect,
    out: &mut plinth_cpui::HitMap<StartAction>,
) {
    let p = &app.palette;
    let expanded = app.history.start_recent_expanded;
    let heading = Rect::new(x, y, w, SECTION_TITLE);
    let ink = if app.shell_hovered(heading, editor) {
        p.text
    } else {
        p.text_muted
    };
    let direction = if expanded {
        icons::Direction::Down
    } else {
        icons::Direction::Right
    };
    icons::chevron(
        frame,
        (x + 13.0, y + SECTION_TITLE * 0.5),
        5.0,
        direction,
        ink,
        editor,
    );
    let heading_baseline = ui_baseline(app, heading, app.fonts.ui_small);
    frame.text_faux(
        FontKind::Ui,
        Faux {
            bold: false,
            italic: false,
            weight: Some(500),
        },
        app.fonts.ui_small,
        x + 25.0,
        heading_baseline,
        t!("workspace-start-section-recent"),
        ink,
        editor,
    );
    out.push(heading.intersect(editor), StartAction::ToggleRecent);
    if !expanded {
        return;
    }
    y += SECTION_TITLE;
    let available_h = (editor.bottom() - y).max(0.0);
    let max_fit = (available_h / RECENT_ROW).floor().max(0.0) as usize;
    let recent_folders = app.recent_workspace_items(true, usize::MAX);
    let recent_files = app.recent_file_items_filtered();
    let total_folders = recent_folders.len();
    let total_files = recent_files.len();
    let total_available = (total_files + total_folders).min(MAX_SHOWN);
    let (limit, toggle_more) = if app.history.start_recent_show_all {
        if total_available > PREVIEW_SHOWN && available_h >= RECENT_ROW + MORE_ROW {
            let fit_with_btn = ((available_h - MORE_ROW) / RECENT_ROW).floor().max(0.0) as usize;
            let with_btn = fit_with_btn.min(MAX_SHOWN);
            if with_btn > PREVIEW_SHOWN {
                (with_btn, Some(false))
            } else {
                (max_fit.min(MAX_SHOWN), None)
            }
        } else {
            (max_fit.min(MAX_SHOWN), None)
        }
    } else if total_available > PREVIEW_SHOWN
        && available_h >= (PREVIEW_SHOWN as f32) * RECENT_ROW + MORE_ROW
        && max_fit > PREVIEW_SHOWN
    {
        (PREVIEW_SHOWN, Some(true))
    } else {
        (max_fit.min(PREVIEW_SHOWN), None)
    };
    // 同时有文件和文件夹时给两者留位置，跳过当前打开的工作区。
    let reserved = recent_folders.iter().take(limit / 2).count();
    let files = recent_files
        .iter()
        .take(limit - reserved)
        .enumerate()
        .map(|(i, &path)| (StartAction::RecentFile(i), path, None));
    let folders = recent_folders.iter().take(limit).map(|item| {
        (
            StartAction::Recent(item.state_index),
            item.path.as_path(),
            Some(item),
        )
    });
    let mut entries = files.chain(folders).take(limit).peekable();
    if entries.peek().is_none() {
        ui_text_small(
            frame,
            app,
            x + 25.0,
            Rect::new(x, y, w, RECENT_ROW),
            t!("workspace-start-empty"),
            p.text_muted,
            editor,
        );
        return;
    }
    for (open, path, workspace_item) in entries {
        let row = Rect::new(x, y, w, RECENT_ROW);
        let hovered = app.shell_hovered(row, editor);
        if let Some(item) = workspace_item {
            let close = super::draw_recent_workspace_row(app, frame, row, item, hovered, editor);
            out.push(row, open);
            // ✕ 压在整行之上，后追加以确保 `HitMap::at` 逆序查找时优先命中。
            out.push(close, StartAction::Forget(item.state_index));
        } else {
            if hovered {
                frame.rect_clipped(row, p.hover_fill(), p.tab_radius, editor);
            }
            let name = app.workspace_name(path);
            let at = (x + 12.0, center(row).1);
            draw_file_icon(frame, app, at, &name, editor);
            let text_x = x + if app.show_file_icons() { 36.0 } else { 12.0 };
            let room = (row.right() - 12.0 - text_x).max(0.0);
            let label = Rect::new(text_x, y, room, row.h);
            draw_location_label(app, frame, label, &name, path.parent(), editor);
            out.push(row, open);
        }
        y += RECENT_ROW;
    }
    if let Some(expand_more) = toggle_more {
        let more_row = Rect::new(x, y, w, MORE_ROW);
        let hovered = app.shell_hovered(more_row, editor);
        if hovered {
            frame.rect_clipped(more_row, p.hover_fill(), 8.0, editor);
        }
        let ink = if hovered { p.text_muted } else { p.text_dim };
        let direction = if expand_more {
            icons::Direction::Down
        } else {
            icons::Direction::Up
        };
        icons::chevron(
            frame,
            (x + 13.0, y + MORE_ROW * 0.5),
            4.5,
            direction,
            ink,
            editor,
        );
        let label = if expand_more {
            t!("workspace-start-recent-more")
        } else {
            t!("workspace-start-recent-less")
        };
        ui_text_small(frame, app, x + 25.0, more_row, label, ink, editor);
        out.push(more_row.intersect(editor), StartAction::ToggleRecentMore);
    }
}

pub(in crate::view) fn draw_app_icon(frame: &mut Frame<'_>, tile: Rect, clip: Rect) {
    if let Some(pixels) = app_icon() {
        // icon.svg 在 1024×1024 画布内居中绘制 920×920 圆角底板（四周各有 52 透明边距）。
        let inset = tile.w * (52.0 / 920.0);
        let icon_rect = Rect::new(
            tile.x - inset,
            tile.y - inset,
            tile.w + inset * 2.0,
            tile.h + inset * 2.0,
        );
        frame.pixels_scaled(icon_rect, pixels.width, pixels.height, &pixels.rgba, clip);
    }
}

fn draw_brand_header(app: &App, frame: &mut Frame<'_>, x: f32, y: f32, w: f32, clip: Rect) {
    let p = &app.palette;
    let tile = Rect::new(x, y + 2.0, 40.0, 40.0);
    draw_app_icon(frame, tile, clip);

    let text_x = x + 54.0;
    let text_w = (w - 54.0).max(0.0);
    let title_size = app.fonts.ui + 9.0;
    let top_row = Rect::new(text_x, y, text_w, 25.0);
    let baseline = ui_baseline(app, top_row, title_size);
    frame.text_faux(
        FontKind::Ui,
        Faux {
            bold: false,
            italic: false,
            weight: Some(600),
        },
        title_size,
        top_row.x,
        baseline,
        crate::layout::PRODUCT_NAME,
        p.text,
        clip,
    );

    let sub_row = Rect::new(text_x, y + 25.0, text_w, 18.0);
    let subtitle = match app.setup_page() {
        Some(crate::app::SetupPage::Appearance) => t!("workspace-setup-appearance-step").to_owned(),
        Some(crate::app::SetupPage::Workspace) => t!("workspace-setup-workspace-step").to_owned(),
        None => {
            #[cfg(test)]
            let version_label = plinth_version::VERSION;
            #[cfg(not(test))]
            let version_label = plinth_version::display_version();
            t!("workspace-start-version", version = version_label)
        }
    };
    let subtitle = ellipsize(frame, &subtitle, app.fonts.ui_small, text_w);
    ui_text_small(frame, app, text_x, sub_row, &subtitle, p.text_muted, clip);
}

/// 绘制快捷操作按钮左侧的图标。
fn action_icon(app: &App, frame: &mut Frame<'_>, action: StartAction, row: Rect, color: Color) {
    let (cx, cy) = (row.x + row.w / 2.0, row.y + row.h / 2.0);
    let clip = app.layout.editor;

    match action {
        StartAction::Settings => icons::gear(frame, (cx, cy), color, clip),
        StartAction::NewFile => icons::new_file(frame, (cx - 6.0, cy - 7.5), color, clip),
        StartAction::QuickOpen => icons::search(frame, (cx, cy), 1.0, color, clip),
        StartAction::OpenFolder => icons::folder(frame, (cx - 7.5, cy - 6.0), true, color, clip),
        StartAction::Setup(_)
        | StartAction::Update(_)
        | StartAction::Recent(_)
        | StartAction::Forget(_)
        | StartAction::RecentFile(_)
        | StartAction::ToggleRecent
        | StartAction::ToggleRecentMore => {}
    }
}
