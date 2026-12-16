//! 设置中「扩展 (Beta)」页的几何计算：概览工具条、已安装扩展卡片与启停开关位置。

use plinth_i18n::t;
use plinth_render::{FontKind, Rect};

use super::PluginAction;
use super::agent::{CARD_GAP, CARD_PAD_X, CARD_PAD_Y, TOGGLE_ROW_H, ToggleItem};
use super::{
    SETTINGS_BOTTOM, SETTINGS_CONTROL_H, SETTINGS_DESC_LINE, SETTINGS_PAD, SETTINGS_SWITCH_H,
    SETTINGS_SWITCH_W, Setting, SettingsPart, wrap_text,
};
use crate::app::App;
use crate::extensions::Tier;

const PILL_H: f32 = 20.0;
const ACTION_BTN_H: f32 = SETTINGS_CONTROL_H;
const BTN_GAP: f32 = 8.0;

pub(crate) struct ExtActionButton {
    pub(crate) part: SettingsPart,
    pub(crate) enabled: bool,
    pub(crate) rect: Rect,
    pub(crate) label: &'static str,
}

pub(crate) struct ExtOverviewCard {
    pub(crate) rect: Rect,
    pub(crate) title: &'static str,
    pub(crate) desc_lines: Vec<String>,
    pub(crate) desc_top: f32,
    pub(crate) toggle: ToggleItem,
    pub(crate) toggle_group: Rect,
    pub(crate) buttons: Vec<ExtActionButton>,
}

pub(crate) struct ExtItemCard {
    pub(crate) buttons: Vec<ExtActionButton>,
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
    pub(crate) empty_card: Option<(Rect, &'static str, Vec<String>, f32)>,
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
    let ov_title = t!("plugin-manager");

    #[cfg(not(target_arch = "wasm32"))]
    let busy = app.plugin_transfer_active();
    #[cfg(target_arch = "wasm32")]
    let busy = false;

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
    // Actions wrap independently of the card title and master switch.
    #[cfg(target_arch = "wasm32")]
    let actions = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    let mut actions = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    if app.extensions_enabled() {
        actions.push((
            SettingsPart::Plugin(PluginAction::Install),
            if busy {
                t!("plugin-processing")
            } else {
                t!("plugin-choose-install")
            },
        ));
        actions.push((
            SettingsPart::Action(Setting::ExtensionsDirectory),
            t!("settings-extensions-open-dir"),
        ));
        actions.push((
            SettingsPart::Action(Setting::ExtensionsReload),
            t!("settings-extensions-reload"),
        ));
    }
    let buttons = action_row(
        &actions,
        toggle_group,
        small_size,
        busy,
        &mut parts,
        measure,
    );
    let ov_h = buttons
        .last()
        .map_or(toggle_group.bottom(), |b| b.rect.bottom())
        - y
        + CARD_PAD_Y;
    let overview = ExtOverviewCard {
        rect: Rect::new(x, y, card_w, ov_h),
        title: ov_title,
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

    #[cfg(not(target_arch = "wasm32"))]
    let backups = &app.extensions.backups;
    #[cfg(not(target_arch = "wasm32"))]
    let has_backups = !backups.is_empty();
    #[cfg(target_arch = "wasm32")]
    let has_backups = false;
    if app.extensions.entries.is_empty() && !has_backups {
        let (empty_title, empty_desc) = if app.extensions_enabled() {
            (
                t!("settings-extensions-empty-title"),
                t!("settings-extensions-empty-desc"),
            )
        } else {
            (t!("plugin-off-title"), t!("plugin-off-detail"))
        };
        let edesc_top = y + CARD_PAD_Y + 26.0;
        let edesc_lines: Vec<String> = wrap_text(empty_desc, inner_w, |s| {
            measure(FontKind::Ui, small_size, s)
        })
        .into_iter()
        .map(str::to_owned)
        .collect();
        let edesc_h = (edesc_lines.len().max(1) as f32) * SETTINGS_DESC_LINE;
        let eh = (edesc_top + edesc_h - y) + CARD_PAD_Y;
        empty_card = Some((
            Rect::new(x, y, card_w, eh),
            empty_title,
            edesc_lines,
            edesc_top,
        ));
        y += eh;
    } else {
        for (idx, entry) in app.extensions.entries.iter().enumerate() {
            let title = if entry.name.is_empty() {
                entry.id.clone()
            } else {
                entry.name.clone()
            };
            let tier_text = match entry.tier {
                Tier::L0 => t!("plugin-resources"),
                Tier::L1 => t!("plugin-process"),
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
            let mut actions = Vec::new();
            if entry.managed {
                actions.push((
                    SettingsPart::Plugin(PluginAction::Update(idx)),
                    t!("plugin-choose-update"),
                ));
                if !entry.permissions.is_empty() {
                    actions.push((
                        SettingsPart::Plugin(PluginAction::Permissions(idx)),
                        t!("plugin-permissions"),
                    ));
                }
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(i) = backups.iter().position(|b| b.id == entry.id) {
                    actions.push((
                        SettingsPart::Plugin(PluginAction::Restore(i)),
                        t!("plugin-restore"),
                    ));
                }
                actions.push((
                    SettingsPart::Plugin(PluginAction::Remove(idx)),
                    t!("plugin-remove"),
                ));
            }
            let desc = Rect::new(x + CARD_PAD_X, idesc_top, inner_w, idesc_h);
            let buttons = action_row(&actions, desc, small_size, busy, &mut parts, measure);
            let card_h = buttons.last().map_or(desc.bottom(), |b| b.rect.bottom()) - y + CARD_PAD_Y;

            items.push(ExtItemCard {
                buttons,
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
        #[cfg(not(target_arch = "wasm32"))]
        for (i, backup) in backups.iter().enumerate() {
            if app.extensions.entries.iter().any(|e| e.id == backup.id) {
                continue;
            }
            let label = t!("plugin-backup-source");
            let bw = measure(FontKind::Ui, small_size, label) + 12.;
            let badge = Rect::new(x + card_w - CARD_PAD_X - bw, y + CARD_PAD_Y, bw, PILL_H);
            let meta = Rect::new(x + CARD_PAD_X, y + CARD_PAD_Y + 24., inner_w, 18.);
            let buttons = action_row(
                &[(
                    SettingsPart::Plugin(PluginAction::Restore(i)),
                    t!("plugin-restore"),
                )],
                meta,
                small_size,
                busy,
                &mut parts,
                measure,
            );
            let h = buttons.last().map_or(meta.bottom(), |b| b.rect.bottom()) - y + CARD_PAD_Y;
            items.push(ExtItemCard {
                buttons,
                rect: Rect::new(x, y, card_w, h),
                title: backup.id.clone(),
                meta: t!("plugin-removed-note").to_owned(),
                tier_badge: (label, badge),
                desc_lines: Vec::new(),
                desc_top: meta.bottom(),
                toggle: None,
                status_note: None,
                status_is_error: false,
            });
            y += h + CARD_GAP;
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

fn action_row(
    actions: &[(SettingsPart, &'static str)],
    above: Rect,
    size: f32,
    busy: bool,
    parts: &mut Vec<(Rect, SettingsPart)>,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> Vec<ExtActionButton> {
    let mut x = above.x;
    let mut y = above.bottom() + 12.;
    let mut buttons = Vec::new();
    for &(part, label) in actions {
        let width = (measure(FontKind::Ui, size, label) + 24.).min(above.w);
        if x > above.x && x + width > above.right() {
            x = above.x;
            y += ACTION_BTN_H + BTN_GAP;
        }
        let rect = Rect::new(x, y, width, ACTION_BTN_H);
        let enabled = !busy;
        if enabled {
            parts.push((rect, part));
        }
        buttons.push(ExtActionButton {
            part,
            rect,
            label,
            enabled,
        });
        x = rect.right() + BTN_GAP;
    }
    buttons
}
