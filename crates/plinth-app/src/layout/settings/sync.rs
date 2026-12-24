//! 「工作区」设置页中「我的工作区」卡片布局。

use std::path::PathBuf;

use plinth_i18n::t;
use plinth_render::Rect;

use super::SETTINGS_ROW;
use crate::theme::{SETTINGS_CONTROL_H, SETTINGS_INSET};

const ICON_SIZE: f32 = 36.0;
const ICON_GAP: f32 = 12.0;
const INFO_HEIGHT: f32 = 40.0;
const ROW_PADDING: f32 = 14.0;
const ACTION_GAP: f32 = 8.0;
const MIN_INFO_WIDTH: f32 = 168.0;
const SYNC_CARD_BOTTOM_GAP: f32 = 12.0;

/// 「我的工作区」列表的一条目录数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncFolderItem {
    pub path: PathBuf,
    pub name: String,
    pub display_path: String,
    pub provider_label: &'static str,
    pub managed: bool,
    pub system_managed: bool,
    pub pinned: bool,
    pub active: bool,
}

impl SyncFolderItem {
    pub(crate) fn pin_label(&self) -> &'static str {
        if self.pinned {
            t!("settings-sync-unpin-label")
        } else {
            t!("settings-sync-pin-label")
        }
    }
}

/// 一行工作区的点击与绘制几何。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SyncFolderRow {
    pub row: Rect,
    pub icon: Rect,
    pub info: Rect,
    pub rename: Rect,
    pub pin: Rect,
    pub remove: Rect,
}

/// 常用文件夹卡片的整体布局。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SyncFoldersLayout {
    pub card: Rect,
    pub rows: Vec<SyncFolderRow>,
    pub separators: Vec<Rect>,
}

/// 在 `(x, *y)` 处计算常用文件夹列表卡片并推进 `*y`。
#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; not called on wasm32")
)]
pub(crate) fn compute(
    x: f32,
    y: &mut f32,
    group_w: f32,
    items: &[SyncFolderItem],
    measure: &mut dyn FnMut(&str) -> f32,
) -> SyncFoldersLayout {
    let top = *y;
    if items.is_empty() {
        let card = Rect::new(x, top, group_w, SETTINGS_ROW);
        *y = card.bottom() + SYNC_CARD_BOTTOM_GAP;
        return SyncFoldersLayout {
            card,
            rows: Vec::new(),
            separators: Vec::new(),
        };
    }

    // 同一列使用相同宽度。切换当前工作区或置顶状态时，按钮和路径都不左右跳动。
    let show_remove = items.len() > 1 || !items[0].active;
    let show_rename = items.iter().any(|item| item.managed);
    let columns = 1 + usize::from(show_rename) + usize::from(show_remove);
    let mut button_w =
        measure(t!("settings-sync-pin-label")).max(measure(t!("settings-sync-unpin-label")));
    if show_rename {
        button_w = button_w.max(measure(t!("settings-workspace-rename-label")));
    }
    if show_remove {
        button_w = button_w.max(measure(t!("settings-sync-remove-label")));
    }
    let inner_w = (group_w - SETTINGS_INSET * 2.0).max(0.0);
    let gaps = (columns - 1) as f32 * ACTION_GAP;
    let button_w =
        (button_w.ceil() + 24.0).min(((inner_w - gaps) / columns as f32).max(0.0).floor());
    let icon_space = if inner_w >= ICON_SIZE + ICON_GAP + 80.0 {
        ICON_SIZE + ICON_GAP
    } else {
        0.0
    };
    // 列表整体换行，避免只有带「重命名」的行被撑高。
    let text_w = inner_w - icon_space;
    let stacked = text_w - SETTINGS_INSET - button_w * columns as f32 - gaps < MIN_INFO_WIDTH;
    let left = x + SETTINGS_INSET;
    let mut rows = Vec::with_capacity(items.len());
    let mut separators = Vec::with_capacity(items.len().saturating_sub(1));
    let mut cur_y = top;

    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            separators.push(Rect::new(left, cur_y, inner_w, 1.0));
        }
        let info_y = cur_y + ROW_PADDING;
        let btn_y = if stacked {
            info_y + INFO_HEIGHT + ACTION_GAP
        } else {
            info_y + (INFO_HEIGHT - SETTINGS_CONTROL_H) / 2.0
        };
        let mut right = left + inner_w;
        let mut button = |visible: bool| {
            if !visible {
                return Rect::default();
            }
            let rect = Rect::new(right - button_w, btn_y, button_w, SETTINGS_CONTROL_H);
            right = rect.x - ACTION_GAP;
            rect
        };
        let remove = button(show_remove);
        let pin = button(true);
        let rename = button(item.managed);
        let text_x = left + icon_space;
        let first_button = if item.managed { rename } else { pin };
        let info_w = if stacked {
            text_w
        } else {
            first_button.x - SETTINGS_INSET - text_x
        };
        let info = Rect::new(text_x, info_y, info_w, INFO_HEIGHT);
        let icon = if icon_space > 0.0 {
            Rect::new(
                left,
                info_y + (INFO_HEIGHT - ICON_SIZE) / 2.0,
                ICON_SIZE,
                ICON_SIZE,
            )
        } else {
            Rect::default()
        };
        let bottom = info.bottom().max(pin.bottom()) + ROW_PADDING;
        rows.push(SyncFolderRow {
            row: Rect::new(x, cur_y, group_w, bottom - cur_y),
            icon,
            info,
            rename,
            pin,
            remove,
        });
        cur_y = bottom;
    }

    let card = Rect::new(x, top, group_w, cur_y - top);
    *y = card.bottom() + SYNC_CARD_BOTTOM_GAP;
    SyncFoldersLayout {
        card,
        rows,
        separators,
    }
}
