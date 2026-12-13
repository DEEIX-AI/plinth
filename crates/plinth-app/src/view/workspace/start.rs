//! 开始页的操作和最近目录。

use plinth_i18n::t;
use plinth_render::{Faux, FontKind, Frame, Rect};

use super::*;
use crate::app::StartAction;

/// 内容列的宽度（逻辑像素）。
const WIDTH: f32 = 520.0;
/// 品牌头部的高度与间距（逻辑像素）。
const HEADER_H: f32 = 44.0;
const HEADER_GAP: f32 = 26.0;
/// 快捷操作每行的高度（逻辑像素）。
const ACTION_ROW: f32 = 36.0;
/// 「开始」与「最近」两段之间的留白（逻辑像素）。
const SECTION_GAP: f32 = 24.0;
/// 最近目录列表每行的高度（逻辑像素）。
const RECENT_ROW: f32 = 38.0;
/// 小标题的高度（逻辑像素）。
const SECTION_TITLE: f32 = 24.0;
/// 最近列表最多显示的目录数（个）。
const MAX_SHOWN: usize = 8;

/// 应用主图标 SVG，启动页仅在首次绘制时按 128×128 栅格化并复用。
const APP_ICON_SVG: &str = include_str!("../../../assets/icon.svg");

fn app_icon() -> Option<&'static plinth_preview::image::Pixels> {
    static ICON: std::sync::LazyLock<Option<plinth_preview::image::Pixels>> =
        std::sync::LazyLock::new(|| plinth_preview::svg::thumbnail(APP_ICON_SVG, None, 128).ok());
    ICON.as_ref()
}

/// 「开始」一段的操作：操作、用于显示快捷键的键位表动作；行上的文字见 [`action_label`]。
///
/// 只有 macOS 的选择器能同时选文件和目录，其他平台上打开文件和打开目录是两项。
const ACTIONS: &[(StartAction, Action)] = if cfg!(target_os = "macos") {
    &[
        (StartAction::Settings, Action::Settings),
        (StartAction::NewFile, Action::NewFile),
        (StartAction::Open, Action::OpenFile),
    ]
} else {
    &[
        (StartAction::Settings, Action::Settings),
        (StartAction::NewFile, Action::NewFile),
        (StartAction::Open, Action::OpenFile),
        (StartAction::OpenFolder, Action::OpenFolder),
    ]
};

/// 返回「开始」一段要显示的操作。
fn actions() -> &'static [(StartAction, Action)] {
    ACTIONS
}

/// 返回「开始」一段中操作 `action` 所在按钮上的文字。
fn action_label(action: StartAction) -> &'static str {
    match action {
        StartAction::Settings => t!("workspace-start-settings"),
        StartAction::NewFile => t!("workspace-start-new-file"),
        StartAction::OpenFolder => t!("workspace-start-open-folder"),
        _ if cfg!(target_os = "macos") => t!("workspace-start-open"),
        _ => t!("workspace-start-open-file"),
    }
}

/// 绘制开始页，并登记各操作行和最近目录行的点击区域。
pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let editor = app.layout.editor;
    let recent = app.state.recent.len().min(MAX_SHOWN);

    let actions_h = SECTION_TITLE + actions().len() as f32 * ACTION_ROW;
    let recent_h = if recent > 0 {
        SECTION_GAP + SECTION_TITLE + recent as f32 * RECENT_ROW
    } else {
        0.0
    };
    let total = HEADER_H + HEADER_GAP + actions_h + recent_h;
    let w = WIDTH.min(editor.w - 64.0).max(0.0);
    let x = (editor.x + (editor.w - w) / 2.0).round();
    let mut y = (editor.y + ((editor.h - total) / 2.0 - 16.0).max(20.0)).round();

    draw_brand_header(app, frame, x, y, w, editor);
    y += HEADER_H + HEADER_GAP;

    y = draw_actions(app, frame, x, y, w, editor);

    if recent > 0 {
        draw_recent(app, frame, x, y, w, recent, editor);
    }
}

fn draw_actions(app: &mut App, frame: &mut Frame<'_>, x: f32, y: f32, w: f32, clip: Rect) -> f32 {
    let p = &app.palette;
    let mut y = section_title(app, frame, t!("workspace-start-section-start"), x, y, w);
    let actions = actions();
    if actions.is_empty() || w <= 0.0 {
        return y;
    }

    let bleed = 10.0_f32.min((x - clip.x - 4.0).max(0.0));
    for &(action, key) in actions {
        let row = Rect::new(x - bleed, y, w + bleed * 2.0, ACTION_ROW);
        let hovered = matches!(app.pointer.hover, Hover::Start(a) if a == action);
        if hovered {
            frame.rect_clipped(row, p.hover, 8.0, clip);
        }

        let icon_box = Rect::new(x, y, 16.0, ACTION_ROW);
        action_icon(
            app,
            frame,
            action,
            icon_box,
            if hovered { p.text } else { p.text_muted },
        );

        let text_x = x + 24.0;
        let label_room = if let Some(shortcut) = keymap::shortcut(key) {
            let sw = frame.measure(FontKind::Ui, app.fonts.ui_small, &shortcut);
            let sx = x + w - sw;
            if sx >= text_x + 48.0 {
                ui_text_small(frame, app, sx, row, &shortcut, p.text_dim, clip);
                (sx - 12.0 - text_x).max(0.0)
            } else {
                (w - 24.0).max(0.0)
            }
        } else {
            (w - 24.0).max(0.0)
        };

        let shown_label = ellipsize(frame, action_label(action), app.fonts.ui, label_room);
        ui_text(frame, app, text_x, row, &shown_label, p.text, clip);

        app.hits.start.push((row, action));
        y += ACTION_ROW;
    }

    y
}

fn draw_recent(
    app: &mut App,
    frame: &mut Frame<'_>,
    x: f32,
    mut y: f32,
    w: f32,
    recent: usize,
    editor: Rect,
) {
    let p = &app.palette;
    y += SECTION_GAP;
    y = section_title(app, frame, t!("workspace-start-section-recent"), x, y, w);

    let parents = crate::app::parents(&app.state.recent);
    let bleed = 10.0_f32.min((x - editor.x - 4.0).max(0.0));
    for index in 0..recent {
        let row = Rect::new(x - bleed, y, w + bleed * 2.0, RECENT_ROW);
        let open = StartAction::Recent(index);
        let forget = StartAction::Forget(index);
        let hovered = matches!(app.pointer.hover, Hover::Start(a) if a == open || a == forget);
        if hovered {
            frame.rect_clipped(row, p.hover, 8.0, editor);
        }

        let folder = app.state.recent[index].clone();
        let name = app.recent_title(&folder);

        let icon_color = if hovered { p.text } else { p.text_muted };
        let icon_at = (x, (y + (RECENT_ROW - 12.0) / 2.0).round());
        if app.recent_group(&folder).is_some() {
            icons::folders(frame, icon_at, icon_color, editor);
        } else {
            icons::folder(frame, icon_at, true, icon_color, editor);
        }

        // ✕ 只在悬停时显示，但其位置始终预留，名称和路径不会因 ✕ 出现而移动。
        let close = Rect::new(
            x + w - BUTTON_SMALL,
            y + (RECENT_ROW - BUTTON_SMALL) / 2.0,
            BUTTON_SMALL,
            BUTTON_SMALL,
        );
        let text_x = x + 24.0;
        let room = (close.x - 10.0 - text_x).max(0.0);
        let name = ellipsize(frame, &name, app.fonts.ui, room);
        let end = ui_text(frame, app, text_x, row, &name, p.text, editor);

        // 上级目录右对齐贴在移除按钮左侧（用户主目录缩写为 `~`），放不下时截短，同名目录保留区分彼此的部分。
        let room = close.x - 10.0 - (end + 14.0);
        if let Some(parent) = parents.get(index).filter(|p| !p.text.is_empty())
            && room > 40.0
        {
            let parent = fit_parent(frame, parent, app.fonts.ui_small, room);
            let pw = frame.measure(FontKind::Ui, app.fonts.ui_small, &parent);
            let px = (close.x - 10.0 - pw).max(end + 14.0);
            ui_text_small(frame, app, px, row, &parent, p.text_dim, editor);
        }

        if hovered {
            draw_button(
                frame,
                p,
                close,
                editor,
                app.pointer.hover == Hover::Start(forget),
                false,
            );
            icons::close(frame, center(close), 6.5, p.text_muted, editor);
        }

        // ✕ 的命中区域排在整行之前：二者都包含鼠标时，先匹配到的是 ✕。
        app.hits.start.push((close, forget));
        app.hits.start.push((row, open));
        y += RECENT_ROW;
    }
}

fn draw_brand_header(app: &App, frame: &mut Frame<'_>, x: f32, y: f32, w: f32, clip: Rect) {
    let p = &app.palette;
    let tile = Rect::new(x, y + 2.0, 40.0, 40.0);
    if let Some(pixels) = app_icon() {
        // icon.svg 在 1024×1024 画布内居中绘制 920×920 圆角底板（四周各有 52 透明边距）。
        let inset = 40.0 * (52.0 / 920.0);
        let icon_rect = Rect::new(
            tile.x - inset,
            tile.y - inset,
            tile.w + inset * 2.0,
            tile.h + inset * 2.0,
        );
        frame.pixels_scaled(icon_rect, pixels.width, pixels.height, &pixels.rgba, clip);
    }

    let text_x = x + 54.0;
    let text_w = (w - 54.0).max(0.0);
    let title_size = app.fonts.ui + 8.0;
    let top_row = Rect::new(text_x, y, text_w, 24.0);
    let baseline = ui_baseline(app, top_row, title_size);
    frame.text_faux(
        FontKind::Ui,
        Faux {
            bold: true,
            italic: false,
            weight: None,
        },
        title_size,
        top_row.x,
        baseline,
        crate::layout::PRODUCT_NAME,
        p.text,
        clip,
    );

    let sub_row = Rect::new(text_x, y + 24.0, text_w, 18.0);
    let version = t!("workspace-start-version", version = plinth_version::VERSION);
    let version = ellipsize(frame, &version, app.fonts.ui_small, text_w);
    ui_text_small(frame, app, text_x, sub_row, &version, p.text_dim, clip);
}

fn section_title(app: &App, frame: &mut Frame<'_>, text: &str, x: f32, y: f32, w: f32) -> f32 {
    let rect = Rect::new(x, y, w, SECTION_TITLE);
    let p = &app.palette;
    ui_text_small(
        frame,
        app,
        rect.x,
        rect,
        text,
        p.text_dim,
        app.layout.editor,
    );
    y + SECTION_TITLE
}

/// 绘制快捷操作按钮左侧的图标。
fn action_icon(app: &App, frame: &mut Frame<'_>, action: StartAction, row: Rect, color: Color) {
    let (cx, cy) = (row.x + row.w / 2.0, row.y + row.h / 2.0);
    let clip = app.layout.editor;

    match action {
        StartAction::Settings => icons::gear(frame, (cx, cy), color, clip),
        StartAction::NewFile => icons::new_file(frame, (cx - 6.0, cy - 7.5), color, clip),
        StartAction::Open if !cfg!(target_os = "macos") => {
            icons::files(frame, (cx, cy), 1.0, color, clip);
        }
        StartAction::Open | StartAction::OpenFolder => {
            icons::folder(frame, (cx - 7.5, cy - 6.0), true, color, clip);
        }
        StartAction::Recent(_) | StartAction::Forget(_) => {}
    }
}
