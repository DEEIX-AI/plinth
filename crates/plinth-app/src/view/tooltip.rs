//! 悬停提示与文件预览卡片绘制。

use std::borrow::Cow;

use plinth_i18n::t;
use plinth_render::{Faux, FontKind, Frame, Rect};
use unicode_segmentation::UnicodeSegmentation;

use super::{
    App, Hover, RADIUS_POPUP, RADIUS_ROW, TOOLTIP_DELAY, TOOLTIP_MAX_WIDTH, draw_card, ellipsize,
    label, ui_baseline, ui_text_small, workspace,
};
use crate::app::animation::{FilePreviewTip, LinkTooltip, TipContent};
use crate::keymap::Action;
use crate::layout::SearchParts;

/// 鼠标在按钮上停留满 `TOOLTIP_DELAY`（500 毫秒）才显示，避免鼠标扫过时闪现。提示位于按钮
/// 下方并水平居中；下方放不下时（状态栏上的按钮）改在上方；概览标尺上的提示位于标尺左侧。
pub(super) fn draw_tooltip(app: &App, frame: &mut Frame<'_>) {
    let previous_link = app.overlays.tooltip.link.take();
    // 鼠标刚离开的提示在原处淡出。
    if let Some((button, content, beside, clock)) = &app.overlays.tooltip.leaving {
        draw_tip(app, frame, (*button, content, *beside), clock.fade_out());
    }
    // 停留时间不足时直接返回，不拼接提示文字，也不查找命中框。
    let rested = app
        .overlays
        .tooltip
        .since
        .is_some_and(|since| since.elapsed() >= TOOLTIP_DELAY);
    if !rested {
        return;
    }
    if let Some((button, preview)) = workspace::panel::file_preview_tooltip(app) {
        let content = TipContent::FilePreview(preview);
        let opacity = app.tooltip_opacity();
        draw_tip(app, frame, (button, &content, false), opacity);
        *app.overlays.tooltip.last.borrow_mut() = Some((button, content, false));
        return;
    }
    let mut link_target = None;
    let (button, label): (Rect, String) = match workspace::panel::tooltip(app) {
        Some(tip) => tip,
        None => match app.pointer.hover {
            Hover::Search(button) => (
                SearchParts::new(app.layout.search).rect(button),
                button.label(),
            ),
            Hover::TreeTool(tool) => match app.hits.tree_tools.iter().find(|(_, t)| *t == tool) {
                Some(&(button, _)) => (button, tool.label().to_owned()),
                None => return,
            },
            Hover::TreeMore => match app.hits.tree_more {
                Some(button) => (button, t!("workspace-tip-more-actions").to_owned()),
                None => return,
            },
            Hover::CloudBadge(_) => {
                let (x, y) = app.mouse();
                let Some(&(badge, status)) =
                    app.hits.cloud_badges.iter().find(|(r, _)| r.contains(x, y))
                else {
                    return;
                };
                (badge, status.label().to_owned())
            }
            Hover::SidebarButton => (
                app.layout.sidebar_button,
                crate::layout::with_key(t!("cmd-toggle-sidebar"), Some(Action::ToggleSidebar)),
            ),
            Hover::WorkspaceHistory(forward) => (
                app.hits.workspace_history[usize::from(forward)],
                if forward {
                    t!("cmd-go-forward")
                } else {
                    t!("cmd-go-back")
                }
                .to_owned(),
            ),
            Hover::FocusMode => (
                app.hits.focus_mode,
                crate::layout::with_key(
                    t!("cmd-markdown-focus-mode"),
                    Some(Action::MarkdownFocusMode),
                ),
            ),
            Hover::Browser => (app.layout.browser, t!("preview-browser-open").to_owned()),
            Hover::TerminalButton => {
                let label = if app.terminal.open {
                    t!("terminal-hide-panel")
                } else {
                    t!("terminal-show-panel")
                };
                (
                    app.layout.terminal_button,
                    crate::layout::with_key(label, Some(Action::ToggleTerminalPanel)),
                )
            }
            Hover::Preview(mode) => {
                use plinth_editor::PreviewMode::*;
                let [source, split, preview] = crate::layout::preview_segments(app.layout.preview);
                // 「预览」对应 ⇧⌘V（在源代码与预览之间切换）。
                match mode {
                    Source => (source, t!("preview-mode-source").to_owned()),
                    Split => (split, t!("preview-mode-split").to_owned()),
                    Preview => (
                        preview,
                        crate::layout::with_key(
                            t!("preview-mode-preview"),
                            Some(Action::TogglePreview),
                        ),
                    ),
                }
            }
            // 格式工具栏的按钮：名字和快捷键。
            Hover::SelectionTool(tool) => {
                let Some(&(rect, _)) = app.hits.selection_tools.iter().find(|(_, t)| *t == tool)
                else {
                    return;
                };
                (
                    rect,
                    crate::layout::with_key(tool.label(), Some(tool.action())),
                )
            }
            // Markdown 预览中的链接：提示地址，脚注的编号提示脚注的内容；可编辑的预览中另起一行
            // 说明怎样打开。
            Hover::MarkdownLink(i) | Hover::MarkdownLinkText(i)
                if !app.markdown_link_is_control(i) =>
            {
                let Some((rect, url)) = app.hits.markdown_links.get(i) else {
                    return;
                };
                let source = app.editor.active().map(|doc| (doc.id, doc.revision));
                let (x, y) = app.mouse();
                if !rect.contains(x, y)
                    && !previous_link.is_some_and(|tip| {
                        Some(tip.source) == source
                            && tip.anchor == *rect
                            && tip.target == *url
                            && tip.contains(x, y)
                    })
                {
                    return;
                }
                link_target = source.map(|source| (source, url));
                let note = (url.strip_prefix("#fn-")).and_then(|n| {
                    app.preview
                        .markdown
                        .session
                        .parsed
                        .as_ref()?
                        .footnote_text(n)
                });
                let text = match note {
                    Some(note) => note,
                    None if url.starts_with("#fnref-") => return,
                    None => url.clone(),
                };
                // 无法打开的链接另起一行显示原因。
                let text = match app.preview.markdown.links.get(url) {
                    Some(broken) => format!("{text}\n{}", broken.reason()),
                    None => text,
                };
                let key = if cfg!(target_os = "macos") {
                    "⌘"
                } else {
                    "Ctrl"
                };
                match app.pointer.hover {
                    Hover::MarkdownLinkText(_) => {
                        let hint = t!("preview-markdown-link-hint", key = key);
                        (*rect, format!("{text}\n{hint}"))
                    }
                    _ => (*rect, text),
                }
            }
            Hover::MarkdownLink(i) => {
                use plinth_preview::markdown::properties::control::{
                    NestedAction, PropertyControl, RowAction,
                };
                let (Some((rect, _)), Some(control)) =
                    (app.hits.markdown_links.get(i), app.hits.property_control(i))
                else {
                    return;
                };
                let (x, y) = app.mouse();
                if !rect.contains(x, y) {
                    return;
                }
                let label = match control {
                    PropertyControl::Add => t!("properties-add"),
                    PropertyControl::Fields => t!("properties-source-done"),
                    PropertyControl::Cancel => t!("properties-source-cancel"),
                    PropertyControl::Source => t!("properties-view-source"),
                    PropertyControl::Row(_, RowAction::Type)
                    | PropertyControl::Nested(_, NestedAction::Type) => t!("properties-type"),
                    PropertyControl::Row(_, RowAction::AddItem)
                    | PropertyControl::Nested(_, NestedAction::AddItem) => {
                        t!("properties-add-item")
                    }
                    PropertyControl::Nested(_, NestedAction::AddKey) => t!("properties-add"),
                    PropertyControl::Row(_, RowAction::RemoveItem(_))
                    | PropertyControl::Nested(_, NestedAction::Delete) => {
                        t!("properties-remove-item")
                    }
                    PropertyControl::Row(_, RowAction::Delete) => t!("properties-delete-field"),
                    _ => return,
                };
                (*rect, label.to_owned())
            }
            Hover::ImageAction(action) => {
                let Some(hovered) = app.preview.markdown.image_hover else {
                    return;
                };
                let Some(image) = app.hits.markdown_images.iter().find(|i| i.rect == hovered)
                else {
                    return;
                };
                let Some(overlay) = image.overlay_layout(app.preview.markdown.area) else {
                    return;
                };
                let rect = if action == crate::app::preview::markdown::resize::ImageAction::Delete {
                    let Some(del) = overlay.delete else {
                        return;
                    };
                    del
                } else {
                    let Some((rect, _)) = overlay.pill_buttons.iter().find(|(_, a)| *a == action)
                    else {
                        return;
                    };
                    *rect
                };
                (rect, action.label().to_owned())
            }
            _ => return,
        },
    };
    let content = TipContent::Text(label);
    let opacity = app.tooltip_opacity();
    let card = draw_tip(app, frame, (button, &content, false), opacity);
    if let Some((source, target)) = link_target.filter(|_| opacity > 0.0) {
        *app.overlays.tooltip.link.borrow_mut() = Some(LinkTooltip {
            card,
            anchor: button,
            source,
            pane: app.editor.panes.focused,
            target: target.clone(),
        });
    }
    *app.overlays.tooltip.last.borrow_mut() = Some((button, content, false));
}

/// 画一条提示：对着 `button`，内容 `content`；`beside` 时放在按钮左侧（概览标尺紧靠窗口右边缘），
/// 否则放在按钮下方。整条按 `opacity` 变淡，用于淡入淡出。
pub(super) fn draw_tip(
    app: &App,
    frame: &mut Frame<'_>,
    tip: (Rect, &TipContent, bool),
    opacity: f32,
) -> Rect {
    let (button, content, beside) = tip;
    frame.with_opacity(opacity, |frame| match content {
        TipContent::Text(label) => draw_tip_card(app, frame, button, label, beside),
        TipContent::FilePreview(preview) => draw_file_preview_card(app, frame, button, preview),
    })
}

fn draw_file_preview_card(
    app: &App,
    frame: &mut Frame<'_>,
    anchor: Rect,
    tip: &FilePreviewTip,
) -> Rect {
    const CARD_W: f32 = 320.0;
    const PAD_X: f32 = 16.0;
    const TOP_PAD: f32 = 14.0;
    const BOTTOM_PAD: f32 = 12.0;
    const TITLE_LINE: f32 = 20.0;
    const BODY_LINE: f32 = 19.0;
    const MAX_BODY_LINES: usize = 5;
    const FOOTER_H: f32 = 16.0;

    let p = &app.palette;
    let width = CARD_W.min((app.layout.window.w - 8.0).max(160.0));
    let inner_w = (width - PAD_X * 2.0).max(1.0);
    let bold = Faux {
        bold: true,
        italic: false,
        weight: None,
    };
    let title_size = app.fonts.ui + 0.5;
    let body_size = (app.fonts.ui - 0.5).max(app.fonts.ui_small);
    let small_size = app.fonts.ui_small;

    let wrapped_title = crate::layout::wrap_text(&tip.title, inner_w, |piece| {
        frame.measure_faux(FontKind::Ui, bold, title_size, piece)
    });
    let mut title_lines: Vec<String> = Vec::with_capacity(2);
    if wrapped_title.len() <= 2 {
        title_lines.extend(wrapped_title.into_iter().map(str::to_owned));
    } else {
        title_lines.push(wrapped_title[0].to_owned());
        let start = wrapped_title[1].as_ptr() as usize - tip.title.as_ptr() as usize;
        let tail = crate::layout::fit_text(&tip.title[start..], inner_w, false, |piece| {
            frame.measure_faux(FontKind::Ui, bold, title_size, piece)
        });
        title_lines.push(tail.into_owned());
    }
    if title_lines.is_empty() {
        title_lines.push(String::new());
    }

    let mut body_lines: Vec<String> = Vec::with_capacity(MAX_BODY_LINES);
    let mut wrapped_exceeded = false;
    for (p_idx, paragraph) in tip.paragraphs.iter().enumerate() {
        let wrapped = crate::layout::wrap_text(paragraph, inner_w, |piece| {
            frame.measure(FontKind::Ui, body_size, piece)
        });
        for (l_idx, line) in wrapped.iter().enumerate() {
            if body_lines.len() >= MAX_BODY_LINES {
                wrapped_exceeded = true;
                break;
            }
            body_lines.push((*line).to_owned());
            if body_lines.len() == MAX_BODY_LINES
                && (l_idx + 1 < wrapped.len() || p_idx + 1 < tip.paragraphs.len())
            {
                wrapped_exceeded = true;
                break;
            }
        }
        if wrapped_exceeded {
            break;
        }
    }
    if (tip.truncated || wrapped_exceeded)
        && let Some(last) = body_lines.last_mut()
    {
        let suffix = " ...";
        let mut trimmed = last.trim_end().to_owned();
        while !trimmed.is_empty()
            && frame.measure(FontKind::Ui, body_size, &format!("{trimmed}{suffix}")) > inner_w
        {
            if let Some((idx, _)) = trimmed.grapheme_indices(true).next_back() {
                trimmed.truncate(idx);
                trimmed = trimmed.trim_end().to_owned();
            } else {
                trimmed.clear();
            }
        }
        if trimmed.is_empty() {
            *last = "...".to_owned();
        } else {
            trimmed.push_str(suffix);
            *last = trimmed;
        }
    }

    let has_footer = !tip.modified.is_empty() || !tip.metric.is_empty();
    let mut height = TOP_PAD + title_lines.len() as f32 * TITLE_LINE;
    if !body_lines.is_empty() {
        height += 8.0 + body_lines.len() as f32 * BODY_LINE;
    }
    if has_footer {
        height += if body_lines.is_empty() { 8.0 } else { 10.0 } + 1.0 + 9.0 + FOOTER_H;
    }
    height += BOTTOM_PAD;

    let below = anchor.bottom() + 6.0;
    let y = if below + height > app.layout.window.bottom() {
        (anchor.y - 6.0 - height).max(4.0)
    } else {
        below
    };
    let x = anchor
        .x
        .clamp(4.0, (app.layout.window.right() - width - 4.0).max(4.0));
    let rect = Rect::new(x, y, width, height);

    draw_card(frame, p, rect, RADIUS_POPUP, p.popup_bg);

    let mut cursor_y = rect.y + TOP_PAD;
    for line in &title_lines {
        let row = Rect::new(rect.x, cursor_y, rect.w, TITLE_LINE);
        let baseline = ui_baseline(app, row, title_size);
        frame.text_faux(
            FontKind::Ui,
            bold,
            title_size,
            rect.x + PAD_X,
            baseline,
            line,
            p.text,
            rect,
        );
        cursor_y += TITLE_LINE;
    }

    if !body_lines.is_empty() {
        cursor_y += 8.0;
        for line in &body_lines {
            let row = Rect::new(rect.x, cursor_y, rect.w, BODY_LINE);
            label(
                frame,
                app,
                body_size,
                (rect.x + PAD_X, row),
                line,
                p.text_muted,
                rect,
            );
            cursor_y += BODY_LINE;
        }
    }

    if has_footer {
        cursor_y += if body_lines.is_empty() { 8.0 } else { 10.0 };
        frame.rect_clipped(
            Rect::new(rect.x + PAD_X, cursor_y, inner_w, 1.0),
            p.separator,
            0.0,
            rect,
        );
        cursor_y += 1.0 + 9.0;
        let footer_row = Rect::new(rect.x, cursor_y, rect.w, FOOTER_H);

        let metric = if tip.metric.is_empty() {
            Cow::Borrowed("")
        } else {
            ellipsize(frame, &tip.metric, small_size, inner_w)
        };
        let metric_w = if metric.is_empty() {
            0.0
        } else {
            frame.measure(FontKind::Ui, small_size, &metric)
        };
        if !tip.modified.is_empty() {
            let mod_room = if metric_w > 0.0 {
                (inner_w - metric_w - 12.0).max(0.0)
            } else {
                inner_w
            };
            if mod_room > 0.0 {
                let modified = ellipsize(frame, &tip.modified, small_size, mod_room);
                ui_text_small(
                    frame,
                    app,
                    rect.x + PAD_X,
                    footer_row,
                    &modified,
                    p.text_dim,
                    rect,
                );
            }
        }
        if metric_w > 0.0 {
            ui_text_small(
                frame,
                app,
                rect.right() - PAD_X - metric_w,
                footer_row,
                &metric,
                p.text_dim,
                rect,
            );
        }
    }

    rect
}

fn draw_tip_card(
    app: &App,
    frame: &mut Frame<'_>,
    button: Rect,
    label: &str,
    beside: bool,
) -> Rect {
    let p = &app.palette;
    // 提示分「名称   快捷键」两栏，快捷键以淡色显示在右侧，两栏间距至少 16 逻辑像素。含 `\n` 时
    // 第一段为正文，其余各段为淡色说明（如标签的文件名和所在目录）。
    let (name, key) = match label.split_once(crate::layout::TIP_KEY) {
        Some((name, key)) => (name, Some(key)),
        None => (label, None),
    };
    let size = app.fonts.ui_small;
    let key_w = key.map_or(0.0, |k| 16.0 + frame.measure(FontKind::Ui, size, k));
    // 提示宽度不超过 `TOOLTIP_MAX_WIDTH`，也不超出窗口（左右各留 4 逻辑像素边距）；
    // 文字区再减去左右各 10 逻辑像素的内边距。
    let max_width = TOOLTIP_MAX_WIDTH.min(app.layout.window.w - 8.0);
    let room = max_width - 20.0;
    let lines = tip_lines(name, room, key_w, |piece| {
        frame.measure(FontKind::Ui, size, piece)
    });
    let name_w = lines
        .iter()
        .map(|(line, _)| frame.measure(FontKind::Ui, size, line))
        .fold(0.0, f32::max);
    let width = (name_w + key_w + 20.0).min(max_width);
    // 单行高 26 逻辑像素，每多一行增加 18。
    const LINE: f32 = 18.0;
    let height = 8.0 + LINE * lines.len() as f32;
    let rect = if beside {
        // 概览标尺紧靠窗口右边缘：提示放在标尺左侧、与鼠标同高，不遮挡鼠标所指的标记。
        Rect::new(
            button.x - 8.0 - width,
            button.y + button.h / 2.0 - height / 2.0,
            width,
            height,
        )
    } else {
        let below = button.bottom() + 6.0;
        let y = if below + height > app.layout.window.bottom() {
            button.y - 6.0 - height
        } else {
            below
        };
        Rect::new(
            (button.x + (button.w - width) / 2.0)
                .clamp(4.0, (app.layout.window.right() - width - 4.0).max(4.0)),
            y,
            width,
            height,
        )
    };
    draw_card(frame, p, rect, RADIUS_ROW, p.popup_bg);
    for (i, &(line, body)) in lines.iter().enumerate() {
        let row = Rect::new(rect.x, rect.y + 4.0 + LINE * i as f32, rect.w, LINE);
        let color = if body { p.text } else { p.text_dim };
        ui_text_small(frame, app, rect.x + 10.0, row, line, color, rect);
    }
    if let Some(key) = key {
        let w = frame.measure(FontKind::Ui, size, key);
        let row = Rect::new(rect.x, rect.y + 4.0, rect.w, LINE);
        ui_text_small(
            frame,
            app,
            rect.right() - 10.0 - w,
            row,
            key,
            p.text_dim,
            rect,
        );
    }
    rect
}

/// 把提示正文 `name` 按宽度 `room`（逻辑像素）折行，返回各行及其是否属于正文段。
///
/// `name` 以 `\n` 分段，第一段为正文，其余为说明；正文折出的各行都属于正文段。快捷键只占
/// 第一行，因此第一段的宽度再减去 `key_w`。`measure` 返回一段文字的宽度（逻辑像素）。
pub(super) fn tip_lines(
    name: &str,
    room: f32,
    key_w: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> Vec<(&str, bool)> {
    let mut lines = Vec::new();
    for (i, part) in name.split('\n').enumerate() {
        let width = (room - if i == 0 { key_w } else { 0.0 }).max(1.0);
        let wrapped = crate::layout::wrap_text(part, width, &mut measure);
        lines.extend(wrapped.into_iter().map(|line| (line, i == 0)));
    }
    lines
}
