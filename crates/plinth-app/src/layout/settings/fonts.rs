//! 外观与主题工作室共用的字体链、试排和字库筛选布局。

use super::*;
use crate::app::settings::{FontFacet, FontFilter, FontSubpageState, FontTab};
use plinth_i18n::t;

/// 顶部实时合成效果预览头高度（仅在已配置自定义字体时展开）。
pub const FONT_CHAIN_PREVIEW_H: f32 = 44.0;
/// 降级链中每一行的高度（逻辑像素）。
pub const FONT_CHAIN_ROW_H: f32 = 42.0;
/// 已安装字库目录中每一行的高度（逻辑像素）。
pub const FONT_CATALOG_ROW_H: f32 = 68.0;
const SUMMARY_H: f32 = 28.0;
const TOOLBAR_PAD: f32 = 12.0;
const TOOLBAR_GAP: f32 = 10.0;
const CUSTOM_ERR_H: f32 = 18.0;
const ICON_BTN: f32 = 24.0;
const ICON_GAP: f32 = 4.0;

/// 降级链单行及其排序、移除按钮区域。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontChainRowLayout {
    pub row: Rect,
    pub up: Rect,
    pub down: Rect,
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
    pub chain_summary: Rect,
    pub has_chain: bool,
    pub empty_row: Rect,
    /// 已配置降级链时顶部卡片（含实时效果预览行与有序降级链）。
    pub chain_card: Rect,
    pub chain_preview: Rect,
    pub reset_button: Rect,
    pub chain_rows: Vec<FontChainRowLayout>,
    pub chain_separators: Vec<Rect>,
    /// 统一已安装字库容器卡片（搜索、试排、多维筛选与结果）。
    pub catalog_card: Rect,
    pub tab: FontTab,
    pub tab_track: Rect,
    pub tab_rects: Vec<Rect>,
    pub search: Rect,
    pub search_clear: Option<Rect>,
    pub refresh: Rect,
    pub import: Rect,
    pub filter_toggle: Rect,
    pub browse: Option<Rect>,
    pub empty_library: bool,
    pub sample: Rect,
    pub sample_clear: Option<Rect>,
    pub facet_rects: Vec<(FontFacet, Rect)>,
    pub count: Rect,
    pub filter_rects: Vec<(FontFilter, Rect)>,
    pub custom_error_rect: Option<Rect>,
    pub catalog_toolbar_sep: Rect,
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
        let has_chain = chain_len > 0;
        let chain_summary = Rect::new(x, body.y + 2.0, group_w, SUMMARY_H);
        let mut y = chain_summary.bottom() + 6.0;
        let catalog_top = y;
        let tab = state.tab;
        let mut toolbar_y = y + TOOLBAR_PAD;
        let search_x = x + TOOLBAR_PAD;
        let width = (group_w - TOOLBAR_PAD * 2.0).max(0.0);
        let import_w = (measure(t!("settings-font-import")) + 22.).clamp(74., 112.);
        let import = Rect::new(
            search_x + width - import_w,
            toolbar_y,
            import_w,
            SETTINGS_CONTROL_H,
        );
        let tab_track = Rect::new(
            search_x,
            toolbar_y,
            width - import_w - TOOLBAR_GAP,
            SETTINGS_CONTROL_H,
        );
        let mut tab_rects = Vec::new();
        if !crate::font_library::PACKAGES.is_empty() {
            let cell = tab_track.w / FontTab::ALL.len() as f32;
            for i in 0..FontTab::ALL.len() {
                tab_rects.push(Rect::new(
                    search_x + i as f32 * cell,
                    toolbar_y,
                    cell,
                    SETTINGS_CONTROL_H,
                ));
            }
            toolbar_y = tab_track.bottom() + 8.0;
        }
        let toggle_w = (measure(t!("settings-font-filters")) + 47.).clamp(78., 110.);
        let filter_toggle = Rect::new(
            search_x + width - toggle_w,
            toolbar_y,
            toggle_w,
            SETTINGS_CONTROL_H,
        );
        let refresh = if tab == FontTab::Local {
            Rect::new(
                filter_toggle.x - 6. - SETTINGS_CONTROL_H,
                toolbar_y,
                SETTINGS_CONTROL_H,
                SETTINGS_CONTROL_H,
            )
        } else {
            Rect::default()
        };
        let search_w = if tab == FontTab::Local {
            refresh.x
        } else {
            filter_toggle.x
        } - search_x
            - 8.;
        let search = Rect::new(search_x, toolbar_y, search_w, SETTINGS_CONTROL_H);
        let search_clear =
            (!state.search.text().is_empty()).then(|| search_clear_button(search, search.right()));
        let result = t!(
            "settings-font-results",
            count = catalog_indices.len().to_string()
        );
        let count_w = measure(&result) + 4.;
        let count = Rect::new(
            search_x + width - count_w,
            search.bottom() + 8.,
            count_w,
            SETTINGS_CONTROL_H,
        );
        let sample = Rect::new(
            search_x,
            count.y,
            (count.x - search_x - 12.).max(0.),
            SETTINGS_CONTROL_H,
        );
        let sample_clear = (tab != FontTab::Online && !state.sample.text().is_empty())
            .then(|| search_clear_button(sample, sample.right()));
        y = sample.bottom() + 10.0;
        let filters = &state.filters;
        // 下拉项始终由本机菜单或应用的浮层承载。六个触发按钮等分整行，
        // 窗口过窄时稳定地分成两行，不随当前选中的文案来回换行。
        let gap = FilterLine::GAP;
        let facets = if tab == FontTab::Local {
            &FontFacet::ALL[..]
        } else {
            &FontFacet::ALL[..5]
        };
        let mut filter_rects = Vec::new();
        let mut facet_rects = Vec::new();
        let empty_library = tab == FontTab::Downloaded
            && catalog_indices.is_empty()
            && filters.is_empty()
            && state.search.text().is_empty();
        if empty_library {
            y = toolbar_y + 4.;
        } else if state.show_filters {
            let columns = if width >= 438.0 { facets.len() } else { 3 };
            let cell = ((width + gap) / columns as f32 - gap).max(0.0);

            for (i, &facet) in facets.iter().enumerate() {
                if i > 0 && i % columns == 0 {
                    y += FilterLine::HEIGHT + gap;
                }
                let left = search_x + (i % columns) as f32 * (cell + gap);
                facet_rects.push((facet, Rect::new(left, y, cell, FilterLine::HEIGHT)));
            }
            let mut line = FilterLine::new(search_x, y + FilterLine::HEIGHT + gap, width);

            for filter in [
                FontFilter::Recommended,
                FontFilter::Complete,
                FontFilter::All,
            ] {
                if tab == FontTab::Online && filter == FontFilter::Complete {
                    continue;
                }
                if filter != FontFilter::All || !filters.is_empty() {
                    filter_rects.push((filter, line.next(measure(filter.label()) + 20.0)));
                }
            }
            y = line.y + FilterLine::HEIGHT + 10.;
        }
        let custom_error_rect = if state.custom_error.is_some() || state.import_note.is_some() {
            let err = Rect::new(x + SETTINGS_INSET, y - 4.0, sep_w, CUSTOM_ERR_H);
            y += CUSTOM_ERR_H;
            Some(err)
        } else {
            None
        };

        let catalog_toolbar_sep = Rect::new(x + 1.0, y, (group_w - 2.0).max(0.0), 1.0);
        let top = catalog_toolbar_sep.bottom();
        let scroll_body = Rect::new(body.x, top, body.w, (body.bottom() - top).max(0.0));
        let drawn = super::super::drawn_scroll(scroll);
        y = top - drawn;
        let mut chain_card = Rect::default();
        let mut chain_preview = Rect::default();
        let mut reset_button = Rect::default();
        let mut chain_rows = Vec::with_capacity(chain_len);
        let mut chain_separators = Vec::new();

        if has_chain && state.chain_return_scroll.is_some() {
            let chain_top = y;
            chain_preview = Rect::new(x, y, group_w, FONT_CHAIN_PREVIEW_H);
            let reset_w_box = (reset_w + 20.0).clamp(68.0, 132.0);
            reset_button = Rect::new(
                x + group_w - SETTINGS_INSET - reset_w_box,
                y + (FONT_CHAIN_PREVIEW_H - 26.0) / 2.0,
                reset_w_box,
                26.0,
            );
            y += FONT_CHAIN_PREVIEW_H;
            chain_separators.push(Rect::new(x + 1.0, y, (group_w - 2.0).max(0.0), 1.0));
            y += 1.0;

            for i in 0..chain_len {
                if i > 0 {
                    chain_separators.push(Rect::new(sep_x, y, sep_w, 1.0));
                }
                let row = Rect::new(x, y, group_w, FONT_CHAIN_ROW_H);
                let remove = Rect::new(
                    row.right() - SETTINGS_INSET - ICON_BTN,
                    row.y + (row.h - ICON_BTN) / 2.0,
                    ICON_BTN,
                    ICON_BTN,
                );
                let down = Rect::new(remove.x - ICON_GAP - ICON_BTN, remove.y, ICON_BTN, ICON_BTN);
                let up = Rect::new(down.x - ICON_GAP - ICON_BTN, remove.y, ICON_BTN, ICON_BTN);
                chain_rows.push(FontChainRowLayout {
                    row,
                    up,
                    down,
                    remove,
                });
                y += FONT_CHAIN_ROW_H;
            }
            chain_card = Rect::new(x, chain_top, group_w, (y - chain_top).max(0.0));
            y += 6.0;
        }

        let empty_row = Rect::new(sep_x, y, sep_w, FONT_CATALOG_ROW_H);
        let mut catalog_rows = Vec::with_capacity(catalog_indices.len());
        let mut catalog_separators = Vec::new();
        let browse = (catalog_indices.is_empty() && tab == FontTab::Downloaded).then(|| {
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
                catalog_rows.push((installed_idx, Rect::new(x, y, group_w, FONT_CATALOG_ROW_H)));
                y += FONT_CATALOG_ROW_H;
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
            chain_summary,
            has_chain,
            empty_row,
            chain_card,
            chain_preview,
            reset_button,
            chain_rows,
            chain_separators,
            catalog_card,
            tab,
            tab_track,
            tab_rects,
            search,
            search_clear,
            refresh,
            import,
            filter_toggle,
            browse,
            empty_library,
            sample,
            sample_clear,
            facet_rects,
            count,
            filter_rects,
            custom_error_rect,
            catalog_toolbar_sep,
            catalog_rows,
            catalog_separators,
            content_h,
        }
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
        if self.has_chain && self.chain_summary.contains(x, y) {
            return Some(SettingsPart::FontChainToggle);
        }
        if let Some(i) = self.tab_rects.iter().position(|r| r.contains(x, y)) {
            return Some(SettingsPart::FontTab(FontTab::ALL[i]));
        }
        if !self.tab_rects.is_empty() && self.import.contains(x, y) {
            return Some(SettingsPart::FontImport);
        }
        if !self.empty_library {
            if self.filter_toggle.contains(x, y) {
                return Some(SettingsPart::FontFilters);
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
            if let Some(&(facet, _)) = self.facet_rects.iter().find(|(_, r)| r.contains(x, y)) {
                return Some(SettingsPart::FontFacet(facet));
            }
            if self.refresh.contains(x, y) {
                return Some(SettingsPart::FontCatalogRefresh);
            }
            if let Some(&(filter, _)) = self.filter_rects.iter().find(|(_, r)| r.contains(x, y)) {
                return Some(SettingsPart::FontCatalogFilter(filter));
            }
        }
        if !self.scroll_body.contains(x, y) {
            return None;
        }
        if self.browse.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::FontTab(FontTab::Online));
        }
        if !self.chain_rows.is_empty() && self.reset_button.contains(x, y) {
            return Some(SettingsPart::FontChainReset);
        }
        let len = self.chain_rows.len();
        for (i, row) in self.chain_rows.iter().enumerate() {
            if !row.row.contains(x, y) {
                continue;
            }
            if row.remove.contains(x, y) {
                return Some(SettingsPart::FontChainRemove(i));
            }
            if i > 0 && row.up.contains(x, y) {
                return Some(SettingsPart::FontChainUp(i));
            }
            if i + 1 < len && row.down.contains(x, y) {
                return Some(SettingsPart::FontChainDown(i));
            }
            return None;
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

struct FilterLine {
    left: f32,
    width: f32,
    x: f32,
    y: f32,
}

impl FilterLine {
    const HEIGHT: f32 = 26.0;
    const GAP: f32 = 6.0;

    fn new(left: f32, y: f32, width: f32) -> Self {
        Self {
            left,
            width,
            x: left,
            y,
        }
    }

    fn new_row(&mut self) {
        self.x = self.left;
        self.y += Self::HEIGHT + Self::GAP;
    }

    fn next(&mut self, w: f32) -> Rect {
        let width = w.ceil().min(self.width);
        if self.x > self.left && self.x + width > self.left + self.width {
            self.new_row();
        }
        let r = Rect::new(self.x, self.y, width, Self::HEIGHT);
        self.x = r.right() + Self::GAP;
        r
    }
}
