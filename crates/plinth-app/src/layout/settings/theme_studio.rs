//! 「主题工作室」二级页面的几何布局、吸顶解剖预览、对齐控件栅格与内联拾色器。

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

const PREVIEW_H: f32 = 148.0;
const BAR_H: f32 = 28.0;
const ROW_H: f32 = 46.0;
const COMPACT_ROW_H: f32 = 38.0;
const PICKER_H: f32 = 172.0;
const GRID_CARD_H: f32 = 46.0;
const CONTROL_W: f32 = 196.0;
const SWATCH_BTN_W: f32 = 28.0;
const CONTROL_GAP: f32 = 6.0;
const RESET_SLOT_W: f32 = 24.0;
const RESET_GAP: f32 = 6.0;

/// 内联交互式拾色器的完整区域几何。
#[derive(Debug, Clone, PartialEq)]
pub struct ColorPickerLayout {
    pub field: ThemeStudioField,
    pub row: Rect,
    pub card: Rect,
    pub sv_rect: Rect,
    pub hue_rect: Rect,
    pub alpha_rect: Rect,
    pub semantic_rects: Vec<(usize, Rect, &'static str)>,
    pub swatch_rects: Vec<(usize, Rect, Color)>,
    pub close_rect: Rect,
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
    ColorPicker(ColorPickerLayout),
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
        sync_btn: Rect,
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
    pub preview_card: Rect,
    pub action_buttons: Vec<(ThemeStudioPart, Rect, String, bool)>,
    pub tab_track: Rect,
    pub tab_rects: Vec<(ThemeStudioTab, Rect)>,
    pub field_error_rect: Option<Rect>,
    pub sticky_divider: Option<Rect>,
    pub headings: Vec<(Rect, String)>,
    pub cards: Vec<Rect>,
    pub separators: Vec<Rect>,
    pub rows: Vec<StudioRow>,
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

        // 1. 顶部吸顶双栏解剖预览卡片（固定位置，不随内容滚动）
        let mut sy = body.y + 4.0;
        let preview_card = Rect::new(x, sy, group_w, PREVIEW_H);
        sy += PREVIEW_H + 10.0;

        // 2. 顶部吸顶动作条（随机 / 保存 / 还原 / 极性 / 在编辑器打开）
        let mut action_buttons = Vec::new();
        let mut cx = x;
        let mut push_btn = |part: ThemeStudioPart, label: &str, primary: bool| {
            let w = (measure(super::SettingsMeasure::SmallText(label)) + 18.0).max(52.0);
            if cx + w > x + group_w && cx > x {
                return;
            }
            action_buttons.push((part, Rect::new(cx, sy, w, BAR_H), label.to_owned(), primary));
            cx += w + 6.0;
        };
        push_btn(
            ThemeStudioPart::Shuffle,
            t!("settings-theme-mix-shuffle"),
            false,
        );
        if !cfg!(target_arch = "wasm32") {
            push_btn(ThemeStudioPart::Save, t!("settings-studio-save"), true);
        }
        push_btn(
            ThemeStudioPart::Reset,
            t!("settings-theme-mix-reset"),
            false,
        );
        let pol_label = if studio.draft.dark {
            t!("settings-theme-dark")
        } else {
            t!("settings-theme-light")
        };
        push_btn(ThemeStudioPart::TogglePolarity, pol_label, false);
        if !cfg!(target_arch = "wasm32") {
            push_btn(
                ThemeStudioPart::OpenInEditor,
                t!("settings-studio-open-editor"),
                false,
            );
        }
        sy += BAR_H + 10.0;

        // 3. 六分页分段条
        let tab_track = Rect::new(x, sy, group_w, SETTINGS_CONTROL_H);
        let inner = tab_track.inset(2.0, 2.0);
        let tab_w = inner.w / ThemeStudioTab::ALL.len() as f32;
        let mut tab_rects = Vec::with_capacity(ThemeStudioTab::ALL.len());
        for (i, &tab) in ThemeStudioTab::ALL.iter().enumerate() {
            tab_rects.push((
                tab,
                Rect::new(inner.x + i as f32 * tab_w, inner.y, tab_w, inner.h),
            ));
        }
        sy += SETTINGS_CONTROL_H + 8.0;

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

        let content_h = (y + drawn - scroll_body.y + SETTINGS_BOTTOM).max(0.0);
        Self {
            full_body: body,
            scroll_body,
            preview_card,
            action_buttons,
            tab_track,
            tab_rects,
            field_error_rect,
            sticky_divider,
            headings,
            cards,
            separators,
            rows,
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

    /// 根据当前正在点击或拖动的颜色通道，返回拾色器内该通道的几何矩形。
    pub fn picker_channel_rect(&self, channel: StudioColorChannel) -> Option<Rect> {
        self.rows.iter().find_map(|row| match row {
            StudioRow::ColorPicker(cp) => Some(match channel {
                StudioColorChannel::Sv => cp.sv_rect,
                StudioColorChannel::Hue => cp.hue_rect,
                StudioColorChannel::Alpha => cp.alpha_rect,
            }),
            _ => None,
        })
    }

    pub fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        if !self.full_body.contains(x, y) {
            return None;
        }
        // 1. 优先命中顶部吸顶栏，避免滚动到下方的值区透过吸顶区抢事件。
        for (part, rect, _, _) in &self.action_buttons {
            if rect.contains(x, y) {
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
                    row,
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
                    if row.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::RowSpot(*field)));
                    }
                }
                StudioRow::ColorPicker(cp) => {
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
                            return Some(SettingsPart::ThemeStudio(
                                ThemeStudioPart::PickerSemantic(*idx),
                            ));
                        }
                    }
                    for (idx, rect, _) in &cp.swatch_rects {
                        if rect.contains(x, y) {
                            return Some(SettingsPart::ThemeStudio(ThemeStudioPart::PickerSwatch(
                                *idx,
                            )));
                        }
                    }
                }
                StudioRow::TextField {
                    field,
                    row,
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
                    if row.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::RowSpot(*field)));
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
                    row,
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
                    if row.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::MetricRow(
                            *metric,
                        )));
                    }
                }
                StudioRow::Choice {
                    choice,
                    row,
                    button,
                    ..
                } => {
                    if button.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::ChoiceCycle(
                            *choice,
                        )));
                    }
                    if row.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::ChoiceRow(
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
                    if sync_btn.contains(x, y) {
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

        if let Some(cp_state) = self.studio.color_picker
            && cp_state.field == field
        {
            self.push_color_picker_drawer(cp_state, swatch);
        }
    }

    fn push_color_picker_drawer(&mut self, state: ColorPickerState, current_color: Color) {
        let row = Rect::new(self.x, *self.y, self.group_w, PICKER_H);
        let card = row.inset(SETTINGS_INSET, 6.0);
        let pad = 10.0;
        let inner = card.inset(pad, pad);

        // 左列：2D SV 调色盘
        let sv_w = (inner.w * 0.44).clamp(130.0, 210.0);
        let sv_h = inner.h;
        let sv_rect = Rect::new(inner.x, inner.y, sv_w, sv_h);

        // 右列：关闭按钮、色相条、透明度条、语义 $var 标签、12 个推荐色卡
        let rx = sv_rect.right() + 12.0;
        let rw = (inner.right() - rx).max(80.0);
        let close_rect = Rect::new(inner.right() - 22.0, inner.y - 2.0, 22.0, 22.0);
        let bar_w = (rw - 28.0).max(60.0);
        let hue_rect = Rect::new(rx, inner.y + 2.0, bar_w, 16.0);
        let alpha_rect = Rect::new(rx, hue_rect.bottom() + 8.0, bar_w, 16.0);

        let sem_y = alpha_rect.bottom() + 10.0;
        let mut sx = rx;
        let mut semantic_rects = Vec::with_capacity(SEMANTIC_VARS.len());
        for (i, &(_, zh_label, en_label)) in SEMANTIC_VARS.iter().enumerate() {
            let label = if self.zh { zh_label } else { en_label };
            let chip_w = (self.measure_small(label) + 12.0).max(46.0);
            if sx + chip_w > inner.right() && sx > rx {
                break;
            }
            semantic_rects.push((i, Rect::new(sx, sem_y, chip_w, 22.0), label));
            sx += chip_w + 4.0;
        }

        let sw_y = sem_y + 30.0;
        let sw_size = 18.0;
        let sw_gap = 6.0;
        let mut swatch_rects = Vec::new();
        for (i, &rgb) in curated_swatches(self.studio.draft.dark).iter().enumerate() {
            let x = rx + i as f32 * (sw_size + sw_gap);
            if x + sw_size > inner.right() {
                break;
            }
            swatch_rects.push((
                i,
                Rect::new(x, sw_y, sw_size, sw_size),
                plinth_theme::Rgba::hex(rgb),
            ));
        }

        self.rows.push(StudioRow::ColorPicker(ColorPickerLayout {
            field: state.field,
            row,
            card,
            sv_rect,
            hue_rect,
            alpha_rect,
            semantic_rects,
            swatch_rects,
            close_rect,
            state,
            current_color,
        }));
        *self.y += PICKER_H;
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
