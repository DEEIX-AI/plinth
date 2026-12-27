//! 「主题工作室」二级页面的几何布局、极性分段顶栏、对齐控件栅格与悬浮拾色器弹窗。

mod tabs;

use std::sync::Arc;

use plinth_i18n::t;
use plinth_render::{Color, Rect};
use plinth_theme::{StylePresetId, Theme, ThemeDimension};

use super::*;
use crate::app::settings::theme_studio::meta::{SEMANTIC_VARS, curated_swatches, field_meta};
use crate::app::settings::theme_studio::{
    ColorPickerState, StudioColorChannel, ThemeStudioChoice, ThemeStudioField, ThemeStudioMetric,
    ThemeStudioPart, ThemeStudioSection, ThemeStudioState, ThemeStudioTab,
};

const BAR_H: f32 = 28.0;
const ROW_H: f32 = 46.0;
const COMPACT_ROW_H: f32 = 38.0;
const POPOVER_W: f32 = 296.0;
const POPOVER_H: f32 = 264.0;
const GRID_CARD_H: f32 = 46.0;
const CONTROL_W: f32 = 196.0;
const SWATCH_BTN_W: f32 = 28.0;
const CONTROL_GAP: f32 = 6.0;
const RESET_SLOT_W: f32 = 24.0;
const RESET_GAP: f32 = 6.0;

/// 悬浮交互式拾色器的完整区域几何。
#[derive(Debug, Clone, PartialEq)]
pub struct ColorPickerLayout {
    pub field: ThemeStudioField,
    pub card: Rect,
    pub header_rect: Rect,
    pub preview_rect: Rect,
    pub sv_rect: Rect,
    pub hue_rect: Rect,
    pub alpha_rect: Rect,
    pub semantic_rects: Vec<(usize, Rect, &'static str)>,
    pub swatch_rects: Vec<(usize, Rect, Color)>,
    pub close_rect: Rect,
    pub value_label: String,
    pub state: ColorPickerState,
    pub current_color: Color,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StudioRow {
    Layer {
        dim: ThemeDimension,
        row: Rect,
        lock: Rect,
        reroll: Rect,
        title: String,
        summary: String,
        locked: bool,
    },
    BuiltinGrid {
        items: Vec<(usize, Rect, String, Color, Color, bool)>,
    },
    StyleGrid {
        items: Vec<(StylePresetId, Rect, String, String, bool)>,
    },
    SectionToggle {
        section: ThemeStudioSection,
        row: Rect,
        label: String,
        count: String,
        expanded: bool,
    },
    HeadingBar {
        rects: Vec<(usize, Rect, String)>,
    },
    ColorField {
        field: ThemeStudioField,
        row: Rect,
        swatch_rect: Rect,
        field_rect: Rect,
        reset_rect: Option<Rect>,
        swatch: Color,
        picker_open: bool,
        title: String,
        desc: String,
        value: String,
        placeholder: String,
        is_custom: bool,
    },
    TextField {
        field: ThemeStudioField,
        row: Rect,
        field_rect: Rect,
        reset_rect: Option<Rect>,
        title: String,
        desc: String,
        value: String,
        placeholder: String,
        is_custom: bool,
    },
    FontLink {
        slot: usize,
        field: ThemeStudioField,
        row: Rect,
        chevron_rect: Rect,
        reset_rect: Option<Rect>,
        title: String,
        desc: String,
        value: String,
        placeholder: String,
        is_custom: bool,
    },
    Stepper {
        metric: ThemeStudioMetric,
        row: Rect,
        track: Rect,
        minus: Rect,
        plus: Rect,
        label: String,
        value: String,
    },
    Choice {
        choice: ThemeStudioChoice,
        row: Rect,
        button: Rect,
        label: String,
        value: String,
    },
    Source {
        apply_btn: Rect,
        sync_btn: Option<Rect>,
        open_btn: Option<Rect>,
        editor_card: Rect,
        editor_rect: Rect,
        diag_rect: Option<Rect>,
    },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThemeStudioLayout {
    pub full_body: Rect,
    pub scroll_body: Rect,
    pub polarity_track: Rect,
    pub polarity_rects: [(bool, Rect); 2],
    /// `(part, rect, label, primary, enabled)`
    pub action_buttons: Vec<(ThemeStudioPart, Rect, String, bool, bool)>,
    pub tab_track: Rect,
    pub tab_rects: Vec<(ThemeStudioTab, Rect)>,
    pub field_error_rect: Option<Rect>,
    pub sticky_divider: Option<Rect>,
    pub headings: Vec<(Rect, String)>,
    pub cards: Vec<Rect>,
    pub separators: Vec<Rect>,
    pub rows: Vec<StudioRow>,
    pub color_picker: Option<ColorPickerLayout>,
    pub content_h: f32,
}

impl ThemeStudioLayout {
    pub(crate) fn compute(
        body: Rect,
        studio: &ThemeStudioState,
        active_theme: &Arc<Theme>,
        scroll: f32,
        measure: &mut dyn FnMut(super::SettingsMeasure<'_>) -> f32,
    ) -> Self {
        let zh = plinth_i18n::locale() == plinth_i18n::Locale::ZhCn;
        let x = body.x + SETTINGS_PAD;
        let group_w = (body.w - SETTINGS_PAD * 2.0).max(0.0);
        let resolved = studio.preview_theme.as_ref().unwrap_or(active_theme);

        // 1. 顶部吸顶操作行：左侧 [浅色 | 深色] 分段切换，右侧 [随机] [还原] [保存主题]
        let mut sy = body.y + 4.0;
        let light_lbl = t!("settings-theme-light");
        let dark_lbl = t!("settings-theme-dark");
        let seg_w = (measure(super::SettingsMeasure::SmallText(light_lbl))
            .max(measure(super::SettingsMeasure::SmallText(dark_lbl)))
            + 24.0)
            .clamp(54.0, 74.0);
        let polarity_track = Rect::new(x, sy, seg_w * 2.0 + segment_gaps(2), SETTINGS_CONTROL_H);
        let mut slot = place_segment(polarity_track);
        let polarity_rects = [false, true].map(|dark| (dark, slot(seg_w)));

        let can_reset = studio.source_dirty || studio.draft != studio.baseline;
        let mut specs = Vec::new();
        if !studio.source_copy {
            specs.push((
                ThemeStudioPart::Shuffle,
                t!("settings-theme-mix-shuffle"),
                false,
                true,
            ));
        }
        specs.push((
            ThemeStudioPart::Reset,
            t!("settings-theme-mix-reset"),
            false,
            can_reset,
        ));
        if !cfg!(target_arch = "wasm32") {
            specs.push((
                ThemeStudioPart::Save,
                if studio.source_copy {
                    t!("settings-theme-copy-save")
                } else {
                    t!("settings-studio-save")
                },
                true,
                true,
            ));
        }

        let mut action_buttons = Vec::new();
        let mut rx = x + group_w;
        let min_x = polarity_track.right() + 8.0;
        for (part, label, primary, enabled) in specs.into_iter().rev() {
            let w = (measure(super::SettingsMeasure::SmallText(label)) + 20.0).max(56.0);
            if rx - w < min_x && !action_buttons.is_empty() {
                break;
            }
            let bx = (rx - w).max(min_x);
            action_buttons.push((
                part,
                Rect::new(bx, sy, w, BAR_H),
                label.to_owned(),
                primary,
                enabled,
            ));
            rx = bx - 6.0;
        }
        action_buttons.reverse();
        sy += SETTINGS_CONTROL_H + 8.0;

        // 2. 六分页分段条
        let tab_track = Rect::new(x, sy, group_w, SETTINGS_CONTROL_H);
        let tab_rects = if studio.source_copy {
            Vec::new()
        } else {
            sy += SETTINGS_CONTROL_H + 8.0;
            ThemeStudioTab::ALL
                .into_iter()
                .zip(equal_segments(tab_track, ThemeStudioTab::ALL.len()))
                .collect()
        };

        let mut field_error_rect = None;
        if studio.field_error.is_some() {
            field_error_rect = Some(Rect::new(x + 2.0, sy, group_w - 4.0, 18.0));
            sy += 20.0;
        }

        let scroll_body = Rect::new(body.x, sy, body.w, (body.bottom() - sy).max(0.0));
        let sticky_divider = (scroll > 2.0).then(|| Rect::new(body.x, sy, body.w, 1.0));
        let drawn = super::super::drawn_scroll(scroll);
        let mut y = scroll_body.y + 6.0 - drawn;

        let mut headings = Vec::new();
        let mut cards = Vec::new();
        let mut separators = Vec::new();
        let mut rows = Vec::new();

        let mut builder = SectionBuilder {
            x,
            group_w,
            y: &mut y,
            headings: &mut headings,
            cards: &mut cards,
            separators: &mut separators,
            rows: &mut rows,
            studio,
            resolved,
            zh,
            picker_anchor: None,
            measure,
        };

        match studio.tab {
            ThemeStudioTab::Recipes => builder.build_recipes(),
            ThemeStudioTab::Interface => builder.build_interface(),
            ThemeStudioTab::Colors => builder.build_colors(),
            ThemeStudioTab::Typography => builder.build_typography(),
            ThemeStudioTab::Elements => builder.build_elements(),
            ThemeStudioTab::Source => builder.build_source(scroll_body.bottom()),
        }

        let color_picker = if let (Some(cp_state), Some((swatch_rect, field_rect, current_color))) =
            (studio.color_picker, builder.picker_anchor)
            && swatch_rect.bottom() >= scroll_body.y
            && swatch_rect.y <= scroll_body.bottom()
        {
            Some(build_floating_picker(
                FloatingPickerAnchor {
                    body,
                    x,
                    group_w,
                    swatch_rect,
                    field_rect,
                },
                FloatingPickerContent {
                    state: cp_state,
                    current_color,
                    value_label: studio.field_effective(cp_state.field, resolved),
                    dark: studio.draft.dark,
                    zh,
                },
                builder.measure,
            ))
        } else {
            None
        };

        let content_h = (y + drawn - scroll_body.y + SETTINGS_BOTTOM).max(0.0);
        Self {
            full_body: body,
            scroll_body,
            polarity_track,
            polarity_rects,
            action_buttons,
            tab_track,
            tab_rects,
            field_error_rect,
            sticky_divider,
            headings,
            cards,
            separators,
            rows,
            color_picker,
            content_h,
        }
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_h - self.scroll_body.h).max(0.0)
    }

    pub fn source_editor_rect(&self) -> Option<Rect> {
        self.rows.iter().find_map(|row| match row {
            StudioRow::Source { editor_rect, .. } => Some(*editor_rect),
            _ => None,
        })
    }

    /// 根据当前正在点击或拖动的颜色通道，返回悬浮拾色器内该通道的几何矩形。
    pub fn picker_channel_rect(&self, channel: StudioColorChannel) -> Option<Rect> {
        self.color_picker.as_ref().map(|cp| match channel {
            StudioColorChannel::Sv => cp.sv_rect,
            StudioColorChannel::Hue => cp.hue_rect,
            StudioColorChannel::Alpha => cp.alpha_rect,
        })
    }

    pub fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        // 1. 最高层级：悬浮拾色器弹窗优先拦截卡片内一切事件。
        if let Some(cp) = &self.color_picker
            && cp.card.contains(x, y)
        {
            if cp.close_rect.contains(x, y) {
                return Some(SettingsPart::ThemeStudio(ThemeStudioPart::PickerClose));
            }
            if cp.sv_rect.contains(x, y) {
                return Some(SettingsPart::ThemeStudio(ThemeStudioPart::PickerSv));
            }
            if cp.hue_rect.contains(x, y) {
                return Some(SettingsPart::ThemeStudio(ThemeStudioPart::PickerHue));
            }
            if cp.alpha_rect.contains(x, y) {
                return Some(SettingsPart::ThemeStudio(ThemeStudioPart::PickerAlpha));
            }
            for (idx, rect, _) in &cp.semantic_rects {
                if rect.contains(x, y) {
                    return Some(SettingsPart::ThemeStudio(ThemeStudioPart::PickerSemantic(
                        *idx,
                    )));
                }
            }
            for (idx, rect, _) in &cp.swatch_rects {
                if rect.contains(x, y) {
                    return Some(SettingsPart::ThemeStudio(ThemeStudioPart::PickerSwatch(
                        *idx,
                    )));
                }
            }
            return Some(SettingsPart::ThemeStudio(ThemeStudioPart::PickerBody));
        }

        if !self.full_body.contains(x, y) {
            return None;
        }
        // 2. 顶部吸顶栏（极性分段、操作按钮、6 分页）。
        for &(dark, rect) in &self.polarity_rects {
            if rect.contains(x, y) {
                return Some(SettingsPart::ThemeStudio(ThemeStudioPart::SetPolarity(
                    dark,
                )));
            }
        }
        for (part, rect, _, _, enabled) in &self.action_buttons {
            if *enabled && rect.contains(x, y) {
                return Some(SettingsPart::ThemeStudio(*part));
            }
        }
        for &(tab, rect) in &self.tab_rects {
            if rect.contains(x, y) {
                return Some(SettingsPart::ThemeStudio(ThemeStudioPart::Tab(tab)));
            }
        }
        if !self.scroll_body.contains(x, y) {
            return None;
        }

        // 2. 滚动内容区内的行命中检测。
        for row in &self.rows {
            match row {
                StudioRow::Layer {
                    dim, lock, reroll, ..
                } => {
                    if lock.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::ToggleLock(*dim)));
                    }
                    if reroll.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::RerollLayer(
                            *dim,
                        )));
                    }
                }
                StudioRow::BuiltinGrid { items } => {
                    for (idx, rect, _, _, _, _) in items {
                        if rect.contains(x, y) {
                            return Some(SettingsPart::ThemeStudio(
                                ThemeStudioPart::BuiltinPreset(*idx),
                            ));
                        }
                    }
                }
                StudioRow::StyleGrid { items } => {
                    for (id, rect, _, _, _) in items {
                        if rect.contains(x, y) {
                            return Some(SettingsPart::ThemeStudio(ThemeStudioPart::StylePreset(
                                *id,
                            )));
                        }
                    }
                }
                StudioRow::SectionToggle { section, row, .. } => {
                    if row.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::ToggleSection(
                            *section,
                        )));
                    }
                }
                StudioRow::HeadingBar { rects } => {
                    for (lvl, rect, _) in rects {
                        if rect.contains(x, y) {
                            return Some(SettingsPart::ThemeStudio(
                                ThemeStudioPart::SelectHeading(*lvl),
                            ));
                        }
                    }
                }
                StudioRow::ColorField {
                    field,
                    swatch_rect,
                    field_rect,
                    reset_rect,
                    ..
                } => {
                    if reset_rect.is_some_and(|r| r.contains(x, y)) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::FieldReset(
                            *field,
                        )));
                    }
                    if swatch_rect.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::SwatchToggle(
                            *field,
                        )));
                    }
                    if field_rect.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::FieldEdit(
                            *field,
                        )));
                    }
                }
                StudioRow::TextField {
                    field,
                    field_rect,
                    reset_rect,
                    ..
                } => {
                    if reset_rect.is_some_and(|r| r.contains(x, y)) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::FieldReset(
                            *field,
                        )));
                    }
                    if field_rect.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::FieldEdit(
                            *field,
                        )));
                    }
                }
                StudioRow::FontLink {
                    slot,
                    field,
                    row,
                    reset_rect,
                    ..
                } => {
                    if reset_rect.is_some_and(|r| r.contains(x, y)) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::FieldReset(
                            *field,
                        )));
                    }
                    if row.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::FontOpen(*slot)));
                    }
                }
                StudioRow::Stepper {
                    metric,
                    minus,
                    plus,
                    ..
                } => {
                    if minus.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::MetricStep(
                            *metric, -1,
                        )));
                    }
                    if plus.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::MetricStep(
                            *metric, 1,
                        )));
                    }
                }
                StudioRow::Choice { choice, button, .. } => {
                    if button.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::ChoiceCycle(
                            *choice,
                        )));
                    }
                }
                StudioRow::Source {
                    apply_btn,
                    sync_btn,
                    open_btn,
                    editor_rect,
                    ..
                } => {
                    if apply_btn.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::SourceApply));
                    }
                    if sync_btn.is_some_and(|r| r.contains(x, y)) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::SourceSync));
                    }
                    if open_btn.is_some_and(|r| r.contains(x, y)) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::OpenInEditor));
                    }
                    if editor_rect.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::SourceEditor));
                    }
                }
            }
        }
        None
    }
}

pub(super) struct SectionBuilder<'a> {
    pub(super) x: f32,
    pub(super) group_w: f32,
    pub(super) y: &'a mut f32,
    pub(super) headings: &'a mut Vec<(Rect, String)>,
    pub(super) cards: &'a mut Vec<Rect>,
    pub(super) separators: &'a mut Vec<Rect>,
    pub(super) rows: &'a mut Vec<StudioRow>,
    pub(super) studio: &'a ThemeStudioState,
    pub(super) resolved: &'a Theme,
    pub(super) zh: bool,
    pub(super) picker_anchor: Option<(Rect, Rect, Color)>,
    pub(super) measure: &'a mut dyn FnMut(super::SettingsMeasure<'_>) -> f32,
}

impl SectionBuilder<'_> {
    pub(super) fn measure_small(&mut self, text: &str) -> f32 {
        (self.measure)(super::SettingsMeasure::SmallText(text))
    }

    pub(super) fn heading(&mut self, title: &str) {
        self.headings.push((
            Rect::new(
                self.x + SETTINGS_INSET,
                *self.y,
                (self.group_w - SETTINGS_INSET).max(0.0),
                SETTINGS_TITLE,
            ),
            title.to_owned(),
        ));
        *self.y += SETTINGS_TITLE;
    }

    pub(super) fn card(&mut self, build: impl FnOnce(&mut Self, &mut usize)) {
        let top = *self.y;
        let mut count = 0usize;
        build(self, &mut count);
        if *self.y > top {
            self.cards
                .push(Rect::new(self.x, top, self.group_w, *self.y - top));
        }
        *self.y += SETTINGS_GROUP_GAP;
    }

    pub(super) fn sep(&mut self, count: &mut usize) {
        if *count > 0 {
            let inner = (self.group_w - SETTINGS_INSET * 2.0).max(0.0);
            self.separators
                .push(Rect::new(self.x + SETTINGS_INSET, *self.y, inner, 1.0));
        }
        *count += 1;
    }

    /// 所有控件右边界统一对齐到 `control_right`，右侧预留固定宽度给重置按钮槽位（有或无都不漂移）。
    fn aligned_control_bounds(&self, row: Rect) -> (f32, f32, Rect) {
        let reset_slot = Rect::new(
            row.right() - SETTINGS_INSET - RESET_SLOT_W,
            row.y + (row.h - RESET_SLOT_W) / 2.0,
            RESET_SLOT_W,
            RESET_SLOT_W,
        );
        let control_right = reset_slot.x - RESET_GAP;
        let max_cw = (control_right - (row.x + SETTINGS_INSET + 132.0)).max(110.0);
        let control_w = CONTROL_W.min(max_cw);
        (control_right, control_w, reset_slot)
    }

    pub(super) fn add_color_field(
        &mut self,
        count: &mut usize,
        field: ThemeStudioField,
        placeholder: &str,
        allow_reset: bool,
    ) {
        self.sep(count);
        let (title, desc) = field_meta(field, self.zh);
        let row = Rect::new(self.x, *self.y, self.group_w, ROW_H);
        let is_custom = self.studio.field_raw(field).is_some();
        let (control_right, control_w, reset_slot) = self.aligned_control_bounds(row);
        let reset_rect = (allow_reset && is_custom).then_some(reset_slot);

        let control_left = control_right - control_w;
        let cy = row.y + (ROW_H - SETTINGS_CONTROL_H) / 2.0;
        let swatch_rect = Rect::new(control_left, cy, SWATCH_BTN_W, SETTINGS_CONTROL_H);
        let field_x = swatch_rect.right() + CONTROL_GAP;
        let field_rect = Rect::new(
            field_x,
            cy,
            (control_right - field_x).max(60.0),
            SETTINGS_CONTROL_H,
        );
        let swatch = self
            .studio
            .field_swatch(field, self.resolved)
            .unwrap_or_else(|| {
                self.resolved
                    .variant(self.studio.draft.dark)
                    .map_or(plinth_theme::Rgba::hex(0x888888), |v| v.palette.border)
            });
        let value = self.studio.field_effective(field, self.resolved);
        let picker_open = self.studio.color_picker.is_some_and(|cp| cp.field == field);

        self.rows.push(StudioRow::ColorField {
            field,
            row,
            swatch_rect,
            field_rect,
            reset_rect,
            swatch,
            picker_open,
            title: title.to_owned(),
            desc: desc.to_owned(),
            value,
            placeholder: placeholder.to_owned(),
            is_custom,
        });
        *self.y += ROW_H;

        if picker_open {
            self.picker_anchor = Some((swatch_rect, field_rect, swatch));
        }
    }

    pub(super) fn add_text_field(
        &mut self,
        count: &mut usize,
        field: ThemeStudioField,
        placeholder: &str,
        allow_reset: bool,
    ) {
        self.sep(count);
        let (title, desc) = field_meta(field, self.zh);
        let row = Rect::new(self.x, *self.y, self.group_w, ROW_H);
        let is_custom = self.studio.field_raw(field).is_some();
        let (control_right, control_w, reset_slot) = self.aligned_control_bounds(row);
        let reset_rect = (allow_reset && is_custom).then_some(reset_slot);
        let field_rect = Rect::new(
            control_right - control_w,
            row.y + (ROW_H - SETTINGS_CONTROL_H) / 2.0,
            control_w,
            SETTINGS_CONTROL_H,
        );
        let value = self.studio.field_effective(field, self.resolved);
        self.rows.push(StudioRow::TextField {
            field,
            row,
            field_rect,
            reset_rect,
            title: title.to_owned(),
            desc: desc.to_owned(),
            value,
            placeholder: placeholder.to_owned(),
            is_custom,
        });
        *self.y += ROW_H;
    }

    pub(super) fn add_font_link(
        &mut self,
        count: &mut usize,
        slot: usize,
        title: &str,
        desc: &str,
        placeholder: &str,
    ) {
        self.sep(count);
        let field = ThemeStudioField::FontSlot(slot);
        let row = Rect::new(self.x, *self.y, self.group_w, ROW_H);
        let is_custom = self.studio.field_raw(field).is_some();
        let (control_right, _, reset_slot) = self.aligned_control_bounds(row);
        let reset_rect = is_custom.then_some(reset_slot);
        let chevron_rect = Rect::new(
            control_right - 16.0,
            row.y + (ROW_H - 16.0) / 2.0,
            16.0,
            16.0,
        );
        let value = self.studio.field_raw(field).unwrap_or_default();
        self.rows.push(StudioRow::FontLink {
            slot,
            field,
            row,
            chevron_rect,
            reset_rect,
            title: title.to_owned(),
            desc: desc.to_owned(),
            value,
            placeholder: placeholder.to_owned(),
            is_custom,
        });
        *self.y += ROW_H;
    }

    pub(super) fn add_stepper(
        &mut self,
        count: &mut usize,
        metric: ThemeStudioMetric,
        label: &str,
        value: String,
    ) {
        self.sep(count);
        let row = Rect::new(self.x, *self.y, self.group_w, COMPACT_ROW_H);
        let (control_right, control_w, _) = self.aligned_control_bounds(row);
        let track = Rect::new(
            control_right - control_w,
            row.y + (COMPACT_ROW_H - SETTINGS_CONTROL_H) / 2.0,
            control_w,
            SETTINGS_CONTROL_H,
        );
        let minus = Rect::new(track.x, track.y, 34.0, track.h);
        let plus = Rect::new(track.right() - 34.0, track.y, 34.0, track.h);
        self.rows.push(StudioRow::Stepper {
            metric,
            row,
            track,
            minus,
            plus,
            label: label.to_owned(),
            value,
        });
        *self.y += COMPACT_ROW_H;
    }

    pub(super) fn add_choice(
        &mut self,
        count: &mut usize,
        choice: ThemeStudioChoice,
        label: &str,
        value: String,
    ) {
        self.sep(count);
        let row = Rect::new(self.x, *self.y, self.group_w, COMPACT_ROW_H);
        let (control_right, control_w, _) = self.aligned_control_bounds(row);
        let button = Rect::new(
            control_right - control_w,
            row.y + (COMPACT_ROW_H - SETTINGS_CONTROL_H) / 2.0,
            control_w,
            SETTINGS_CONTROL_H,
        );
        self.rows.push(StudioRow::Choice {
            choice,
            row,
            button,
            label: label.to_owned(),
            value,
        });
        *self.y += COMPACT_ROW_H;
    }

    pub(super) fn section_toggle_row(
        &mut self,
        section: ThemeStudioSection,
        label: &str,
        count_text: String,
    ) {
        let expanded = self.studio.is_section_expanded(section);
        let card_top = *self.y;
        let row = Rect::new(self.x, card_top, self.group_w, COMPACT_ROW_H);
        self.rows.push(StudioRow::SectionToggle {
            section,
            row,
            label: label.to_owned(),
            count: count_text,
            expanded,
        });
        *self.y += COMPACT_ROW_H;
    }
}

struct FloatingPickerAnchor {
    body: Rect,
    x: f32,
    group_w: f32,
    swatch_rect: Rect,
    field_rect: Rect,
}

struct FloatingPickerContent {
    state: ColorPickerState,
    current_color: Color,
    value_label: String,
    dark: bool,
    zh: bool,
}

/// 构造悬浮交互式拾色器浮层，优先在锚点下方展开，底部空间不足时自动向上翻转并保持在卡片安全边距内。
fn build_floating_picker(
    anchor: FloatingPickerAnchor,
    content: FloatingPickerContent,
    measure: &mut dyn FnMut(super::SettingsMeasure<'_>) -> f32,
) -> ColorPickerLayout {
    let FloatingPickerAnchor {
        body,
        x,
        group_w,
        swatch_rect,
        field_rect,
    } = anchor;
    let FloatingPickerContent {
        state,
        current_color,
        value_label,
        dark,
        zh,
    } = content;
    let card_w = POPOVER_W.min(group_w);
    let card_h = POPOVER_H.min((body.h - 12.0).max(220.0));
    let px = (field_rect.right() - card_w).clamp(x, (x + group_w - card_w).max(x));

    let below_y = swatch_rect.bottom() + 6.0;
    let above_y = swatch_rect.y - 6.0 - card_h;
    let py = if below_y + card_h <= body.bottom() - 8.0 {
        below_y
    } else if above_y >= body.y + 4.0 {
        above_y
    } else {
        below_y.clamp(
            body.y + 4.0,
            (body.bottom() - card_h - 8.0).max(body.y + 4.0),
        )
    };

    let card = Rect::new(px, py, card_w, card_h);
    let inner = card.inset(12.0, 12.0);

    let header_rect = Rect::new(inner.x, inner.y, inner.w, 20.0);
    let preview_rect = Rect::new(inner.x, inner.y + 1.0, 18.0, 18.0);
    let close_rect = Rect::new(inner.right() - 20.0, inner.y, 20.0, 20.0);

    let sv_y = header_rect.bottom() + 8.0;
    let hue_h = 14.0;
    let alpha_h = 14.0;
    let sem_h = 22.0;
    let sw_size = 18.0;
    let bottom_needed = 10.0 + hue_h + 8.0 + alpha_h + 10.0 + sem_h + 8.0 + sw_size;
    let sv_h = (inner.bottom() - sv_y - bottom_needed).clamp(76.0, 132.0);
    let sv_rect = Rect::new(inner.x, sv_y, inner.w, sv_h);

    let hue_rect = Rect::new(inner.x, sv_rect.bottom() + 10.0, inner.w, hue_h);
    let alpha_rect = Rect::new(inner.x, hue_rect.bottom() + 8.0, inner.w, alpha_h);

    let sem_y = alpha_rect.bottom() + 10.0;
    let mut sx = inner.x;
    let mut semantic_rects = Vec::with_capacity(SEMANTIC_VARS.len());
    for (i, &(_, zh_label, en_label)) in SEMANTIC_VARS.iter().enumerate() {
        let label = if zh { zh_label } else { en_label };
        let chip_w = (measure(super::SettingsMeasure::SmallText(label)) + 10.0).max(36.0);
        if sx + chip_w > inner.right() && sx > inner.x {
            break;
        }
        semantic_rects.push((i, Rect::new(sx, sem_y, chip_w, sem_h), label));
        sx += chip_w + 4.0;
    }

    let sw_y = sem_y + sem_h + 8.0;
    let sw_gap = 5.0;
    let mut swatch_rects = Vec::new();
    for (i, &rgb) in curated_swatches(dark).iter().enumerate() {
        let sx = inner.x + i as f32 * (sw_size + sw_gap);
        if sx + sw_size > inner.right() {
            break;
        }
        swatch_rects.push((
            i,
            Rect::new(sx, sw_y, sw_size, sw_size),
            plinth_theme::Rgba::hex(rgb),
        ));
    }

    ColorPickerLayout {
        field: state.field,
        card,
        header_rect,
        preview_rect,
        sv_rect,
        hue_rect,
        alpha_rect,
        semantic_rects,
        swatch_rects,
        close_rect,
        value_label,
        state,
        current_color,
    }
}
