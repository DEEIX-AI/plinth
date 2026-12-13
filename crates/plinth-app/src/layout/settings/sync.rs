//! 「文件与同步」设置页中的常用文件夹与同步卡片布局。

use std::path::PathBuf;

use plinth_i18n::t;
use plinth_render::Rect;

use super::SETTINGS_ROW;
use crate::theme::{SETTINGS_INSET, SETTINGS_ROW_TALL};

const SYNC_ROW_H: f32 = SETTINGS_ROW_TALL + 6.0;
const SYNC_BTN_H: f32 = 24.0;
const SYNC_BTN_PAD_X: f32 = 20.0;
const SYNC_BTN_MIN_W: f32 = 46.0;
const SYNC_BTN_GAP: f32 = 6.0;
const SYNC_CARD_BOTTOM_GAP: f32 = 10.0;

/// 设置页「常用文件夹与同步」列表的一条目录数据。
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

/// 一行常用文件夹的点击与绘制几何。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SyncFolderRow {
    pub row: Rect,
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
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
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

    let rename_w =
        (measure(t!("settings-workspace-rename-label")) + SYNC_BTN_PAD_X).max(SYNC_BTN_MIN_W);
    let remove_w = (measure(t!("settings-sync-remove-label")) + SYNC_BTN_PAD_X).max(SYNC_BTN_MIN_W);
    let inner_w = (group_w - SETTINGS_INSET * 2.0).max(0.0);
    let mut rows = Vec::with_capacity(items.len());
    let mut separators = Vec::with_capacity(items.len().saturating_sub(1));
    let mut cur_y = top;

    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            separators.push(Rect::new(x + SETTINGS_INSET, cur_y, inner_w, 1.0));
        }
        let row = Rect::new(x, cur_y, group_w, SYNC_ROW_H);
        let pin_label = if item.pinned {
            t!("settings-sync-unpin-label")
        } else {
            t!("settings-sync-pin-label")
        };
        let pin_w = (measure(pin_label) + SYNC_BTN_PAD_X).max(SYNC_BTN_MIN_W);
        let btn_y = row.y + (row.h - SYNC_BTN_H) / 2.0;
        let remove = Rect::new(
            row.right() - SETTINGS_INSET - remove_w,
            btn_y,
            remove_w.min(inner_w),
            SYNC_BTN_H,
        );
        let pin = Rect::new(
            (remove.x - SYNC_BTN_GAP - pin_w).max(row.x + SETTINGS_INSET),
            btn_y,
            pin_w.min((remove.x - row.x - SETTINGS_INSET - SYNC_BTN_GAP).max(0.0)),
            SYNC_BTN_H,
        );
        let rename = if item.managed {
            Rect::new(
                (pin.x - SYNC_BTN_GAP - rename_w).max(row.x + SETTINGS_INSET),
                btn_y,
                rename_w.min((pin.x - row.x - SETTINGS_INSET - SYNC_BTN_GAP).max(0.0)),
                SYNC_BTN_H,
            )
        } else {
            Rect::default()
        };
        rows.push(SyncFolderRow {
            row,
            rename,
            pin,
            remove,
        });
        cur_y += SYNC_ROW_H;
    }

    let card = Rect::new(x, top, group_w, cur_y - top);
    *y = card.bottom() + SYNC_CARD_BOTTOM_GAP;
    SyncFoldersLayout {
        card,
        rows,
        separators,
    }
}
