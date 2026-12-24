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
                frame.rect_clipped(row.row.inset(4.0, 3.0), p.hover_fill(), RADIUS_ROW, clip);
            }

            if row.icon.w > 0.0 {
                let kind = if item.managed {
                    icons::UiIcon::Bookmark
                } else if item.system_managed {
                    icons::UiIcon::Cloud
                } else {
                    icons::UiIcon::Folder
                };
                let color = if item.active { p.accent } else { p.text_muted };
                frame.rect_clipped(row.icon, color.alpha(0.10), 9.0, clip);
                icons::with_emphasized(true, || {
                    icons::ui(frame, kind, center(row.icon), 19.0, color, clip);
                });
            }

            draw_info(app, frame, item, row.info, clip);

            if row.rename.w > 0.0 {
                hits.merge(widgets::button_sized(
                    app,
                    frame,
                    row.rename,
                    widgets::ButtonStyle {
                        label: t!("settings-workspace-rename-label"),
                        font_size: app.fonts.ui,
                        role: ButtonRole::Normal,
                        enabled: true,
                        action: Some(SettingsPart::SyncFolderRename(i)),
                    },
                    clip,
                ));
            }
            hits.merge(widgets::button_sized(
                app,
                frame,
                row.pin,
                widgets::ButtonStyle {
                    label: item.pin_label(),
                    font_size: app.fonts.ui,
                    role: if item.pinned {
                        ButtonRole::Primary
                    } else {
                        ButtonRole::Normal
                    },
                    enabled: true,
                    action: Some(SettingsPart::SyncFolderPin(i)),
                },
                clip,
            ));
            if row.remove.w > 0.0 {
                hits.merge(widgets::button_sized(
                    app,
                    frame,
                    row.remove,
                    widgets::ButtonStyle {
                        label: t!("settings-sync-remove-label"),
                        font_size: app.fonts.ui,
                        role: ButtonRole::Normal,
                        enabled: !item.active,
                        action: Some(SettingsPart::SyncFolderRemove(i)),
                    },
                    clip,
                ));
            }
        }
    });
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
    // 先给名称留出宽度，剩余空间依次安排当前标记和同步来源。
    let badges = [
        (
            item.active.then(|| t!("settings-workspace-active-badge")),
            widgets::BadgeTone::Accent,
        ),
        (Some(item.provider_label), widgets::BadgeTone::Neutral),
    ]
    .map(|(label, tone)| {
        let label = label?;
        let width = frame
            .measure(FontKind::Ui, app.fonts.ui_small, label)
            .ceil()
            + 14.0;
        if name_room - width - GAP < 64.0 {
            return None;
        }
        name_room -= width + GAP;
        Some((label, tone, width))
    });
    let name = widgets::truncate_medium_end(frame, &item.name, app.fonts.ui, name_room);
    let mut end = widgets::ui_text_medium(
        frame,
        app,
        title.x,
        title,
        &name,
        widgets::title_color(&app.palette),
        clip,
    );
    for (label, tone, width) in badges.into_iter().flatten() {
        let rect = Rect::new(end + GAP, title.y + 1.0, width, 18.0);
        widgets::badge(app, frame, rect, label, tone, clip);
        end = rect.right();
    }
    let location = workspace_path(frame, &item.display_path, app.fonts.ui_small, path.w);
    ui_text_small(
        frame,
        app,
        path.x,
        path,
        &location,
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
