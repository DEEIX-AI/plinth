//! 「图像与附件」设置页的脚本化交互演示微组件：实时联动附件目录、命名模板、复制策略与路径风格。

use plinth_config::{ImageInsertAction, ImagePathStyle};
use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::super::*;
use super::cycle_opacity;
use crate::layout::DEMO_CYCLE_MS;

/// 「插入与路径规则」演示横幅的纯采样状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ImageInsertDemoState {
    pub action: ImageInsertAction,
    pub path_style: ImagePathStyle,
    /// `0.0..=1.0` 指示图片插入与链接生成动作进度。
    pub progress: f32,
    pub opacity: f32,
}

/// 按时间 `t_ms`、复制策略与路径风格采样一帧演示状态。
pub(crate) fn sample_image_insert_demo(
    t_ms: u64,
    action: ImageInsertAction,
    path_style: ImagePathStyle,
) -> ImageInsertDemoState {
    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);
    let progress = if t < 550 {
        0.0
    } else if t < 1750 {
        ((t - 550) as f32 / 1200.0).clamp(0.0, 1.0)
    } else {
        1.0
    };
    ImageInsertDemoState {
        action,
        path_style,
        progress,
        opacity,
    }
}

fn preview_folder_segment(configured: Option<&str>) -> String {
    let raw = configured.map(str::trim).unwrap_or("");
    if raw.is_empty() || raw == "." {
        return String::new();
    }
    raw.replace("${filename}", "note")
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_owned()
}

fn preview_image_filename(configured: Option<&str>) -> String {
    let raw = configured.map(str::trim).unwrap_or("");
    if raw.is_empty() {
        return "image.png".to_owned();
    }
    let expanded = raw
        .replace("${filename}", "note")
        .replace("${date}", "20261212")
        .replace(['/', '\\'], "-");
    let stem = expanded.trim();
    if stem.is_empty() {
        "image.png".to_owned()
    } else {
        format!("{stem}.png")
    }
}

fn format_preview_markdown(
    folder_cfg: Option<&str>,
    name_cfg: Option<&str>,
    action: ImageInsertAction,
    path_style: ImagePathStyle,
) -> String {
    let file = preview_image_filename(name_cfg);
    let stem = file.strip_suffix(".png").unwrap_or("image");
    if action == ImageInsertAction::KeepPath {
        let link = match path_style {
            ImagePathStyle::Relative => "downloads/photo.png".to_owned(),
            ImagePathStyle::DotSlash => "./downloads/photo.png".to_owned(),
            ImagePathStyle::Absolute => "/Users/demo/Downloads/photo.png".to_owned(),
        };
        return format!("![photo]({link})");
    }

    let folder = preview_folder_segment(folder_cfg);
    let clean_folder = folder.trim_start_matches("./");
    let link = match path_style {
        ImagePathStyle::Relative => {
            if clean_folder.is_empty() {
                file.clone()
            } else {
                format!("{clean_folder}/{file}")
            }
        }
        ImagePathStyle::DotSlash => {
            if clean_folder.is_empty() {
                format!("./{file}")
            } else if clean_folder.starts_with("../") || clean_folder.starts_with('/') {
                format!("{clean_folder}/{file}")
            } else {
                format!("./{clean_folder}/{file}")
            }
        }
        ImagePathStyle::Absolute => {
            if clean_folder.is_empty() {
                format!("/vault/notes/{file}")
            } else if clean_folder.starts_with('/') {
                format!("{clean_folder}/{file}")
            } else {
                format!("/vault/{clean_folder}/{file}")
            }
        }
    };
    format!("![{stem}]({link})")
}

/// 绘制「插入与路径规则」实时演示微组件。
pub(super) fn draw_image_insert(
    app: &App,
    frame: &mut Frame<'_>,
    t_ms: u64,
    rect: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let state = sample_image_insert_demo(t_ms, app.image_insert_action(), app.image_path_style());

    let card_w = 324.0_f32.min((rect.w - 32.0).max(200.0));
    let card_h = 84.0;
    let card = Rect::new(
        (rect.x + (rect.w - card_w) / 2.0).round(),
        (rect.y + (rect.h - card_h) / 2.0).round(),
        card_w,
        card_h,
    );

    frame.rect_clipped(card, super::super::widgets::canvas_bg(p), 8.0, clip);
    let card_outline = icons::rounded_outline(card.x, card.y, card.w, card.h, 8.0);
    frame.stroke(
        &card_outline,
        1.0,
        super::super::widgets::card_border(p),
        clip,
    );

    let small = (app.fonts.ui_small - 0.5).max(9.5);
    let inner = card.inset(2.0, 2.0).intersect(clip);
    let folder_cfg = app.effective_image_folder_setting();
    let name_cfg = app.config.markdown_image_name.as_deref();

    frame.with_opacity(state.opacity, |frame| {
        // 顶部流程：原图 -> 插入策略 -> 目标目录
        let src_pill = Rect::new(card.x + 12.0, card.y + 12.0, 62.0, 21.0);
        frame.rect_clipped(src_pill, p.editor_bg, 5.0, inner);
        frame.text(
            FontKind::Mono,
            small,
            src_pill.x + 6.0,
            src_pill.y + 14.0,
            "photo.png",
            p.text_muted,
            inner,
        );

        let action_label = match state.action {
            ImageInsertAction::CopyExternal => t!("settings-image-insert-external"),
            ImageInsertAction::CopyAlways => t!("settings-image-insert-always"),
            ImageInsertAction::KeepPath => t!("settings-image-insert-keep"),
        };
        let action_w = (frame.measure(FontKind::Ui, small, action_label) + 14.0).clamp(54.0, 88.0);

        let folder_badge = if state.action == ImageInsertAction::KeepPath {
            t!("settings-demo-source-dir").to_owned()
        } else {
            let folder = preview_folder_segment(folder_cfg);
            if folder.is_empty() {
                "./".to_owned()
            } else {
                format!("{folder}/")
            }
        };
        let dest_w = (frame.measure(FontKind::Mono, small, &folder_badge) + 14.0).clamp(36.0, 96.0);
        let dest_pill = Rect::new(card.right() - dest_w - 12.0, card.y + 12.0, dest_w, 21.0);
        let dest_fill = if state.action == ImageInsertAction::KeepPath {
            p.editor_bg.alpha(0.75)
        } else {
            p.accent.alpha(0.14)
        };
        let dest_fg = if state.action == ImageInsertAction::KeepPath {
            p.text_muted
        } else {
            p.accent
        };
        frame.rect_clipped(dest_pill, dest_fill, 5.0, inner);
        frame.text(
            FontKind::Mono,
            small,
            dest_pill.x + 7.0,
            dest_pill.y + 14.0,
            &folder_badge,
            dest_fg,
            inner,
        );

        let mid_x = src_pill.right() + ((dest_pill.x - src_pill.right() - action_w) / 2.0).max(4.0);
        let action_pill = Rect::new(mid_x, card.y + 12.0, action_w, 21.0);
        let track_left = Rect::new(
            src_pill.right() + 3.0,
            card.y + 22.0,
            (action_pill.x - src_pill.right() - 6.0).max(0.0),
            1.5,
        );
        let track_right = Rect::new(
            action_pill.right() + 3.0,
            card.y + 22.0,
            (dest_pill.x - action_pill.right() - 6.0).max(0.0),
            1.5,
        );
        if track_left.w > 2.0 {
            frame.rect_clipped(track_left, p.text_muted.alpha(0.28), 0.75, inner);
        }
        if track_right.w > 2.0 {
            frame.rect_clipped(track_right, p.text_muted.alpha(0.28), 0.75, inner);
        }
        frame.rect_clipped(
            action_pill,
            p.accent.alpha(0.12 + 0.06 * state.progress),
            5.0,
            inner,
        );
        frame.text(
            FontKind::Ui,
            small,
            action_pill.x + 7.0,
            action_pill.y + 14.0,
            action_label,
            p.accent,
            inner,
        );

        // 底部输出：生成的 Markdown 图片链接语法实时预览
        let out_box = Rect::new(card.x + 12.0, card.bottom() - 36.0, card.w - 24.0, 24.0);
        frame.rect_clipped(out_box, p.editor_bg.alpha(0.82), 5.5, inner);
        let md_preview =
            format_preview_markdown(folder_cfg, name_cfg, state.action, state.path_style);
        frame.text(
            FontKind::Mono,
            small,
            out_box.x + 8.0,
            out_box.y + 15.5,
            &md_preview,
            if state.progress > 0.35 {
                p.text
            } else {
                p.text_muted
            },
            out_box.inset(2.0, 0.0).intersect(inner),
        );
    });
}
