//! 设置中「打字音效」市场页的几何计算：概览控制卡片、分段音量条、分类筛选条与分组音效包卡片。

use plinth_i18n::t;
use plinth_render::{FontKind, Rect};

use super::agent::{CARD_GAP, CARD_PAD_X, CARD_PAD_Y};
use super::{
    SETTINGS_BOTTOM, SETTINGS_CONTROL_H, SETTINGS_DESC_LINE, SETTINGS_PAD, SETTINGS_SWITCH_H,
    SETTINGS_SWITCH_W, Setting, SettingsPart, StepperParts, wrap_text,
};
use crate::app::App;
use crate::app::settings::sound::sound_category_label;
use crate::audio::marketplace::SoundCategory;

const META_PILL_H: f32 = 18.0;
const ACTION_BTN_H: f32 = 26.0;
const BTN_GAP: f32 = 6.0;
const SEG_H: f32 = 30.0;
const SEG_PAD: f32 = 3.0;
const SECTION_H: f32 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SoundToolbarKind {
    Import,
    Directory,
    Web,
}

pub(crate) struct SoundToolbarButton {
    pub(crate) rect: Rect,
    pub(crate) label: &'static str,
    pub(crate) part: SettingsPart,
    pub(crate) kind: SoundToolbarKind,
}

pub(crate) struct SoundOverviewCard {
    pub(crate) rect: Rect,
    pub(crate) title: &'static str,
    pub(crate) active_badge: (String, Rect),
    pub(crate) switch_rect: Rect,
    pub(crate) switch_on: bool,
    pub(crate) desc_lines: Vec<String>,
    pub(crate) desc_top: f32,
    pub(crate) sep1: Rect,
    pub(crate) volume_row: Rect,
    pub(crate) volume_label: &'static str,
    pub(crate) volume_bar: Rect,
    pub(crate) volume_steps: Vec<(Rect, u8)>,
    pub(crate) volume_level: u8,
    pub(crate) volume_stepper: Rect,
    pub(crate) volume_value: (String, bool, bool),
    pub(crate) sep2: Rect,
    pub(crate) buttons: Vec<SoundToolbarButton>,
}

pub(crate) struct SoundCategoryPill {
    pub(crate) rect: Rect,
    pub(crate) label: &'static str,
    pub(crate) active: bool,
    pub(crate) part: SettingsPart,
}

pub(crate) struct SoundCategoryTrack {
    pub(crate) rect: Rect,
    pub(crate) pills: Vec<SoundCategoryPill>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SoundCardButtonKind {
    Preview {
        playing: bool,
        loading: bool,
    },
    Primary {
        active: bool,
        installed: bool,
        downloading: bool,
    },
    Remove,
}

pub(crate) struct SoundCardButton {
    pub(crate) rect: Rect,
    pub(crate) label: &'static str,
    pub(crate) part: SettingsPart,
    pub(crate) kind: SoundCardButtonKind,
    pub(crate) enabled: bool,
}

pub(crate) struct SoundSectionHeading {
    pub(crate) rect: Rect,
    pub(crate) text: String,
}

pub(crate) struct SoundItemCard {
    pub(crate) rect: Rect,
    pub(crate) title: String,
    pub(crate) title_max_w: f32,
    pub(crate) category_badge: (&'static str, Rect),
    pub(crate) size_badge: (String, Rect),
    pub(crate) footer_top: f32,
    pub(crate) license_x: f32,
    pub(crate) license_max_w: f32,
    pub(crate) license: String,
    pub(crate) license_is_error: bool,
    pub(crate) active: bool,
    pub(crate) installed: bool,
    pub(crate) body_part: Option<SettingsPart>,
    pub(crate) desc_lines: Vec<String>,
    pub(crate) desc_top: f32,
    pub(crate) buttons: Vec<SoundCardButton>,
}

/// 「打字音效」市场页完整几何，供绘制、滚动范围与鼠标点击共用。
pub(crate) struct SoundLayout {
    pub(crate) overview: SoundOverviewCard,
    pub(crate) categories: SoundCategoryTrack,
    pub(crate) headings: Vec<SoundSectionHeading>,
    pub(crate) items: Vec<SoundItemCard>,
    pub(crate) empty_card: Option<Rect>,
    pub(crate) content_h: f32,
    pub(crate) body: Rect,
    pub(crate) parts: Vec<(Rect, SettingsPart)>,
}

impl SoundLayout {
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

/// 用给定测量函数计算「打字音效」市场页几何。
pub(crate) fn compute(
    app: &App,
    body: Rect,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> SoundLayout {
    let x = body.x + SETTINGS_PAD;
    let card_w = (body.w - SETTINGS_PAD * 2.0).max(0.0);
    let inner_w = (card_w - CARD_PAD_X * 2.0).max(0.0);
    let ui_size = app.fonts.ui;
    let small_size = app.fonts.ui_small;
    let scroll = crate::layout::drawn_scroll(app.settings.scroll).max(0.0);
    let start_y = body.y + 4.0 - scroll;

    let mut y = start_y;
    let mut parts = Vec::new();

    // 1. 顶部概览控制卡片
    let switch_on = app.switch_on(Setting::TypingSound);
    let ov_title = t!("settings-page-sound");
    let title_w = measure(FontKind::Ui, ui_size, ov_title);
    let active_title = if switch_on {
        app.active_sound_pack_title()
    } else {
        t!("settings-sound-off").to_string()
    };
    let badge_extra = if switch_on { 22.0 } else { 14.0 };
    let badge_w = (measure(FontKind::Ui, small_size, &active_title) + badge_extra)
        .min((inner_w - title_w - SETTINGS_SWITCH_W - 24.0).max(60.0));
    let active_badge_rect = Rect::new(
        x + CARD_PAD_X + title_w + 10.0,
        y + CARD_PAD_Y + 2.0,
        badge_w,
        META_PILL_H,
    );

    let switch_rect = Rect::new(
        x + card_w - CARD_PAD_X - SETTINGS_SWITCH_W,
        y + CARD_PAD_Y + 1.0,
        SETTINGS_SWITCH_W,
        SETTINGS_SWITCH_H,
    );
    parts.push((switch_rect, SettingsPart::Switch(Setting::TypingSound)));

    let desc_top = y + CARD_PAD_Y + 25.0;
    let desc_text = t!("settings-typing-sound-desc");
    let desc_lines: Vec<String> =
        wrap_text(desc_text, inner_w, |s| measure(FontKind::Ui, small_size, s))
            .into_iter()
            .map(str::to_owned)
            .collect();
    let desc_h = (desc_lines.len().max(1) as f32) * SETTINGS_DESC_LINE;

    let sep1 = Rect::new(x + CARD_PAD_X, desc_top + desc_h + 10.0, inner_w, 1.0);

    // 音量行：左侧标题 + 中间可直接点击的 10 档滑动条 + 右侧微调器
    let volume_y = sep1.bottom() + 9.0;
    let volume_row = Rect::new(x + CARD_PAD_X, volume_y, inner_w, SETTINGS_CONTROL_H);
    let volume_label = t!("settings-typing-sound-volume");
    let vol_label_w = measure(FontKind::Ui, ui_size, volume_label);
    let volume_stepper = Rect::new(
        volume_row.right() - 100.0,
        volume_row.y,
        100.0,
        SETTINGS_CONTROL_H,
    );
    let stepper_parts = StepperParts::new(volume_stepper);
    parts.push((
        stepper_parts.minus,
        SettingsPart::Decrease(Setting::TypingSoundVolume),
    ));
    parts.push((
        stepper_parts.plus,
        SettingsPart::Increase(Setting::TypingSoundVolume),
    ));

    let bar_left = volume_row.x + vol_label_w + 16.0;
    let bar_right = volume_stepper.x - 16.0;
    let bar_w = (bar_right - bar_left).max(0.0);
    let volume_bar = Rect::new(bar_left, volume_row.y, bar_w, volume_row.h);
    let mut volume_steps = Vec::with_capacity(10);
    if bar_w >= 60.0 {
        let step_w = bar_w / 10.0;
        for i in 0..10_u8 {
            let level = (i + 1) * 10;
            let hit = Rect::new(
                bar_left + f32::from(i) * step_w,
                volume_row.y,
                step_w,
                volume_row.h,
            );
            parts.push((hit, SettingsPart::SoundVolumeLevel(level)));
            volume_steps.push((hit, level));
        }
    }

    let volume_level = app
        .config
        .typing_sound_volume
        .unwrap_or(plinth_config::Config::TYPING_SOUND_VOLUME_DEFAULT)
        .clamp(10, 100);

    let sep2 = Rect::new(x + CARD_PAD_X, volume_row.bottom() + 9.0, inner_w, 1.0);

    // 底部工具栏：左侧本地导入与打开目录，右侧远端 Mechvibes 社区入口
    let toolbar_y = sep2.bottom() + 9.0;
    let mut buttons = Vec::new();
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut btn_x = x + CARD_PAD_X;
    #[cfg(not(target_arch = "wasm32"))]
    for (label, part, kind) in [
        (
            t!("settings-sound-import-btn"),
            SettingsPart::Action(Setting::TypingSoundImport),
            SoundToolbarKind::Import,
        ),
        (
            t!("settings-sound-open-dir-btn"),
            SettingsPart::Action(Setting::TypingSoundDirectory),
            SoundToolbarKind::Directory,
        ),
    ] {
        let w = measure(FontKind::Ui, small_size, label) + 34.0;
        let rect = Rect::new(btn_x, toolbar_y, w, ACTION_BTN_H);
        parts.push((rect, part));
        buttons.push(SoundToolbarButton {
            rect,
            label,
            part,
            kind,
        });
        btn_x = rect.right() + BTN_GAP;
    }
    let web_label = t!("settings-sound-mechvibes-hub");
    let web_w = measure(FontKind::Ui, small_size, web_label) + 28.0;
    let web_rect = Rect::new(
        (volume_row.right() - web_w).max(btn_x + BTN_GAP),
        toolbar_y,
        web_w,
        ACTION_BTN_H,
    );
    let web_part = SettingsPart::Link(Setting::TypingSoundWeb);
    parts.push((web_rect, web_part));
    buttons.push(SoundToolbarButton {
        rect: web_rect,
        label: web_label,
        part: web_part,
        kind: SoundToolbarKind::Web,
    });

    let ov_h = (toolbar_y + ACTION_BTN_H - y) + CARD_PAD_Y;
    let overview = SoundOverviewCard {
        rect: Rect::new(x, y, card_w, ov_h),
        title: ov_title,
        active_badge: (active_title, active_badge_rect),
        switch_rect,
        switch_on,
        desc_lines,
        desc_top,
        sep1,
        volume_row,
        volume_label,
        volume_bar,
        volume_steps,
        volume_level,
        volume_stepper,
        volume_value: app.setting_value(Setting::TypingSoundVolume),
        sep2,
        buttons,
    };
    y = overview.rect.bottom() + CARD_GAP;

    // 2. 分段式分类筛选条（原生分段槽样式）
    let track_rect = Rect::new(x, y, card_w, SEG_H);
    let mut pills = Vec::with_capacity(SoundCategory::ALL.len());
    let seg_inner_h = (SEG_H - SEG_PAD * 2.0).max(0.0);
    let seg_gap = 2.0;
    let widths: Vec<f32> = SoundCategory::ALL
        .iter()
        .map(|&c| measure(FontKind::Ui, small_size, sound_category_label(c)) + 16.0)
        .collect();
    let total_w: f32 =
        widths.iter().sum::<f32>() + seg_gap * SoundCategory::ALL.len().saturating_sub(1) as f32;
    let avail_w = (card_w - SEG_PAD * 2.0).max(0.0);
    let scale = if total_w > avail_w && total_w > 0.0 {
        avail_w / total_w
    } else {
        1.0
    };
    let mut seg_x = x + SEG_PAD;
    for (idx, (&category, &raw_w)) in SoundCategory::ALL.iter().zip(widths.iter()).enumerate() {
        let label = sound_category_label(category);
        let w = raw_w * scale;
        let rect = Rect::new(seg_x, y + SEG_PAD, w, seg_inner_h);
        let part = SettingsPart::SoundCategory(idx);
        parts.push((rect, part));
        pills.push(SoundCategoryPill {
            rect,
            label,
            active: app.settings.sound.category == category,
            part,
        });
        seg_x = rect.right() + seg_gap;
    }
    let categories = SoundCategoryTrack {
        rect: track_rect,
        pills,
    };
    y = track_rect.bottom() + CARD_GAP;

    // 3. 分组与音效包卡片列表（已安装在前、在线市场在后）
    let cards = app.sound_cards();
    let installed_count = cards.iter().take_while(|c| c.installed).count();
    let market_count = cards.len().saturating_sub(installed_count);
    let mut headings = Vec::new();
    let mut items = Vec::with_capacity(cards.len());

    if cards.is_empty() {
        let empty_rect = Rect::new(x, y, card_w, 58.0);
        y = empty_rect.bottom() + CARD_GAP;
        let content_h = (y - start_y) - CARD_GAP + SETTINGS_BOTTOM;
        return SoundLayout {
            overview,
            categories,
            headings,
            items,
            empty_card: Some(empty_rect),
            content_h,
            body,
            parts,
        };
    }

    for (idx, card) in cards.into_iter().enumerate() {
        if idx == 0 && installed_count > 0 {
            let text = format!(
                "{} · {installed_count}",
                t!("settings-sound-section-installed")
            );
            let rect = Rect::new(x + 4.0, y, card_w - 8.0, SECTION_H);
            headings.push(SoundSectionHeading { rect, text });
            y = rect.bottom() + 6.0;
        } else if idx == installed_count && market_count > 0 {
            if installed_count > 0 {
                y += 4.0;
            }
            let text = format!(
                "{} · {market_count}",
                t!("settings-sound-section-marketplace")
            );
            let rect = Rect::new(x + 4.0, y, card_w - 8.0, SECTION_H);
            headings.push(SoundSectionHeading { rect, text });
            y = rect.bottom() + 6.0;
        }

        let mut card_buttons = Vec::new();
        let mut right_edge = x + card_w - CARD_PAD_X;
        let btn_y = y + CARD_PAD_Y - 2.0;

        if card.can_remove {
            let rm_rect = Rect::new(right_edge - ACTION_BTN_H, btn_y, ACTION_BTN_H, ACTION_BTN_H);
            let part = SettingsPart::SoundRemove(idx);
            parts.push((rm_rect, part));
            card_buttons.push(SoundCardButton {
                rect: rm_rect,
                label: "",
                part,
                kind: SoundCardButtonKind::Remove,
                enabled: true,
            });
            right_edge = rm_rect.x - BTN_GAP;
        }

        let primary_label = if card.active {
            t!("settings-sound-in-use")
        } else if card.installed {
            t!("settings-sound-use-btn")
        } else if card.downloading {
            t!("settings-sound-downloading")
        } else {
            t!("settings-sound-download-btn")
        };
        let primary_extra = if card.active || (!card.installed && !card.downloading) {
            34.0
        } else {
            20.0
        };
        let primary_w = measure(FontKind::Ui, small_size, primary_label) + primary_extra;
        let primary_rect = Rect::new(right_edge - primary_w, btn_y, primary_w, ACTION_BTN_H);
        let primary_part = SettingsPart::SoundPrimary(idx);
        if !card.active && !card.downloading {
            parts.push((primary_rect, primary_part));
        }
        card_buttons.push(SoundCardButton {
            rect: primary_rect,
            label: primary_label,
            part: primary_part,
            kind: SoundCardButtonKind::Primary {
                active: card.active,
                installed: card.installed,
                downloading: card.downloading,
            },
            enabled: !card.active && !card.downloading,
        });
        right_edge = primary_rect.x - BTN_GAP;

        let preview_label = if card.previewing {
            t!("settings-sound-previewing")
        } else if card.playing {
            t!("settings-sound-playing")
        } else {
            t!("settings-sound-preview-btn")
        };
        let preview_extra = if card.previewing { 20.0 } else { 32.0 };
        let preview_w = measure(FontKind::Ui, small_size, preview_label) + preview_extra;
        let preview_rect = Rect::new(right_edge - preview_w, btn_y, preview_w, ACTION_BTN_H);
        let preview_part = SettingsPart::SoundPreview(idx);
        if !card.previewing {
            parts.push((preview_rect, preview_part));
        }
        card_buttons.push(SoundCardButton {
            rect: preview_rect,
            label: preview_label,
            part: preview_part,
            kind: SoundCardButtonKind::Preview {
                playing: card.playing,
                loading: card.previewing,
            },
            enabled: !card.previewing,
        });

        let title_max_w = (preview_rect.x - x - CARD_PAD_X - 10.0).max(60.0);

        let desc_top = y + CARD_PAD_Y + 26.0;
        let desc_lines: Vec<String> = wrap_text(&card.description, inner_w, |s| {
            measure(FontKind::Ui, small_size, s)
        })
        .into_iter()
        .map(str::to_owned)
        .collect();
        let footer_top = desc_top + (desc_lines.len().max(1) as f32) * SETTINGS_DESC_LINE + 7.0;

        let cat_w = measure(FontKind::Ui, small_size, card.category_label) + 12.0;
        let cat_rect = Rect::new(x + CARD_PAD_X, footer_top, cat_w, META_PILL_H);
        let size_w = measure(FontKind::Ui, small_size, &card.size_label) + 12.0;
        let size_rect = Rect::new(cat_rect.right() + 6.0, footer_top, size_w, META_PILL_H);
        let license_x = size_rect.right() + 8.0;
        let license_max_w = (x + card_w - CARD_PAD_X - license_x).max(0.0);

        let card_h = (footer_top + META_PILL_H - y) + CARD_PAD_Y;
        let card_rect = Rect::new(x, y, card_w, card_h);
        let body_part = if card.installed && !card.active {
            parts.push((card_rect, primary_part));
            Some(primary_part)
        } else {
            None
        };

        items.push(SoundItemCard {
            rect: card_rect,
            title: card.title,
            title_max_w,
            category_badge: (card.category_label, cat_rect),
            size_badge: (card.size_label, size_rect),
            footer_top,
            license_x,
            license_max_w,
            license: card.license,
            license_is_error: card.has_error,
            active: card.active,
            installed: card.installed,
            body_part,
            desc_lines,
            desc_top,
            buttons: card_buttons,
        });
        y += card_h + CARD_GAP;
    }

    let content_h = (y - start_y) - CARD_GAP + SETTINGS_BOTTOM;
    SoundLayout {
        overview,
        categories,
        headings,
        items,
        empty_card: None,
        content_h,
        body,
        parts,
    }
}
