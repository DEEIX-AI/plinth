//! 侧栏文件树行、折叠目录、云盘徽章、置顶目录与重命名输入行绘制。

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::path::PathBuf;

use plinth_editor::{Entry, EntryKind};
use plinth_i18n::t;

use super::super::*;
use super::overflow::{
    chain_current, chain_folded, draw_chain, draw_old_label, entry_display_label, label_key,
    label_width, part_name, split_notebook_file_badge,
};
use crate::app::animation::stage;
use crate::app::{DropZone, Focus, LabelCause, NameInput, TreeMotion};
use crate::layout::{tree_indent_x, tree_row_slot_at_height};
use crate::view::controls::list::{CHAIN_GAP, FADE_FROM, NAME_FADE};

/// 绘制文件树：选中行和悬停行是内缩的圆角块。
pub(super) fn draw_tree(app: &mut App, frame: &mut Frame<'_>) {
    let animate = app.animate_tree_labels();
    app.panels.tree.labels.begin_frame(animate);
    let p = &{ app.palette };
    let tree = app.layout.tree;

    let Some(ws) = app.editor.workspace.as_ref() else {
        // 顶部已经显示「未打开目录」，这里只提示打开方式，并与该文本左对齐。
        let row = Rect::new(tree.x, tree.y + 4.0, tree.w, TREE_ROW);
        let x = app.layout.sidebar_header.x + 14.0;
        // 只有 macOS 的选择器能同时选文件和目录，其他平台上提示打开目录的快捷键。
        let hint = if cfg!(target_os = "macos") {
            match keymap::shortcut(Action::OpenFile) {
                Some(key) => t!("workspace-tree-open-hint-key", key = key),
                None => t!("workspace-tree-open-hint").to_owned(),
            }
        } else {
            match keymap::shortcut(Action::OpenFolder) {
                Some(key) => t!("workspace-tree-open-folder-hint-key", key = key),
                None => t!("workspace-tree-open-folder-hint").to_owned(),
            }
        };
        ui_text_small(frame, app, x, row, &hint, p.text_dim, tree);
        return;
    };

    let rows = ws.rows();
    let row_height = app.tree_row_height();

    // 目录为空时居中显示一句提示，说明新建文件的方式，与搜索、提交视图的空列表相同；
    // 双击空白处即在根目录新建文件（见 `click_tree`）。正在输入新建的名称时不显示提示。
    let creating = app.panels.name_input.is_some();
    if rows.is_empty() && !creating {
        let span = (tree, sidebar_span(app));
        let (title, hint) = (t!("workspace-tree-empty"), t!("workspace-tree-empty-hint"));
        draw_empty_state(app, frame, span, title, Some(hint));
    }

    // 新建文件、目录时在目标目录子树中插入一行输入名称的输入行；输入框先从 `app` 中取出，
    // 绘制后放回，这样循环中读取 `app` 时不需要复制整棵文件树。
    let mut name_input = app.panels.name_input.take();
    let editing = name_input.as_ref().map(|e| e.index);
    let inserted = name_input
        .as_ref()
        .filter(|e| e.renaming.is_none())
        .map(|e| e.index);
    let mut ime = None;

    // 目录展开或收起的动画中，按展开后的行序排布：收起时把正在收起的子行插回原位。子行区域
    // 停在原位，只露出 `reveal` 所示比例的部分；其下的行向上移动 `hidden`（逻辑像素）的高度。
    let motion = app
        .panels
        .tree
        .motion
        .as_ref()
        .filter(|m| m.parent < rows.len());
    let block = motion.map(TreeMotion::block);
    let removed: &[Entry] = motion.map_or(&[], |m| m.removed.as_slice());
    let reveal = motion.map_or(1.0, TreeMotion::reveal);
    let hidden = motion.map_or(0.0, |m| m.hidden(row_height));
    let total = rows.len() + removed.len() + usize::from(inserted.is_some());

    // 内容高度与点击、拖动滚动条使用的相同（见 `tree_max_scroll`：末尾多留一行），动画中减去
    // 尚未露出的高度。行数变少之后（收起目录、外部删除了文件），滚动位置在这里夹回有效范围；
    // 收起动画中，滚动位置随露出的高度平滑回收。
    let content = app.tree_content_height(total) - hidden;
    let scroll = app
        .panels
        .tree
        .scroll
        .clamp(0.0, (content - tree.h).max(0.0));
    // 固定在顶部的目录按该滚动位置计算，因此先写回 `app.panels.tree.scroll`。
    app.panels.tree.scroll = scroll;
    let scroll = drawn_scroll(scroll);
    let animate_drag = app.animations_on();
    app.panels.tree.drag_fx.step(
        app.panels.tree.drag.as_ref(),
        Some(ws),
        tree,
        scroll,
        row_height,
        animate_drag,
    );

    // 返回按展开后的行序数的第 `v` 行对应的条目，以及该条目在文件树数据中的行号；正在收起的子行
    // 已不在文件树数据中，行号为 `None`。
    let entry_at = |v: usize| -> (&Entry, Option<usize>) {
        match block {
            Some((start, end)) if !removed.is_empty() && v >= start => {
                if v < end {
                    (&removed[v - start], None)
                } else {
                    (&rows[v - removed.len()], Some(v - removed.len()))
                }
            }
            _ => (&rows[v], Some(v)),
        }
    };

    // 拖动时（也包括从系统文件管理器拖着文件经过），作为放置目标的目录连同其已展开的子行铺一层
    // 底色；目标是根目录时覆盖整棵树。拖动期间的展开只会是停在目录上触发的自动展开，不存在正在
    // 收起的子行，因此 `removed` 总是空的。
    let target = match app.file_hover() {
        Some(DropZone::Tree(dir)) => Some(dir),
        _ => app
            .tree_dragging()
            .filter(|d| d.reorder.is_none())
            .and_then(|d| d.target.as_ref()),
    };
    if let Some(dir) = target.filter(|_| removed.is_empty()) {
        let area = if *dir == ws.root {
            Some(tree.inset(8.0, 2.0))
        } else {
            // 合并显示的一行上，放进哪一级就高亮哪一级（见 `draw_chain`），这里只铺最后一级的子项。
            ws.row_of(dir)
                .filter(|&start| rows[start].path == *dir)
                .and_then(|start| {
                    let count = rows[start].end - start - 1;
                    let merged = !rows[start].chain().is_empty();
                    if merged && count == 0 {
                        return None;
                    }
                    let first = start + usize::from(merged);
                    let (top, _) =
                        tree_row_slot_at_height(tree, scroll, first, block, hidden, row_height);
                    let (last, clip) = tree_row_slot_at_height(
                        tree,
                        scroll,
                        start + count,
                        block,
                        hidden,
                        row_height,
                    );
                    let bottom = last.bottom().min(clip.bottom());
                    Some(Rect::new(
                        tree.x + 8.0,
                        top.y + 1.0,
                        tree.w - 16.0,
                        bottom - top.y - 2.0,
                    ))
                })
        };
        if let Some(area) = area {
            frame.rect_clipped(area, p.drop_target, RADIUS_ROW, tree);
            let outline = icons::rounded_outline(
                area.x + 0.75,
                area.y + 0.75,
                (area.w - 1.5).max(0.0),
                (area.h - 1.5).max(0.0),
                (RADIUS_ROW - 0.75).max(1.0),
            );
            frame.stroke(&outline, 1.5, p.accent.alpha(0.55), tree);
        }
    }

    let first = (scroll / row_height).floor().max(0.0) as usize;
    let visible = (tree.h / row_height).ceil() as usize + 1 + (hidden / row_height).ceil() as usize;
    let notebook = app.notebook_sidebar();
    if let Some(slot) = app.panels.tree.drag_fx.slot_rect() {
        let slot = slot.intersect(tree);
        if slot.w > 0.0 && slot.h > 0.0 {
            let radius = if notebook { 5.0 } else { RADIUS_ROW };
            frame.rect_clipped(slot, crate::view::drag_slot_fill(p), radius, tree);
        }
    }
    let active_file_path = notebook
        .then(|| {
            app.editor
                .active()
                .filter(|_| !app.tree_open_pending())
                .and_then(|d| d.path.as_deref())
        })
        .flatten();
    if notebook {
        let mut active_slot = None;
        for v in first..(first + visible).min(total) {
            if editing == Some(v) {
                continue;
            }
            let (entry, _) = entry_at(match inserted {
                Some(at) if v > at => v - 1,
                _ => v,
            });
            if active_file_path.is_some_and(|p| p == entry.path.as_path()) {
                let hidden_by_drag = app.panels.tree.drag_fx.row_hidden(&entry.path)
                    || app
                        .panels
                        .tree
                        .drag_fx
                        .drop_glide
                        .as_ref()
                        .is_some_and(|g| !g.into_folder && g.path == entry.path);
                if !hidden_by_drag {
                    let (mut row, row_clip) =
                        tree_row_slot_at_height(tree, scroll, v, block, hidden, row_height);
                    row.y += app.panels.tree.drag_fx.row_shift(&entry.path);
                    active_slot = Some((row, row_clip));
                }
                break;
            }
        }
        if let Some((row, row_clip)) = active_slot {
            let mut pill = app.motion.sidebar_pill.get();
            let sheet_bit = u64::from(app.layout.sidebar.y > 0.5) << 63;
            let key = (ws.root.as_os_str().len() as u64) | sheet_bit;
            let (py, ph) = pill.step(
                key,
                row.y + 1.0,
                (row_height - 2.0).max(0.0),
                app.animations_on(),
            );
            app.motion.sidebar_pill.set(pill);
            let pill_rect = Rect::new(row.x + 8.0, py, (row.w - 16.0).max(0.0), ph);
            draw_active_row(app, frame, pill_rect, row_clip);
        } else {
            let mut pill = app.motion.sidebar_pill.get();
            pill.reset();
            app.motion.sidebar_pill.set(pill);
        }
    }
    // 横向滚动使缩进、图标和名称一起左移；底色的圆角矩形不动。
    let shift = -app.panels.tree.scroll_x;
    let mut segments = Vec::new();
    let mut row_actions = Vec::new();
    let mut gliding_row: Option<(Rect, f32, Option<usize>)> = None;

    for v in first..(first + visible).min(total) {
        let (mut row, row_clip) =
            tree_row_slot_at_height(tree, scroll, v, block, hidden, row_height);

        // 输入行（重命名时是原条目所在的行）改为绘制输入框，不绘制条目。
        if editing == Some(v) {
            if let Some(entry) = name_input.as_mut() {
                draw_name_input(app, frame, entry, row, row_clip, shift, &mut ime);
            }

            continue;
        }

        // 输入行占用一个显示槽位，其后的条目在数据中的行号比显示槽位号小 1，位置不变。
        let (entry, index) = entry_at(match inserted {
            Some(at) if v > at => v - 1,
            _ => v,
        });

        let dy = app.panels.tree.drag_fx.row_shift(&entry.path);
        row.y += dy;

        if row.bottom() <= row_clip.y || row.y >= row_clip.bottom() {
            continue;
        }

        // 正在展开或收起的目录，箭头随动画进度转动。
        let open = match motion {
            Some(m) if index == Some(m.parent) => reveal,
            _ if entry.expanded => 1.0,
            _ => 0.0,
        };

        let is_drop_gliding = app
            .panels
            .tree
            .drag_fx
            .drop_glide
            .as_ref()
            .is_some_and(|g| !g.into_folder && g.path == entry.path);
        if app.panels.tree.drag_fx.row_hidden(&entry.path) {
            continue;
        }
        if is_drop_gliding {
            gliding_row = Some((row, open, index));
            continue;
        }

        let is_dragged_row = app.tree_dragging().is_some_and(|d| {
            d.paths
                .iter()
                .any(|p| entry.path == *p || entry.path.starts_with(p))
        });

        let parts = (row, row_clip, open);
        if is_dragged_row {
            frame.with_opacity(0.35, |frame| {
                draw_tree_entry(
                    app,
                    frame,
                    entry,
                    index,
                    parts,
                    &mut segments,
                    &mut row_actions,
                );
            });
        } else {
            draw_tree_entry(
                app,
                frame,
                entry,
                index,
                parts,
                &mut segments,
                &mut row_actions,
            );
        }
        if let Some(status) = app.cloud_status(&entry.path) {
            let badge = cloud_badge_rect(tree, row);
            draw_cloud_badge(app, frame, status, badge, row_clip);
            app.hits
                .cloud_badges
                .push((badge.intersect(row_clip), status));
        }
    }

    let active_file_path = notebook
        .then(|| {
            app.editor
                .active()
                .filter(|_| !app.tree_open_pending())
                .and_then(|d| d.path.as_deref())
        })
        .flatten();

    if app.panels.tree.drag_fx.slot_rect().is_none()
        && let Some(reorder) = app.tree_dragging().and_then(|d| d.reorder.as_ref())
    {
        let insert_row_idx =
            crate::app::workspace::tree_drag_fx::reorder_insert_row_index(ws, reorder);
        let line_y = (tree.y + insert_row_idx as f32 * row_height - scroll)
            .clamp(tree.y + 1.5, (tree.bottom() - 1.5).max(tree.y + 1.5));
        let depth = if reorder.parent_dir == ws.root {
            0
        } else {
            ws.row_of(&reorder.parent_dir)
                .map_or(0, |d| rows[d].depth + 1)
        };
        let line_x =
            (tree.x + 12.0 + depth as f32 * TREE_INDENT).min((tree.right() - 24.0).max(tree.x));
        let bar = Rect::new(
            line_x,
            line_y - 1.0,
            (tree.right() - 10.0 - line_x).max(0.0),
            2.0,
        );
        frame.rect_clipped(bar, p.accent, 1.0, tree);
        let dot = Rect::new(line_x - 3.0, line_y - 3.0, 6.0, 6.0);
        frame.rect_clipped(dot, p.accent, 3.0, tree);
    }

    draw_sticky(app, frame, rows, &mut segments, &mut row_actions);

    if let Some((orig_row, open, index)) = gliding_row
        && let Some(glide) = app.panels.tree.drag_fx.drop_glide.as_ref()
        && let Some(entry) = index.and_then(|i| rows.get(i))
    {
        let (dx, dy) = (glide.dx.pos, glide.dy.pos);
        let moved_row = Rect::new(orig_row.x + dx, orig_row.y + dy, orig_row.w, orig_row.h);
        let lift = (dx.hypot(dy) / 24.0).clamp(0.0, 1.0);
        if lift > 0.01 {
            let card = Rect::new(
                moved_row.x + 8.0,
                moved_row.y + 1.0,
                (moved_row.w - 16.0).max(24.0),
                (moved_row.h - 2.0).max(16.0),
            );
            let radius = if notebook { 6.0 } else { RADIUS_ROW };
            // 不透明底先盖住被滑过的邻行，颜色随归位从卡片白渐回侧栏底色；阴影与描边同步淡出。
            let side_bg = crate::view::workspace_sidebar_bg(app);
            let base = over(side_bg, crate::view::drag_card_bg(p).alpha(lift));
            frame.rect_clipped(card, base, radius, tree);
            frame.with_opacity(lift, |frame| {
                crate::view::draw_elevated_drag_card(frame, p, card, radius, 14.0, 4.0, tree);
            });
        }
        if notebook && active_file_path == Some(entry.path.as_path()) {
            let pill = Rect::new(
                moved_row.x + 8.0,
                moved_row.y + 1.0,
                (moved_row.w - 16.0).max(0.0),
                (moved_row.h - 2.0).max(0.0),
            );
            draw_active_row(app, frame, pill, tree);
        }
        draw_tree_entry(
            app,
            frame,
            entry,
            index,
            (moved_row, tree, open),
            &mut segments,
            &mut row_actions,
        );
    } else if let Some(glide) = app
        .panels
        .tree
        .drag_fx
        .drop_glide
        .as_ref()
        .filter(|g| g.into_folder)
        && let Some(dir_idx) = glide.fallback_dir.as_deref().and_then(|dir| ws.row_of(dir))
    {
        let (dx, dy) = (glide.dx.pos, glide.dy.pos);
        let target_x = tree.x + 8.0;
        let target_y = tree.y + dir_idx as f32 * row_height - scroll + 1.0;
        let alpha = (dx.hypot(dy) / 36.0).clamp(0.0, 0.85);
        if alpha > 0.02 {
            let card = Rect::new(
                target_x + dx,
                target_y + dy,
                glide.from_card.w,
                glide.from_card.h,
            );
            let radius = if notebook { 6.0 } else { RADIUS_ROW };
            frame.with_opacity(alpha, |frame| {
                crate::view::draw_elevated_drag_card(frame, p, card, radius, 10.0, 2.5, tree);
            });
        }
    }
    app.hits.tree_segments = segments;
    app.hits.tree_row_actions = row_actions;
    app.panels.tree.labels.end_frame();

    draw_scrollbar(app, frame, ScrollArea::Tree, 0, tree, scroll, content);

    // 侧栏宽度固定，内容宽度不超过可见区域，禁止横向滚动。
    app.panels.tree.content_w = tree.w;
    app.clamp_tree_scroll_x();
    app.panels.name_input = name_input;
    app.ime.cursor = ime;
}

/// 绘制文件树的一行：选中或悬停的底色、箭头、图标和名称。
///
/// `open` 是目录箭头已转过的比例（0 为收起，1 为展开）。
fn draw_tree_entry(
    app: &App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    index: Option<usize>,
    (row, clip, open): (Rect, Rect, f32),
    segments: &mut Vec<(usize, f32, f32, PathBuf)>,
    row_actions: &mut Vec<(Rect, usize, crate::app::TreeRowAction)>,
) {
    let p = &app.palette;
    let tree = app.layout.tree;
    let shift = -app.panels.tree.scroll_x;
    let ws = app.editor.workspace.as_ref();
    let selected = index.is_some_and(|i| ws.is_some_and(|w| w.is_selected(i)));
    let primary_selected = index.is_some_and(|i| ws.is_some_and(|w| w.selected == Some(i)));
    let hovered = index.is_some_and(|i| {
        matches!(
            app.pointer.hover,
            Hover::TreeRow(row) | Hover::CloudBadge(row) | Hover::TreeRowAction(row, _)
                if row == i
        ) || app.panels.tree.overflow.is_some_and(|(_, o)| o == i)
    });
    let notebook = app.notebook_sidebar();
    let show_actions = notebook
        && hovered
        && entry.kind == EntryKind::Dir
        && index.is_some()
        && app.tree_dragging().is_none()
        && !ws.is_some_and(|w| w.multi_selected());

    // 名称放不下时，底色一直铺到侧栏边缘、右侧不留圆角，看起来像被侧栏边缘截断；
    // 鼠标移上去时在编辑区上方继续绘制完整名称（见 `draw_tree_overflow`）。
    let depth = entry.depth + app.tree_depth_offset();
    let label_x = tree_label_x(app, row, depth, shift);
    // 合并显示的一行放不下时折叠中间的各级；鼠标在这一行上时展开完整路径，任意一级都点得到。
    let side_bg = crate::view::workspace_sidebar_bg(app);
    let badge = app
        .cloud_status(&entry.path)
        .map(|_| cloud_badge_rect(tree, row));
    let action_reserve = if show_actions { 44.0 } else { 0.0 };
    let show_pin_right = entry.pinned
        && (entry.kind == EntryKind::Dir || !notebook)
        && !show_actions
        && badge.is_none();
    let pin_reserve = if show_pin_right { 16.0 } else { 0.0 };
    let base_right = if let Some(badge) = badge {
        badge.x - 6.0
    } else if notebook {
        tree.right() - 14.0
    } else {
        tree.right() - 12.0
    };
    let room = (base_right - action_reserve - pin_reserve - label_x).max(0.0);
    let folded = chain_folded(app, frame, entry, room);
    let full = label_width(app, frame, entry);
    // 悬停和收回时名字的内容、宽度都缓动；放不下的普通名字收回到侧栏边缘。
    let shown: Vec<Cow<'_, str>> = match &folded {
        Some((parts, _)) if !hovered => parts.iter().map(|&part| part_name(entry, part)).collect(),
        Some(_) => entry
            .chain()
            .iter()
            .map(|p| plinth_editor::segment_name(p))
            .collect(),
        None => vec![Cow::Borrowed(entry.name.as_str())],
    };
    let target = match &folded {
        Some((_, width)) if !hovered => *width,
        _ if hovered && !notebook => full,
        _ => full.min(room.max(0.0)),
    };
    let cause = LabelCause {
        hovered: hovered && !notebook,
        levels: entry.chain().len(),
        current: chain_current(app, entry),
    };
    let view = app
        .panels
        .tree
        .labels
        .sync(label_key(entry), cause, &shown, target);
    let label_end = match &folded {
        None if !hovered || notebook => label_x + full,
        _ => label_x + view.width,
    };
    let overflows =
        !notebook && badge.is_none() && !show_actions && label_overflows(tree, label_end);
    let pill = if notebook {
        (
            Rect::new(
                row.x + 8.0,
                row.y + 1.0,
                (row.w - 16.0).max(0.0),
                (row.h - 2.0).max(0.0),
            ),
            [app.active_theme.layout.tree_radius.map_or(5.0, f32::from); 4],
        )
    } else {
        tree_row_pill(row, overflows)
    };

    let focused = app.focus == Focus::Tree;
    let focused_selected = focused && selected;
    let pending_new_file = notebook
        && app.tree_open_pending()
        && app.editor.active().and_then(|d| d.path.as_deref()) != Some(entry.path.as_path());
    let focused_ring = notebook && focused && primary_selected && !pending_new_file;
    let retracting = !hovered && view.progress < 1.0 && label_x + view.width > tree.right() - 12.0;
    let active_file = notebook
        && !app.tree_open_pending()
        && app.editor.active().and_then(|d| d.path.as_deref()) == Some(entry.path.as_path());
    let background = if retracting {
        retracting_color(p, selected, focused, view.progress)
    } else if notebook {
        if active_file {
            None
        } else if focused_selected {
            Some(p.sidebar_selected())
        } else if hovered {
            Some(p.tab_strip_hover())
        } else {
            None
        }
    } else {
        row_color(p, selected, focused, hovered)
    };

    let scroll_x = app.panels.tree.scroll_x;
    let cy = icon_center_y(app, row, app.fonts.ui);

    if notebook {
        const GUIDE_END_INSET: f32 = 4.0;
        let depth_offset = app.tree_depth_offset();
        let guide_color = if p.dark {
            Color::hex(0xFFFFFF).alpha(0.07)
        } else {
            Color::hex(0x000000).alpha(0.065)
        };
        let rows = ws.map(|w| w.rows());
        for level in 0..entry.depth {
            let gx =
                (row.x + 19.0 + (level + depth_offset) as f32 * TREE_INDENT - scroll_x).round();
            if gx >= clip.x && gx < clip.right() {
                let is_first = index
                    .and_then(|i| rows.map(|r| i == 0 || r[i - 1].depth <= level))
                    .unwrap_or(false);
                let is_last = index
                    .and_then(|i| rows.map(|r| i + 1 >= r.len() || r[i + 1].depth <= level))
                    .unwrap_or(false);
                let top = row.y + if is_first { GUIDE_END_INSET } else { 0.0 };
                let bottom = row.bottom() - if is_last { GUIDE_END_INSET } else { 0.0 };
                if bottom > top {
                    frame.rect_clipped(
                        Rect::new(gx, top, 1.0, bottom - top),
                        guide_color,
                        0.0,
                        clip,
                    );
                }
            }
        }
    }

    // 被拿起的原行（变暗显示时）不画选中底色与焦点环；归位滑行中的行随浮卡淡出逐渐恢复。
    let lifted = app.tree_dragging().is_some_and(|d| {
        d.paths
            .iter()
            .any(|p| entry.path == *p || entry.path.starts_with(p))
    });
    let glide_lift = app
        .panels
        .tree
        .drag_fx
        .drop_glide
        .as_ref()
        .filter(|g| !g.into_folder && g.path == entry.path)
        .map_or(0.0, |g| (g.dx.pos.hypot(g.dy.pos) / 24.0).clamp(0.0, 1.0));
    let chrome_alpha = if lifted { 0.0 } else { 1.0 - glide_lift };
    if let Some(color) = background.filter(|_| chrome_alpha > 0.01) {
        let fill = if notebook && !crate::view::sidebar_backdrop_translucent(app) {
            over(side_bg, color)
        } else {
            color
        };
        frame.rect_corners(pill.0, fill.alpha(fill.a * chrome_alpha), pill.1, clip);
    }
    if focused_ring && !retracting && chrome_alpha > 0.01 {
        let ring = pill.0.inset(0.625, 0.625);
        let outline =
            icons::rounded_outline(ring.x, ring.y, ring.w, ring.h, (pill.1[0] - 0.625).max(0.0));
        let border = if p.dark {
            Color::hex(0xFFFFFF).alpha(0.15 * chrome_alpha)
        } else {
            Color::hex(0x000000).alpha(0.12 * chrome_alpha)
        };
        frame.stroke(&outline, 1.25, border, clip);
    }

    let mut x = if notebook {
        row.x + 14.0 + (depth as f32 * TREE_INDENT) - scroll_x
    } else {
        tree_indent_x(row.x, depth, scroll_x)
    };

    if notebook {
        let is_drop_target = app.file_hover() == Some(&DropZone::Tree(entry.path.clone()))
            || app
                .tree_dragging()
                .filter(|d| d.reorder.is_none())
                .and_then(|d| d.target.as_ref())
                == Some(&entry.path);
        if entry.kind == EntryKind::Dir {
            let chevron_color = if is_drop_target {
                p.accent
            } else if hovered {
                p.text_muted
            } else {
                p.text_dim.alpha(0.75)
            };
            let angle = open * FRAC_PI_2;
            icons::chevron_turned(frame, (x + 5.0, cy), 4.8, angle, chevron_color, clip);
        } else if entry.pinned {
            icons::with_emphasized(true, || {
                icons::ui(
                    frame,
                    icons::UiIcon::Pin,
                    (x + 5.0, cy),
                    10.5,
                    p.accent.alpha(0.85),
                    clip,
                );
            });
        }
        if app.active_theme.layout.tree_icons == Some(true) {
            x += 14.0;
            if entry.kind == EntryKind::Dir {
                icons::folder(
                    frame,
                    (x, (cy - 6.0).round()),
                    entry.expanded,
                    p.folder,
                    clip,
                );
            } else {
                let (glyph, _) = p.file_icon(&entry.name);
                let color = if active_file {
                    app.theme_variant().tree_selected_text.unwrap_or(p.accent)
                } else {
                    p.folder
                };
                icons::file(frame, (x + 1.5, cy - 7.5), glyph, color, clip);
            }
        }
    } else {
        if entry.kind == EntryKind::Dir {
            let angle = open * FRAC_PI_2;
            icons::chevron_turned(frame, (x + 4.0, cy), 6.0, angle, p.text_dim, clip);
        }

        x += 14.0;

        icons::with_emphasized(selected, || {
            if entry.kind == EntryKind::Dir {
                let top = (cy - 6.0).round();
                icons::folder(frame, (x, top), entry.expanded, p.folder, clip);
            } else {
                draw_file_icon(frame, p, (x + 1.5, cy), &entry.name, clip);
            }
        });
    }
    if entry.symlink {
        let bg = background.map_or(side_bg, |c| over(side_bg, c));
        icons::link_badge(frame, (x + 2.5, cy + 4.0), bg, p.text_muted, clip);
    }

    // 名字画到哪里为止：留给云盘角标、置顶图标或悬停操作按钮时让出宽度，其余到侧栏边缘。
    let (text_right, cut) = if badge.is_some() || show_actions || show_pin_right {
        (label_x + room, false)
    } else {
        (tree.right(), overflows)
    };

    let color = tree_entry_color(app, entry, selected, hovered);
    let text_clip = Rect::new(clip.x, clip.y, (text_right - clip.x).max(0.0), clip.h);
    let text_clip = text_clip.intersect(clip);
    // 内容变化途中，名字只露出到当前宽度。
    let text_clip = if view.old.is_empty() {
        text_clip
    } else {
        let w = (label_x + view.width + CHAIN_GAP - text_clip.x).max(0.0);
        Rect::new(text_clip.x, text_clip.y, w.min(text_clip.w), text_clip.h)
    };
    draw_old_label(app, frame, (label_x, row), &view, color, text_clip);
    if entry.chain().is_empty() {
        let shown = if view.common > 0 {
            color
        } else {
            color.alpha(color.a * view.alpha)
        };
        if notebook && entry.kind == EntryKind::File {
            let (stem, ext_badge) = split_notebook_file_badge(app.hide_markdown_ext(), &entry.name);
            let badge_font = 9.0_f32;
            let badge_pad_x = 4.0_f32;
            let badge_metrics = ext_badge.as_ref().map(|ext| {
                let tw = frame.measure(FontKind::Ui, badge_font, ext);
                (ext.as_str(), tw)
            });
            let reserve = badge_metrics.map_or(0.0, |(_, tw)| tw + badge_pad_x * 2.0 + 10.0);
            let stem_room = (room - reserve).max(16.0);
            let stem_text = truncate_end(frame, stem, app.fonts.ui, stem_room);
            ui_text(frame, app, label_x, row, &stem_text, shown, text_clip);
            if let Some((ext, tw)) = badge_metrics {
                let chip_w = tw + badge_pad_x * 2.0;
                let chip_h = 15.0_f32;
                let chip_x = (tree.right() - 12.0 - chip_w).max(label_x);
                let chip_y = row.y + (row.h - chip_h) * 0.5;
                let chip_rect = Rect::new(chip_x, chip_y, chip_w, chip_h);
                if chip_rect.right() <= text_clip.right() + 1.0 && chip_x > label_x {
                    let chip_fill = p.text.alpha(if active_file || focused_selected || hovered {
                        0.065
                    } else {
                        0.045
                    });
                    frame.rect_clipped(chip_rect, chip_fill, 3.0, clip);
                    let baseline = ui_baseline(app, chip_rect, badge_font);
                    let tag_color = if active_file || focused_selected || hovered {
                        p.text_muted
                    } else {
                        p.text_dim
                    };
                    frame.text(
                        FontKind::Ui,
                        badge_font,
                        chip_x + badge_pad_x,
                        baseline,
                        ext,
                        tag_color,
                        chip_rect.intersect(text_clip),
                    );
                }
            }
        } else {
            let label = entry_display_label(app, entry);
            let text = if notebook || badge.is_some() {
                truncate_end(frame, &label, app.fonts.ui, room.max(0.0))
            } else {
                Cow::Borrowed(label.as_ref())
            };
            ui_text(frame, app, label_x, row, &text, shown, text_clip);
        }
    } else {
        let style = (color, selected);
        let parts = folded
            .as_ref()
            .filter(|_| !hovered)
            .map(|(parts, _)| parts.as_slice());
        draw_chain(
            app,
            frame,
            entry,
            (label_x, row, parts, Some(&view)),
            style,
            text_clip,
            |left, right, path| {
                if let Some(index) = index {
                    segments.push((index, left, right, path.to_path_buf()));
                }
            },
        );
    }

    // 截断的名字逐渐淡出，避免在半个字处直接截断。悬停时不淡：完整名称继续绘制在编辑区上方
    // （[`draw_tree_overflow`]），淡出会使两段接不上。
    // 收回途中名字还连着编辑区上方那一段，到最后才淡出，名字不会先变暗、再缩回来。
    let reach = NAME_FADE * stage(view.progress, FADE_FROM, 1.0);
    if !notebook && cut && !hovered && reach > 0.0 {
        let solid = background.map_or(side_bg, |c| over(side_bg, c));
        let edge = Rect::new(text_right - reach, row.y, reach, row.h);
        frame.within(clip, |frame| fade(frame, edge, solid, false));
    }

    if show_pin_right {
        icons::with_emphasized(true, || {
            icons::ui(
                frame,
                icons::UiIcon::Pin,
                (tree.right() - 18.0, cy),
                10.5,
                p.accent.alpha(0.85),
                clip,
            );
        });
    }

    if show_actions && let Some(row_idx) = index {
        let right_edge = badge.map_or(tree.right() - 8.0, |b| b.x - 4.0);
        let btn = 20.0_f32;
        let y = row.y + (row.h - btn) * 0.5;
        let more_rect = Rect::new(right_edge - btn, y, btn, btn);
        let plus_rect = Rect::new(more_rect.x - 2.0 - btn, y, btn, btn);
        if plus_rect.x > label_x + 12.0 {
            for (btn_rect, action, icon) in [
                (
                    plus_rect,
                    crate::app::TreeRowAction::NewNote,
                    icons::UiIcon::Plus,
                ),
                (
                    more_rect,
                    crate::app::TreeRowAction::More,
                    icons::UiIcon::Ellipsis,
                ),
            ] {
                let btn_hovered = app.pointer.hover == Hover::TreeRowAction(row_idx, action);
                draw_button(frame, p, btn_rect, clip, btn_hovered, false);
                let icon_color = if btn_hovered { p.text } else { p.text_muted };
                icons::ui(frame, icon, center(btn_rect), 13.0, icon_color, clip);
                row_actions.push((btn_rect.intersect(clip), row_idx, action));
            }
        }
    }
}

fn cloud_badge_rect(tree: Rect, row: Rect) -> Rect {
    Rect::new(tree.right() - 29.0, row.y, 16.0, row.h).intersect(tree)
}

fn draw_cloud_badge(
    app: &App,
    frame: &mut Frame<'_>,
    status: crate::app::workspace::cloud::CloudStatus,
    badge: Rect,
    clip: Rect,
) {
    use crate::app::workspace::cloud::CloudStatus;
    use plinth_render::Stroke;

    let p = &app.palette;
    let (x, y) = center(badge);
    match status {
        CloudStatus::OnlineOnly => icons::cloud_outline(frame, (x, y), p.text_muted, clip),
        CloudStatus::Downloading | CloudStatus::Uploading => {
            let radius = 4.5;
            frame.stroke(&[Stroke::Circle(x, y, radius)], 1.3, p.separator, clip);
            let start = if app.animations_on() {
                icons::spin_turn().rem_euclid(1.0) * TAU - PI
            } else {
                -FRAC_PI_2
            };
            frame.stroke(
                &[Stroke::Arc(x, y, radius, start, start + 2.2)],
                1.3,
                p.text_muted,
                clip,
            );
        }
        CloudStatus::Failed => {
            let warning = [
                Stroke::Circle(x, y, 5.0),
                Stroke::Line(x, y - 2.5, x, y + 0.4),
                Stroke::Line(x, y + 2.6, x, y + 2.7),
            ];
            frame.stroke(&warning, 1.1, p.error, clip);
        }
    }
}

/// 绘制固定在文件树顶部的各级目录：覆盖在滚到上方的行之上，下沿一道淡阴影把它们与滚动的行分开。
///
/// 被推上去的那一层压在上一层之下，因此按从内层到外层的顺序绘制。
fn draw_sticky(
    app: &App,
    frame: &mut Frame<'_>,
    rows: &[Entry],
    segments: &mut Vec<(usize, f32, f32, PathBuf)>,
    row_actions: &mut Vec<(Rect, usize, crate::app::TreeRowAction)>,
) {
    let sticky = app.tree_sticky();
    let Some(bottom) = sticky.iter().map(|s| s.rect.bottom()).reduce(f32::max) else {
        return;
    };
    let p = &app.palette;
    let tree = app.layout.tree;

    frame.within(tree, |frame| {
        let header = Rect::new(tree.x, tree.y, tree.w, bottom - tree.y);
        let covered = frame.covered(header, 0.0);
        frame.shadow(header, 0.0, 6.0, 0.0, p.shadow, Some(covered));

        for s in sticky.iter().rev() {
            if crate::view::sidebar_backdrop_translucent(app) {
                frame.clear_rect_clipped(s.rect, crate::view::sidebar_vibrancy_tint(app), tree);
            } else {
                frame.rect_clipped(s.rect, crate::view::workspace_sidebar_bg(app), 0.0, tree);
            }
            draw_tree_entry(
                app,
                frame,
                &rows[s.index],
                Some(s.index),
                (s.rect, tree, 1.0),
                segments,
                row_actions,
            );
        }
    });
}

/// 绘制文件树中正在输入名称的那一行：图标、输入框，出错时右侧显示原因；光标矩形写入 `ime`。
///
/// 位置与普通行一致（缩进、图标都在相同的位置），使该行看起来就是目录中即将出现的一项。
fn draw_name_input(
    app: &App,
    frame: &mut Frame<'_>,
    entry: &mut NameInput,
    row: Rect,
    row_clip: Rect,
    shift: f32,
    ime: &mut Option<Rect>,
) {
    let p = &app.palette;
    let depth = entry.depth + app.tree_depth_offset();
    let kind = entry.kind;
    let error = entry.error.clone();
    let cy = icon_center_y(app, row, app.fonts.ui);
    // 正在输入的这一行铺一层圆角底色（与其他行的底色一样大），可以看出在编辑哪一行；出错时
    // 底色外加一圈红色细线，出错原因写在底色内右侧，与红线连在一起。不另绘制一个输入框：树里
    // 一行很窄，再套一个框显得拥挤。
    let text_x = tree_label_x(app, row, depth, shift);
    let focused = app.focus == Focus::Prompt;
    let (pill, radii) = tree_row_pill(row, false);
    if error.is_some() {
        let ring = radii.map(|r| r + 1.0);
        frame.rect_corners(pill.inset(-1.0, -1.0), p.error, ring, row_clip);
    }
    // 用悬停的浅色而不是选中色：重命名时文件名主干是选中的，选中色底上看不出文字的选区。
    // 先和侧栏底色混合成不透明的颜色，盖住底下的红线。
    let fill = over(crate::view::workspace_sidebar_bg(app), p.hover);
    frame.rect_corners(pill, fill, radii, row_clip);

    // 缩进和图标按普通行的位置放置，与上下相邻的条目对齐。
    if app.notebook_sidebar() && kind == EntryKind::Dir {
        let x = row.x + 14.0 + depth as f32 * TREE_INDENT + shift;
        icons::chevron_turned(
            frame,
            (x + 5.0, cy),
            4.8,
            0.0,
            p.text_dim.alpha(0.75),
            row_clip,
        );
    }
    if !app.notebook_sidebar() || app.active_theme.layout.tree_icons == Some(true) {
        let x = text_x - 20.0;
        if kind == EntryKind::Dir {
            icons::folder(frame, (x, (cy - 6.0).round()), true, p.folder, row_clip);
        } else {
            draw_file_icon(frame, p, (x + 1.5, cy), entry.field.text(), row_clip);
        }
    }

    // 出错时底色里右侧留出显示原因的位置，文字只使用剩余宽度。
    let error_room = error.as_ref().map_or(0.0, |e| {
        frame.measure(FontKind::Ui, app.fonts.ui_small, e) + 16.0
    });
    let width = (pill.right() - 4.0 - error_room - text_x).max(0.0);
    let area = Rect::new(text_x, row.y, width, row.h);
    let placeholder = if entry.renaming.is_some() {
        t!("workspace-tree-rename-placeholder")
    } else {
        t!("workspace-tree-create-placeholder")
    };
    let caret = draw_bar_field(app, frame, area, &mut entry.field, placeholder, focused);

    if let Some(error) = &error {
        let x = pill.right() - 8.0 - frame.measure(FontKind::Ui, app.fonts.ui_small, error);
        ui_text_small(frame, app, x, row, error, p.error, row_clip);
    }

    *ime = caret;
}

/// 返回文件树一行内名称起点的 x 坐标：位于缩进、箭头和图标之后，再加上横向滚动偏移
/// `shift`（为负值）。
///
/// 目录和文件的图标同宽。
pub(super) fn tree_label_x(app: &App, row: Rect, depth: usize, shift: f32) -> f32 {
    let base = if app.notebook_sidebar() && app.active_theme.layout.tree_icons != Some(true) {
        29.0
    } else {
        48.0
    };
    row.x + base + depth as f32 * TREE_INDENT + shift
}

/// 是否名称末尾 `label_end` 超出了该行圆角底色的右边界。
pub(super) fn label_overflows(tree: Rect, label_end: f32) -> bool {
    label_end > tree.right() - 12.0
}

/// 返回一行的圆角底色矩形和四个角的半径。
///
/// 名称放不下（`overflows`）时底色铺到侧栏边缘，右侧为直角。
pub(super) fn tree_row_pill(row: Rect, overflows: bool) -> (Rect, [f32; 4]) {
    let (y, h) = (row.y + 1.0, row.h - 2.0);

    if overflows {
        let r = RADIUS_ROW;
        (Rect::new(row.x + 8.0, y, row.w - 8.0, h), [r, 0.0, 0.0, r])
    } else {
        (Rect::new(row.x + 8.0, y, row.w - 16.0, h), [RADIUS_ROW; 4])
    }
}

/// 返回文件树中 `entry` 名称的颜色：编辑区中当前打开的文件用强调色标出（已选中时除外）；
/// 其余有 Git 状态的用状态色，被 Git 忽略的用淡色，都没有的用正文色。
///
/// 按住另一个文件、尚未松开时，当前打开的文件不用强调色：选中在按下时移走，文件在松开时才
/// 打开，其间若改用强调色，该文件会在按下与松开之间多一次颜色变化。
///
/// 文件树中的行与放不下时在编辑区上方继续绘制的部分共用该颜色，使两段颜色连续。
pub(super) fn tree_entry_color(app: &App, entry: &Entry, selected: bool, hovered: bool) -> Color {
    let p = &app.palette;
    let active = app.editor.active().and_then(|d| d.path.as_deref());
    let is_active = !app.tree_open_pending() && active == Some(entry.path.as_path());
    let color = if app.notebook_sidebar() {
        if is_active {
            app.theme_variant().tree_selected_text.unwrap_or(p.text)
        } else if (app.focus == Focus::Tree && selected) || hovered {
            p.text
        } else if crate::view::sidebar_backdrop_translucent(app) {
            p.text_muted.mix(p.text, 0.18)
        } else {
            p.text_muted
        }
    } else if is_active && !selected {
        p.accent
    } else {
        p.text
    };
    // 剪切了、还没粘贴的项绘制得更淡；合并显示的目录逐级判断（见 `draw_chain`）。
    if entry.chain().is_empty() && app.link.shared.cut_files.borrow().contains(&entry.path) {
        color.alpha(color.a * 0.5)
    } else {
        color
    }
}

fn draw_active_row(app: &App, frame: &mut Frame<'_>, row: Rect, clip: Rect) {
    let p = &app.palette;
    let radius = app.active_theme.layout.tree_radius;
    let fill = if radius.is_some() {
        p.selected
    } else if crate::view::sidebar_backdrop_translucent(app) {
        p.accent.alpha(if p.dark { 0.24 } else { 0.16 })
    } else {
        over(
            crate::view::workspace_sidebar_bg(app),
            p.accent.alpha(if p.dark { 0.17 } else { 0.11 }),
        )
    };
    let row = if radius == Some(0) {
        row.inset(-8.0, 0.0)
    } else {
        row
    };
    let r = radius.map_or(5.0, f32::from);
    if radius.is_some() && app.theme_variant().backdrop.is_some() {
        frame.within(clip, |frame| {
            let covered = frame.covered(row, r);
            frame.shadow(
                row,
                r,
                4.0,
                1.0,
                p.shadow.alpha(if p.dark { 0.25 } else { 0.06 }),
                Some(covered),
            );
        });
    }
    frame.rect_clipped(row, fill, r, clip);
}
