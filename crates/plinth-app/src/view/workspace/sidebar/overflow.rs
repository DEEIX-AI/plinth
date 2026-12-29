//! 侧栏过长文件名延续悬浮条（Overflow）与合并目录链（Chain）测量绘制。

use std::borrow::Cow;
use std::path::Path;

use plinth_editor::Entry;

use super::super::*;
use super::tree::{TreeEntryState, label_overflows, tree_entry_color};
use crate::app::SidebarHover;
use crate::app::{Focus, LabelView};
use crate::layout::SidebarView;
use crate::view::controls::list::{CHAIN_FOLD, CHAIN_GAP, CHAIN_SEPARATOR, fold_chain};

const CHAIN_DIM: f32 = 0.6;

/// 返回鼠标所在的文件树行在名称放不下时，于编辑区上方继续绘制的那一段：矩形和该行的行号。
///
/// 不需要接续绘制时返回 `None`。
pub(in crate::view) fn tree_overflow(app: &App, frame: &mut Frame<'_>) -> Option<(Rect, usize)> {
    if app.notebook_sidebar() {
        return None;
    }
    let index = app.overflow_candidate()?;
    let entry = app.editor.workspace.as_ref()?.rows().get(index)?;
    if app.cloud_status(&entry.path).is_some() {
        return None;
    }
    let tree = app.layout.tree;
    let (row, clip) = overflow_row(app, index);
    let end = app
        .tree_columns(row.x, entry.depth + app.tree_depth_offset())
        .label_x
        + label_width(app, frame, entry);

    if !label_overflows(tree, end) {
        return None;
    }

    let rect = overflow_rect(app, row, clip, end);
    (rect.w > 0.0 && rect.h > 0.0 && app.mouse().0 < rect.right()).then_some((rect, index))
}

/// 在编辑区上方继续绘制放不下的文件名：底色和文本都与文件树中的那一行连成一体。
pub(in crate::view) fn draw_tree_overflow(app: &App, frame: &mut Frame<'_>) {
    let (Some((rect, index)), Some(ws)) = (app.panels.tree.overflow, &app.editor.workspace) else {
        return;
    };
    let Some(entry) = ws.rows().get(index) else {
        return;
    };
    let (row, _) = overflow_row(app, index);
    let view = app.panels.tree.labels.peek(label_key(entry));
    draw_overflow_band(
        app,
        frame,
        (entry, index),
        (row, rect),
        view.as_ref(),
        false,
    );
}

/// 绘制鼠标移开后正在收回的名字：不响应点击，收回到侧栏边缘时消失。
pub(in crate::view) fn draw_tree_overflow_closing(app: &App, frame: &mut Frame<'_>) {
    // 文件树不在显示时不画：动画途中隐藏了侧栏或切换到其他视图。
    if !app.sidebar_open() || app.panels.sidebar.view != SidebarView::Files {
        return;
    }
    let Some(ws) = &app.editor.workspace else {
        return;
    };
    let open = app.panels.tree.overflow.map(|(_, index)| index);
    for (key, view) in app.panels.tree.labels.moving_rows() {
        let Some(index) = ws.row_of(&key).filter(|&index| Some(index) != open) else {
            continue;
        };
        let entry = &ws.rows()[index];
        if app.cloud_status(&entry.path).is_some() {
            continue;
        }
        let (row, clip) = overflow_row(app, index);
        let end = app
            .tree_columns(row.x, entry.depth + app.tree_depth_offset())
            .label_x
            + view.width;
        let rect = overflow_rect(app, row, clip, end);
        if rect.w > 0.0 && rect.h > 0.0 {
            draw_overflow_band(app, frame, (entry, index), (row, rect), Some(&view), true);
        }
    }
}

/// 返回行的位置和可见区域。固定目录只露出未被更外层目录覆盖的部分。
fn overflow_row(app: &App, index: usize) -> (Rect, Rect) {
    let tree = app.layout.tree;
    let mut top = tree.y;
    let below = |top: f32| Rect::new(tree.x, top, tree.w, (tree.bottom() - top).max(0.0));
    for sticky in app.tree_sticky() {
        if sticky.index == index {
            return (sticky.rect, below(top));
        }
        top = top.max(sticky.rect.bottom());
    }
    let (row, clip) = app.tree_row_geometry(index);
    (row, clip.intersect(below(top)))
}

fn overflow_rect(app: &App, row: Rect, clip: Rect, end: f32) -> Rect {
    let left = app.layout.tree.right();
    let right = (end + 8.0).min(app.layout.window.right() - 8.0);
    let w = right - left;
    let band = Rect::new(left, row.y + 1.0, w, row.h - 2.0);
    band.intersect(Rect::new(left, clip.y, w, clip.h))
}

/// 在 `rect` 中绘制第 `index` 行超出侧栏的部分，按 `view` 的当前宽度露出。
///
/// `closing` 为真时显示收回途中的旧内容，否则显示这一行的完整名字。
fn draw_overflow_band(
    app: &App,
    frame: &mut Frame<'_>,
    (entry, index): (&Entry, usize),
    (row, rect): (Rect, Rect),
    view: Option<&LabelView>,
    closing: bool,
) {
    let Some(ws) = &app.editor.workspace else {
        return;
    };
    let p = &app.palette;
    let tree = app.layout.tree;
    let x = app
        .tree_columns(row.x, entry.depth + app.tree_depth_offset())
        .label_x;
    // 命中范围按完整宽度计算，绘制时才按当前宽度露出：过渡途中鼠标移过去不会落空。
    let right = view.map_or(rect.right(), |v| rect.right().min(x + v.width + 8.0));
    if right <= rect.x {
        return;
    }
    // 这一行在最上层：底色从滚动条的范围起，滚动条只被这一行的高度挡住，上下两段照常显示。
    let left = tree.right() - SCROLLBAR_HIT;
    let clip = Rect::new(left, rect.y, right - left, rect.h);
    let rect = Rect::new(left, row.y + 1.0, clip.w, row.h - 2.0);
    let radii = [0.0, RADIUS_ROW, RADIUS_ROW, 0.0];
    let selected = ws.is_selected(index);
    let focused = app.focus == Focus::Tree && app.window_active();

    // 底层先垫一层侧栏底色，再叠半透明的选中色，使颜色与文件树中的那一段一致。
    frame.rect_corners(rect, crate::view::workspace_sidebar_bg(app), radii, clip);

    // 收回时与侧栏内的那一段用同一个底色，一起淡出，两段不割裂。
    let tint = match view.filter(|_| closing) {
        Some(view) => retracting_color(p, RowFocus { selected, focused }, view.progress),
        None => row_color(
            p,
            RowState {
                selected,
                focused,
                hovered: true,
            },
        ),
    };
    if let Some(color) = tint {
        frame.rect_corners(rect, color, radii, clip);
    }
    let outline = icons::rounded_outline(
        rect.x - RADIUS_ROW,
        rect.y + 0.5,
        rect.w + RADIUS_ROW - 0.5,
        rect.h - 1.0,
        RADIUS_ROW,
    );
    frame.stroke(&outline, 1.0, p.chrome_border(), clip);

    let color = tree_entry_color(
        app,
        entry,
        TreeEntryState {
            selected,
            hovered: true,
        },
    );
    if let Some(view) = view.filter(|view| closing && !view.old.is_empty()) {
        // 收回中的内容：相同的前缀不淡，其余随过渡淡出。
        let step = chain_step(app, frame);
        let separator = color.alpha(color.a * CHAIN_SEPARATOR);
        let mut at = x;
        for (k, name) in view.old.iter().enumerate() {
            let alpha = if k < view.common { 1.0 } else { view.old_alpha };
            let width = frame.measure(FontKind::Ui, app.fonts.ui, name);
            ui_text(
                frame,
                app,
                at,
                row,
                name,
                color.alpha(color.a * alpha),
                clip,
            );
            if k + 1 < view.old.len() {
                let bar = separator.alpha(separator.a * alpha);
                ui_text(frame, app, at + width + CHAIN_GAP, row, "/", bar, clip);
            }
            at += width + step;
        }
        return;
    }
    if let Some(view) = view {
        draw_old_label(app, frame, (x, row), view, color, clip);
    }
    if entry.chain().is_empty() {
        let label = entry_display_label(app, entry);
        ui_text(frame, app, x, row, &label, color, clip);
    } else {
        draw_chain(
            app,
            frame,
            entry,
            (x, row, None, view),
            (color, selected),
            clip,
            |_, _, _| {},
        );
    }
}

/// 返回当前的一级在合并显示的目录中的下标：选中了其中某一级时是那一级，否则是最后一级；没有
/// 合并时为 0。
pub(super) fn chain_current(app: &App, entry: &Entry) -> usize {
    let chain = entry.chain();
    let segment = app.editor.workspace.as_ref().and_then(|w| w.segment());
    chain
        .iter()
        .position(|path| Some(path.as_path()) == segment)
        .unwrap_or(chain.len().saturating_sub(1))
}

/// 返回这一行过渡状态的键：合并显示时是最上一级，展开、收起前后不变。
pub(super) fn label_key(entry: &Entry) -> &Path {
    entry.chain().first().unwrap_or(&entry.path)
}

/// 返回折叠后一部分的显示名。
pub(super) fn part_name<'a>(entry: &'a Entry, part: Option<usize>) -> Cow<'a, str> {
    part.map_or(Cow::Borrowed(CHAIN_FOLD), |i| {
        plinth_editor::segment_name(&entry.chain()[i])
    })
}

/// 返回相邻两部分的间距：分隔符和两侧的留白。
fn chain_step(app: &App, frame: &mut Frame<'_>) -> f32 {
    frame.measure(FontKind::Ui, app.fonts.ui, "/") + CHAIN_GAP * 2.0
}

/// 绘制过渡中淡出的旧内容，相同的前缀由新内容绘制，这里跳过。
pub(super) fn draw_old_label(
    app: &App,
    frame: &mut Frame<'_>,
    (start, row): (f32, Rect),
    view: &LabelView,
    color: Color,
    clip: Rect,
) {
    if view.old.is_empty() {
        return;
    }
    let step = chain_step(app, frame);
    let text = color.alpha(color.a * view.old_alpha);
    let separator = color.alpha(color.a * CHAIN_SEPARATOR * view.old_alpha);
    let mut x = start;
    for (k, name) in view.old.iter().enumerate() {
        let width = frame.measure(FontKind::Ui, app.fonts.ui, name);
        if k >= view.common {
            ui_text(frame, app, x, row, name, text, clip);
        }
        if k + 1 < view.old.len() && k + 1 > view.common {
            ui_text(frame, app, x + width + CHAIN_GAP, row, "/", separator, clip);
        }
        x += width + step;
    }
}

pub(super) fn entry_display_label<'a>(app: &App, entry: &'a Entry) -> Cow<'a, str> {
    if entry.kind == EntryKind::File && entry.chain().is_empty() {
        match entry.label() {
            Cow::Borrowed(s) => Cow::Borrowed(app.note_display_name(s)),
            Cow::Owned(s) => Cow::Owned(app.note_display_name(&s).to_owned()),
        }
    } else {
        entry.label()
    }
}

/// 将笔记侧栏文件名拆分为「显示名主干 + 非 Markdown 大写格式角标」。
///
/// Markdown 文件在开启隐藏扩展名时不显示角标；非 Markdown 文件（如 PNG、WEBP、AVIF、JSON、TXT）
/// 提取大写扩展名作为轻量格式角标。
pub(crate) fn split_notebook_file_badge(
    hide_markdown_ext: bool,
    name: &str,
) -> (&str, Option<String>) {
    if let Some((stem, ext)) = name.rsplit_once('.')
        && !stem.is_empty()
        && !ext.is_empty()
        && ext.len() <= 8
        && ext.is_ascii()
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        if ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown") {
            if hide_markdown_ext {
                return (stem, None);
            }
            return (name, None);
        }
        return (stem, Some(ext.to_ascii_uppercase()));
    }
    (name, None)
}

/// 返回这一行名称的宽度（逻辑像素）；合并显示的目录含各级之间的分隔符和留白。
pub(super) fn label_width(app: &App, frame: &mut Frame<'_>, entry: &Entry) -> f32 {
    let size = app.fonts.ui;
    let chain = entry.chain();
    if chain.is_empty() {
        let name = if entry.kind == EntryKind::File {
            app.note_display_name(&entry.name)
        } else {
            &entry.name
        };
        return frame.measure(FontKind::Ui, size, name);
    }
    let names: f32 = chain
        .iter()
        .map(|path| frame.measure(FontKind::Ui, size, &plinth_editor::segment_name(path)))
        .sum();
    let slash = frame.measure(FontKind::Ui, size, "/") + CHAIN_GAP * 2.0;
    names + slash * (chain.len() - 1) as f32
}

/// 逐级绘制合并显示的目录，起点是 `at` 的横坐标和所在的行；`report` 收到每一级的左右边界和路径。
///
/// 拖动放进其中某一级或鼠标悬停在某一级时，那一级加上底色并突出；选中这一行（`style` 的第二项）
/// 时突出选中的那一级。突出的一级用文字颜色（`style` 的第一项），其余按 [`CHAIN_DIM`] 变淡，被 Git
/// 忽略等本身较淡的文字也能分出是哪一级。分隔符和留白归入相邻的两级，各占一半。
///
/// `at` 的第三项是要显示的各部分（见 [`fold_chain`]），`None` 时显示全部；第四项是过渡的绘制
/// 参数，相同的前缀之后的部分按它淡入。
pub(super) fn draw_chain(
    app: &App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    (start, row, parts, view): (f32, Rect, Option<&[Option<usize>]>, Option<&LabelView>),
    (color, selected): (Color, bool),
    clip: Rect,
    mut report: impl FnMut(f32, f32, &Path),
) {
    let ws = app.editor.workspace.as_ref();
    let chain = entry.chain();
    let dropping = match app.file_hover() {
        Some(crate::app::DropZone::Tree(dir)) => Some(dir.as_path()),
        _ => app.tree_dragging().and_then(|d| d.target.as_deref()),
    }
    .filter(|target| chain.iter().any(|path| path == target));
    let current = dropping
        .or_else(|| ws.and_then(|w| w.segment()))
        .unwrap_or(&entry.path);
    let emphasize = dropping.is_some() || selected && ws.is_some_and(|w| !w.multi_selected());
    let faded = color.alpha(color.a * CHAIN_DIM);
    let separator = color.alpha(color.a * CHAIN_SEPARATOR);
    let slash = frame.measure(FontKind::Ui, app.fonts.ui, "/");
    let step = slash + CHAIN_GAP * 2.0;
    let every: Vec<Option<usize>>;
    let parts = match parts {
        Some(parts) => parts,
        None => {
            every = (0..chain.len()).map(Some).collect();
            &every
        }
    };
    let mut x = start;
    for (k, part) in parts.iter().enumerate() {
        let fade = view
            .filter(|view| k >= view.common)
            .map_or(1.0, |view| view.alpha);
        let width = match part {
            Some(i) => {
                let path = &chain[*i];
                let name = plinth_editor::segment_name(path);
                let width = frame.measure(FontKind::Ui, app.fonts.ui, &name);
                let hovered = dropping.is_none()
                    && matches!(app.pointer.hover, Hover::Sidebar(SidebarHover::TreeRow(_)))
                    && app.panels.tree.hover_segment.as_ref() == Some(path);
                if hovered || dropping == Some(path.as_path()) {
                    let area = Rect::new(
                        x - CHAIN_GAP,
                        row.y + 3.0,
                        width + CHAIN_GAP * 2.0,
                        row.h - 6.0,
                    );
                    frame.rect_clipped(area, app.palette.drop_target, RADIUS_ROW, clip);
                }
                let text = if emphasize && path != current && !hovered {
                    faded
                } else {
                    color
                };
                let text = if app.link.shared.cut_files.borrow().contains(path) {
                    text.alpha(text.a * 0.5)
                } else {
                    text
                };
                let text = text.alpha(text.a * fade);
                ui_text(frame, app, x, row, &name, text, clip);
                let left = if k == 0 { x } else { x - step / 2.0 };
                report(left, x + width + step / 2.0, path);
                width
            }
            None => {
                let mark = separator.alpha(separator.a * fade);
                ui_text(frame, app, x, row, CHAIN_FOLD, mark, clip);
                frame.measure(FontKind::Ui, app.fonts.ui, CHAIN_FOLD)
            }
        };
        if k + 1 < parts.len() {
            let bar = separator.alpha(separator.a * fade);
            ui_text(frame, app, x + width + CHAIN_GAP, row, "/", bar, clip);
        }
        x += width + step;
    }
}

/// 返回这一行折叠后要显示的各部分及其宽度（逻辑像素），放得进 `room` 时不折叠；不是合并显示的
/// 一行时返回 `None`。
pub(super) fn chain_folded(
    app: &App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    room: f32,
) -> Option<(Vec<Option<usize>>, f32)> {
    let chain = entry.chain();
    if chain.is_empty() {
        return None;
    }
    let size = app.fonts.ui;
    let widths: Vec<f32> = chain
        .iter()
        .map(|path| frame.measure(FontKind::Ui, size, &plinth_editor::segment_name(path)))
        .collect();
    let step = frame.measure(FontKind::Ui, size, "/") + CHAIN_GAP * 2.0;
    let fold = frame.measure(FontKind::Ui, size, CHAIN_FOLD);
    Some(fold_chain(
        &widths,
        step,
        fold,
        chain_current(app, entry),
        room,
    ))
}
