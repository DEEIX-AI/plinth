//! 「工作区」设置页中「我的工作区」卡片布局。

use std::path::PathBuf;
use std::sync::Arc;

use plinth_i18n::t;
use plinth_render::Rect;

use super::SETTINGS_ROW;
use crate::theme::SETTINGS_INSET;

use plinth_cpui::space;

const ICON_SIZE: f32 = 32.0;
const ICON_GAP: f32 = space::LG;
const INFO_HEIGHT: f32 = 38.0;
const ROW_PADDING: f32 = space::LG;
const ACTION_BUTTON_SIZE: f32 = 28.0;
const ACTION_GAP: f32 = space::XS;
const MIN_INFO_WIDTH: f32 = 148.0;
const SYNC_CARD_BOTTOM_GAP: f32 = space::XL;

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

/// 列宽取决于整份列表中是否存在可重命名项；滚动时不再扫描屏幕外的项。
#[derive(Debug, Clone)]
pub struct SyncFolderList {
    pub items: Arc<[SyncFolderItem]>,
    pub has_managed: bool,
}

/// 一行工作区的点击与绘制几何。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SyncFolderRow {
    /// 在完整列表中的下标，滚动后仍与点击命令对应。
    pub index: usize,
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
    /// 绘制与命中使用同一批按行排列的数据。
    pub items: Arc<[SyncFolderItem]>,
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
    list: SyncFolderList,
    clip: Rect,
) -> SyncFoldersLayout {
    let items = list.items;
    let top = *y;
    if items.is_empty() {
        let card = Rect::new(x, top, group_w, SETTINGS_ROW);
        *y = card.bottom() + SYNC_CARD_BOTTOM_GAP;
        return SyncFoldersLayout {
            card,
            ..Default::default()
        };
    }

    // 同一列使用固定尺寸的轻量图标按钮，切换当前工作区或置顶状态时，图标与路径都不左右跳动。
    let show_remove = items.len() > 1 || !items[0].active;
    let show_rename = list.has_managed;
    let columns = 1 + usize::from(show_rename) + usize::from(show_remove);
    let inner_w = (group_w - SETTINGS_INSET * 2.0).max(0.0);
    let gaps = (columns - 1) as f32 * ACTION_GAP;
    let button_w = ACTION_BUTTON_SIZE.min(((inner_w - gaps) / columns as f32).max(0.0).floor());
    let icon_space = if inner_w >= ICON_SIZE + ICON_GAP + 80.0 {
        ICON_SIZE + ICON_GAP
    } else {
        0.0
    };
    // 列表整体换行，避免只有带「重命名」的行被撑高。
    let text_w = inner_w - icon_space;
    let stacked = text_w - SETTINGS_INSET - button_w * columns as f32 - gaps < MIN_INFO_WIDTH;
    let left = x + SETTINGS_INSET;
    let height =
        ROW_PADDING * 2.0 + INFO_HEIGHT + if stacked { ACTION_GAP + button_w } else { 0.0 };
    let offset = clip.y - top;
    let (visible, _, total_height) =
        plinth_cpui::VisibleWindow::fixed(items.len(), height, clip.h + offset.min(0.0), offset)
            .bounds();
    let mut rows = Vec::with_capacity(visible.len());
    let mut separators = Vec::with_capacity(visible.len());

    for i in visible {
        let item = &items[i];
        let cur_y = top + i as f32 * height;
        if i > 0 {
            separators.push(Rect::new(left, cur_y, inner_w, 1.0));
        }
        let info_y = cur_y + ROW_PADDING;
        let btn_y = if stacked {
            info_y + INFO_HEIGHT + ACTION_GAP
        } else {
            info_y + (INFO_HEIGHT - ACTION_BUTTON_SIZE) / 2.0
        };
        let mut right = left + inner_w;
        let mut button = |visible: bool| {
            if !visible {
                return Rect::default();
            }
            let rect = Rect::new(right - button_w, btn_y, button_w, ACTION_BUTTON_SIZE);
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
        rows.push(SyncFolderRow {
            index: i,
            row: Rect::new(x, cur_y, group_w, height),
            icon,
            info,
            rename,
            pin,
            remove,
        });
    }

    let card = Rect::new(x, top, group_w, total_height);
    *y = card.bottom() + SYNC_CARD_BOTTOM_GAP;
    SyncFoldersLayout {
        card,
        items,
        rows,
        separators,
    }
}
