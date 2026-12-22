//! 「通用」设置页「默认应用」分组卡片与 `(i)` 详情浮层的几何布局。

use plinth_cpui::popover::{PopoverOptions, place_below_or_above};
use plinth_i18n::t;
use plinth_render::Rect;

use super::{SETTINGS_ROW, SettingsMeasure, SettingsPart};
use crate::app::settings::default_apps::{DefaultAppCategory, DefaultAppsState};
use crate::theme::{SETTINGS_CONTROL_H, SETTINGS_INSET};

const INFO_SIZE: f32 = 20.0;
const INFO_GAP: f32 = 6.0;
const ACTION_GAP: f32 = 12.0;
const ACTION_MIN_W: f32 = 88.0;
const POPOVER_W: f32 = 296.0;
const POPOVER_ROW_H: f32 = 32.0;
const POPOVER_PAD_X: f32 = 6.0;
const POPOVER_PAD_Y: f32 = 8.0;
const POPOVER_MAX_H: f32 = 300.0;
const POPOVER_BTN_H: f32 = 24.0;
const POPOVER_BTN_MIN_W: f32 = 76.0;
const POPOVER_SCROLLBAR_GUTTER: f32 = 8.0;

/// 「默认应用」卡片中的单个分类行布局。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DefaultAppRowLayout {
    /// 对应分类。
    pub category: DefaultAppCategory,
    /// 整行矩形。
    pub row: Rect,
    /// 多扩展名分类的 `(i)` 详情按钮。
    pub info_btn: Option<Rect>,
    /// 右侧状态文字（或 `✓ Plinth`）区域。
    pub status: Rect,
    /// 「使用 Plinth」按钮；分类已全部为 Plinth 时为 `None`。
    pub action_btn: Option<Rect>,
}

/// 详情浮层内的单条扩展名行布局。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DefaultAppPopoverRowLayout {
    /// 分类内部扩展名下标。
    pub ext_index: usize,
    /// 行矩形。
    pub row: Rect,
    /// 「使用 Plinth」按钮；该扩展名已是 Plinth 时为 `None`。
    pub action_btn: Option<Rect>,
}

/// 分类 `(i)` 详情浮层的完整布局。
#[derive(Debug, Clone, PartialEq)]
pub struct DefaultAppPopoverLayout {
    /// 所属分类。
    pub category: DefaultAppCategory,
    /// 浮层卡片矩形。
    pub card: Rect,
    /// 可滚动列表视口矩形。
    pub list: Rect,
    /// 触发该浮层的 `(i)` 按钮矩形，用于绘制指向小三角。
    pub anchor: Rect,
    /// 浮层内的各扩展名行（已减去当前滚动偏移）。
    pub rows: Vec<DefaultAppPopoverRowLayout>,
    /// 当前滚动量（已夹紧）。
    pub scroll: f32,
    /// 最大滚动量。
    pub max_scroll: f32,
}

/// 「默认应用」分组卡片与可选详情浮层的整体布局。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DefaultAppsLayout {
    /// 卡片外框矩形；非 macOS 或搜索态为空矩形。
    pub card: Rect,
    /// 行间细分割线。
    pub separators: Vec<Rect>,
    /// 各分类行。
    pub rows: Vec<DefaultAppRowLayout>,
    /// 底部汇总操作行。
    pub footer_row: Rect,
    /// 「全部使用 Plinth」按钮。
    pub apply_all_btn: Rect,
    /// 当前展开的详情浮层。
    pub popover: Option<DefaultAppPopoverLayout>,
}

/// 计算「默认应用」卡片布局并推进 `*y`。
#[allow(clippy::too_many_arguments)]
pub(super) fn compute(
    x: f32,
    y: &mut f32,
    group_w: f32,
    body: Rect,
    settings_card: Rect,
    state: &DefaultAppsState,
    measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
) -> DefaultAppsLayout {
    let top = *y;
    let inner_w = (group_w - SETTINGS_INSET * 2.0).max(0.0);
    let btn_label = t!("settings-default-app-use-plinth");
    let btn_w = (measure(SettingsMeasure::UiText(btn_label)) + 24.0)
        .ceil()
        .max(ACTION_MIN_W)
        .min((inner_w * 0.45).max(ACTION_MIN_W));
    let all_label = t!("settings-default-app-use-all");
    let all_w = (measure(SettingsMeasure::UiText(all_label)) + 24.0)
        .ceil()
        .max(ACTION_MIN_W)
        .min(inner_w);

    let mut rows = Vec::with_capacity(DefaultAppCategory::ALL.len());
    let mut separators = Vec::with_capacity(DefaultAppCategory::ALL.len());
    let mut anchor = None;

    for (idx, category) in DefaultAppCategory::ALL.into_iter().enumerate() {
        if idx > 0 {
            separators.push(Rect::new(x + SETTINGS_INSET, *y, inner_w, 1.0));
        }
        let row = Rect::new(x, *y, group_w, SETTINGS_ROW);
        let title_w = measure(SettingsMeasure::Title(category.label())).ceil();
        let all_plinth = state.category_all_plinth(category);
        let action_btn = (!all_plinth).then(|| {
            Rect::new(
                row.right() - SETTINGS_INSET - btn_w,
                row.y + (row.h - SETTINGS_CONTROL_H) / 2.0,
                btn_w,
                SETTINGS_CONTROL_H,
            )
        });
        let status_right =
            action_btn.map_or(row.right() - SETTINGS_INSET, |btn| btn.x - ACTION_GAP);
        let info_btn = category.has_details().then(|| {
            let max_x = (status_right - INFO_SIZE - 8.0).max(row.x + SETTINGS_INSET);
            let ix = (row.x + SETTINGS_INSET + title_w + INFO_GAP).min(max_x);
            Rect::new(ix, row.y + (row.h - INFO_SIZE) / 2.0, INFO_SIZE, INFO_SIZE)
        });
        let status_left = info_btn.map_or(row.x + SETTINGS_INSET + title_w + ACTION_GAP, |b| {
            b.right() + ACTION_GAP
        });
        let status = Rect::new(
            status_left,
            row.y,
            (status_right - status_left).max(0.0),
            row.h,
        );
        if state.popover.is_some_and(|pop| pop.category == category) {
            anchor = info_btn;
        }
        rows.push(DefaultAppRowLayout {
            category,
            row,
            info_btn,
            status,
            action_btn,
        });
        *y += SETTINGS_ROW;
    }

    separators.push(Rect::new(x + SETTINGS_INSET, *y, inner_w, 1.0));
    let footer_row = Rect::new(x, *y, group_w, SETTINGS_ROW);
    let apply_all_btn = Rect::new(
        footer_row.right() - SETTINGS_INSET - all_w,
        footer_row.y + (footer_row.h - SETTINGS_CONTROL_H) / 2.0,
        all_w,
        SETTINGS_CONTROL_H,
    );
    *y += SETTINGS_ROW;

    let card = Rect::new(x, top, group_w, *y - top);
    let popover = state.popover.and_then(|pop| {
        let anchor_rect = anchor?;
        if anchor_rect.bottom() < body.y || anchor_rect.y > body.bottom() {
            return None;
        }
        let exts = pop.category.extensions();
        let w = POPOVER_W.min((settings_card.w - 24.0).max(0.0));
        let content_h = exts.len() as f32 * POPOVER_ROW_H;
        let ideal_h = (content_h + POPOVER_PAD_Y * 2.0).min(POPOVER_MAX_H);
        let pop_card = place_below_or_above(
            anchor_rect,
            settings_card,
            (w, ideal_h),
            PopoverOptions {
                margin: 10.0,
                gap: 8.0,
                offset_x: -36.0,
                prefer_larger_side: true,
                min_height: Some(120.0),
            },
        );
        let list = pop_card.inset(POPOVER_PAD_X, POPOVER_PAD_Y);
        let max_scroll = (content_h - list.h).max(0.0);
        let scroll = pop.scroll.clamp(0.0, max_scroll);
        let row_w = if max_scroll > 0.0 {
            (list.w - POPOVER_SCROLLBAR_GUTTER).max(0.0)
        } else {
            list.w
        };
        let pop_btn_w = (measure(SettingsMeasure::SmallText(btn_label)) + 16.0)
            .ceil()
            .max(POPOVER_BTN_MIN_W)
            .min((row_w * 0.45).max(POPOVER_BTN_MIN_W));
        let items = state.category_items(pop.category);
        let pop_rows = (0..exts.len())
            .map(|ext_index| {
                let row = Rect::new(
                    list.x,
                    list.y + ext_index as f32 * POPOVER_ROW_H - scroll,
                    row_w,
                    POPOVER_ROW_H,
                );
                let is_plinth = items.get(ext_index).is_some_and(|item| item.is_plinth);
                let action_btn = (!is_plinth).then(|| {
                    Rect::new(
                        row.right() - 4.0 - pop_btn_w,
                        row.y + (row.h - POPOVER_BTN_H) / 2.0,
                        pop_btn_w,
                        POPOVER_BTN_H,
                    )
                });
                DefaultAppPopoverRowLayout {
                    ext_index,
                    row,
                    action_btn,
                }
            })
            .collect();
        Some(DefaultAppPopoverLayout {
            category: pop.category,
            card: pop_card,
            list,
            anchor: anchor_rect,
            rows: pop_rows,
            scroll,
            max_scroll,
        })
    });

    DefaultAppsLayout {
        card,
        separators,
        rows,
        footer_row,
        apply_all_btn,
        popover,
    }
}

impl DefaultAppsLayout {
    /// 命中浮层内的部件（优先级高于底层设置正文）。
    pub(crate) fn popover_part_at(&self, x: f32, y: f32, available: bool) -> Option<SettingsPart> {
        let pop = self.popover.as_ref()?;
        if !pop.card.contains(x, y) {
            return None;
        }
        if available && pop.list.contains(x, y) {
            for row in &pop.rows {
                if row.action_btn.is_some_and(|btn| btn.contains(x, y)) {
                    return Some(SettingsPart::DefaultAppApplyExt(
                        pop.category,
                        row.ext_index,
                    ));
                }
            }
        }
        Some(SettingsPart::DefaultAppPopoverBody)
    }

    /// 命中「默认应用」卡片内的部件。
    pub(crate) fn card_part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        if self.card.w <= 0.0 || !self.card.contains(x, y) {
            return None;
        }
        if self.apply_all_btn.contains(x, y) {
            return Some(SettingsPart::DefaultAppApplyAll);
        }
        for row in &self.rows {
            if !row.row.contains(x, y) {
                continue;
            }
            if row.info_btn.is_some_and(|btn| btn.contains(x, y)) {
                return Some(SettingsPart::DefaultAppInfo(row.category));
            }
            if row.action_btn.is_some_and(|btn| btn.contains(x, y)) {
                return Some(SettingsPart::DefaultAppApplyCategory(row.category));
            }
            break;
        }
        None
    }
}
