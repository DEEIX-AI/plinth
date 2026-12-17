//! 设置中「扩展 (Beta)」页的几何计算：概览工具条、已安装扩展卡片与启停开关位置。

use plinth_i18n::t;
use plinth_render::{FontKind, Rect};

use super::{
    SETTINGS_BOTTOM, SETTINGS_CONTROL_H, SETTINGS_DESC_LINE, SETTINGS_PAD, SETTINGS_SWITCH_H,
    SETTINGS_SWITCH_W, Setting, SettingsPart, wrap_text,
};
use crate::app::App;
use crate::extensions::Tier;

pub(crate) const CARD_GAP: f32 = 16.0;
pub(crate) const CARD_PAD_X: f32 = 20.0;
pub(crate) const CARD_PAD_Y: f32 = 16.0;
pub(crate) const SNIPPET_RADIUS: f32 = 8.0;
pub(crate) const TOGGLE_ROW_H: f32 = 40.0;

pub(crate) struct ToggleItem {
    pub(crate) row: Rect,
    pub(crate) track: Rect,
    pub(crate) setting: Setting,
    pub(crate) label: &'static str,
}

const PILL_H: f32 = 20.0;
const ACTION_BTN_H: f32 = SETTINGS_CONTROL_H;
const BTN_GAP: f32 = 8.0;

pub(crate) struct ExtActionButton {
    pub(crate) rect: Rect,
    pub(crate) label: &'static str,
}

pub(crate) struct ExtOverviewCard {
    pub(crate) rect: Rect,
    pub(crate) title: &'static str,
    pub(crate) badge: (&'static str, Rect),
    pub(crate) desc_lines: Vec<String>,
    pub(crate) desc_top: f32,
    pub(crate) toggle: ToggleItem,
    pub(crate) toggle_group: Rect,
    pub(crate) buttons: Vec<ExtActionButton>,
}

pub(crate) struct ExtItemCard {
    pub(crate) rect: Rect,
    pub(crate) title: String,
    pub(crate) meta: String,
    pub(crate) tier_badge: (&'static str, Rect),
    pub(crate) desc_lines: Vec<String>,
    pub(crate) desc_top: f32,
    pub(crate) toggle: Option<(Rect, bool)>,
    pub(crate) status_note: Option<&'static str>,
    pub(crate) status_is_error: bool,
}

/// 「扩展 (Beta)」页完整几何，供绘制、滚动范围与鼠标点击共用。
pub(crate) struct ExtensionsLayout {
    pub(crate) overview: ExtOverviewCard,
    pub(crate) items: Vec<ExtItemCard>,
    pub(crate) empty_card: Option<(Rect, Vec<String>, f32)>,
    pub(crate) content_h: f32,
    pub(crate) body: Rect,
    pub(crate) parts: Vec<(Rect, SettingsPart)>,
}

impl ExtensionsLayout {
    /// 返回正文的最大滚动量（逻辑像素）。
    pub(crate) fn max_scroll(&self) -> f32 {
        (self.content_h - self.body.h).max(0.0)
    }

    /// 返回窗口坐标 `(x, y)` 处的可交互部件。
    pub(crate) fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        if !self.body.contains(x, y) {
            return None;
        }
        self.parts
            .iter()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|&(_, part)| part)
    }
}

/// 用给定测量函数计算「扩展 (Beta)」页几何。
pub(crate) fn compute(
    app: &App,
    body: Rect,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> ExtensionsLayout {
    let x = body.x + SETTINGS_PAD;
    let card_w = (body.w - SETTINGS_PAD * 2.0).max(0.0);
    let inner_w = (card_w - CARD_PAD_X * 2.0).max(0.0);
    let ui_size = app.fonts.ui;
    let small_size = app.fonts.ui_small;
    let scroll = crate::layout::drawn_scroll(app.settings.scroll).max(0.0);
    let start_y = body.y + 4.0 - scroll;

    let mut y = start_y;
    let mut parts = Vec::new();

    // 1. 顶部概览与工具条卡片
    let ov_title = t!("settings-page-extensions");
    let badge_text = t!("settings-badge-beta");
    let title_w = measure(FontKind::Ui, ui_size, ov_title);
    let badge_w = measure(FontKind::Ui, small_size, badge_text) + 14.0;
    let badge_rect = Rect::new(
        x + CARD_PAD_X + title_w + 8.0,
        y + CARD_PAD_Y + 1.0,
        badge_w,
        PILL_H,
    );

    let mut buttons = Vec::new();
    let mut btn_right = x + card_w - CARD_PAD_X;
    let reload_label = t!("settings-extensions-reload");
    let reload_w = measure(FontKind::Ui, small_size, reload_label) + 20.0;
    let reload_rect = Rect::new(
        btn_right - reload_w,
        y + CARD_PAD_Y - 2.0,
        reload_w,
        ACTION_BTN_H,
    );
    parts.push((reload_rect, SettingsPart::Action(Setting::ExtensionsReload)));
    buttons.push(ExtActionButton {
        rect: reload_rect,
        label: reload_label,
    });
    btn_right = reload_rect.x - BTN_GAP;

    #[cfg(not(target_arch = "wasm32"))]
    {
        let open_label = t!("settings-extensions-open-dir");
        let open_w = measure(FontKind::Ui, small_size, open_label) + 20.0;
        let open_rect = Rect::new(
            btn_right - open_w,
            y + CARD_PAD_Y - 2.0,
            open_w,
            ACTION_BTN_H,
        );
        parts.push((
            open_rect,
            SettingsPart::Action(Setting::ExtensionsDirectory),
        ));
        buttons.push(ExtActionButton {
            rect: open_rect,
            label: open_label,
        });
    }
    #[cfg(target_arch = "wasm32")]
    let _ = btn_right;

    let desc_top = y + CARD_PAD_Y + 28.0;
    let desc_text = t!("settings-extensions-beta-notice");
    let desc_lines: Vec<String> =
        wrap_text(desc_text, inner_w, |s| measure(FontKind::Ui, small_size, s))
            .into_iter()
            .map(str::to_owned)
            .collect();
    let desc_h = (desc_lines.len().max(1) as f32) * SETTINGS_DESC_LINE;
    let toggle_top = desc_top + desc_h + 12.0;
    let toggle_group = Rect::new(x + CARD_PAD_X, toggle_top, inner_w, TOGGLE_ROW_H);
    let track = Rect::new(
        toggle_group.right() - super::SETTINGS_INSET - SETTINGS_SWITCH_W,
        toggle_group.y + (TOGGLE_ROW_H - SETTINGS_SWITCH_H) / 2.0,
        SETTINGS_SWITCH_W,
        SETTINGS_SWITCH_H,
    );
    parts.push((track, SettingsPart::Switch(Setting::ExperimentalExtensions)));
    let toggle = ToggleItem {
        row: toggle_group,
        track,
        setting: Setting::ExperimentalExtensions,
        label: t!("settings-extensions-enable"),
    };
    let ov_h = (toggle_group.bottom() - y) + CARD_PAD_Y;
    let overview = ExtOverviewCard {
        rect: Rect::new(x, y, card_w, ov_h),
        title: ov_title,
        badge: (badge_text, badge_rect),
        desc_lines,
        desc_top,
        toggle,
        toggle_group,
        buttons,
    };
    y = overview.rect.bottom() + CARD_GAP;

    // 2. 已扫描的扩展列表或空状态卡片
    let mut items = Vec::with_capacity(app.extensions.entries.len());
    let mut empty_card = None;

    if app.extensions.entries.is_empty() {
        let edesc_top = y + CARD_PAD_Y + 26.0;
        let edesc_lines: Vec<String> =
            wrap_text(t!("settings-extensions-empty-desc"), inner_w, |s| {
                measure(FontKind::Ui, small_size, s)
            })
            .into_iter()
            .map(str::to_owned)
            .collect();
        let edesc_h = (edesc_lines.len().max(1) as f32) * SETTINGS_DESC_LINE;
        let eh = (edesc_top + edesc_h - y) + CARD_PAD_Y;
        empty_card = Some((Rect::new(x, y, card_w, eh), edesc_lines, edesc_top));
        y += eh;
    } else {
        for (idx, entry) in app.extensions.entries.iter().enumerate() {
            let title = if entry.name.is_empty() {
                entry.id.clone()
            } else {
                entry.name.clone()
            };
            let tier_text = match entry.tier {
                Tier::L0 => "L0",
                Tier::L1 => "L1",
            };
            let title_w = measure(FontKind::Ui, ui_size, &title);
            let tier_w = measure(FontKind::Ui, small_size, tier_text) + 12.0;
            let tier_rect = Rect::new(
                (x + CARD_PAD_X + title_w + 8.0)
                    .min(x + card_w - CARD_PAD_X - SETTINGS_SWITCH_W - tier_w - 10.0),
                y + CARD_PAD_Y + 1.0,
                tier_w,
                PILL_H,
            );

            let meta = if entry.version.is_empty() {
                entry.id.clone()
            } else if entry.author.is_empty() {
                format!("{} · v{}", entry.id, entry.version)
            } else {
                format!("{} · v{} · {}", entry.id, entry.version, entry.author)
            };

            let callable = app.extensions.supports_process(&entry.id);
            let toggle = if entry.is_valid()
                && (entry.tier == Tier::L0 || callable)
                && entry.platform_supported
            {
                let track = Rect::new(
                    x + card_w - CARD_PAD_X - SETTINGS_SWITCH_W,
                    y + CARD_PAD_Y + (22.0 - SETTINGS_SWITCH_H) / 2.0,
                    SETTINGS_SWITCH_W,
                    SETTINGS_SWITCH_H,
                );
                parts.push((track, SettingsPart::ExtensionToggle(idx)));
                Some((track, entry.enabled))
            } else {
                None
            };

            let (status_note, status_is_error) = if !entry.is_valid() {
                (None, true)
            } else if !entry.platform_supported {
                (Some(t!("settings-extensions-unsupported-os")), false)
            } else if callable {
                (Some(t!("plugin-local-manual")), false)
            } else if entry.tier == Tier::L1 {
                (Some(t!("settings-extensions-l1-pending")), false)
            } else {
                (None, false)
            };

            let idesc_top = y + CARD_PAD_Y + 46.0;
            let body_text = if !entry.errors.is_empty() {
                entry.errors.join("；")
            } else if entry.description.is_empty() {
                entry.dir.display().to_string()
            } else {
                entry.description.clone()
            };
            let mut idesc_lines = Vec::new();
            for line in wrap_text(&body_text, inner_w, |s| {
                measure(FontKind::Ui, small_size, s)
            }) {
                idesc_lines.push(line.to_owned());
            }
            if let Some(note) = status_note {
                idesc_lines.push(note.to_owned());
            }
            let idesc_h = (idesc_lines.len().max(1) as f32) * SETTINGS_DESC_LINE;
            let card_h = (idesc_top + idesc_h - y) + CARD_PAD_Y;

            items.push(ExtItemCard {
                rect: Rect::new(x, y, card_w, card_h),
                title,
                meta,
                tier_badge: (tier_text, tier_rect),
                desc_lines: idesc_lines,
                desc_top: idesc_top,
                toggle,
                status_note,
                status_is_error,
            });
            y += card_h + CARD_GAP;
        }
        y -= CARD_GAP;
    }

    let content_h = (y - start_y) + 4.0 + SETTINGS_BOTTOM;
    ExtensionsLayout {
        overview,
        items,
        empty_card,
        content_h,
        body,
        parts,
    }
}
