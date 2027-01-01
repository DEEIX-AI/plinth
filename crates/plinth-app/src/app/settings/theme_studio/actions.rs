//! 主题工作室的全部状态变更、拾色器交互、字体二级页下钻与持久化动作。

use std::sync::Arc;

use plinth_i18n::t;
use plinth_render::Rect;
use plinth_theme::{
    HeadingAlign, HeadingRule, LinkUnderline, ListBullet, QuoteStyle, StylePresetId, TableStyle,
    ThemeDimension, ThemeDraft, cascade::MAX_CONTENT_RADIUS, format_color,
};

use super::meta::{SEMANTIC_VARS, curated_swatches, hsv_to_rgba, rgba_to_hsv};
use super::{
    ColorPickerState, StudioColorChannel, ThemeStudioChoice, ThemeStudioField, ThemeStudioMetric,
    ThemeStudioSection, ThemeStudioState, ThemeStudioTab,
};
use crate::app::settings::{ActiveSubpage, FontSubpageState};
use crate::app::{App, Focus};
use crate::field::TextField;
use crate::layout::Setting;

impl App {
    /// 打开「外观 → 主题工作室」二级页面，以当前激活主题（或随机预览草稿）初始化。
    pub(crate) fn open_theme_studio(&mut self) {
        let dark = self.palette.dark;
        let source_theme = self
            .theme
            .preview
            .clone()
            .unwrap_or_else(|| Arc::clone(&self.theme.active));
        let draft = if let Some(recipe) = &self.settings.theme_mixer.recipe {
            let mut draft = recipe.draft.clone();
            draft.select_variant(dark);
            draft.id = plinth_theme::custom_theme_id(&format!("mix-{:016x}", recipe.seed));
            draft
        } else {
            self.theme
                .registry
                .saved_draft(&source_theme.meta.id, dark)
                .unwrap_or_else(|| {
                    let mut draft = ThemeDraft::from_theme(&source_theme, dark);
                    if !plinth_theme::installable_id(&source_theme.meta.id) {
                        draft.name = t!(
                            "settings-theme-palette-copy",
                            name = source_theme.meta.name.as_str()
                        );
                    }
                    draft
                })
        };

        let seed = self.next_theme_mix_seed();
        self.enter_theme_studio(draft, seed, ThemeStudioTab::Recipes);
    }

    /// 色盘加号始终另存为新主题，即使源主题来自已保存的随机配方。
    pub(crate) fn open_theme_palette(&mut self) {
        let seed = self.next_theme_mix_seed();
        let id = format!("custom.palette-{seed:016x}");
        let theme = &self.theme.active;
        let kind = plinth_theme::ThemeOption::Colorway;
        let title = theme.meta.name.as_str();
        let base = if theme.options.labels(kind).len() > 0 {
            format!(
                "{title} · {}",
                self.theme_option_name(kind, self.theme_option_index(kind))
            )
        } else {
            title.to_owned()
        };
        let base: String = base.chars().take(104).collect();
        let title = t!("settings-theme-palette-copy", name = base);
        let mut name = title.clone();
        let mut n = 1;
        while [false, true].into_iter().any(|dark| {
            self.theme
                .registry
                .custom_entries(dark)
                .any(|(_, t)| t.meta.name == name)
        }) {
            n += 1;
            name = format!("{title} {n}");
        }
        let dark = self.palette.dark;
        let draft = if let Some(mut saved) = self.theme.registry.saved_draft(&theme.meta.id, dark) {
            saved.id = id;
            saved.name = name;
            saved
        } else {
            ThemeDraft::palette_copy(theme, dark, id, name)
        };
        self.enter_theme_studio(draft, seed, ThemeStudioTab::Colors);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn open_builtin_theme_source(&mut self) {
        let draft = self.active_theme_draft();
        self.enter_theme_studio(draft, 0, ThemeStudioTab::Source);
        self.focus = Focus::ThemeStudioSource;
        self.reset_blink();
    }

    fn enter_theme_studio(&mut self, draft: ThemeDraft, seed: u64, tab: ThemeStudioTab) {
        self.prepare_settings_subpage(self.settings.selected);
        let return_scroll = self.settings.scroll;
        let return_selected = Some(self.settings.selected);
        let mut state = ThemeStudioState::new(draft, seed, return_scroll, return_selected);
        state.tab = tab;
        state.source_copy = tab == ThemeStudioTab::Source;
        self.enter_settings_subpage(
            ActiveSubpage::ThemeStudio(Box::new(state)),
            Setting::ThemeStudio,
        );
        self.theme_studio_sync_preview(true);
    }

    /// 退出主题工作室二级页面，并清除未保存的临时预览。
    pub(crate) fn close_theme_studio(&mut self) -> bool {
        if self.settings.theme_studio().is_none() {
            return false;
        }
        self.exit_settings_subpage()
    }

    fn next_studio_seed(&mut self) -> u64 {
        let next = self.next_theme_mix_seed();
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.seed = next;
        }
        next
    }

    /// 根据当前 `draft` 校验并实时刷新应用内主题预览及源码文本。
    pub(crate) fn theme_studio_sync_preview(&mut self, refresh_source: bool) {
        let Some(draft) = self.settings.theme_studio().map(|s| s.draft.clone()) else {
            return;
        };
        let toml = match draft.try_to_toml() {
            Ok(source) => source,
            Err(error) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.source_error = Some(error.to_string());
                }
                self.request_redraw();
                return;
            }
        };
        match ThemeDraft::resolve_source(&toml) {
            Ok((theme, diagnostics)) => {
                let arc = Arc::new(theme);
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.preview_theme = Some(Arc::clone(&arc));
                    studio.diagnostics_errors = diagnostics.errors;
                    studio.diagnostics_warnings = diagnostics.warnings;
                    studio.source_error = None;
                    if refresh_source {
                        studio.set_source_toml(&toml);
                        studio.source_dirty = false;
                    }
                }
                self.theme.preview = Some(arc);
                self.theme.preview_rev = self.theme.preview_rev.wrapping_add(1);
                let dark = draft.dark;
                self.set_theme(if dark {
                    winit::window::Theme::Dark
                } else {
                    winit::window::Theme::Light
                });
            }
            Err(err) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.diagnostics_errors = vec![err.to_string()];
                    studio.diagnostics_warnings.clear();
                    if refresh_source {
                        studio.set_source_toml(&toml);
                        studio.source_dirty = false;
                    }
                }
            }
        }
        self.request_redraw();
    }

    /// 切页、工具栏操作和保存都要先接收手写源码。解析失败时保留编辑器和错误提示，
    /// 由用户修正或显式从工作室还原。
    fn theme_studio_commit_pending_source(&mut self) -> bool {
        if !self
            .settings
            .theme_studio()
            .is_some_and(|studio| studio.source_dirty)
        {
            return true;
        }
        if self.theme_studio_apply_source_internal(false) {
            return true;
        }
        self.focus = Focus::ThemeStudioSource;
        false
    }

    pub(crate) fn theme_studio_set_tab(&mut self, tab: ThemeStudioTab) {
        if tab != ThemeStudioTab::Source && !self.theme_studio_commit_pending_source() {
            return;
        }
        if let Some(studio) = self.settings.theme_studio() {
            self.fade_segment(
                crate::app::animation::SegmentGroup::Studio,
                studio.tab.index(),
                tab.index(),
            );
        }
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.tab = tab;
            studio.color_picker = None;
            if tab == ThemeStudioTab::Source && !studio.source_dirty {
                let toml = studio.draft.to_toml();
                studio.set_source_toml(&toml);
                studio.source_error = None;
            }
        }
        self.settings.scroll = 0.0;
        self.focus = if tab == ThemeStudioTab::Source {
            Focus::ThemeStudioSource
        } else {
            Focus::Settings
        };
        self.reset_blink();
        self.request_redraw();
    }

    /// 打开或切换某个颜色字段的内联可视化拾色器抽屉。
    pub(crate) fn theme_studio_toggle_picker(&mut self, field: ThemeStudioField) {
        if !field.is_color() {
            return;
        }
        self.theme_studio_cancel_field();
        let active_fallback = Arc::clone(&self.theme.active);
        if let Some(studio) = self.settings.theme_studio_mut() {
            if studio.color_picker.is_some_and(|cp| cp.field == field) {
                studio.color_picker = None;
            } else {
                let resolved = studio.preview_theme.as_ref().unwrap_or(&active_fallback);
                let rgba = studio
                    .field_swatch(field, resolved)
                    .unwrap_or_else(|| self.palette.accent);
                let (h, s, v, a) = rgba_to_hsv(rgba);
                studio.color_picker = Some(ColorPickerState { field, h, s, v, a });
            }
        }
        self.request_redraw();
    }

    pub(crate) fn theme_studio_close_picker(&mut self) {
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.color_picker = None;
        }
        self.request_redraw();
    }

    /// 拖动/点击拾色器的色域面、色相条或透明度滑条，实时刷新整窗主题配色。
    pub(crate) fn theme_studio_picker_drag(
        &mut self,
        channel: StudioColorChannel,
        rect: Rect,
        x: f32,
        y: f32,
    ) {
        let u = ((x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
        let v = ((y - rect.y) / rect.h.max(1.0)).clamp(0.0, 1.0);
        let active_fallback = Arc::clone(&self.theme.active);
        let mut updated = false;
        if let Some(studio) = self.settings.theme_studio_mut()
            && let Some(mut picker) = studio.color_picker
        {
            match channel {
                StudioColorChannel::Sv => {
                    picker.s = u;
                    picker.v = 1.0 - v;
                }
                StudioColorChannel::Hue => {
                    picker.h = (u * 359.99).clamp(0.0, 359.99);
                }
                StudioColorChannel::Alpha => {
                    picker.a = u;
                }
            }
            let a = if picker.a >= 0.995 { 1.0 } else { picker.a };
            picker.a = a;
            let rgba = hsv_to_rgba(picker.h, picker.s, picker.v, picker.a);
            let hex = format_color(rgba);
            let resolved = studio
                .preview_theme
                .clone()
                .unwrap_or_else(|| Arc::clone(&active_fallback));
            let _ = studio.set_field_value(picker.field, Some(hex), &resolved);
            studio.color_picker = Some(picker);
            studio.field_error = None;
            updated = true;
        }
        if updated {
            self.theme_studio_sync_preview(false);
        }
    }

    /// 结束拾色器拖动后同步更新 `theme.toml` 源码文本。
    pub(crate) fn theme_studio_picker_end_drag(&mut self) {
        if let Some(studio) = self.settings.theme_studio_mut() {
            let toml = studio.draft.to_toml();
            studio.set_source_toml(&toml);
            studio.source_dirty = false;
        }
        self.request_redraw();
    }

    /// 在拾色器内点击快捷 `$token` 语义变量并绑定到当前字段。
    pub(crate) fn theme_studio_picker_apply_semantic(&mut self, index: usize) {
        let Some((token, _, _)) = SEMANTIC_VARS.get(index) else {
            return;
        };
        let resolved_fb = Arc::clone(&self.theme.active);
        let Some(studio) = self.settings.theme_studio_mut() else {
            return;
        };
        let Some(mut picker) = studio.color_picker else {
            return;
        };
        let resolved = studio
            .preview_theme
            .clone()
            .unwrap_or_else(|| Arc::clone(&resolved_fb));
        if let Err(err) = studio.set_field_value(picker.field, Some((*token).to_owned()), &resolved)
        {
            studio.field_error = Some(err);
            self.request_redraw();
            return;
        }
        if let Some(rgba) = studio.field_swatch(picker.field, &resolved) {
            let (h, s, v, a) = rgba_to_hsv(rgba);
            picker.h = h;
            picker.s = s;
            picker.v = v;
            picker.a = a;
            studio.color_picker = Some(picker);
        }
        studio.field_error = None;
        self.theme_studio_sync_preview(true);
    }

    /// 在拾色器内点击协调色卡预设并应用到当前字段。
    pub(crate) fn theme_studio_picker_apply_swatch(&mut self, index: usize) {
        let resolved_fb = Arc::clone(&self.theme.active);
        let Some(studio) = self.settings.theme_studio_mut() else {
            return;
        };
        let Some(mut picker) = studio.color_picker else {
            return;
        };
        let Some(&rgb) = curated_swatches(studio.draft.dark).get(index) else {
            return;
        };
        let rgba = plinth_theme::Rgba::hex(rgb);
        let (h, s, v, a) = rgba_to_hsv(rgba);
        picker.h = h;
        picker.s = s;
        picker.v = v;
        picker.a = a;
        let hex = format_color(rgba);
        let resolved = studio
            .preview_theme
            .clone()
            .unwrap_or_else(|| Arc::clone(&resolved_fb));
        let _ = studio.set_field_value(picker.field, Some(hex), &resolved);
        studio.color_picker = Some(picker);
        studio.field_error = None;
        self.theme_studio_sync_preview(true);
    }

    /// 从主题工作室直接下钻进入复用的原生字体二级页面配置第 `slot` 个字体槽位。
    pub(crate) fn open_theme_studio_font_subpage(&mut self, slot: usize) {
        self.theme_studio_cancel_field();
        let return_scroll = self.settings.scroll;
        let Some(ActiveSubpage::ThemeStudio(mut studio)) = self.settings.subpage.take() else {
            return;
        };
        studio.color_picker = None;
        let subpage = FontSubpageState::new_for_studio(
            slot,
            studio,
            return_scroll,
            &self.link.shared.font_library.borrow().tag_edits,
        );
        self.enter_settings_subpage(ActiveSubpage::Font(Box::new(subpage)), Setting::ThemeStudio);
    }

    pub(crate) fn theme_studio_shuffle(&mut self) {
        if !self.theme_studio_commit_pending_source() {
            return;
        }
        self.theme_studio_cancel_field();
        let seed = self.next_studio_seed();
        self.with_studio_font_candidates(|studio, candidates| {
            let locks = studio.locks;
            studio.draft.randomize_layers(seed, &locks, candidates);
            studio.color_picker = None;
            studio.field_error = None;
        });
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_toggle_lock(&mut self, dim: ThemeDimension) {
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.locks.toggle(dim);
        }
        self.request_redraw();
    }

    pub(crate) fn theme_studio_reroll_layer(&mut self, dim: ThemeDimension) {
        self.theme_studio_cancel_field();
        let seed = self.next_studio_seed();
        self.with_studio_font_candidates(|studio, candidates| {
            studio.draft.reroll_layer(dim, seed, candidates);
            studio.color_picker = None;
            studio.field_error = None;
        });
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_apply_builtin(&mut self, index: usize) {
        if !self.theme_studio_commit_pending_source() {
            return;
        }
        self.theme_studio_cancel_field();
        let Some(dark) = self.settings.theme_studio().map(|s| s.draft.dark) else {
            return;
        };
        let Some(entry) = plinth_theme::builtin_themes()
            .get(index)
            .and_then(|t| t.variant(dark))
        else {
            return;
        };
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.draft.apply_palette(&entry.palette);
            studio.color_picker = None;
            studio.field_error = None;
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_apply_style(&mut self, preset_id: StylePresetId) {
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.draft.apply_style_preset(preset_id);
            studio.field_error = None;
        }
        self.theme_studio_sync_preview(true);
    }

    /// 切换主题极性（浅色 / 深色），若已在目标极性则不重置当前草稿。
    pub(crate) fn theme_studio_set_polarity(&mut self, dark: bool) {
        if !self.theme_studio_commit_pending_source() {
            return;
        }
        self.theme_studio_cancel_field();
        let changed = if let Some(studio) = self.settings.theme_studio_mut() {
            if studio.draft.dark == dark || (studio.source_copy && !studio.draft.is_adaptive()) {
                false
            } else {
                if studio.draft.is_adaptive() {
                    studio.draft.select_variant(dark);
                } else {
                    studio.draft.apply_palette(if dark {
                        &plinth_theme::PLINTH_NIGHT
                    } else {
                        &plinth_theme::PLINTH_DAY
                    });
                }
                studio.color_picker = None;
                studio.field_error = None;
                true
            }
        } else {
            false
        };
        if changed {
            self.fade_segment(
                crate::app::animation::SegmentGroup::Polarity,
                usize::from(!dark),
                usize::from(dark),
            );
            // A source-only preview switches variants without reformatting hand-written TOML.
            let refresh = !self.settings.theme_studio().is_some_and(|s| s.source_copy);
            self.theme_studio_sync_preview(refresh);
        }
    }

    pub(crate) fn theme_studio_toggle_section(&mut self, section: ThemeStudioSection) {
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.toggle_section(section);
            studio.color_picker = None;
        }
        self.request_redraw();
    }

    pub(crate) fn theme_studio_select_heading(&mut self, level: usize) {
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.selected_heading = level.min(6);
            studio.color_picker = None;
        }
        self.request_redraw();
    }

    pub(crate) fn theme_studio_start_field(&mut self, field: ThemeStudioField) {
        let Some(studio) = self.settings.theme_studio_mut() else {
            return;
        };
        let text = studio.field_raw(field).unwrap_or_default();
        let mut input = TextField::with_text(&text, false);
        input.select_all();
        studio.editing = Some((field, input));
        studio.field_error = None;
        self.focus = Focus::ThemeStudioField;
        self.reset_blink();
        self.request_redraw();
    }

    pub(crate) fn theme_studio_cancel_field(&mut self) {
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.editing = None;
            studio.field_error = None;
        }
        if self.focus == Focus::ThemeStudioField {
            self.focus = Focus::Settings;
        }
        self.ime.field_preedit.clear();
    }

    pub(crate) fn theme_studio_commit_field(&mut self) {
        let Some((field, raw, resolved)) = self.settings.theme_studio().and_then(|s| {
            let (f, tf) = s.editing.as_ref()?;
            let resolved = s
                .preview_theme
                .clone()
                .unwrap_or_else(|| Arc::clone(&self.theme.active));
            Some((*f, tf.text().to_owned(), resolved))
        }) else {
            return;
        };
        let mut trial = {
            let Some(studio) = self.settings.theme_studio() else {
                return;
            };
            studio.draft.clone()
        };
        let mut temp_state = ThemeStudioState::new(trial.clone(), 0, 0.0, None);
        if let Err(err) = temp_state.set_field_value(field, Some(raw), &resolved) {
            if let Some(studio) = self.settings.theme_studio_mut() {
                studio.field_error = Some(err);
            }
            self.request_redraw();
            return;
        }
        trial = temp_state.draft;
        match trial.resolve() {
            Ok((next_theme, _)) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.draft = trial;
                    studio.editing = None;
                    studio.field_error = None;
                    if let Some(mut picker) = studio.color_picker
                        && picker.field == field
                        && let Some(rgba) = studio.field_swatch(field, &next_theme)
                    {
                        let (h, s, v, a) = rgba_to_hsv(rgba);
                        picker.h = h;
                        picker.s = s;
                        picker.v = v;
                        picker.a = a;
                        studio.color_picker = Some(picker);
                    }
                }
                self.focus = Focus::Settings;
                self.ime.field_preedit.clear();
                self.theme_studio_sync_preview(true);
            }
            Err(err) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.field_error = Some(err.to_string());
                }
                self.request_redraw();
            }
        }
    }

    pub(crate) fn theme_studio_clear_field(&mut self, field: ThemeStudioField) {
        self.theme_studio_cancel_field();
        let resolved = self
            .settings
            .theme_studio()
            .and_then(|s| s.preview_theme.clone())
            .unwrap_or_else(|| Arc::clone(&self.theme.active));
        if let Some(studio) = self.settings.theme_studio_mut() {
            if let Err(err) = studio.set_field_value(field, None, &resolved) {
                studio.field_error = Some(err);
                self.request_redraw();
                return;
            }
            if studio.color_picker.is_some_and(|cp| cp.field == field) {
                studio.color_picker = None;
            }
            studio.field_error = None;
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_step_metric(&mut self, metric: ThemeStudioMetric, delta: i8) {
        self.theme_studio_cancel_field();
        let dir = f32::from(delta.signum());
        if let Some(studio) = self.settings.theme_studio_mut() {
            let d = &mut studio.draft;
            match metric {
                ThemeStudioMetric::FontSize => {
                    let cur = d.font_size.unwrap_or(16.0);
                    d.font_size = Some((cur + dir * 0.5).clamp(12.0, 28.0));
                }
                ThemeStudioMetric::LineHeight => {
                    let cur = d.line_height.unwrap_or(1.5);
                    d.line_height = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(1.1, 2.4));
                }
                ThemeStudioMetric::ParagraphGap => {
                    let cur = d.paragraph_gap.unwrap_or(0.8);
                    d.paragraph_gap = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.3, 2.5));
                }
                ThemeStudioMetric::LetterSpacing => {
                    let cur = d.letter_spacing.unwrap_or(0.0);
                    d.letter_spacing = Some(((cur + dir * 0.005) * 1000.0).round() / 1000.0)
                        .map(|v| v.clamp(-0.05, 0.25));
                }
                ThemeStudioMetric::ContentWidth => {
                    let cur = i32::from(d.content_width.unwrap_or(720));
                    d.content_width =
                        Some((cur + i32::from(delta.signum()) * 20).clamp(480, 1600) as u16);
                }
                ThemeStudioMetric::HeadingsWeight => {
                    let cur = i32::from(d.headings_weight.unwrap_or(600));
                    d.headings_weight =
                        Some((cur + i32::from(delta.signum()) * 100).clamp(100, 900) as u16);
                }
                ThemeStudioMetric::HeadingsLineHeight => {
                    let cur = d.headings_line_height.unwrap_or(1.25);
                    d.headings_line_height = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(1.0, 2.0));
                }
                ThemeStudioMetric::HeadingsMarginTop => {
                    let cur = d.headings_margin_top.unwrap_or(1.25);
                    d.headings_margin_top = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.0, 8.0));
                }
                ThemeStudioMetric::HeadingsMarginBottom => {
                    let cur = d.headings_margin_bottom.unwrap_or(0.4);
                    d.headings_margin_bottom = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.0, 8.0));
                }
                ThemeStudioMetric::HeadingScale(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        let cur = h.scale.unwrap_or(1.5);
                        h.scale = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                            .map(|v| v.clamp(0.7, 4.0));
                    }
                }
                ThemeStudioMetric::HeadingWeight(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        let cur = i32::from(h.weight.or(d.headings_weight).unwrap_or(600));
                        h.weight =
                            Some((cur + i32::from(delta.signum()) * 100).clamp(100, 900) as u16);
                    }
                }
                ThemeStudioMetric::HeadingLineHeight(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        let cur = h.line_height.or(d.headings_line_height).unwrap_or(1.25);
                        h.line_height = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                            .map(|v| v.clamp(1.0, 2.0));
                    }
                }
                ThemeStudioMetric::HeadingMarginTop(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        let cur = h.margin_top.or(d.headings_margin_top).unwrap_or(1.25);
                        h.margin_top = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                            .map(|v| v.clamp(0.0, 8.0));
                    }
                }
                ThemeStudioMetric::HeadingMarginBottom(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        let cur = h.margin_bottom.or(d.headings_margin_bottom).unwrap_or(0.4);
                        h.margin_bottom = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                            .map(|v| v.clamp(0.0, 8.0));
                    }
                }
                ThemeStudioMetric::QuoteBarWidth => {
                    let cur = d.blockquote.bar_width.unwrap_or(3.0);
                    d.blockquote.bar_width = Some((cur + dir * 0.5).clamp(1.0, 12.0));
                }
                ThemeStudioMetric::QuoteIndent => {
                    let cur = d.blockquote.indent.unwrap_or(20.0);
                    d.blockquote.indent = Some((cur + dir * 2.0).clamp(4.0, 64.0));
                }
                ThemeStudioMetric::QuoteRadius => {
                    let cur = d.blockquote.radius.unwrap_or(4.0);
                    d.blockquote.radius = Some((cur + dir * 1.0).clamp(0.0, 24.0));
                }
                ThemeStudioMetric::InlineCodeScale => {
                    let cur = d.inline_code.scale.unwrap_or(0.85);
                    d.inline_code.scale = Some(((cur + dir * 0.02) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.6, 1.2));
                }
                ThemeStudioMetric::InlineCodeRadius => {
                    let cur = d.inline_code.radius.unwrap_or(4.0);
                    d.inline_code.radius = Some((cur + dir).clamp(0.0, MAX_CONTENT_RADIUS));
                }
                ThemeStudioMetric::CodeScale => {
                    let cur = d.code_block.scale.unwrap_or(0.85);
                    d.code_block.scale = Some(((cur + dir * 0.02) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.6, 1.2));
                }
                ThemeStudioMetric::CodeLineHeight => {
                    let cur = d.code_block.line_height.unwrap_or(1.45);
                    d.code_block.line_height = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(1.0, 2.2));
                }
                ThemeStudioMetric::CodeRadius => {
                    let cur = d.code_block.radius.unwrap_or(6.0);
                    d.code_block.radius = Some((cur + dir).clamp(0.0, MAX_CONTENT_RADIUS));
                }
                ThemeStudioMetric::TableScale => {
                    let cur = d.table.scale.unwrap_or(0.88);
                    d.table.scale = Some(((cur + dir * 0.02) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.6, 1.2));
                }
                ThemeStudioMetric::TableRadius => {
                    let cur = d.table.radius.unwrap_or(6.0);
                    d.table.radius = Some((cur + dir).clamp(0.0, MAX_CONTENT_RADIUS));
                }
                ThemeStudioMetric::ListIndent => {
                    let cur = d.list.indent.unwrap_or(2.0);
                    d.list.indent = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(1.0, 4.0));
                }
                ThemeStudioMetric::ListGap => {
                    let cur = d.list.gap.unwrap_or(0.25);
                    d.list.gap = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.0, 1.5));
                }
                ThemeStudioMetric::HrHeight => {
                    let cur = d.hr.height.unwrap_or(2.0);
                    d.hr.height = Some((cur + dir * 0.5).clamp(0.5, 8.0));
                }
                ThemeStudioMetric::HrMargin => {
                    let cur = d.hr.margin.unwrap_or(1.2);
                    d.hr.margin = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.0, 8.0));
                }
                ThemeStudioMetric::WikilinkRadius => {
                    let cur = d.wikilink.radius.unwrap_or(5.0);
                    d.wikilink.radius = Some((cur + dir * 1.0).clamp(0.0, 16.0));
                }
                ThemeStudioMetric::StrongWeight => {
                    let cur = i32::from(d.strong.weight.unwrap_or(700));
                    d.strong.weight =
                        Some((cur + i32::from(delta.signum()) * 100).clamp(100, 900) as u16);
                }
            }
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_cycle_choice(&mut self, choice: ThemeStudioChoice) {
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            let d = &mut studio.draft;
            match choice {
                ThemeStudioChoice::TintedTab => {
                    d.tinted_tab = Some(!d.tinted_tab.unwrap_or(true));
                }
                ThemeStudioChoice::HeadingsAlign => {
                    d.headings_align = Some(match d.headings_align.unwrap_or(HeadingAlign::Left) {
                        HeadingAlign::Left => HeadingAlign::Center,
                        HeadingAlign::Center => HeadingAlign::Left,
                    });
                }
                ThemeStudioChoice::HeadingAlign(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        h.align = Some(match h.align.unwrap_or(HeadingAlign::Left) {
                            HeadingAlign::Left => HeadingAlign::Center,
                            HeadingAlign::Center => HeadingAlign::Left,
                        });
                    }
                }
                ThemeStudioChoice::HeadingRule(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        h.rule = Some(match h.rule.unwrap_or(HeadingRule::None) {
                            HeadingRule::None => HeadingRule::Below,
                            HeadingRule::Below => HeadingRule::Double,
                            HeadingRule::Double => HeadingRule::LeftBar,
                            HeadingRule::LeftBar => HeadingRule::None,
                        });
                    }
                }
                ThemeStudioChoice::QuoteStyle => {
                    d.blockquote.style =
                        Some(match d.blockquote.style.unwrap_or(QuoteStyle::Bar) {
                            QuoteStyle::Bar => QuoteStyle::Tinted,
                            QuoteStyle::Tinted => QuoteStyle::Plain,
                            QuoteStyle::Plain => QuoteStyle::Bar,
                        });
                }
                ThemeStudioChoice::CodeStyle => {
                    d.code_block.style = Some(
                        match d.code_block.style.unwrap_or(plinth_theme::CodeStyle::Flat) {
                            plinth_theme::CodeStyle::Flat => plinth_theme::CodeStyle::Outline,
                            plinth_theme::CodeStyle::Outline => plinth_theme::CodeStyle::Flat,
                        },
                    );
                }
                ThemeStudioChoice::TableStyle => {
                    d.table.style = Some(match d.table.style.unwrap_or(TableStyle::Grid) {
                        TableStyle::Grid => TableStyle::Horizontal,
                        TableStyle::Horizontal => TableStyle::Striped,
                        TableStyle::Striped => TableStyle::GridStriped,
                        TableStyle::GridStriped => TableStyle::Grid,
                    });
                }
                ThemeStudioChoice::ListBullet => {
                    d.list.bullet = Some(match d.list.bullet.unwrap_or(ListBullet::Disc) {
                        ListBullet::Disc => ListBullet::Dash,
                        ListBullet::Dash => ListBullet::Square,
                        ListBullet::Square => ListBullet::Twin,
                        ListBullet::Twin => ListBullet::Ring,
                        ListBullet::Ring => ListBullet::Diamond,
                        ListBullet::Diamond => ListBullet::None,
                        ListBullet::None => ListBullet::Disc,
                    });
                }
                ThemeStudioChoice::LinkUnderline => {
                    d.link.underline =
                        Some(match d.link.underline.unwrap_or(LinkUnderline::Default) {
                            LinkUnderline::Default | LinkUnderline::Always => LinkUnderline::Hover,
                            LinkUnderline::Hover => LinkUnderline::None,
                            LinkUnderline::None => LinkUnderline::Always,
                        });
                }
                ThemeStudioChoice::WikilinkStyle => {
                    d.wikilink.style = Some(match d.wikilink.style.unwrap_or_default() {
                        plinth_theme::WikilinkStyle::Button => plinth_theme::WikilinkStyle::Pill,
                        plinth_theme::WikilinkStyle::Pill => plinth_theme::WikilinkStyle::Text,
                        plinth_theme::WikilinkStyle::Text => plinth_theme::WikilinkStyle::Button,
                    });
                }
                ThemeStudioChoice::EmStyle => {
                    d.em.em_font = Some(!d.em.em_font.unwrap_or(false));
                }
            }
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_apply_source(&mut self) -> bool {
        self.theme_studio_apply_source_internal(true)
    }

    fn theme_studio_apply_source_internal(&mut self, notify_ok: bool) -> bool {
        let Some((source, dark)) = self
            .settings
            .theme_studio()
            .map(|s| (s.source_editor.text().to_owned(), s.draft.dark))
        else {
            return false;
        };
        match ThemeDraft::from_toml(&source, dark) {
            Ok(parsed) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.draft = parsed;
                    studio.color_picker = None;
                    studio.source_dirty = false;
                    studio.source_error = None;
                    studio.field_error = None;
                }
                self.theme_studio_sync_preview(false);
                if notify_ok {
                    self.flash_done(t!("settings-studio-source-applied"));
                }
                true
            }
            Err(err) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.source_error = Some(err.to_string());
                }
                self.request_redraw();
                false
            }
        }
    }

    pub(crate) fn theme_studio_sync_source_from_draft(&mut self) {
        if let Some(studio) = self.settings.theme_studio_mut() {
            let toml = studio.draft.to_toml();
            studio.set_source_toml(&toml);
            studio.source_dirty = false;
            studio.source_error = None;
        }
        self.request_redraw();
    }

    pub(crate) fn theme_studio_reset(&mut self) {
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.draft = studio.baseline.clone();
            studio.color_picker = None;
            studio.field_error = None;
            studio.source_error = None;
        }
        self.theme_studio_sync_preview(true);
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl App {
    fn with_studio_font_candidates(
        &mut self,
        f: impl FnOnce(&mut super::ThemeStudioState, &[plinth_theme::FontCandidate<'_>]),
    ) {
        let installed_owned = plinth_render::installed_fonts();
        let candidates = self.installed_font_candidates(&installed_owned);
        if let Some(studio) = self.settings.theme_studio_mut() {
            f(studio, &candidates);
        }
    }

    pub(crate) fn theme_studio_save(&mut self) {
        use crate::app::NoticeKind;
        if !self.theme_studio_commit_pending_source() {
            return;
        }
        let Some(studio) = self.settings.theme_studio() else {
            return;
        };
        let draft = studio.draft.clone();
        let id = &draft.id;
        let name = draft.name.clone();
        let source_copy = studio.source_copy;
        let result = self
            .theme
            .registry
            .ensure_directory()
            .map_err(|e| e.to_string())
            .and_then(|root| {
                if source_copy {
                    crate::theme::install::from_toml(id, studio.source_editor.text(), &root)
                        .map_err(|e| e.message())
                } else {
                    let source = draft.try_to_toml().map_err(|e| e.to_string())?;
                    crate::theme::install::upsert_toml(id, &source, &root)
                }
            });
        match result {
            Ok(saved_id) => {
                self.settings.theme_mixer.recipe = None;
                self.theme.preview = None;
                self.theme.preview_rev = self.theme.preview_rev.wrapping_add(1);
                self.reload_themes();
                self.activate_saved_draft(&saved_id, &draft);
                if source_copy {
                    self.close_theme_studio();
                } else if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.baseline = studio.draft.clone();
                    studio.preview_theme = Some(Arc::clone(&self.theme.active));
                    studio.source_dirty = false;
                    studio.source_error = None;
                }
                self.notify(NoticeKind::Done, t!("settings-studio-saved", name = name));
            }
            Err(error) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.source_error = Some(error.clone());
                }
                self.notify(
                    NoticeKind::Error,
                    t!("settings-theme-install-failed", error = error),
                );
            }
        }
        self.request_redraw();
    }

    pub(crate) fn theme_studio_open_in_editor(&mut self) {
        use crate::app::NoticeKind;
        if !self.theme_studio_commit_pending_source() {
            return;
        }
        let Some(draft) = self.settings.theme_studio().map(|s| s.draft.clone()) else {
            return;
        };
        let id = &draft.id;
        let result = self
            .theme
            .registry
            .ensure_directory()
            .map_err(|e| e.to_string())
            .and_then(|root| {
                let toml = draft.try_to_toml().map_err(|e| e.to_string())?;
                crate::theme::install::upsert_toml(id, &toml, &root)
                    .map(|saved_id| root.join(saved_id).join("theme.toml"))
            });
        match result {
            Ok(toml_path) => {
                self.settings.theme_mixer.recipe = None;
                self.theme.preview = None;
                self.theme.preview_rev = self.theme.preview_rev.wrapping_add(1);
                self.reload_themes();
                self.activate_saved_draft(id, &draft);
                self.close_settings();
                self.open_path(&toml_path);
            }
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("settings-theme-install-failed", error = error),
                );
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl App {
    fn with_studio_font_candidates(
        &mut self,
        f: impl FnOnce(&mut super::ThemeStudioState, &[plinth_theme::FontCandidate<'_>]),
    ) {
        if let Some(studio) = self.settings.theme_studio_mut() {
            f(studio, &[]);
        }
    }

    pub(crate) fn theme_studio_save(&mut self) {}
    pub(crate) fn theme_studio_open_in_editor(&mut self) {}
}
