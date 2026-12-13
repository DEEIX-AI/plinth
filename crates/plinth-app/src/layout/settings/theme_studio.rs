//! 「主题工作室」二级页面的几何布局、控件测量与点击命中检测。

use std::sync::Arc;

use plinth_i18n::t;
use plinth_render::{Color, Rect};
use plinth_theme::{
    CHROME_KEYS, CodeStyle, HeadingAlign, HeadingRule, LinkUnderline, ListBullet, QuoteStyle,
    STYLE_PRESETS, SYNTAX_KEYS, StylePresetId, TableStyle, Theme, ThemeDimension,
};

use super::*;
use crate::app::settings::theme_studio::{
    ThemeStudioChoice, ThemeStudioField, ThemeStudioMetric, ThemeStudioPart, ThemeStudioSection,
    ThemeStudioState, ThemeStudioTab, alert_labels, core_palette_fields, font_slot_labels,
};

const PREVIEW_H: f32 = 112.0;
const BAR_H: f32 = 28.0;
const ROW_H: f32 = 38.0;
const GRID_CARD_H: f32 = 46.0;
const STEPPER_W: f32 = 136.0;
const FIELD_W: f32 = 186.0;
const RESET_W: f32 = 22.0;
const CYCLE_W: f32 = 44.0;
const CHOICE_W: f32 = 148.0;
const SWATCH_W: f32 = 18.0;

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
    Field {
        field: ThemeStudioField,
        row: Rect,
        field_rect: Rect,
        reset_rect: Option<Rect>,
        cycle_rect: Option<Rect>,
        swatch: Option<Color>,
        label: String,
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
    pub scroll_body: Rect,
    pub preview_card: Rect,
    pub action_buttons: Vec<(ThemeStudioPart, Rect, String, bool)>,
    pub tab_track: Rect,
    pub tab_rects: Vec<(ThemeStudioTab, Rect)>,
    pub headings: Vec<(Rect, String)>,
    pub cards: Vec<Rect>,
    pub separators: Vec<Rect>,
    pub rows: Vec<StudioRow>,
    pub field_error_rect: Option<Rect>,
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
        let drawn = super::super::drawn_scroll(scroll);
        let mut y = body.y + 4.0 - drawn;
        let resolved = studio.preview_theme.as_ref().unwrap_or(active_theme);

        // 1. 顶部实时微缩文档预览卡片
        let preview_card = Rect::new(x, y, group_w, PREVIEW_H);
        y += PREVIEW_H + 10.0;

        // 2. 顶部动作条（随机 / 保存 / 还原 / 极性 / 编辑器打开）
        let mut action_buttons = Vec::new();
        let mut cx = x;
        let mut push_btn = |part: ThemeStudioPart, label: &str, primary: bool| {
            let w = (measure(super::SettingsMeasure::SmallText(label)) + 18.0).max(52.0);
            if cx + w > x + group_w && cx > x {
                return;
            }
            action_buttons.push((part, Rect::new(cx, y, w, BAR_H), label.to_owned(), primary));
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
        y += BAR_H + 10.0;

        // 3. 五分页分段条
        let tab_track = Rect::new(x, y, group_w, SETTINGS_CONTROL_H);
        let inner = tab_track.inset(2.0, 2.0);
        let tab_w = inner.w / ThemeStudioTab::ALL.len() as f32;
        let mut tab_rects = Vec::with_capacity(ThemeStudioTab::ALL.len());
        for (i, &tab) in ThemeStudioTab::ALL.iter().enumerate() {
            tab_rects.push((
                tab,
                Rect::new(inner.x + i as f32 * tab_w, inner.y, tab_w, inner.h),
            ));
        }
        y += SETTINGS_CONTROL_H + 12.0;

        let mut field_error_rect = None;
        if studio.field_error.is_some() {
            field_error_rect = Some(Rect::new(x + 2.0, y - 4.0, group_w - 4.0, 18.0));
            y += 20.0;
        }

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
            ThemeStudioTab::Colors => builder.build_colors(),
            ThemeStudioTab::Typography => builder.build_typography(),
            ThemeStudioTab::Elements => builder.build_elements(),
            ThemeStudioTab::Source => builder.build_source(body.bottom()),
        }

        let content_h = (y + drawn - body.y + SETTINGS_BOTTOM).max(0.0);
        Self {
            scroll_body: body,
            preview_card,
            action_buttons,
            tab_track,
            tab_rects,
            headings,
            cards,
            separators,
            rows,
            field_error_rect,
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

    pub fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        if !self.scroll_body.contains(x, y) {
            return None;
        }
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
                StudioRow::Field {
                    field,
                    field_rect,
                    reset_rect,
                    cycle_rect,
                    ..
                } => {
                    if reset_rect.is_some_and(|r| r.contains(x, y)) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::FieldReset(
                            *field,
                        )));
                    }
                    if cycle_rect.is_some_and(|r| r.contains(x, y))
                        && let ThemeStudioField::FontSlot(slot) = *field
                    {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::FontCycle(slot)));
                    }
                    if field_rect.contains(x, y) {
                        return Some(SettingsPart::ThemeStudio(ThemeStudioPart::FieldEdit(
                            *field,
                        )));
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

struct SectionBuilder<'a> {
    x: f32,
    group_w: f32,
    y: &'a mut f32,
    headings: &'a mut Vec<(Rect, String)>,
    cards: &'a mut Vec<Rect>,
    separators: &'a mut Vec<Rect>,
    rows: &'a mut Vec<StudioRow>,
    studio: &'a ThemeStudioState,
    resolved: &'a Theme,
    zh: bool,
    measure: &'a mut dyn FnMut(super::SettingsMeasure<'_>) -> f32,
}

impl SectionBuilder<'_> {
    fn measure_small(&mut self, text: &str) -> f32 {
        (self.measure)(super::SettingsMeasure::SmallText(text))
    }

    fn heading(&mut self, title: &str) {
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

    fn card(&mut self, build: impl FnOnce(&mut Self, &mut usize)) {
        let top = *self.y;
        let mut count = 0usize;
        build(self, &mut count);
        if *self.y > top {
            self.cards
                .push(Rect::new(self.x, top, self.group_w, *self.y - top));
        }
        *self.y += SETTINGS_GROUP_GAP;
    }

    fn sep(&mut self, count: &mut usize) {
        if *count > 0 {
            let inner = (self.group_w - SETTINGS_INSET * 2.0).max(0.0);
            self.separators
                .push(Rect::new(self.x + SETTINGS_INSET, *self.y, inner, 1.0));
        }
        *count += 1;
    }

    fn add_field(
        &mut self,
        count: &mut usize,
        field: ThemeStudioField,
        label: &str,
        placeholder: &str,
        allow_reset: bool,
        with_cycle: bool,
    ) {
        self.sep(count);
        let row = Rect::new(self.x, *self.y, self.group_w, ROW_H);
        let is_custom = self.studio.field_raw(field).is_some();
        let mut right = row.right() - SETTINGS_INSET;
        let reset_rect = (allow_reset && is_custom).then(|| {
            let r = Rect::new(
                right - RESET_W,
                row.y + (ROW_H - RESET_W) / 2.0,
                RESET_W,
                RESET_W,
            );
            right = r.x - 4.0;
            r
        });
        let cycle_rect = with_cycle.then(|| {
            let r = Rect::new(right - CYCLE_W, row.y + (ROW_H - 24.0) / 2.0, CYCLE_W, 24.0);
            right = r.x - 6.0;
            r
        });
        let fw = FIELD_W.min((right - (row.x + SETTINGS_INSET + 120.0)).max(90.0));
        let field_rect = Rect::new(
            right - fw,
            row.y + (ROW_H - SETTINGS_CONTROL_H) / 2.0,
            fw,
            SETTINGS_CONTROL_H,
        );
        let swatch = self.studio.field_swatch(field, self.resolved);
        let value = self.studio.field_effective(field, self.resolved);
        self.rows.push(StudioRow::Field {
            field,
            row,
            field_rect,
            reset_rect,
            cycle_rect,
            swatch,
            label: label.to_owned(),
            value,
            placeholder: placeholder.to_owned(),
            is_custom,
        });
        *self.y += ROW_H;
    }

    fn add_stepper(
        &mut self,
        count: &mut usize,
        metric: ThemeStudioMetric,
        label: &str,
        value: String,
    ) {
        self.sep(count);
        let row = Rect::new(self.x, *self.y, self.group_w, ROW_H);
        let track = Rect::new(
            row.right() - SETTINGS_INSET - STEPPER_W,
            row.y + (ROW_H - SETTINGS_CONTROL_H) / 2.0,
            STEPPER_W,
            SETTINGS_CONTROL_H,
        );
        let minus = Rect::new(track.x, track.y, 32.0, track.h);
        let plus = Rect::new(track.right() - 32.0, track.y, 32.0, track.h);
        self.rows.push(StudioRow::Stepper {
            metric,
            row,
            track,
            minus,
            plus,
            label: label.to_owned(),
            value,
        });
        *self.y += ROW_H;
    }

    fn add_choice(
        &mut self,
        count: &mut usize,
        choice: ThemeStudioChoice,
        label: &str,
        value: String,
    ) {
        self.sep(count);
        let row = Rect::new(self.x, *self.y, self.group_w, ROW_H);
        let bw = CHOICE_W.min((self.group_w * 0.42).max(100.0));
        let button = Rect::new(
            row.right() - SETTINGS_INSET - bw,
            row.y + (ROW_H - SETTINGS_CONTROL_H) / 2.0,
            bw,
            SETTINGS_CONTROL_H,
        );
        self.rows.push(StudioRow::Choice {
            choice,
            row,
            button,
            label: label.to_owned(),
            value,
        });
        *self.y += ROW_H;
    }

    fn build_recipes(&mut self) {
        self.heading(t!("settings-studio-section-layers"));
        self.card(|this, count| {
            for dim in ThemeDimension::ALL {
                this.sep(count);
                let row = Rect::new(this.x, *this.y, this.group_w, ROW_H);
                let reroll_w = (this.measure_small(t!("settings-studio-reroll")) + 16.0).max(48.0);
                let lock_label = if this.studio.locks.is_locked(dim) {
                    t!("settings-studio-locked")
                } else {
                    t!("settings-studio-lock")
                };
                let lock_w = (this.measure_small(lock_label) + 16.0).max(48.0);
                let reroll = Rect::new(
                    row.right() - SETTINGS_INSET - reroll_w,
                    row.y + (ROW_H - 24.0) / 2.0,
                    reroll_w,
                    24.0,
                );
                let lock = Rect::new(reroll.x - 6.0 - lock_w, reroll.y, lock_w, 24.0);
                this.rows.push(StudioRow::Layer {
                    dim,
                    row,
                    lock,
                    reroll,
                    title: dim.label(this.zh).to_owned(),
                    summary: this.studio.draft.layer_summary(dim, this.zh),
                    locked: this.studio.locks.is_locked(dim),
                });
                *this.y += ROW_H;
            }
        });

        self.heading(t!("settings-studio-section-builtins"));
        self.card(|this, _| {
            let entries = plinth_theme::themes(this.studio.draft.dark);
            let cols = 3usize;
            let pad = 10.0;
            let gap = 8.0;
            let cell_w =
                ((this.group_w - pad * 2.0 - gap * (cols as f32 - 1.0)) / cols as f32).max(80.0);
            let mut items = Vec::new();
            let start_y = *this.y + pad;
            for (i, entry) in entries.iter().enumerate() {
                let col = i % cols;
                let row_idx = i / cols;
                let rx = this.x + pad + col as f32 * (cell_w + gap);
                let ry = start_y + row_idx as f32 * (GRID_CARD_H + gap);
                let active =
                    this.studio
                        .draft
                        .card
                        .eq_ignore_ascii_case(&plinth_theme::format_color(entry.palette.editor_bg))
                        && this.studio.draft.accent.eq_ignore_ascii_case(
                            &plinth_theme::format_color(entry.palette.accent),
                        );
                items.push((
                    i,
                    Rect::new(rx, ry, cell_w, GRID_CARD_H),
                    entry.name.to_owned(),
                    entry.palette.editor_bg,
                    entry.palette.accent,
                    active,
                ));
            }
            let total_rows = entries.len().div_ceil(cols);
            *this.y = start_y
                + total_rows as f32 * GRID_CARD_H
                + total_rows.saturating_sub(1) as f32 * gap
                + pad;
            this.rows.push(StudioRow::BuiltinGrid { items });
        });

        self.heading(t!("settings-studio-section-styles"));
        self.card(|this, _| {
            let cols = 3usize;
            let pad = 10.0;
            let gap = 8.0;
            let cell_w =
                ((this.group_w - pad * 2.0 - gap * (cols as f32 - 1.0)) / cols as f32).max(80.0);
            let mut items = Vec::new();
            let start_y = *this.y + pad;
            for (i, preset) in STYLE_PRESETS.iter().enumerate() {
                let col = i % cols;
                let row_idx = i / cols;
                let rx = this.x + pad + col as f32 * (cell_w + gap);
                let ry = start_y + row_idx as f32 * (GRID_CARD_H + gap);
                let name = if this.zh {
                    preset.name_zh
                } else {
                    preset.name_en
                };
                let desc = if this.zh {
                    preset.desc_zh
                } else {
                    preset.desc_en
                };
                let active = this.studio.draft.blockquote.style == Some(preset.style.quote)
                    && this.studio.draft.code_block.style == Some(preset.style.code)
                    && this.studio.draft.table.style == Some(preset.style.table);
                items.push((
                    preset.id,
                    Rect::new(rx, ry, cell_w, GRID_CARD_H),
                    name.to_owned(),
                    desc.to_owned(),
                    active,
                ));
            }
            let total_rows = STYLE_PRESETS.len().div_ceil(cols);
            *this.y = start_y
                + total_rows as f32 * GRID_CARD_H
                + total_rows.saturating_sub(1) as f32 * gap
                + pad;
            this.rows.push(StudioRow::StyleGrid { items });
        });
    }

    fn build_colors(&mut self) {
        self.heading(t!("settings-studio-section-meta"));
        self.card(|this, count| {
            this.add_field(
                count,
                ThemeStudioField::MetaName,
                t!("settings-studio-meta-name"),
                "Custom Theme",
                false,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::MetaId,
                t!("settings-studio-meta-id"),
                "custom.studio",
                false,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::MetaAuthor,
                t!("settings-studio-meta-author"),
                "Author",
                true,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::MetaDesc,
                t!("settings-studio-meta-desc"),
                "Description",
                true,
                false,
            );
        });

        self.heading(t!("settings-studio-section-palette"));
        self.card(|this, count| {
            for &(field, label, required) in core_palette_fields() {
                this.add_field(count, field, label, "#RRGGBB", !required, false);
            }
            let tinted = this.studio.draft.tinted_tab.unwrap_or(true);
            this.add_choice(
                count,
                ThemeStudioChoice::TintedTab,
                "tinted_tab",
                if tinted { "true" } else { "false" }.to_owned(),
            );
        });

        for (section, title, count_str) in [
            (
                ThemeStudioSection::Chrome,
                t!("settings-studio-section-chrome"),
                format!("{} / {}", self.studio.draft.chrome.len(), CHROME_KEYS.len()),
            ),
            (
                ThemeStudioSection::Syntax,
                t!("settings-studio-section-syntax"),
                format!("{} / {}", self.studio.draft.syntax.len(), SYNTAX_KEYS.len()),
            ),
            (
                ThemeStudioSection::Alerts,
                t!("settings-studio-section-alerts"),
                format!(
                    "{} / 5",
                    self.studio
                        .draft
                        .alerts
                        .iter()
                        .filter(|a| a.is_some())
                        .count()
                ),
            ),
            (
                ThemeStudioSection::Ansi,
                t!("settings-studio-section-ansi"),
                if self.studio.draft.ansi.is_some() {
                    "16 / 16".to_owned()
                } else {
                    "auto".to_owned()
                },
            ),
        ] {
            self.card(|this, count| {
                this.sep(count);
                let expanded = this.studio.is_section_expanded(section);
                let row = Rect::new(this.x, *this.y, this.group_w, ROW_H);
                this.rows.push(StudioRow::SectionToggle {
                    section,
                    row,
                    label: title.to_owned(),
                    count: count_str,
                    expanded,
                });
                *this.y += ROW_H;
                if !expanded {
                    return;
                }
                match section {
                    ThemeStudioSection::Chrome => {
                        for (i, key) in CHROME_KEYS.iter().enumerate() {
                            this.add_field(
                                count,
                                ThemeStudioField::Chrome(i),
                                key,
                                "auto / $token",
                                true,
                                false,
                            );
                        }
                    }
                    ThemeStudioSection::Syntax => {
                        for (i, key) in SYNTAX_KEYS.iter().enumerate() {
                            this.add_field(
                                count,
                                ThemeStudioField::Syntax(i),
                                key,
                                "auto / $token",
                                true,
                                false,
                            );
                        }
                    }
                    ThemeStudioSection::Alerts => {
                        for (i, key) in alert_labels().iter().enumerate() {
                            this.add_field(
                                count,
                                ThemeStudioField::Alert(i),
                                key,
                                "auto",
                                true,
                                false,
                            );
                        }
                    }
                    ThemeStudioSection::Ansi => {
                        for i in 0..16 {
                            let label = format!("ansi[{i}]");
                            this.add_field(
                                count,
                                ThemeStudioField::Ansi(i),
                                &label,
                                "#RRGGBB",
                                true,
                                false,
                            );
                        }
                    }
                }
            });
        }
    }

    fn build_typography(&mut self) {
        self.heading(t!("settings-studio-section-fonts"));
        self.card(|this, count| {
            for (i, label) in font_slot_labels().iter().enumerate() {
                this.add_field(
                    count,
                    ThemeStudioField::FontSlot(i),
                    label,
                    t!("settings-font-follow-theme"),
                    true,
                    true,
                );
            }
        });

        self.heading(t!("settings-studio-section-metrics"));
        self.card(|this, count| {
            let d = &this.studio.draft;
            this.add_stepper(
                count,
                ThemeStudioMetric::FontSize,
                t!("settings-markdown-font-size"),
                format!("{:.1} px", d.font_size.unwrap_or(16.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::LineHeight,
                t!("settings-line-height"),
                format!("{:.2}", d.line_height.unwrap_or(1.5)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::ParagraphGap,
                t!("settings-paragraph-spacing"),
                format!("{:.2} em", d.paragraph_gap.unwrap_or(0.8)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::LetterSpacing,
                t!("settings-letter-spacing"),
                format!("{:.3} em", d.letter_spacing.unwrap_or(0.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::ContentWidth,
                t!("settings-content-width"),
                format!("{} px", d.content_width.unwrap_or(720)),
            );
        });
    }

    fn build_elements(&mut self) {
        self.heading(t!("settings-studio-section-headings"));
        self.card(|this, count| {
            let bar_row = Rect::new(this.x, *this.y, this.group_w, ROW_H);
            let pad = 10.0;
            let labels = [
                t!("settings-studio-heading-all"),
                "H1",
                "H2",
                "H3",
                "H4",
                "H5",
                "H6",
            ];
            let bw = ((this.group_w - pad * 2.0 - 6.0 * 6.0) / 7.0).max(32.0);
            let mut rects = Vec::with_capacity(7);
            for (i, label) in labels.iter().enumerate() {
                rects.push((
                    i,
                    Rect::new(
                        bar_row.x + pad + i as f32 * (bw + 6.0),
                        bar_row.y + (ROW_H - 24.0) / 2.0,
                        bw,
                        24.0,
                    ),
                    (*label).to_owned(),
                ));
            }
            this.rows.push(StudioRow::HeadingBar { rects });
            *this.y += ROW_H;
            *count += 1;

            let sel = this.studio.selected_heading;
            let d = &this.studio.draft;
            if sel == 0 {
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingsWeight,
                    "weight",
                    format!("{}", d.headings_weight.unwrap_or(600)),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingsLineHeight,
                    "line_height",
                    format!("{:.2}", d.headings_line_height.unwrap_or(1.25)),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingsMarginTop,
                    "margin_top",
                    format!("{:.2} em", d.headings_margin_top.unwrap_or(1.25)),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingsMarginBottom,
                    "margin_bottom",
                    format!("{:.2} em", d.headings_margin_bottom.unwrap_or(0.4)),
                );
                this.add_choice(
                    count,
                    ThemeStudioChoice::HeadingsAlign,
                    "align",
                    align_label(d.headings_align.unwrap_or(HeadingAlign::Left)).to_owned(),
                );
                this.add_field(
                    count,
                    ThemeStudioField::HeadingsColor,
                    "color",
                    "$text",
                    true,
                    false,
                );
            } else {
                let idx = sel - 1;
                let h = &d.headings[idx];
                let def_scale = [2.0, 1.5, 1.25, 1.0, 0.875, 0.85][idx];
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingScale(idx),
                    "scale",
                    format!("{:.2}×", h.scale.unwrap_or(def_scale)),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingWeight(idx),
                    "weight",
                    format!("{}", h.weight.or(d.headings_weight).unwrap_or(600)),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingLineHeight(idx),
                    "line_height",
                    format!(
                        "{:.2}",
                        h.line_height.or(d.headings_line_height).unwrap_or(1.25)
                    ),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingMarginTop(idx),
                    "margin_top",
                    format!(
                        "{:.2} em",
                        h.margin_top.or(d.headings_margin_top).unwrap_or(1.25)
                    ),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingMarginBottom(idx),
                    "margin_bottom",
                    format!(
                        "{:.2} em",
                        h.margin_bottom.or(d.headings_margin_bottom).unwrap_or(0.4)
                    ),
                );
                this.add_choice(
                    count,
                    ThemeStudioChoice::HeadingAlign(idx),
                    "align",
                    align_label(h.align.or(d.headings_align).unwrap_or(HeadingAlign::Left))
                        .to_owned(),
                );
                this.add_choice(
                    count,
                    ThemeStudioChoice::HeadingRule(idx),
                    "rule",
                    rule_label(h.rule.unwrap_or(HeadingRule::None)).to_owned(),
                );
                this.add_field(
                    count,
                    ThemeStudioField::HeadingColor(idx),
                    "color",
                    "$text",
                    true,
                    false,
                );
                this.add_field(
                    count,
                    ThemeStudioField::HeadingRuleColor(idx),
                    "rule_color",
                    "$border",
                    true,
                    false,
                );
            }
        });

        self.heading(t!("settings-studio-section-quote"));
        self.card(|this, count| {
            let q = &this.studio.draft.blockquote;
            this.add_choice(
                count,
                ThemeStudioChoice::QuoteStyle,
                "style",
                match q.style.unwrap_or(QuoteStyle::Bar) {
                    QuoteStyle::Bar => "bar",
                    QuoteStyle::Plain => "plain",
                    QuoteStyle::Tinted => "tinted",
                }
                .to_owned(),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::QuoteBarWidth,
                "bar_width",
                format!("{:.1} px", q.bar_width.unwrap_or(3.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::QuoteIndent,
                "indent",
                format!("{:.1} px", q.indent.unwrap_or(20.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::QuoteRadius,
                "radius",
                format!("{:.1} px", q.radius.unwrap_or(4.0)),
            );
            this.add_field(
                count,
                ThemeStudioField::QuoteColor,
                "color",
                "$text_muted",
                true,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::QuoteBarColor,
                "bar_color",
                "$accent",
                true,
                false,
            );
            this.add_field(count, ThemeStudioField::QuoteBg, "bg", "auto", true, false);
        });

        self.heading(t!("settings-studio-section-code"));
        self.card(|this, count| {
            let ic = &this.studio.draft.inline_code;
            let cb = &this.studio.draft.code_block;
            this.add_stepper(
                count,
                ThemeStudioMetric::InlineCodeScale,
                "inline_code.scale",
                format!("{:.2}×", ic.scale.unwrap_or(0.85)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::InlineCodeRadius,
                "inline_code.radius",
                format!("{:.1} px", ic.radius.unwrap_or(4.0)),
            );
            this.add_field(
                count,
                ThemeStudioField::InlineCodeColor,
                "inline_code.color",
                "$text",
                true,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::InlineCodeBg,
                "inline_code.bg",
                "auto",
                true,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::InlineCodeBorder,
                "inline_code.border",
                "none / $border",
                true,
                false,
            );
            this.add_choice(
                count,
                ThemeStudioChoice::CodeStyle,
                "code_block.style",
                match cb.style.unwrap_or(CodeStyle::Flat) {
                    CodeStyle::Flat => "flat",
                    CodeStyle::Outline => "outline",
                }
                .to_owned(),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::CodeScale,
                "code_block.scale",
                format!("{:.2}×", cb.scale.unwrap_or(0.85)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::CodeLineHeight,
                "code_block.line_height",
                format!("{:.2}", cb.line_height.unwrap_or(1.45)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::CodeRadius,
                "code_block.radius",
                format!("{:.1} px", cb.radius.unwrap_or(6.0)),
            );
            this.add_field(
                count,
                ThemeStudioField::CodeBg,
                "code_block.bg",
                "auto",
                true,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::CodeBorder,
                "code_block.border",
                "$border",
                true,
                false,
            );
        });

        self.heading(t!("settings-studio-section-table-list"));
        self.card(|this, count| {
            let tb = &this.studio.draft.table;
            let ls = &this.studio.draft.list;
            this.add_choice(
                count,
                ThemeStudioChoice::TableStyle,
                "table.style",
                match tb.style.unwrap_or(TableStyle::Grid) {
                    TableStyle::Grid => "grid",
                    TableStyle::Horizontal => "horizontal",
                    TableStyle::Striped => "striped",
                    TableStyle::GridStriped => "grid_striped",
                }
                .to_owned(),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::TableScale,
                "table.scale",
                format!("{:.2}×", tb.scale.unwrap_or(0.88)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::TableRadius,
                "table.radius",
                format!("{:.1} px", tb.radius.unwrap_or(6.0)),
            );
            this.add_field(
                count,
                ThemeStudioField::TableHeaderBg,
                "table.header_bg",
                "auto",
                true,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::TableHeaderColor,
                "table.header_color",
                "$text",
                true,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::TableStripeBg,
                "table.stripe_bg",
                "auto",
                true,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::TableBorder,
                "table.border",
                "$border",
                true,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::TableLine,
                "table.line",
                "$border",
                true,
                false,
            );
            this.add_choice(
                count,
                ThemeStudioChoice::ListBullet,
                "list.bullet",
                match ls.bullet.unwrap_or(ListBullet::Disc) {
                    ListBullet::Disc => "disc",
                    ListBullet::Dash => "dash",
                    ListBullet::Square => "square",
                }
                .to_owned(),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::ListIndent,
                "list.indent",
                format!("{:.2} em", ls.indent.unwrap_or(2.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::ListGap,
                "list.gap",
                format!("{:.2} em", ls.gap.unwrap_or(0.25)),
            );
            this.add_field(
                count,
                ThemeStudioField::ListColor,
                "list.color",
                "$accent",
                true,
                false,
            );
        });

        self.heading(t!("settings-studio-section-inline"));
        self.card(|this, count| {
            let d = &this.studio.draft;
            this.add_stepper(
                count,
                ThemeStudioMetric::HrHeight,
                "hr.height",
                format!("{:.1} px", d.hr.height.unwrap_or(2.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::HrMargin,
                "hr.margin",
                format!("{:.2} em", d.hr.margin.unwrap_or(1.2)),
            );
            this.add_field(
                count,
                ThemeStudioField::HrColor,
                "hr.color",
                "$border",
                true,
                false,
            );
            this.add_choice(
                count,
                ThemeStudioChoice::LinkUnderline,
                "link.underline",
                match d.link.underline.unwrap_or(LinkUnderline::Hover) {
                    LinkUnderline::Always => "always",
                    LinkUnderline::Hover | LinkUnderline::Default => "hover",
                    LinkUnderline::None => "none",
                }
                .to_owned(),
            );
            this.add_field(
                count,
                ThemeStudioField::LinkColor,
                "link.color",
                "$accent",
                true,
                false,
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::StrongWeight,
                "strong.weight",
                format!("{}", d.strong.weight.unwrap_or(700)),
            );
            this.add_field(
                count,
                ThemeStudioField::StrongColor,
                "strong.color",
                "$text",
                true,
                false,
            );
            this.add_choice(
                count,
                ThemeStudioChoice::EmStyle,
                "em.style",
                if d.em.em_font.unwrap_or(false) {
                    "font"
                } else {
                    "italic"
                }
                .to_owned(),
            );
            this.add_field(
                count,
                ThemeStudioField::EmColor,
                "em.color",
                "$text",
                true,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::MarkBg,
                "mark.bg",
                "auto",
                true,
                false,
            );
            this.add_field(
                count,
                ThemeStudioField::MarkColor,
                "mark.color",
                "$text",
                true,
                false,
            );
        });
    }

    fn build_source(&mut self, body_bottom: f32) {
        let apply_w = (self.measure_small(t!("settings-studio-source-apply")) + 20.0).max(74.0);
        let sync_w = (self.measure_small(t!("settings-studio-source-sync")) + 20.0).max(88.0);
        let apply_btn = Rect::new(self.x, *self.y, apply_w, BAR_H);
        let sync_btn = Rect::new(apply_btn.right() + 8.0, *self.y, sync_w, BAR_H);
        let open_btn = (!cfg!(target_arch = "wasm32")).then(|| {
            let w = (self.measure_small(t!("settings-studio-open-editor")) + 20.0).max(84.0);
            Rect::new(self.x + self.group_w - w, *self.y, w, BAR_H)
        });
        *self.y += BAR_H + 8.0;

        let has_diag =
            self.studio.source_error.is_some() || !self.studio.diagnostics_errors.is_empty();
        let diag_rect = has_diag.then(|| {
            let r = Rect::new(self.x, *self.y, self.group_w, 34.0);
            *self.y += 42.0;
            r
        });

        let avail = (body_bottom - *self.y - SETTINGS_BOTTOM).max(260.0);
        let editor_card = Rect::new(self.x, *self.y, self.group_w, avail);
        let editor_rect = editor_card.inset(10.0, 10.0);
        self.cards.push(editor_card);
        self.rows.push(StudioRow::Source {
            apply_btn,
            sync_btn,
            open_btn,
            editor_card,
            editor_rect,
            diag_rect,
        });
        *self.y += avail;
    }
}

fn align_label(a: HeadingAlign) -> &'static str {
    match a {
        HeadingAlign::Left => "left",
        HeadingAlign::Center => "center",
    }
}

fn rule_label(r: HeadingRule) -> &'static str {
    match r {
        HeadingRule::None => "none",
        HeadingRule::Below => "below",
        HeadingRule::Double => "double",
        HeadingRule::LeftBar => "left_bar",
    }
}

pub(crate) fn swatch_rect(field_rect: Rect) -> Rect {
    Rect::new(
        field_rect.x + 6.0,
        field_rect.y + (field_rect.h - SWATCH_W) / 2.0,
        SWATCH_W,
        SWATCH_W,
    )
}
