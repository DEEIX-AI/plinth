//! 「文件与工作区」设置页中的两个脚本化交互演示微组件：删除与链接安全、文件树与大纲预览。

use plinth_config::{FileTreeSortOrder, LinkUpdatePolicy, TrashDestination};
use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect, Stroke};

use super::super::*;
use super::cycle_opacity;
use crate::layout::{DEMO_CYCLE_MS, Setting};

/// 「删除与链接安全」双半卡演示的纯采样状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TrashLinkDemoState {
    pub confirm_delete: bool,
    pub trash_dest: TrashDestination,
    pub link_policy: LinkUpdatePolicy,
    /// `0.0..=1.0` 指示已进入动作后段（删除确认弹出 / 重命名触发链接更新）。
    pub action_progress: f32,
    pub opacity: f32,
}

/// 「文件树与大纲」预览演示的纯采样状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FileTreeDemoState {
    pub sort_order: FileTreeSortOrder,
    pub compact_folders: bool,
    pub outline: bool,
    pub pulse: f32,
    pub opacity: f32,
}

fn pulse_window(t: u64) -> f32 {
    if (650..=1800).contains(&t) {
        let u = (t - 650) as f32 / (1800 - 650) as f32;
        (u * std::f32::consts::PI).sin().max(0.0)
    } else {
        0.0
    }
}

/// 按时间 `t_ms` 与安全策略采样一帧「删除确认 + 回收站去向 + 改名更新链接」演示状态。
pub(crate) fn sample_trash_link_demo(
    t_ms: u64,
    confirm_delete: bool,
    trash_dest: TrashDestination,
    link_policy: LinkUpdatePolicy,
) -> TrashLinkDemoState {
    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);
    let action_progress = if t < 700 {
        0.0
    } else if t < 1600 {
        ((t - 700) as f32 / 900.0).clamp(0.0, 1.0)
    } else {
        1.0
    };
    TrashLinkDemoState {
        confirm_delete,
        trash_dest,
        link_policy,
        action_progress,
        opacity,
    }
}

/// 按时间 `t_ms` 与文件树设置采样一帧「排序规则 + 压缩单子目录 + 大纲」演示状态。
pub(crate) fn sample_file_tree_demo(
    t_ms: u64,
    sort_order: FileTreeSortOrder,
    compact_folders: bool,
    outline: bool,
) -> FileTreeDemoState {
    let t = t_ms % DEMO_CYCLE_MS;
    FileTreeDemoState {
        sort_order,
        compact_folders,
        outline,
        pulse: pulse_window(t),
        opacity: cycle_opacity(t),
    }
}

/// 绘制「删除与链接安全」双半卡实时演示微组件。
pub(super) fn draw_trash_link(app: &App, frame: &mut Frame<'_>, t_ms: u64, rect: Rect, clip: Rect) {
    let p = &app.palette;
    let state = sample_trash_link_demo(
        t_ms,
        app.switch_on(Setting::ConfirmDelete),
        app.trash_destination(),
        app.auto_update_links_policy(),
    );

    let total_w = 324.0_f32.min((rect.w - 32.0).max(200.0));
    let gap = 10.0;
    let half_w = ((total_w - gap) / 2.0).floor();
    let card_h = 84.0;
    let start_x = (rect.x + (rect.w - (half_w * 2.0 + gap)) / 2.0).round();
    let top_y = (rect.y + (rect.h - card_h) / 2.0).round();
    let left_card = Rect::new(start_x, top_y, half_w, card_h);
    let right_card = Rect::new(start_x + half_w + gap, top_y, half_w, card_h);

    for card in [left_card, right_card] {
        frame.rect_clipped(card, super::super::widgets::canvas_bg(p), 8.0, clip);
        let outline = icons::rounded_outline(card.x, card.y, card.w, card.h, 8.0);
        frame.stroke(&outline, 1.0, super::super::widgets::card_border(p), clip);
    }

    let small = (app.fonts.ui_small - 0.5).max(9.5);
    let left_clip = left_card.inset(2.0, 2.0).intersect(clip);
    let right_clip = right_card.inset(2.0, 2.0).intersect(clip);

    frame.with_opacity(state.opacity, |frame| {
        // 左半卡：删除确认门禁 -> 回收站去向
        let src_pill = Rect::new(left_card.x + 10.0, left_card.y + 12.0, 58.0, 20.0);
        frame.rect_clipped(src_pill, p.editor_bg, 5.0, left_clip);
        frame.text(
            FontKind::Mono,
            small,
            src_pill.x + 6.0,
            src_pill.y + 13.5,
            "draft.md",
            p.text_muted,
            left_clip,
        );

        let dest_label = match state.trash_dest {
            TrashDestination::SystemTrash => t!("settings-trash-dest-system"),
            TrashDestination::WorkspaceTrash => ".trash/",
            TrashDestination::Permanent => t!("settings-trash-dest-permanent"),
        };
        let dest_w = (frame.measure(FontKind::Ui, small, dest_label) + 14.0).clamp(44.0, 74.0);
        let dest_pill = Rect::new(
            left_card.right() - dest_w - 10.0,
            left_card.y + 12.0,
            dest_w,
            20.0,
        );
        let dest_fill = match state.trash_dest {
            TrashDestination::Permanent => p.accent.alpha(0.18),
            TrashDestination::WorkspaceTrash => p.accent.alpha(0.14),
            TrashDestination::SystemTrash => p.editor_bg,
        };
        let dest_fg = match state.trash_dest {
            TrashDestination::Permanent | TrashDestination::WorkspaceTrash => p.accent,
            TrashDestination::SystemTrash => p.text,
        };
        frame.rect_clipped(dest_pill, dest_fill, 5.0, left_clip);
        let dest_outline =
            icons::rounded_outline(dest_pill.x, dest_pill.y, dest_pill.w, dest_pill.h, 5.0);
        frame.stroke(&dest_outline, 1.0, dest_fg.alpha(0.35), left_clip);
        frame.text(
            FontKind::Ui,
            small,
            dest_pill.x + 7.0,
            dest_pill.y + 13.5,
            dest_label,
            dest_fg,
            left_clip,
        );

        // 流动轨迹与确认门禁小胶囊
        let track_y = left_card.y + 22.0;
        let track_x0 = src_pill.right() + 4.0;
        let track_x1 = dest_pill.x - 4.0;
        if track_x1 > track_x0 + 6.0 {
            let track = Rect::new(track_x0, track_y - 0.75, track_x1 - track_x0, 1.5);
            frame.rect_clipped(track, p.text_muted.alpha(0.28), 0.75, left_clip);
            let dot_x = track_x0 + (track_x1 - track_x0 - 4.0) * state.action_progress;
            frame.rect_clipped(
                Rect::new(dot_x, track_y - 2.0, 4.0, 4.0),
                p.accent,
                2.0,
                left_clip,
            );
        }

        let confirm_bar = Rect::new(
            left_card.x + 10.0,
            left_card.bottom() - 32.0,
            left_card.w - 20.0,
            22.0,
        );
        let confirm_text = if state.confirm_delete {
            t!("settings-demo-confirm-on")
        } else {
            t!("settings-demo-confirm-off")
        };
        let confirm_bg = if state.confirm_delete {
            p.accent.alpha(0.12 + 0.06 * state.action_progress)
        } else {
            p.editor_bg.alpha(0.7)
        };
        let confirm_fg = if state.confirm_delete {
            p.accent
        } else {
            p.text_muted
        };
        frame.rect_clipped(confirm_bar, confirm_bg, 5.0, left_clip);
        frame.text(
            FontKind::Ui,
            small,
            confirm_bar.x + 8.0,
            confirm_bar.y + 14.5,
            confirm_text,
            confirm_fg,
            left_clip,
        );

        // 右半卡：重命名 old.md -> new.md 与工作区双链联动
        frame.text(
            FontKind::Mono,
            small,
            right_card.x + 10.0,
            right_card.y + 23.0,
            "old.md → new.md",
            p.text_muted,
            right_clip,
        );

        let link_box = Rect::new(
            right_card.x + 10.0,
            right_card.y + 33.0,
            right_card.w - 20.0,
            22.0,
        );
        let updated = state.action_progress >= 0.45;
        let (link_text, link_bg, link_fg) = match state.link_policy {
            LinkUpdatePolicy::Always => {
                if updated {
                    ("[[new]]", p.accent.alpha(0.14), p.accent)
                } else {
                    ("[[old]]", p.editor_bg, p.text)
                }
            }
            LinkUpdatePolicy::Ask => {
                if updated {
                    ("[[old]] → [[new]] ?", p.accent.alpha(0.12), p.accent)
                } else {
                    ("[[old]]", p.editor_bg, p.text)
                }
            }
            LinkUpdatePolicy::Never => ("[[old]]", p.editor_bg.alpha(0.7), p.text_muted),
        };
        frame.rect_clipped(link_box, link_bg, 5.0, right_clip);
        frame.text(
            FontKind::Mono,
            small,
            link_box.x + 7.0,
            link_box.y + 14.5,
            link_text,
            link_fg,
            right_clip,
        );

        let policy_label = match state.link_policy {
            LinkUpdatePolicy::Always => t!("settings-auto-update-links-always"),
            LinkUpdatePolicy::Ask => t!("settings-auto-update-links-ask"),
            LinkUpdatePolicy::Never => t!("settings-auto-update-links-never"),
        };
        frame.text(
            FontKind::Ui,
            small,
            right_card.x + 10.0,
            right_card.bottom() - 10.0,
            policy_label,
            if state.link_policy == LinkUpdatePolicy::Never {
                p.text_muted
            } else {
                p.accent
            },
            right_clip,
        );
    });
}

/// 绘制「文件树排序、单子目录压缩与大纲」预览微组件。
pub(super) fn draw_file_tree(app: &App, frame: &mut Frame<'_>, t_ms: u64, rect: Rect, clip: Rect) {
    let p = &app.palette;
    let state = sample_file_tree_demo(
        t_ms,
        app.file_tree_sort_order(),
        app.switch_on(Setting::CompactFolders),
        app.switch_on(Setting::Outline),
    );

    let total_w = 304.0_f32.min((rect.w - 32.0).max(180.0));
    let card_h = 76.0;
    let card = Rect::new(
        (rect.x + (rect.w - total_w) / 2.0).round(),
        (rect.y + (rect.h - card_h) / 2.0).round(),
        total_w,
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
    let outline_w = if state.outline { 84.0 } else { 0.0 };
    let tree_w = card.w - outline_w;

    frame.with_opacity(state.opacity, |frame| {
        // 右上角显示当前排序模式标记
        let sort_badge = match state.sort_order {
            FileTreeSortOrder::NameAsc => "A → Z",
            FileTreeSortOrder::NameDesc => "Z → A",
            FileTreeSortOrder::ModifiedDesc => t!("settings-tree-sort-modified-desc"),
            FileTreeSortOrder::CreatedDesc => t!("settings-tree-sort-created-desc"),
        };
        let badge_w = (frame.measure(FontKind::Ui, small, sort_badge) + 12.0).min(tree_w * 0.48);
        let badge_rect = Rect::new(card.x + tree_w - badge_w - 8.0, card.y + 8.0, badge_w, 17.0);
        frame.rect_clipped(
            badge_rect,
            p.accent.alpha(0.12 + 0.05 * state.pulse),
            4.5,
            inner,
        );
        frame.text(
            FontKind::Ui,
            small,
            badge_rect.x + 6.0,
            badge_rect.y + 12.0,
            sort_badge,
            p.accent,
            inner,
        );

        let mut y = card.y + 20.0;
        let tree_x = card.x + 12.0;
        if state.compact_folders {
            frame.text(
                FontKind::Mono,
                small,
                tree_x,
                y,
                "▸ docs/notes",
                p.accent,
                inner,
            );
            y += 15.0;
        } else {
            frame.text(FontKind::Mono, small, tree_x, y, "▾ docs", p.text, inner);
            y += 14.0;
            frame.text(
                FontKind::Mono,
                small,
                tree_x + 10.0,
                y,
                "▸ notes",
                p.text_muted,
                inner,
            );
            y += 14.0;
        }

        let ordered: [(&str, &str); 3] = match state.sort_order {
            FileTreeSortOrder::NameAsc => [("Alpha.md", ""), ("Notes.md", ""), ("Plan.md", "")],
            FileTreeSortOrder::NameDesc => [("Plan.md", ""), ("Notes.md", ""), ("Alpha.md", "")],
            FileTreeSortOrder::ModifiedDesc => {
                [("Plan.md", "2m"), ("Alpha.md", "1h"), ("Notes.md", "3d")]
            }
            FileTreeSortOrder::CreatedDesc => {
                [("Notes.md", "1d"), ("Plan.md", "2d"), ("Alpha.md", "5d")]
            }
        };

        let file_x = if state.compact_folders {
            tree_x + 12.0
        } else {
            tree_x + 20.0
        };
        for (idx, (name, age)) in ordered.iter().enumerate() {
            if y + 4.0 > card.bottom() {
                break;
            }
            let color = if idx == 0 { p.text } else { p.text_muted };
            frame.text(FontKind::Mono, small, file_x, y, name, color, inner);
            if !age.is_empty() {
                let age_x = (card.x + tree_w - 28.0).max(file_x + 70.0);
                frame.text(FontKind::Mono, small, age_x, y, age, p.accent, inner);
            }
            y += 14.0;
        }

        if state.outline {
            let sep_x = card.x + tree_w;
            let sep = Stroke::Line(sep_x, card.y + 8.0, sep_x, card.bottom() - 8.0);
            frame.stroke(&[sep], 1.0, super::super::widgets::card_border(p), inner);

            let ox = sep_x + 10.0;
            frame.text(
                FontKind::Ui,
                small,
                ox,
                card.y + 20.0,
                t!("settings-outline"),
                p.text,
                inner,
            );
            frame.rect_clipped(
                Rect::new(ox, card.y + 28.0, 54.0, 4.0),
                p.accent.alpha(0.45),
                2.0,
                inner,
            );
            frame.rect_clipped(
                Rect::new(ox + 6.0, card.y + 39.0, 44.0, 4.0),
                p.text_muted.alpha(0.35),
                2.0,
                inner,
            );
            frame.rect_clipped(
                Rect::new(ox + 6.0, card.y + 50.0, 38.0, 4.0),
                p.text_muted.alpha(0.35),
                2.0,
                inner,
            );
        }
    });
}
