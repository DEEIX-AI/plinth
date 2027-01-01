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
use crate::app::SidebarHover;
use crate::app::TreeSlot;
use crate::app::animation::stage;
use crate::app::{DropZone, Focus, LabelCause, NameInput, TreeMotion};
use crate::view::controls::list::{CHAIN_GAP, FADE_FROM, NAME_FADE};

/// 绘制文件树：选中行和悬停行是内缩的圆角块。
pub(super) fn draw_tree(app: &mut App, frame: &mut Frame<'_>) {
    let animate = app.animate_tree_labels();
    app.panels.tree.labels.begin_frame(animate);
    let p = &app.palette.clone();
    let tree = app.layout.tree;

    let Some(ws) = app
        .editor
        .workspace
        .as_ref()
        .or(app.panels.sidebar.parent_tree.as_ref())
    else {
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
        ui_text_small(frame, app, x, row, &hint, p.text_muted, tree);
        return;
    };

    let rows = ws.rows();
    let layout = app.tree_rows();
    app.panels.tree.scroll = layout.view.metrics().offset;

    // 目录为空时居中显示一句提示，说明新建文件的方式，与搜索、提交视图的空列表相同；
    // 双击空白处即在根目录新建文件（见 `click_tree`）。正在输入新建的名称时不显示提示。
    let creating = app.panels.name_input.is_some();
    if rows.is_empty() && !creating {
        let span = (tree, sidebar_span(app));
        let hint = app
            .editor
            .workspace
            .as_ref()
            .map(|_| t!("workspace-tree-empty-hint"));
        draw_empty_state(app, frame, span, t!("workspace-tree-empty"), hint);
    }

    // 新建文件、目录时在目标目录子树中插入一行输入名称的输入行；输入框先从 `app` 中取出，
    // 绘制后放回，这样循环中读取 `app` 时不需要复制整棵文件树。
    let mut name_input = app.panels.name_input.take();
    let editing = name_input.as_ref().map(|e| e.index);
    let mut ime = None;

    // 目录展开或收起的动画中，按展开后的行序排布：收起时把正在收起的子行插回原位。子行区域
    // 停在原位，只露出 `reveal` 所示比例的部分；其下的行向上移动 `hidden`（逻辑像素）的高度。
    let motion = app
        .panels
        .tree
        .motion
        .as_ref()
        .filter(|m| m.parent < rows.len());
    let removed: &[Entry] = motion.map_or(&[], |m| m.removed.as_slice());
    let reveal = motion.map_or(1.0, TreeMotion::reveal);

    // 返回按展开后的行序数的第 `v` 行对应的条目，以及该条目在文件树数据中的行号；正在收起的子行
    // 已不在文件树数据中，行号为 `None`。
    let entry_at = |v| match layout.slot(v) {
        TreeSlot::Entry(i) => Some((&rows[i], Some(i))),
        TreeSlot::Removed(i) => Some((&removed[i], None)),
        TreeSlot::Inserted | TreeSlot::Empty => None,
    };

    // 拖动时（也包括从系统文件管理器拖着文件经过），作为放置目标的目录连同其已展开的子行铺一层
    // 底色；目标是根目录时覆盖整棵树。拖动期间的展开只会是停在目录上触发的自动展开，不存在正在
    // 收起的子行，因此 `removed` 总是空的。
    let target = match app.file_hover() {
        Some(DropZone::Tree(dir)) => Some(dir),
        _ => app.tree_dragging().and_then(|d| d.target.as_ref()),
    };
    if let Some(dir) = target.filter(|_| removed.is_empty()) {
        let area = if *dir == ws.root && ws.extra_folders().is_empty() {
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
                    let (top, _) = layout.row(first);
                    let (last, clip) = layout.row(start + count);
                    let bottom = last.bottom().min(clip.bottom());
                    Some(Rect::new(
                        tree.x + 8.0,
                        top.y + 1.0,
                        (tree.w - 16.0).max(0.0),
                        (bottom - top.y - 2.0).max(0.0),
                    ))
                })
        };
        if let Some(area) = area.filter(|a| a.w > 0.0 && a.h > 0.0) {
            frame.rect_clipped(area, p.drop_target, RADIUS_ROW, tree);
        }
    }

    let notebook = app.writing_tree();
    // 按下只准备拖动。文稿实际切换前，原行继续使用同一套选中样式。
    let active_file_path = app.editor.active().and_then(|d| d.path.as_deref());
    if notebook {
        let mut active_slot = None;
        for v in layout.visible() {
            if editing == Some(v) {
                continue;
            }
            let Some((entry, _)) = entry_at(v) else {
                continue;
            };
            if active_file_path.is_some_and(|p| p == entry.path.as_path()) {
                let (row, row_clip) = layout.row(v);
                let content_y = layout.view.content_y(row.y);
                active_slot = Some((content_y, row, row_clip));
                break;
            }
        }
        if let Some((content_y, row, row_clip)) = active_slot {
            let mut pill = app.motion.sidebar_pill.get();
            if app.panels.tree.highlighted_path.as_deref() == active_file_path {
                pill.rebase_row(content_y);
            } else {
                app.panels.tree.highlighted_path =
                    active_file_path.map(std::path::Path::to_path_buf);
            }
            let sheet_bit = u64::from(app.panels.sidebar.peek) << 63;
            let key = (ws.root.as_os_str().len() as u64) | sheet_bit;
            let selected = pill.step_row(
                key,
                content_y,
                row.inset(0.0, 1.0),
                app.motion_on(plinth_config::Motion::Highlight),
            );
            app.motion.sidebar_pill.set(pill);
            draw_active_row(app, frame, selected, row_clip);
        } else {
            app.panels.tree.highlighted_path = None;
            let mut pill = app.motion.sidebar_pill.get();
            pill.reset();
            app.motion.sidebar_pill.set(pill);
        }
    }
    // 横向滚动使缩进、图标和名称一起左移；底色的圆角矩形不动。
    let mut segments = Vec::new();
    let mut row_actions = plinth_cpui::HitMap::new();

    for v in layout.visible() {
        let (row, row_clip) = layout.row(v);

        // 输入行（重命名时是原条目所在的行）改为绘制输入框，不绘制条目。
        if editing == Some(v) {
            if let Some(entry) = name_input.as_mut() {
                draw_name_input(app, frame, entry, row, row_clip, &mut ime);
            }

            continue;
        }

        let Some((entry, index)) = entry_at(v) else {
            continue;
        };

        if row.bottom() <= row_clip.y || row.y >= row_clip.bottom() {
            continue;
        }

        // 正在展开或收起的目录，箭头随动画进度转动。
        let open = match motion {
            Some(m) if index == Some(m.parent) => reveal,
            _ if entry.expanded => 1.0,
            _ => 0.0,
        };

        let parts = (row, row_clip, open);
        draw_tree_entry(
            app,
            frame,
            entry,
            index,
            parts,
            &mut segments,
            &mut row_actions,
        );
        if let Some(status) = app.cloud_status(&entry.path) {
            let badge = cloud_badge_rect(tree, row);
            draw_cloud_badge(app, frame, status, badge, row_clip);
            app.hits
                .cloud_badges
                .push(badge.intersect(row_clip), status);
        }
    }

    draw_sidebar_scroll_edges(app, frame, layout.view);
    draw_sticky(app, frame, rows, &mut segments, &mut row_actions);
    app.hits.tree_segments = segments;
    app.hits.tree_row_actions = row_actions;
    app.panels.tree.labels.end_frame();

    draw_viewport_scrollbar(app, frame, ScrollArea::Tree, 0, layout.view);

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
    row_actions: &mut plinth_cpui::HitMap<(usize, crate::app::TreeRowAction)>,
) {
    let p = &app.palette;
    let tree = app.layout.tree;
    let ws = app.sidebar_tree();
    let selected = index.is_some_and(|i| ws.is_some_and(|w| w.is_selected(i)));
    let primary_selected = index.is_some_and(|i| ws.is_some_and(|w| w.selected == Some(i)));
    let hovered = index.is_some_and(|i| {
        matches!(
            app.pointer.hover,
            Hover::Sidebar(SidebarHover::TreeRow(row)) | Hover::Sidebar(SidebarHover::CloudBadge(row)) | Hover::Sidebar(SidebarHover::TreeRowAction(row, _))
                if row == i
        ) || app.panels.tree.overflow.is_some_and(|(_, o)| o == i)
    });
    let notebook = app.writing_tree();
    let show_actions = app.notebook_sidebar()
        && hovered
        && entry.kind == EntryKind::Dir
        && index.is_some_and(|row| app.folder_actions_visible(row))
        && app.tree_dragging().is_none()
        && !ws.is_some_and(|w| w.multi_selected());

    // 名称放不下时，底色一直铺到侧栏边缘、右侧不留圆角，看起来像被侧栏边缘截断；
    // 鼠标移上去时在编辑区上方继续绘制完整名称（见 `draw_tree_overflow`）。
    let depth = entry.depth + app.tree_depth_offset();
    let columns = app.tree_columns(row.x, depth);
    let label_x = columns.label_x;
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
            row.inset(TreeSelectionStyle::ROW_INSET, 1.0),
            [app.theme
                .active
                .layout
                .tree_radius
                .map_or(TreeSelectionStyle::DEFAULT_RADIUS, f32::from); 4],
        )
    } else {
        tree_row_pill(row, overflows)
    };

    let focused = app.focus == Focus::Tree && app.window_active();
    let active_file = notebook
        && app.editor.active().and_then(|d| d.path.as_deref()) == Some(entry.path.as_path());
    let focused_selected = focused
        && selected
        && !(notebook && app.tree_open_pending() && !ws.is_some_and(|w| w.multi_selected()));
    let focused_ring = notebook
        && focused_selected
        && primary_selected
        && app.pointer.modality == crate::ui::InputModality::Keyboard;
    let retracting = !hovered && view.progress < 1.0 && label_x + view.width > tree.right() - 12.0;
    let background = if retracting {
        retracting_color(p, RowFocus { selected, focused }, view.progress)
    } else if notebook {
        if active_file {
            None
        } else if focused_selected {
            Some(p.sidebar_selected_focused())
        } else if hovered {
            Some(p.sidebar.row.hover.background)
        } else {
            None
        }
    } else {
        row_color(
            p,
            RowState {
                selected,
                focused,
                hovered,
            },
        )
    };

    let cy = icon_center_y(app, row, app.fonts.ui);

    if let Some(color) = background {
        let fill = if notebook && !crate::view::sidebar_backdrop_translucent(app) {
            over(side_bg, color)
        } else {
            color
        };
        frame.rect_corners(pill.0, fill, pill.1, clip);
    }
    if focused_ring && !retracting {
        let ring = pill.0.inset(0.625, 0.625);
        let outline =
            icons::rounded_outline(ring.x, ring.y, ring.w, ring.h, (pill.1[0] - 0.625).max(0.0));
        let border = p.accent.alpha(0.85);
        frame.stroke(&outline, 1.25, border, clip);
    }

    let flags = TreeEntryFlags {
        notebook,
        selected,
        focused_selected,
        hovered,
        active_file,
    };
    draw_tree_entry_icons(
        app,
        frame,
        entry,
        &columns,
        cy,
        open,
        TreeIconCtx {
            clip,
            side_bg,
            background,
            flags,
        },
    );

    // 名字画到哪里为止：留给云盘角标、置顶图标或悬停操作按钮时让出宽度，其余到侧栏边缘。
    let (text_right, cut) = if badge.is_some() || show_actions || show_pin_right {
        (label_x + room, false)
    } else {
        (tree.right(), overflows)
    };

    let color = tree_entry_color(app, entry, TreeEntryState { selected, hovered });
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
            draw_notebook_file_label(
                app,
                frame,
                entry,
                row,
                text_clip,
                (label_x, room),
                (shown, flags, clip),
            );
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
        draw_tree_row_actions(
            app,
            frame,
            row_idx,
            (row, clip, badge, label_x),
            flags,
            row_actions,
        );
    }
}

#[derive(Clone, Copy)]
struct TreeEntryFlags {
    notebook: bool,
    selected: bool,
    focused_selected: bool,
    hovered: bool,
    active_file: bool,
}

struct TreeIconCtx {
    clip: Rect,
    side_bg: Color,
    background: Option<Color>,
    flags: TreeEntryFlags,
}

fn draw_tree_entry_icons(
    app: &App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    columns: &crate::layout::TreeColumns,
    cy: f32,
    open: f32,
    ctx: TreeIconCtx,
) {
    let p = &app.palette;
    let TreeIconCtx {
        clip,
        side_bg,
        background,
        flags,
    } = ctx;
    if flags.notebook {
        let is_drop_target = matches!(app.file_hover(), Some(DropZone::Tree(dir)) if *dir == entry.path)
            || app.tree_dragging().and_then(|d| d.target.as_ref()) == Some(&entry.path);
        if entry.kind == EntryKind::Dir {
            let chevron_color = if is_drop_target {
                p.accent
            } else if flags.hovered {
                p.sidebar.row.hover.foreground
            } else {
                p.text_dim.alpha(0.75)
            };
            let angle = open * FRAC_PI_2;
            icons::chevron_turned(
                frame,
                (columns.disclosure_x, cy),
                columns.disclosure_size,
                angle,
                chevron_color,
                clip,
            );
        } else if entry.pinned {
            icons::with_emphasized(true, || {
                icons::ui(
                    frame,
                    icons::UiIcon::Pin,
                    (columns.disclosure_x, cy),
                    10.5,
                    p.accent.alpha(0.85),
                    clip,
                );
            });
        }
    } else if entry.kind == EntryKind::Dir {
        let angle = open * FRAC_PI_2;
        icons::chevron_turned(
            frame,
            (columns.disclosure_x, cy),
            columns.disclosure_size,
            angle,
            p.text_dim,
            clip,
        );
    }
    if let Some(x) = columns.icon_x {
        let target = IconTarget::entry(entry.kind, &entry.name, entry.expanded);
        icons::with_emphasized(flags.selected, || {
            draw_tree_icon(frame, app, (x, cy), target, clip);
        });
    }
    if entry.symlink {
        let bg = background.map_or(side_bg, |c| over(side_bg, c));
        icons::link_badge(
            frame,
            (columns.link_badge_x(), cy + 4.0),
            bg,
            p.text_muted,
            clip,
        );
    }
}

fn draw_notebook_file_label(
    app: &App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    row: Rect,
    text_clip: Rect,
    (label_x, room): (f32, f32),
    (shown, flags, clip): (Color, TreeEntryFlags, Rect),
) {
    let p = &app.palette;
    let tree = app.layout.tree;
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
    if flags.active_file {
        let medium = plinth_render::Faux {
            bold: false,
            italic: false,
            weight: Some(500),
        };
        let baseline = ui_baseline(app, row, app.fonts.ui);
        frame.text_faux(
            FontKind::Ui,
            medium,
            app.fonts.ui,
            label_x,
            baseline,
            &stem_text,
            shown,
            text_clip,
        );
    } else {
        ui_text(frame, app, label_x, row, &stem_text, shown, text_clip);
    }
    if let Some((ext, tw)) = badge_metrics {
        let chip_w = tw + badge_pad_x * 2.0;
        let chip_h = 15.0_f32;
        let chip_x = (tree.right() - 12.0 - chip_w).max(label_x);
        let chip_y = row.y + (row.h - chip_h) * 0.5;
        let chip_rect = Rect::new(chip_x, chip_y, chip_w, chip_h);
        if chip_rect.right() <= text_clip.right() + 1.0 && chip_x > label_x {
            let emphasized = flags.active_file || flags.focused_selected || flags.hovered;
            let chip_fill = p.text.alpha(if emphasized { 0.065 } else { 0.045 });
            frame.rect_clipped(chip_rect, chip_fill, 3.0, clip);
            let baseline = ui_baseline(app, chip_rect, badge_font);
            let tag_color = if emphasized { p.text_muted } else { p.text_dim };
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
}

fn draw_tree_row_actions(
    app: &App,
    frame: &mut Frame<'_>,
    row_idx: usize,
    (row, clip, badge, label_x): (Rect, Rect, Option<Rect>, f32),
    flags: TreeEntryFlags,
    row_actions: &mut plinth_cpui::HitMap<(usize, crate::app::TreeRowAction)>,
) {
    let p = &app.palette;
    let tree = app.layout.tree;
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
            let btn_hovered =
                app.pointer.hover == Hover::Sidebar(SidebarHover::TreeRowAction(row_idx, action));
            let action_colors = if flags.focused_selected {
                p.controls().ghost.hover
            } else {
                p.sidebar.row.hover_action
            };
            let icon_color = if btn_hovered {
                frame.rect_clipped(btn_rect, action_colors.background, RADIUS_ROW, clip);
                action_colors.foreground
            } else if flags.focused_selected {
                p.text_muted
            } else {
                p.sidebar.row.hover.foreground
            };
            icons::ui(frame, icon, center(btn_rect), 13.0, icon_color, clip);
            row_actions.push(btn_rect.intersect(clip), (row_idx, action));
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
        CloudStatus::Downloading => {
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
    row_actions: &mut plinth_cpui::HitMap<(usize, crate::app::TreeRowAction)>,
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
        draw_shadow(
            frame,
            p,
            header,
            0.0,
            ShadowLevel::StickyTree,
            Some(covered),
        );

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
    let columns = app.tree_columns(row.x, depth);
    let text_x = columns.label_x;
    let focused = app.focus == Focus::Prompt && app.window_active();
    let (pill, radii) = tree_row_pill(row, false);
    if error.is_some() {
        let ring = radii.map(|r| r + 1.0);
        frame.rect_corners(pill.inset(-1.0, -1.0), p.error, ring, row_clip);
    } else if focused {
        let ring = radii.map(|r| r + 1.0);
        frame.rect_corners(pill.inset(-1.0, -1.0), p.accent.alpha(0.55), ring, row_clip);
    }
    // 用悬停的浅色而不是选中色：重命名时文件名主干是选中的，选中色底上看不出文字的选区。
    // 先和侧栏底色混合成不透明的颜色，盖住底下的描边环。
    let fill = over(crate::view::workspace_sidebar_bg(app), p.hover_fill());
    frame.rect_corners(pill, fill, radii, row_clip);

    // 缩进和图标按普通行的位置放置，与上下相邻的条目对齐。
    if app.notebook_sidebar() && kind == EntryKind::Dir {
        icons::chevron_turned(
            frame,
            (columns.disclosure_x, cy),
            columns.disclosure_size,
            0.0,
            p.text_dim.alpha(0.75),
            row_clip,
        );
    }
    if let Some(x) = columns.icon_x {
        let target = IconTarget::entry(kind, entry.field.text(), true);
        draw_tree_icon(frame, app, (x, cy), target, row_clip);
    }

    // 出错时在右侧留出显示原因的位置，但至少保留输入框基础宽度并对超长错误做省略，
    // 防止窄侧栏下错误文字反向覆盖左侧图标或把输入框挤成 0 宽。
    let total_avail = (pill.right() - 4.0 - text_x).max(0.0);
    let min_field = 56.0_f32.min(total_avail);
    let max_error_w = (total_avail - min_field - 12.0).max(0.0);
    let error_display = error.as_deref().and_then(|e| {
        if max_error_w <= 12.0 {
            None
        } else {
            let shown = ellipsize(frame, e, app.fonts.ui_small, max_error_w);
            let measured = frame
                .measure(FontKind::Ui, app.fonts.ui_small, &shown)
                .min(max_error_w);
            Some((shown, measured))
        }
    });
    let error_room = error_display.as_ref().map_or(0.0, |(_, w)| *w + 12.0);
    let width = (total_avail - error_room).max(0.0);
    let area = Rect::new(text_x, row.y, width, row.h);
    let placeholder = if entry.renaming.is_some() {
        t!("workspace-tree-rename-placeholder")
    } else {
        t!("workspace-tree-create-placeholder")
    };
    let caret = draw_bar_field(app, frame, area, &mut entry.field, placeholder, focused);

    if let Some((shown, measured)) = &error_display {
        let x = (pill.right() - 8.0 - measured).max(area.right() + 4.0);
        ui_text_small(frame, app, x, row, shown, p.error, row_clip);
    }

    *ime = caret;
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
/// 旧版文件树按住另一个文件时，当前打开的文件不用强调色：选中在按下时移走，文件在松开时才
/// 打开，其间若改用强调色，该文件会在按下与松开之间多一次颜色变化。
///
/// 文件树中的行与放不下时在编辑区上方继续绘制的部分共用该颜色，使两段颜色连续。
#[derive(Clone, Copy)]
pub(super) struct TreeEntryState {
    pub selected: bool,
    pub hovered: bool,
}

pub(super) fn tree_entry_color(app: &App, entry: &Entry, state: TreeEntryState) -> Color {
    let TreeEntryState { selected, hovered } = state;
    let p = &app.palette;
    let active = app.editor.active().and_then(|d| d.path.as_deref());
    let is_active = active == Some(entry.path.as_path());
    let color = if app.notebook_sidebar() {
        if is_active {
            p.sidebar.row.selected.foreground
        } else if app.focus == Focus::Tree && app.window_active() && selected {
            p.text
        } else if hovered {
            p.sidebar.row.hover.foreground
        } else if crate::view::sidebar_backdrop_translucent(app) {
            p.text_muted.mix(p.text, 0.18)
        } else {
            p.sidebar.row.normal.foreground
        }
    } else if hovered && !selected {
        p.controls().ghost.hover.foreground
    } else if is_active && !selected && !app.tree_open_pending() {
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
    let style = TreeSelectionStyle::resolve(
        &app.theme.active.layout,
        app.theme_variant(),
        &app.palette,
        crate::view::workspace_sidebar_bg(app),
        crate::view::sidebar_backdrop_translucent(app),
    );
    // 通栏选中行在内嵌侧栏里沿用悬停行的留白，保留主题的直角和填色。
    let inset = if style.inset == 0. && app.sidebar_card().is_some() {
        TreeSelectionStyle::ROW_INSET
    } else {
        style.inset
    };
    let rect = row.inset(inset, 0.0);
    if let Some(shadow) = style.shadow {
        frame.within(clip, |frame| {
            let covered = frame.covered(rect, style.radius);
            let mut spec = app.palette.shadow_spec(ShadowLevel::Subtle);
            spec.color = shadow;
            paint_shadow(frame, rect, style.radius, spec, Some(covered));
        });
    }
    frame.rect_clipped(rect, style.fill, style.radius, clip);
}
