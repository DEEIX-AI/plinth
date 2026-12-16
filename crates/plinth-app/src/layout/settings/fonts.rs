//! 外观与主题工作室共用的字体链、试排和字库筛选布局。

use super::*;
use crate::app::settings::{FontFilter, FontSubpageState, FontTab};
use plinth_i18n::t;

const FONT_CHAIN_ROW_H: f32 = 34.;
const FONT_CATALOG_ROW_H: f32 = 68.;
const CHARSET_H: f32 = 40.;
const CUSTOM_ERR_H: f32 = 18.0;
const ICON_BTN: f32 = 24.0;
const ICON_GAP: f32 = 4.0;

/// 降级链单行及其排序、移除按钮区域。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontChainRowLayout {
    pub row: Rect,
    pub grip: Rect,
    pub remove: Rect,
}

/// 字体二级页面的完整几何。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FontSubpageLayout {
    pub setting: Setting,
    /// 固定区和列表共同的裁切边界。
    pub body: Rect,
    /// 仅列表接受滚动位移和滚动条命中。
    pub scroll_body: Rect,
    pub panel: Option<FontPanel>,
    pub empty_row: Rect,
    pub chain_header: Rect,
    pub chain_card: Rect,
    pub chain_offset: f32,
    pub chain_max_scroll: f32,
    pub reset_button: Rect,
    pub chain_rows: Vec<FontChainRowLayout>,
    pub sample: Rect,
    pub sample_clear: Option<Rect>,
    pub search: Rect,
    pub search_clear: Option<Rect>,
    /// 独立滚动的字库结果卡片。
    pub catalog_card: Rect,
    pub tab: FontTab,
    pub filter_toggle: Rect,
    pub browse: Option<Rect>,
    pub empty_library: bool,
    pub count: Rect,
    pub custom_error_rect: Option<Rect>,
    /// 本机和已下载页使用字族下标，在线页使用清单下标。
    pub catalog_rows: Vec<(usize, Rect)>,
    pub catalog_separators: Vec<Rect>,
    pub content_h: f32,
}

impl FontSubpageLayout {
    pub(crate) fn compute(
        body: Rect,
        state: &FontSubpageState,
        chain_len: usize,
        catalog_indices: &[usize],
        scroll: f32,
        mut measure: impl FnMut(&str) -> f32,
    ) -> Self {
        let setting = state.setting;
        let reset_w = measure(t!("settings-font-reset"));

        let x = body.x + SETTINGS_PAD;
        let group_w = (body.w - SETTINGS_PAD * 2.0).max(0.0);
        let sep_x = x + SETTINGS_INSET;
        let sep_w = (group_w - SETTINGS_INSET * 2.0).max(0.0);
        let tab = state.tab;
        let mut y = body.y + 6.;
        let chain_header = Rect::new(x, y, group_w, if chain_len > 0 { 28. } else { 0. });
        let reset_w = (reset_w + 20.).clamp(68., 132.);
        let reset_button = Rect::new(x + group_w - reset_w, y, reset_w, 24.);
        // 长列表单独滚动，给试排、搜索和字库保留空间。
        let visible = ((body.h - 265.).min(body.h * 0.33) / FONT_CHAIN_ROW_H)
            .floor()
            .clamp(2., 5.) as usize;
        let chain_card = Rect::new(
            x,
            chain_header.bottom(),
            group_w,
            chain_len.min(visible) as f32 * FONT_CHAIN_ROW_H,
        );
        let chain_max_scroll = chain_len.saturating_sub(visible) as f32 * FONT_CHAIN_ROW_H;
        let chain_offset = state.chain_scroll.clamp(0., chain_max_scroll);
        let chain_rows = (0..chain_len)
            .map(|i| {
                let row = Rect::new(
                    x,
                    chain_card.y + i as f32 * FONT_CHAIN_ROW_H - chain_offset,
                    group_w,
                    FONT_CHAIN_ROW_H,
                );
                let grip = Rect::new(
                    row.right() - SETTINGS_INSET - ICON_BTN,
                    row.y + (row.h - ICON_BTN) / 2.,
                    ICON_BTN,
                    ICON_BTN,
                );
                let remove = Rect::new(grip.x - ICON_GAP - ICON_BTN, grip.y, ICON_BTN, ICON_BTN);
                FontChainRowLayout { row, grip, remove }
            })
            .collect();
        if chain_len > 0 {
            y = chain_card.bottom() + 14.;
        }
        let sample = Rect::new(x, y, group_w, SETTINGS_CONTROL_H + 4.);
        let sample_clear = (!state.sample.text().is_empty() && tab != FontTab::Online)
            .then(|| search_clear_button(sample, sample.right()));
        let toggle_w = (measure(t!("settings-font-filters")) + 52.).clamp(80., 120.);
        let filter_toggle = Rect::new(
            x + group_w - toggle_w,
            sample.bottom() + 8.,
            toggle_w,
            SETTINGS_CONTROL_H + 2.,
        );
        let search = Rect::new(
            x,
            filter_toggle.y,
            (group_w - toggle_w - 8.).max(0.),
            filter_toggle.h,
        );
        let search_clear =
            (!state.search.text().is_empty()).then(|| search_clear_button(search, search.right()));
        let count = Rect::new(x + 2., search.bottom() + 3., group_w - 4., 30.);
        let panel = state
            .show_filters
            .then(|| FontPanel::compute(body, filter_toggle, state, &mut measure));
        y = count.bottom() + 2.;
        let custom_error_rect =
            (state.custom_error.is_some() || state.import_note.is_some()).then(|| {
                let err = Rect::new(x, y - 4., group_w, CUSTOM_ERR_H);
                y += CUSTOM_ERR_H;
                err
            });
        let catalog_top = y;
        let scroll_body = Rect::new(body.x, y, body.w, (body.bottom() - y).max(0.));
        let empty_library = tab == FontTab::Downloaded
            && catalog_indices.is_empty()
            && state.filters.is_empty()
            && state.search.text().is_empty();
        let drawn = super::super::drawn_scroll(scroll);
        y -= drawn;
        let row_h = Self::row_height(state);
        let empty_row = Rect::new(sep_x, y, sep_w, FONT_CATALOG_ROW_H);
        let mut catalog_rows = Vec::with_capacity(catalog_indices.len());
        let mut catalog_separators = Vec::new();
        let browse = empty_library.then(|| {
            let w = (measure(t!("settings-font-browse")) + 26.).min(sep_w);
            Rect::new(sep_x + (sep_w - w) / 2., y + 60., w, SETTINGS_CONTROL_H)
        });
        if catalog_indices.is_empty() {
            y += if browse.is_some() {
                114.
            } else {
                FONT_CATALOG_ROW_H
            };
        } else {
            for (row_i, &installed_idx) in catalog_indices.iter().enumerate() {
                if row_i > 0 {
                    catalog_separators.push(Rect::new(sep_x, y, sep_w, 1.0));
                }
                catalog_rows.push((installed_idx, Rect::new(x, y, group_w, row_h)));
                y += row_h;
            }
        }
        let end = y + drawn;
        let catalog_card = Rect::new(
            x,
            catalog_top,
            group_w,
            (end.min(body.bottom()) - catalog_top).max(0.0),
        );
        let content_h = (end - scroll_body.y + SETTINGS_BOTTOM).max(0.0);

        Self {
            setting,
            body,
            scroll_body,
            chain_header,
            search,
            search_clear,
            sample,
            sample_clear,
            panel,
            empty_row,
            chain_card,
            chain_offset,
            chain_max_scroll,
            reset_button,
            chain_rows,
            catalog_card,
            tab,
            filter_toggle,
            browse,
            empty_library,
            count,
            custom_error_rect,
            catalog_rows,
            catalog_separators,
            content_h,
        }
    }

    pub fn row_height(state: &FontSubpageState) -> f32 {
        if state.show_charset() {
            FONT_CATALOG_ROW_H + CHARSET_H
        } else {
            FONT_CATALOG_ROW_H
        }
    }

    pub fn drop_index(&self, x: f32, y: f32) -> Option<usize> {
        (!self.chain_rows.is_empty() && self.chain_card.inset(-12., -14.).contains(x, y))
            .then(|| self.chain_index(y))
    }

    fn chain_index(&self, y: f32) -> usize {
        (((y - self.chain_card.y + self.chain_offset) / FONT_CHAIN_ROW_H) as usize)
            .min(self.chain_rows.len().saturating_sub(1))
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_h - self.scroll_body.h).max(0.0)
    }

    pub fn package_button(row: Rect) -> Rect {
        Rect::new(
            row.right() - SETTINGS_INSET - 78.0,
            row.y + (row.h - SETTINGS_CONTROL_H) * 0.5,
            78.0,
            SETTINGS_CONTROL_H,
        )
    }

    pub fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        if !self.body.contains(x, y) {
            return None;
        }
        if let Some(panel) = &self.panel
            && panel.rect.contains(x, y)
        {
            return panel.part_at(x, y);
        }
        if self.search_clear.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::FontCatalogSearchClear);
        }
        if self.search.contains(x, y) {
            return Some(SettingsPart::FontCatalogSearch);
        }
        if self.sample_clear.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::FontSampleClear);
        }
        if self.tab != FontTab::Online && self.sample.contains(x, y) {
            return Some(SettingsPart::FontSample);
        }
        if self.panel.is_some() {
            return Some(SettingsPart::FontFilters);
        }
        if !self.chain_rows.is_empty() {
            if self.reset_button.contains(x, y) {
                return Some(SettingsPart::FontChainReset);
            }
            if self.chain_card.contains(x, y) {
                let i = self.chain_index(y);
                let entry = &self.chain_rows[i];
                if entry.remove.contains(x, y) {
                    return Some(SettingsPart::FontChainRemove(i));
                }
                if self.chain_rows.len() > 1 && entry.grip.contains(x, y) {
                    return Some(SettingsPart::FontChainDrag(i));
                }
                return None;
            }
        }
        if self.filter_toggle.contains(x, y) {
            return Some(SettingsPart::FontFilters);
        }
        if !self.scroll_body.contains(x, y) {
            return None;
        }
        if self.browse.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::FontTab(FontTab::Online));
        }
        if let Some(&(installed_idx, row)) =
            self.catalog_rows.iter().find(|(_, r)| r.contains(x, y))
        {
            if self.tab != FontTab::Local && Self::package_button(row).contains(x, y) {
                return Some(SettingsPart::FontPackageAction(installed_idx));
            }
            return Some(SettingsPart::FontCatalogRow(installed_idx));
        }
        None
    }
}

/// 独立浮层，底部操作栏固定。中间的选项按实测宽度换行并独立滚动。
#[derive(Debug, Clone, PartialEq)]
pub struct FontPanel {
    pub rect: Rect,
    pub viewport: Rect,
    pub offset: f32,
    pub max_scroll: f32,
    pub labels: Vec<(&'static str, Rect)>,
    pub chips: Vec<(SettingsPart, Rect)>,
    pub import: Rect,
    pub refresh: Rect,
    pub reset: Rect,
    pub done: Rect,
}

impl FontPanel {
    fn compute(
        body: Rect,
        trigger: Rect,
        state: &FontSubpageState,
        measure: &mut impl FnMut(&str) -> f32,
    ) -> Self {
        use SettingsPart::*;
        let desktop = !crate::font_library::PACKAGES.is_empty();
        let width = (body.w - 2. * SETTINGS_PAD).clamp(0., 520.);
        let x = trigger.right() - width;
        let left = x + 14.;
        let right = trigger.right() - 14.;
        let inner = (right - left).max(0.);
        let mut labels = Vec::new();
        let mut chips = Vec::new();
        let mut height = 0.;
        let mut group = |label: &'static str, values: Vec<(SettingsPart, &str)>| {
            let label_w = if inner > 330. { 48. } else { 44. };
            let start = left + label_w;
            labels.push((label, Rect::new(left, height, label_w - 4., 24.)));
            let mut pen = start;
            for (part, text) in values {
                let w = (measure(text).ceil() + 14.).min((right - start).max(0.));
                if pen > start && pen + w > right {
                    pen = start;
                    height += 28.;
                }
                chips.push((part, Rect::new(pen, height, w, 24.)));
                pen += w + 3.;
            }
            height += 32.;
        };
        let scopes = crate::app::settings::FontTab::ALL
            .into_iter()
            .take(if desktop { 3 } else { 1 })
            .map(|tab| (FontTab(tab), tab.label()))
            .collect::<Vec<_>>();
        group(t!("settings-font-library"), scopes);
        for facet in crate::app::settings::FontFacet::ALL {
            if facet == crate::app::settings::FontFacet::Source
                && state.tab != crate::app::settings::FontTab::Local
            {
                continue;
            }
            let mut values = vec![(FontFacet(facet), t!("settings-font-filter-any"))];
            values.extend(
                facet
                    .options()
                    .iter()
                    .map(|&f| (FontCatalogFilter(f), f.label())),
            );
            group(facet.label(), values);
        }
        let mut flags = vec![(
            FontCatalogFilter(FontFilter::Recommended),
            FontFilter::Recommended.label(),
        )];
        if state.tab != crate::app::settings::FontTab::Online {
            flags.push((
                FontCatalogFilter(FontFilter::Complete),
                FontFilter::Complete.label(),
            ));
        }
        group(t!("settings-font-more"), flags);
        const FIXED: f32 = 34. + SETTINGS_CONTROL_H;
        // 优先向下展开；下方空间不足且上方更宽裕时向上弹出，保留触发按钮。
        let below = body.bottom() - trigger.bottom() - 12.;
        let above = trigger.y - body.y - 12.;
        let upward = below < height + FIXED && above > below;
        let available = if upward { above } else { below };
        let h = (height + FIXED).min(available.max((body.h - 12.).min(FIXED + 32.)));
        let y = if upward {
            (trigger.y - h - 6.).max(body.y + 6.)
        } else {
            (trigger.bottom() + 6.).min(body.bottom() - h - 6.)
        };
        let rect = Rect::new(x, y, width, h);
        let viewport = Rect::new(x, y + 12., width, (h - FIXED).max(0.));
        let max_scroll = (height - viewport.h).max(0.);
        let offset = state.panel_scroll.clamp(0., max_scroll);
        for r in labels
            .iter_mut()
            .map(|(_, r)| r)
            .chain(chips.iter_mut().map(|(_, r)| r))
        {
            r.y += viewport.y - offset;
        }
        let bottom = rect.bottom() - SETTINGS_CONTROL_H - 11.;
        let done_w = (inner * 0.31).clamp(82., 132.);
        let done = Rect::new(right - done_w, bottom, done_w, SETTINGS_CONTROL_H);
        let reset = Rect::new(done.x - 62., bottom, 56., SETTINGS_CONTROL_H);
        let import = Rect::new(
            left,
            bottom,
            (reset.x - left - 44.).clamp(0., 112.),
            SETTINGS_CONTROL_H,
        );
        let refresh = Rect::new(import.right() + 6., bottom, 28., SETTINGS_CONTROL_H);
        Self {
            rect,
            viewport,
            offset,
            max_scroll,
            labels,
            chips,
            import,
            refresh,
            reset,
            done,
        }
    }
    fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        use SettingsPart::*;
        if self.done.contains(x, y) {
            return Some(FontFilters);
        }
        if self.reset.contains(x, y) {
            return Some(FontCatalogFilter(FontFilter::All));
        }
        if !crate::font_library::PACKAGES.is_empty() {
            if self.import.contains(x, y) {
                return Some(FontImport);
            }
            if self.refresh.contains(x, y) {
                return Some(FontCatalogRefresh);
            }
        }
        if self.viewport.contains(x, y) {
            return self
                .chips
                .iter()
                .find(|(_, r)| r.contains(x, y))
                .map(|(part, _)| *part);
        }
        None
    }
}
