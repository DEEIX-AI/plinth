//! 「工作区」设置页中「我的工作区」卡片的绘制。

use plinth_render::{FontKind, Frame, Rect};

use super::*;
use crate::layout::{SettingsLayout, SettingsPage, SettingsPart, SyncFolderItem};
use plinth_i18n::t;

/// 搜索时只显示匹配的设置项，隐藏工作区列表。
pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    if layout.page != SettingsPage::Workspaces || layout.searching {
        return;
    }
    let sync = &layout.sync_folders;
    let clip = layout.body;
    if sync.card.w <= 0.0
        || sync.card.h <= 0.0
        || sync.card.bottom() < clip.y
        || sync.card.y > clip.bottom()
    {
        return;
    }

    let p = &app.palette;
    let items = app.sync_folder_items();

    frame.within(clip, |frame| {
        widgets::card_surface(frame, p, sync.card, clip);
        let divider = widgets::row_divider(p);
        for &sep in &sync.separators {
            frame.rect_clipped(sep, divider, 0.0, clip);
        }

        if items.is_empty() {
            let x = sync.card.x + SETTINGS_INSET;
            let room = (sync.card.w - SETTINGS_INSET * 2.0).max(0.0);
            let msg = truncate_end(
                frame,
                t!("settings-sync-folders-empty"),
                app.fonts.ui_small,
                room,
            );
            ui_text_small(frame, app, x, sync.card, &msg, widgets::desc_color(p), clip);
            return;
        }

        let pointer = widgets::pointer_in(app, clip, None);
        let mut hovered_tip: Option<(Rect, &'static str)> = None;

        for (i, (row, item)) in sync.rows.iter().zip(items.iter()).enumerate() {
            if row.row.bottom() < clip.y || row.row.y > clip.bottom() {
                continue;
            }
            let row_hovered = pointer.is_some_and(|(x, y)| {
                row.row.contains(x, y)
                    && ![row.rename, row.pin, row.remove]
                        .iter()
                        .any(|r| r.contains(x, y))
            });
            if row_hovered {
                frame.rect_clipped(
                    row.row.inset(4.0, 3.0),
                    p.hover_fill(),
                    p.control_radius,
                    clip,
                );
            }

            if row.icon.w > 0.0 {
                let kind = if item.managed {
                    icons::UiIcon::Bookmark
                } else if item.system_managed {
                    icons::UiIcon::Cloud
                } else {
                    icons::UiIcon::Folder
                };
                let (tile_bg, icon_color) = if item.active {
                    let tile_bg = p.tint_accent(TintTier::Soft);
                    let fg = plinth_theme::ColorPair::on(widgets::card_bg(p), tile_bg, p.accent)
                        .foreground;
                    (tile_bg, fg)
                } else {
                    (p.tint_neutral(TintTier::Subtle), p.text_muted)
                };
                frame.rect_clipped(
                    row.icon,
                    tile_bg,
                    p.nested_radius(p.control_radius, 2.0).min(8.0),
                    clip,
                );
                icons::ui_variant(
                    frame,
                    kind,
                    center(row.icon),
                    16.0,
                    item.active,
                    icon_color,
                    clip,
                );
            }

            draw_info(app, frame, item, row.info, clip);

            if row.rename.w > 0.0 {
                let hovered = draw_icon_action(
                    frame,
                    p,
                    row.rename,
                    IconAction {
                        icon: icons::UiIcon::Pencil,
                        size: 14.0,
                        filled: false,
                        tone: ActionTone::Neutral,
                        enabled: true,
                        pointer,
                    },
                    SettingsPart::SyncFolderRename(i),
                    clip,
                    hits,
                );
                if hovered {
                    hovered_tip = Some((row.rename, t!("settings-workspace-rename-label")));
                }
            }
            {
                let hovered = draw_icon_action(
                    frame,
                    p,
                    row.pin,
                    IconAction {
                        icon: icons::UiIcon::Pin,
                        size: 14.5,
                        filled: item.pinned,
                        tone: if item.pinned {
                            ActionTone::AccentActive
                        } else {
                            ActionTone::Neutral
                        },
                        enabled: true,
                        pointer,
                    },
                    SettingsPart::SyncFolderPin(i),
                    clip,
                    hits,
                );
                if hovered {
                    hovered_tip = Some((row.pin, item.pin_label()));
                }
            }
            if row.remove.w > 0.0 {
                let hovered = draw_icon_action(
                    frame,
                    p,
                    row.remove,
                    IconAction {
                        icon: icons::UiIcon::X,
                        size: 14.0,
                        filled: false,
                        tone: ActionTone::Danger,
                        enabled: !item.active,
                        pointer,
                    },
                    SettingsPart::SyncFolderRemove(i),
                    clip,
                    hits,
                );
                if hovered {
                    hovered_tip = Some((row.remove, t!("settings-sync-remove-label")));
                }
            }
        }

        if let Some((anchor, label)) = hovered_tip {
            crate::view::tooltip::draw_tag_in(app, frame, anchor, label, clip, true);
        }
    });
}

#[derive(Clone, Copy)]
enum ActionTone {
    Neutral,
    AccentActive,
    Danger,
}

struct IconAction {
    icon: icons::UiIcon,
    size: f32,
    filled: bool,
    tone: ActionTone,
    enabled: bool,
    pointer: Option<(f32, f32)>,
}

fn draw_icon_action(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    spec: IconAction,
    part: SettingsPart,
    clip: Rect,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) -> bool {
    let clipped = rect.intersect(clip);
    if clipped.w <= 0.0 || clipped.h <= 0.0 {
        return false;
    }
    if spec.enabled {
        hits.push(clipped, part);
    }
    let hovered = spec.enabled && spec.pointer.is_some_and(|(x, y)| rect.contains(x, y));
    let radius = p.control_radius.min(7.0);

    let (bg, fg) = if !spec.enabled {
        (None, p.text_dim.alpha(p.text_dim.a * 0.45))
    } else {
        match spec.tone {
            ActionTone::AccentActive => {
                let tier = if hovered {
                    TintTier::Hover
                } else {
                    TintTier::Soft
                };
                let bg = p.tint_accent(tier);
                let fg = plinth_theme::ColorPair::on(widgets::card_bg(p), bg, p.accent).foreground;
                (Some(bg), fg)
            }
            ActionTone::Neutral => {
                let bg = hovered.then(|| p.hover_fill());
                let fg = if hovered { p.text } else { p.text_muted };
                (bg, fg)
            }
            ActionTone::Danger => {
                if hovered {
                    let bg = p.tint_danger(TintTier::Soft);
                    let fg =
                        plinth_theme::ColorPair::on(widgets::card_bg(p), bg, p.error).foreground;
                    (Some(bg), fg)
                } else {
                    (None, p.text_muted)
                }
            }
        }
    };

    if let Some(bg) = bg {
        frame.rect_clipped(rect, bg, radius, clip);
    }
    icons::ui_variant(
        frame,
        spec.icon,
        center(rect),
        spec.size,
        spec.filled,
        fg,
        clip,
    );
    hovered
}

fn draw_info(app: &App, frame: &mut Frame<'_>, item: &SyncFolderItem, info: Rect, clip: Rect) {
    const GAP: f32 = 6.0;
    let clip = info.intersect(clip);
    let title = Rect::new(info.x, info.y, info.w, 20.0);
    let path = Rect::new(
        info.x,
        info.bottom() - SETTINGS_DESC_LINE,
        info.w,
        SETTINGS_DESC_LINE,
    );
    let mut name_room = title.w;
    // 标题行仅在当前工作区旁展示一枚克制的「当前」软标签，避免与来源标签堆砌。
    let active_badge = item
        .active
        .then(|| t!("settings-workspace-active-badge"))
        .and_then(|label| {
            let width = frame
                .measure(FontKind::Ui, app.fonts.ui_small, label)
                .ceil()
                + 12.0;
            if name_room - width - GAP < 64.0 {
                return None;
            }
            name_room -= width + GAP;
            Some((label, width))
        });
    let name = widgets::truncate_medium_end(frame, &item.name, app.fonts.ui, name_room);
    let end = widgets::ui_text_medium(
        frame,
        app,
        title.x,
        title,
        &name,
        widgets::title_color(&app.palette),
        clip,
    );
    if let Some((label, width)) = active_badge {
        let rect = Rect::new(end + GAP, title.y + 1.0, width, 18.0);
        widgets::badge(app, frame, rect, label, widgets::BadgeTone::Accent, clip);
    }

    // 来源标签与路径合入副标题单行展示（如「由 iCloud 同步 · ~/.../数字花园」），优先保证路径尾部完整。
    let subtitle: Cow<'_, str> = if item.provider_label.is_empty() {
        workspace_path(frame, &item.display_path, app.fonts.ui_small, path.w)
    } else {
        let prefix = format!("{} · ", item.provider_label);
        let prefix_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &prefix);
        let remaining = path.w - prefix_w;
        if remaining >= 80.0 {
            let compact = workspace_path(frame, &item.display_path, app.fonts.ui_small, remaining);
            Cow::Owned(format!("{prefix}{compact}"))
        } else {
            workspace_path(frame, &item.display_path, app.fonts.ui_small, path.w)
        }
    };
    ui_text_small(
        frame,
        app,
        path.x,
        path,
        &subtitle,
        widgets::desc_color(&app.palette),
        clip,
    );
}

/// 长路径先省略整层目录，优先保留工作区及其父目录。只有目录名本身过长时才截断文字。
fn workspace_path<'a>(frame: &mut Frame<'_>, path: &'a str, size: f32, width: f32) -> Cow<'a, str> {
    if frame.measure(FontKind::Ui, size, path) <= width {
        return Cow::Borrowed(path);
    }
    let mut parts = path.rmatch_indices(['/', '\\']);
    let leaf = parts.next();
    if let Some((parent, separator)) = parts.next() {
        let tail = &path[parent..];
        let head = &path[..parent];
        let skip = usize::from(head.starts_with('/')) + 1;
        if let Some((cut, _)) = head.match_indices(['/', '\\']).nth(skip) {
            let compact = format!("{}{separator}…{tail}", &head[..cut]);
            if frame.measure(FontKind::Ui, size, &compact) <= width {
                return Cow::Owned(compact);
            }
        }
        let compact = format!("…{tail}");
        if frame.measure(FontKind::Ui, size, &compact) <= width {
            return Cow::Owned(compact);
        }
    }
    if let Some((pos, _)) = leaf {
        let compact = format!("…{}", &path[pos..]);
        return Cow::Owned(ellipsize(frame, &compact, size, width).into_owned());
    }
    ellipsize(frame, path, size, width)
}
