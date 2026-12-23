//! Shared geometry for the refactored Extensions settings page.
//!
//! Disabled state: a single clean enable card.
//! Enabled state: unified top toolbar (search + Installed/Discover/Updates tabs + manual install + `…` menu),
//! contextual category filter strip, scannable 3-tier cards without accordion button walls, and `…` item menus.

#[cfg(not(target_arch = "wasm32"))]
use super::{PluginAction, SETTINGS_CONTROL_H};
use super::{
    SETTINGS_BOTTOM, SETTINGS_DESC_LINE, SETTINGS_PAD, SETTINGS_SWITCH_H, SETTINGS_SWITCH_W,
    Setting, SettingsPart, wrap_text,
};
use crate::app::App;
#[cfg(not(target_arch = "wasm32"))]
use crate::{
    app::CatalogView,
    extensions::{Tier, registry::ExtensionEntry},
};
use plinth_i18n::t;
use plinth_render::{FontKind, Rect};
#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashMap;

const CARD_GAP: f32 = 16.;
const ACTION_H: f32 = 26.;
const ICON_BTN: f32 = 26.;
const GAP: f32 = 6.;
const PAD: f32 = 16.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExtButtonKind {
    Normal,
    Primary,
    Gear,
    Ellipsis,
}

pub(crate) struct ExtHeading {
    pub(crate) rect: Rect,
    pub(crate) label: String,
}

pub(crate) struct ExtFilters {
    pub(crate) track: Rect,
    pub(crate) segments: Vec<Rect>,
    pub(crate) labels: Vec<&'static str>,
    pub(crate) active: Option<usize>,
}

pub(crate) struct ExtActionButton {
    #[cfg_attr(
        not(all(
            test,
            any(feature = "resource-extensions", feature = "experimental-modules")
        )),
        allow(dead_code)
    )]
    pub(crate) part: SettingsPart,
    pub(crate) enabled: bool,
    pub(crate) rect: Rect,
    pub(crate) label: &'static str,
    pub(crate) kind: ExtButtonKind,
    pub(crate) pinned: bool,
}

pub(crate) struct ExtItemCard {
    pub(crate) rect: Rect,
    pub(crate) title: String,
    pub(crate) meta: String,
    pub(crate) badges: Vec<(&'static str, bool)>,
    pub(crate) lines: Vec<String>,
    pub(crate) footer: Option<String>,
    pub(crate) title_rect: Rect,
    pub(crate) toggle: Option<(Rect, bool)>,
    pub(crate) error: bool,
    pub(crate) divider: bool,
    #[cfg_attr(
        not(all(
            test,
            any(feature = "resource-extensions", feature = "experimental-modules")
        )),
        allow(dead_code)
    )]
    pub(crate) preview: bool,
}

pub(crate) struct ExtensionsLayout {
    pub(crate) items: Vec<ExtItemCard>,
    pub(crate) buttons: Vec<ExtActionButton>,
    pub(crate) groups: Vec<Rect>,
    pub(crate) headings: Vec<ExtHeading>,
    pub(crate) captions: Vec<(Rect, String)>,
    pub(crate) filters: Vec<ExtFilters>,
    pub(crate) busy: bool,
    pub(crate) search: Option<Rect>,
    pub(crate) clear: Option<Rect>,
    pub(crate) content_h: f32,
    pub(crate) body: Rect,
    pub(crate) scroll_body: Rect,
    pub(crate) parts: Vec<(Rect, SettingsPart)>,
    pinned_parts_len: usize,
}

impl ExtensionsLayout {
    pub(crate) fn max_scroll(&self) -> f32 {
        (self.content_h - self.scroll_body.h).max(0.)
    }

    /// 扩展页使用独立布局，键盘滚动和焦点指示应指向同一控件。
    pub(crate) fn setting_rect(&self, setting: Setting) -> Option<Rect> {
        self.parts.iter().find_map(|&(rect, part)| match part {
            SettingsPart::Switch(s) | SettingsPart::Action(s) if s == setting => Some(rect),
            _ => None,
        })
    }

    pub(crate) fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        if !self.body.contains(x, y) {
            return None;
        }
        if let Some(&(_, part)) = self.parts[..self.pinned_parts_len]
            .iter()
            .find(|(r, _)| r.contains(x, y))
        {
            return Some(part);
        }
        if self.scroll_body.contains(x, y) {
            return self.parts[self.pinned_parts_len..]
                .iter()
                .find(|(r, _)| r.contains(x, y))
                .map(|&(_, part)| part);
        }
        None
    }
}

struct Page<'a> {
    layout: ExtensionsLayout,
    measure: &'a mut dyn FnMut(FontKind, f32, &str) -> f32,
    x: f32,
    y: f32,
    width: f32,
    size: f32,
    pinned: bool,
}

#[cfg(not(target_arch = "wasm32"))]
struct ButtonSpec {
    part: SettingsPart,
    label: &'static str,
    kind: ExtButtonKind,
}

struct Row {
    title: String,
    meta: String,
    badges: Vec<(&'static str, bool)>,
    description: String,
    footer: Option<String>,
    toggle: Option<(SettingsPart, bool)>,
    #[cfg(not(target_arch = "wasm32"))]
    trailing: Vec<ButtonSpec>,
    #[cfg(not(target_arch = "wasm32"))]
    preview_part: Option<SettingsPart>,
    #[cfg(not(target_arch = "wasm32"))]
    controls: Vec<ButtonSpec>,
    error: bool,
}

impl Page<'_> {
    fn end_group(&mut self, top: f32) {
        if self.y > top {
            self.layout
                .groups
                .push(Rect::new(self.x, top, self.width, self.y - top));
            self.y += CARD_GAP;
        }
    }

    fn wrap(&mut self, text: &str, width: f32) -> Vec<String> {
        let mut lines = vec![];
        for para in text.lines() {
            lines.extend(
                wrap_text(para, width.max(1.), |s| {
                    (self.measure)(FontKind::Ui, self.size, s)
                })
                .into_iter()
                .map(str::to_owned),
            );
        }
        lines
    }

    fn button_width(&mut self, label: &str) -> f32 {
        (self.measure)(FontKind::Ui, self.size, label) + 18.
    }

    fn push_button(
        &mut self,
        part: SettingsPart,
        label: &'static str,
        kind: ExtButtonKind,
        rect: Rect,
    ) {
        if !self.layout.busy {
            self.layout.parts.push((rect, part));
        }
        self.layout.buttons.push(ExtActionButton {
            part,
            rect,
            label,
            enabled: !self.layout.busy,
            kind,
            pinned: self.pinned,
        });
    }

    fn begin_scroll(&mut self, scroll: f32) -> f32 {
        let top = self.y;
        self.layout.scroll_body = Rect::new(
            self.layout.body.x,
            top,
            self.layout.body.w,
            (self.layout.body.bottom() - top).max(0.),
        );
        self.layout.pinned_parts_len = self.layout.parts.len();
        self.pinned = false;
        let start = top - crate::layout::drawn_scroll(scroll).max(0.);
        self.y = start + 2.;
        start
    }

    fn row(&mut self, top: f32, row: Row) {
        let left = self.x + PAD;
        let width = (self.width - 2. * PAD).max(0.);
        let y = self.y;
        let mut right = left + width;

        // Compute widths for trailing controls from right to left.
        #[cfg(not(target_arch = "wasm32"))]
        let mut trailing_widths: Vec<f32> = Vec::with_capacity(row.trailing.len());
        #[cfg(not(target_arch = "wasm32"))]
        for spec in row.trailing.iter().rev() {
            let w = match spec.kind {
                ExtButtonKind::Gear | ExtButtonKind::Ellipsis => ICON_BTN,
                ExtButtonKind::Normal | ExtButtonKind::Primary => {
                    self.button_width(spec.label).min((width * 0.45).max(40.))
                }
            };
            trailing_widths.push(w);
        }
        #[cfg(not(target_arch = "wasm32"))]
        trailing_widths.reverse();

        // Reserve space for trailing controls (right-aligned: [primary?] [switch?] […]).
        #[cfg(not(target_arch = "wasm32"))]
        let has_trailing_buttons = !row.trailing.is_empty();
        #[cfg(target_arch = "wasm32")]
        let has_trailing_buttons = false;

        let mut reserve = 0.0_f32;
        if row.toggle.is_some() {
            reserve += SETTINGS_SWITCH_W;
        }
        #[cfg(not(target_arch = "wasm32"))]
        for &w in &trailing_widths {
            if reserve > 0.0 {
                reserve += GAP;
            }
            reserve += w;
        }
        if reserve > 0.0 && has_trailing_buttons || row.toggle.is_some() {
            right = (right - reserve - 12.).max(left + 40.);
        }
        right = right.min(left + width);

        let text_w = (right - left).max(0.);
        let title_rect = Rect::new(left, y + 10., text_w, 20.);
        let lines = self.wrap(&row.description, text_w);
        let footer_h = if row.footer.is_some() {
            SETTINGS_DESC_LINE + 2.
        } else {
            0.
        };
        let mut bottom = title_rect.bottom() + lines.len() as f32 * SETTINGS_DESC_LINE + footer_h;

        #[cfg(not(target_arch = "wasm32"))]
        let has_controls = !row.controls.is_empty();
        #[cfg(target_arch = "wasm32")]
        let has_controls = false;

        if has_controls {
            bottom += 8.;
        } else {
            bottom += 10.;
        }
        let center = (y + bottom) * 0.5;

        // Place trailing controls cleanly from right to left so hit rects never overlap.
        let mut cursor_r = left + width;
        #[cfg(not(target_arch = "wasm32"))]
        let mut placed_trailing: Vec<(Rect, ButtonSpec)> = Vec::new();
        #[cfg(not(target_arch = "wasm32"))]
        let last_is_ellipsis = row
            .trailing
            .last()
            .is_some_and(|s| s.kind == ExtButtonKind::Ellipsis);
        #[cfg(not(target_arch = "wasm32"))]
        let mut trailing_iter = row.trailing.into_iter().zip(trailing_widths).rev();
        #[cfg(not(target_arch = "wasm32"))]
        if last_is_ellipsis && let Some((spec, w)) = trailing_iter.next() {
            let rx = (cursor_r - w).max(left);
            placed_trailing.push((Rect::new(rx, center - ACTION_H * 0.5, w, ACTION_H), spec));
            cursor_r = rx - GAP;
        }

        let toggle = row.toggle.map(|(part, on)| {
            let tx = (cursor_r - SETTINGS_SWITCH_W).max(left);
            let rect = Rect::new(
                tx,
                center - SETTINGS_SWITCH_H * 0.5,
                SETTINGS_SWITCH_W,
                SETTINGS_SWITCH_H,
            );
            self.layout.parts.push((rect, part));
            cursor_r = tx - GAP;
            (rect, on)
        });

        #[cfg(not(target_arch = "wasm32"))]
        for (spec, w) in trailing_iter {
            let rx = (cursor_r - w).max(left);
            placed_trailing.push((Rect::new(rx, center - ACTION_H * 0.5, w, ACTION_H), spec));
            cursor_r = rx - GAP;
        }
        #[cfg(not(target_arch = "wasm32"))]
        for (rect, spec) in placed_trailing {
            if rect.x >= self.x && rect.right() <= self.x + self.width {
                self.push_button(spec.part, spec.label, spec.kind, rect);
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(part) = row.preview_part
            && !self.layout.busy
        {
            let hit_w = (cursor_r + GAP - 4. - self.x).max(0.);
            if hit_w > 0. {
                self.layout
                    .parts
                    .push((Rect::new(self.x, y, hit_w, bottom - y), part));
            }
        }

        self.y = bottom;

        #[cfg(not(target_arch = "wasm32"))]
        if !row.controls.is_empty() {
            self.wrap_buttons(&row.controls, left, width, false);
            self.y += 12.;
        }

        #[cfg(not(target_arch = "wasm32"))]
        let preview = row.preview_part.is_some();
        #[cfg(target_arch = "wasm32")]
        let preview = false;

        self.layout.items.push(ExtItemCard {
            rect: Rect::new(self.x, y, self.width, self.y - y),
            title: row.title,
            title_rect,
            meta: row.meta,
            badges: row.badges,
            lines,
            footer: row.footer,
            toggle,
            error: row.error,
            divider: y > top,
            preview,
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn wrap_buttons(&mut self, actions: &[ButtonSpec], left: f32, width: f32, align_right: bool) {
        let mut remaining = actions;
        while !remaining.is_empty() {
            let mut used = 0.;
            let mut widths = Vec::new();
            for spec in remaining {
                let w = match spec.kind {
                    ExtButtonKind::Gear | ExtButtonKind::Ellipsis => ICON_BTN,
                    ExtButtonKind::Normal | ExtButtonKind::Primary => {
                        self.button_width(spec.label).min(width)
                    }
                };
                if !widths.is_empty() {
                    if used + GAP + w > width {
                        break;
                    }
                    used += GAP;
                }
                widths.push(w);
                used += w;
            }
            let mut x = if align_right {
                left + width - used
            } else {
                left
            };
            let (row, rest) = remaining.split_at(widths.len());
            for (spec, w) in row.iter().zip(widths) {
                let rect = Rect::new(x, self.y, w, ACTION_H);
                if rect.x >= self.x && rect.right() <= self.x + self.width {
                    self.push_button(spec.part, spec.label, spec.kind, rect);
                }
                x += w + GAP;
            }
            remaining = rest;
            self.y += ACTION_H;
            if !remaining.is_empty() {
                self.y += GAP;
            }
        }
    }
}

pub(crate) fn compute(
    app: &App,
    body: Rect,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> ExtensionsLayout {
    let start = body.y + 4.;
    #[cfg(not(target_arch = "wasm32"))]
    let busy = app.plugin_transfer_active();
    #[cfg(target_arch = "wasm32")]
    let busy = false;
    let mut p = Page {
        layout: ExtensionsLayout {
            items: vec![],
            buttons: vec![],
            groups: vec![],
            headings: vec![],
            filters: vec![],
            captions: vec![],
            busy,
            search: None,
            clear: None,
            content_h: 0.,
            body,
            scroll_body: body,
            parts: vec![],
            pinned_parts_len: 0,
        },
        x: body.x + SETTINGS_PAD,
        y: start,
        width: (body.w - SETTINGS_PAD * 2.).max(0.),
        size: app.fonts.ui_small,
        measure,
        pinned: true,
    };

    #[cfg(not(target_arch = "wasm32"))]
    if app.extensions_enabled() {
        let list_start = p.browser(app);
        p.layout.content_h = (p.y - list_start + SETTINGS_BOTTOM).max(0.);
        return p.layout;
    }

    // Disabled state: clean single enable card.
    let list_start = p.begin_scroll(app.settings.scroll);
    let options_top = p.y;
    p.row(
        options_top,
        Row {
            title: t!("settings-extensions-enable").into(),
            meta: String::new(),
            badges: vec![],
            description: Setting::ExperimentalExtensions
                .description(app.extensions_enabled())
                .unwrap_or_default()
                .into(),
            footer: None,
            toggle: Some((
                SettingsPart::Switch(Setting::ExperimentalExtensions),
                app.extensions_enabled(),
            )),
            #[cfg(not(target_arch = "wasm32"))]
            trailing: vec![],
            #[cfg(not(target_arch = "wasm32"))]
            preview_part: None,
            #[cfg(not(target_arch = "wasm32"))]
            controls: vec![],
            error: false,
        },
    );
    p.end_group(options_top);
    p.layout.content_h = (p.y - list_start + SETTINGS_BOTTOM).max(0.);
    p.layout
}

#[cfg(not(target_arch = "wasm32"))]
impl Page<'_> {
    fn caption(&mut self, line: String, width: f32) {
        let rect = Rect::new(self.x + 2., self.y, width.max(0.), SETTINGS_DESC_LINE);
        self.layout.captions.push((rect, line));
        self.y += rect.h;
    }

    fn heading(&mut self, label: String) {
        let rect = Rect::new(self.x + PAD, self.y, (self.width - PAD).max(0.), 22.);
        self.layout.headings.push(ExtHeading { rect, label });
        self.y += rect.h + 4.;
    }

    fn toolbar(&mut self, app: &App) {
        use CatalogView::*;
        use PluginAction::{Browse, ClearSearch, Install, PageMenu, Search};
        use SettingsPart::Plugin;

        let browser = app.extension_browser();
        let bar_h = SETTINGS_CONTROL_H + 2.;
        let has_updates_tab = !app.extensions.entries.is_empty();

        let tab_specs: Vec<(CatalogView, &'static str, bool)> = if has_updates_tab {
            vec![
                (
                    Installed,
                    t!("catalog-installed"),
                    browser.view == Installed,
                ),
                (
                    All,
                    t!("catalog-discover-tab"),
                    !matches!(browser.view, Installed | Updates),
                ),
                (Updates, t!("catalog-updates"), browser.view == Updates),
            ]
        } else {
            vec![
                (
                    Installed,
                    t!("catalog-installed"),
                    browser.view == Installed,
                ),
                (
                    All,
                    t!("catalog-discover-tab"),
                    !matches!(browser.view, Installed | Updates),
                ),
            ]
        };

        let tab_widths: Vec<f32> = tab_specs
            .iter()
            .map(|(_, label, _)| self.button_width(label).max(52.))
            .collect();
        let tabs_w = tab_widths.iter().sum::<f32>() + 4.;
        let install_label = t!("plugin-choose-install");
        let install_w = self.button_width(install_label);
        let right_tools_w = install_w + GAP + ICON_BTN;

        let search_text_non_empty = !app.settings.extension_query.text().is_empty();
        let single_row = self.width >= tabs_w + right_tools_w + 180. + GAP * 2.;

        if single_row {
            let search_w = (self.width - tabs_w - right_tools_w - GAP * 2.).max(100.);
            let search = Rect::new(self.x, self.y, search_w, bar_h);
            self.place_search(search, search_text_non_empty, Search, ClearSearch);

            let tabs_x = search.right() + GAP;
            self.place_tabs(
                tabs_x,
                self.y + (bar_h - SETTINGS_CONTROL_H) * 0.5,
                &tab_specs,
                &tab_widths,
                Browse,
            );

            let btn_y = self.y + (bar_h - ACTION_H) * 0.5;
            let install_x = self.x + self.width - right_tools_w;
            self.push_button(
                Plugin(Install),
                install_label,
                ExtButtonKind::Normal,
                Rect::new(install_x, btn_y, install_w, ACTION_H),
            );
            self.push_button(
                Plugin(PageMenu),
                "",
                ExtButtonKind::Ellipsis,
                Rect::new(install_x + install_w + GAP, btn_y, ICON_BTN, ACTION_H),
            );
            self.y += bar_h + 10.;
        } else {
            // Row 1: tabs (left, clamped to available width) + optional install/menu on right.
            let menu_x = self.x + self.width - ICON_BTN;
            let btn_y = self.y + (bar_h - ACTION_H) * 0.5;
            let show_inline_install = self.width >= tabs_w + right_tools_w + GAP;
            let tabs_avail = if show_inline_install {
                (self.width - right_tools_w - GAP).max(0.)
            } else {
                (self.width - ICON_BTN - GAP).max(0.)
            };
            self.place_tabs_clamped(
                self.x,
                self.y + (bar_h - SETTINGS_CONTROL_H) * 0.5,
                tabs_avail,
                &tab_specs,
                &tab_widths,
                Browse,
            );
            if show_inline_install {
                let install_x = menu_x - GAP - install_w;
                self.push_button(
                    Plugin(Install),
                    install_label,
                    ExtButtonKind::Normal,
                    Rect::new(install_x, btn_y, install_w, ACTION_H),
                );
            }
            self.push_button(
                Plugin(PageMenu),
                "",
                ExtButtonKind::Ellipsis,
                Rect::new(menu_x, btn_y, ICON_BTN, ACTION_H),
            );
            self.y += bar_h + 8.;

            // Row 2: search input (full width)
            let search = Rect::new(self.x, self.y, self.width, bar_h);
            self.place_search(search, search_text_non_empty, Search, ClearSearch);
            self.y += bar_h + 8.;

            if !show_inline_install {
                let w = install_w.min(self.width);
                self.push_button(
                    Plugin(Install),
                    install_label,
                    ExtButtonKind::Normal,
                    Rect::new(self.x, self.y, w, ACTION_H),
                );
                self.y += ACTION_H + 8.;
            }
        }
    }

    fn place_search(
        &mut self,
        search: Rect,
        non_empty: bool,
        search_action: PluginAction,
        clear_action: PluginAction,
    ) {
        self.layout.search = Some(search);
        if non_empty {
            let clear = Rect::new(
                search.right() - 26.,
                search.y + (search.h - 20.) * 0.5,
                20.,
                20.,
            );
            self.layout.clear = Some(clear);
            if !self.layout.busy {
                self.layout
                    .parts
                    .push((clear, SettingsPart::Plugin(clear_action)));
            }
        }
        if !self.layout.busy {
            self.layout
                .parts
                .push((search, SettingsPart::Plugin(search_action)));
        }
    }

    fn place_tabs(
        &mut self,
        x: f32,
        y: f32,
        specs: &[(CatalogView, &'static str, bool)],
        widths: &[f32],
        to_action: fn(CatalogView) -> PluginAction,
    ) {
        let mut track = Rect::new(x, y, 4., SETTINGS_CONTROL_H);
        let mut segments = Vec::with_capacity(specs.len());
        let mut labels = Vec::with_capacity(specs.len());
        let mut active = None;
        for (i, (&(view, label, is_active), &w)) in specs.iter().zip(widths).enumerate() {
            let rect = Rect::new(track.right() - 2., y + 2., w, track.h - 4.);
            if is_active {
                active = Some(i);
            }
            if !self.layout.busy {
                self.layout
                    .parts
                    .push((rect, SettingsPart::Plugin(to_action(view))));
            }
            segments.push(rect);
            labels.push(label);
            track.w += w;
        }
        self.layout.filters.push(ExtFilters {
            track,
            segments,
            labels,
            active,
        });
    }

    fn place_tabs_clamped(
        &mut self,
        x: f32,
        y: f32,
        max_w: f32,
        specs: &[(CatalogView, &'static str, bool)],
        widths: &[f32],
        to_action: fn(CatalogView) -> PluginAction,
    ) {
        let total = widths.iter().sum::<f32>() + 4.;
        if total <= max_w {
            self.place_tabs(x, y, specs, widths, to_action);
            return;
        }
        let usable = (max_w - 4.).max(0.);
        let scale = if total > 4. {
            usable / (total - 4.)
        } else {
            1.
        };
        let scaled: Vec<f32> = widths.iter().map(|w| (w * scale).max(1.)).collect();
        self.place_tabs(x, y, specs, &scaled, to_action);
    }

    fn category_strip(
        &mut self,
        choices: Vec<(CatalogView, bool)>,
        to_action: fn(CatalogView) -> PluginAction,
    ) {
        if choices.len() < 2 {
            return;
        }
        let measured: Vec<_> = choices
            .into_iter()
            .map(|(view, is_active)| (view, self.button_width(view.label()).max(48.), is_active))
            .collect();
        let mut remaining = measured.as_slice();
        while !remaining.is_empty() {
            let mut track = Rect::new(self.x, self.y, 4., SETTINGS_CONTROL_H);
            let mut segments = Vec::new();
            let mut labels = Vec::new();
            let mut active = None;
            for &(view, width, is_active) in remaining {
                if !segments.is_empty() && track.w + width > self.width {
                    break;
                }
                let w = width.min((self.width - 4.).max(0.));
                let rect = Rect::new(track.right() - 2., self.y + 2., w, track.h - 4.);
                if is_active {
                    active = Some(segments.len());
                }
                if !self.layout.busy {
                    self.layout
                        .parts
                        .push((rect, SettingsPart::Plugin(to_action(view))));
                }
                segments.push(rect);
                labels.push(view.label());
                track.w += w;
            }
            remaining = &remaining[segments.len()..];
            self.layout.filters.push(ExtFilters {
                track,
                segments,
                labels,
                active,
            });
            self.y = track.bottom() + if remaining.is_empty() { 10. } else { 4. };
        }
    }

    fn browser(&mut self, app: &App) -> f32 {
        let query = app.settings.extension_query.text().trim().to_lowercase();
        let installed: HashMap<_, _> = app
            .extensions
            .entries
            .iter()
            .map(|e| (e.id.as_str(), e))
            .collect();

        self.toolbar(app);

        match app.extension_browser().view {
            CatalogView::Installed => self.installed_view(app, &installed, &query),
            CatalogView::Updates => self.store_view(app, &installed, &query, false),
            _ => self.store_view(app, &installed, &query, true),
        }
    }

    fn installed_view(
        &mut self,
        app: &App,
        installed: &HashMap<&str, &ExtensionEntry>,
        query: &str,
    ) -> f32 {
        use PluginAction::*;
        use SettingsPart::Plugin;

        let browser = app.extension_browser();
        let releases: HashMap<_, _> = browser
            .releases
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.as_str(), (i, r)))
            .collect();
        let active_filter = browser.installed_filter.unwrap_or(CatalogView::All);

        // Compute local categories for each entry once.
        let entry_cats: Vec<Vec<CatalogView>> = app
            .extensions
            .entries
            .iter()
            .map(|e| app.entry_categories(e))
            .collect();

        let filter_choices: Vec<(CatalogView, bool)> = CatalogView::GROUPS
            .into_iter()
            .filter(|&cat| {
                cat == CatalogView::All
                    || cat == active_filter
                    || entry_cats.iter().any(|cats| cats.contains(&cat))
            })
            .map(|cat| (cat, cat == active_filter))
            .collect();
        self.category_strip(filter_choices, FilterInstalled);

        let list_start = self.begin_scroll(app.settings.scroll);
        let top = self.y;
        let backups = &app.extensions.backups;
        let mut shown = 0usize;

        for (i, e) in app.extensions.entries.iter().enumerate() {
            let release = releases.get(e.id.as_str());
            let cats = &entry_cats[i];
            if active_filter != CatalogView::All && !cats.contains(&active_filter) {
                continue;
            }
            let summary = if e.description.is_empty() {
                release.map_or(e.id.as_str(), |(_, r)| r.description())
            } else {
                &e.description
            };
            if !query.is_empty()
                && ![&e.name, &e.id, &e.author, summary]
                    .into_iter()
                    .any(|s: &str| s.to_lowercase().contains(query))
                && !cats
                    .iter()
                    .any(|c| c.label().to_lowercase().contains(query))
                && !release.is_some_and(|(_, r)| CatalogView::matches_query(r, query))
            {
                continue;
            }
            shown += 1;

            let callable = app.extensions.supports_process(&e.id);
            let toggle = (e.is_valid() && (e.tier == Tier::L0 || callable) && e.platform_supported)
                .then_some((SettingsPart::ExtensionToggle(i), e.enabled));

            let mut description = summary.to_owned();
            if !e.is_valid() {
                description = e.errors.join(" · ");
            } else if !e.platform_supported {
                description.push_str(&format!("\n{}", t!("settings-extensions-unsupported-os")));
            } else if !callable && e.tier == Tier::L1 {
                description.push_str(&format!("\n{}", t!("settings-extensions-l1-pending")));
            }

            let theme_id = e.contributed_themes.first();
            let icon_key = e.contributed_icons.first();
            let theme_active = e.enabled
                && theme_id.is_some_and(|tid| {
                    app.configured_theme(false) == Some(tid.as_str())
                        || app.configured_theme(true) == Some(tid.as_str())
                });
            let icons_active = e.enabled
                && icon_key
                    .is_some_and(|k| app.config.ui_file_icon_theme.as_deref() == Some(k.as_str()));

            let mut badges: Vec<(&'static str, bool)> = Vec::new();
            for &cat in cats {
                badges.push((cat.label(), false));
            }
            if theme_active || icons_active {
                badges.push((t!("plugin-active-badge"), true));
            }

            let access = if e.permissions.is_empty() {
                t!("plugin-resources")
            } else {
                t!("plugin-local-manual")
            };
            let footer = if e.author.is_empty() {
                Some(access.to_owned())
            } else {
                Some(format!("{} · {access}", e.author))
            };

            let mut trailing = Vec::new();
            let has_update = release
                .filter(|(_, r)| e.managed && r.compatible() && r.newer_than(&e.version))
                .map(|(j, _)| *j);
            let has_settings = e.managed
                && e.enabled
                && app
                    .extensions
                    .commands
                    .iter()
                    .any(|c| c.id == e.id && !c.schema.settings.is_empty());

            if let Some(j) = has_update {
                trailing.push(ButtonSpec {
                    part: Plugin(Download(j)),
                    label: t!("plugin-update"),
                    kind: ExtButtonKind::Primary,
                });
            } else if e.enabled && theme_id.is_some() && !theme_active {
                trailing.push(ButtonSpec {
                    part: Plugin(ApplyTheme(i)),
                    label: t!("plugin-use-theme"),
                    kind: ExtButtonKind::Normal,
                });
            } else if e.enabled && icon_key.is_some() && !icons_active {
                trailing.push(ButtonSpec {
                    part: Plugin(ApplyIcons(i)),
                    label: t!("plugin-use-icons"),
                    kind: ExtButtonKind::Normal,
                });
            } else if has_settings {
                trailing.push(ButtonSpec {
                    part: Plugin(Options(i)),
                    label: t!("catalog-options"),
                    kind: ExtButtonKind::Gear,
                });
            }
            trailing.push(ButtonSpec {
                part: Plugin(ItemMenu(i)),
                label: "",
                kind: ExtButtonKind::Ellipsis,
            });

            self.row(
                top,
                Row {
                    title: if e.name.is_empty() {
                        e.id.clone()
                    } else {
                        e.name.clone()
                    },
                    meta: e.version.clone(),
                    badges,
                    description,
                    footer,
                    toggle,
                    trailing,
                    preview_part: None,
                    controls: vec![],
                    error: !e.is_valid(),
                },
            );
        }

        if shown == 0 {
            if app.extensions.entries.is_empty() && query.is_empty() {
                self.row(
                    top,
                    Row {
                        title: t!("settings-extensions-empty-title").into(),
                        meta: String::new(),
                        badges: vec![],
                        description: t!("catalog-installed-empty").into(),
                        footer: None,
                        toggle: None,
                        trailing: vec![],
                        preview_part: None,
                        controls: vec![
                            ButtonSpec {
                                part: Plugin(Browse(CatalogView::All)),
                                label: t!("catalog-discover"),
                                kind: ExtButtonKind::Primary,
                            },
                            ButtonSpec {
                                part: Plugin(Install),
                                label: t!("plugin-choose-install"),
                                kind: ExtButtonKind::Normal,
                            },
                        ],
                        error: false,
                    },
                );
                self.end_group(top);
            } else {
                self.caption(t!("catalog-no-match").into(), (self.width - 4.).max(0.));
                self.y += 8.;
            }
        } else {
            self.end_group(top);
        }

        // Removed backups in their own subtle section (only when matching & not installed).
        let backup_items: Vec<_> = backups
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                !installed.contains_key(b.id.as_str())
                    && (query.is_empty() || b.id.to_lowercase().contains(query))
            })
            .collect();
        if !backup_items.is_empty() {
            self.heading(t!("catalog-backups").into());
            let btop = self.y;
            for (i, b) in backup_items {
                self.row(
                    btop,
                    Row {
                        title: b.id.clone(),
                        meta: String::new(),
                        badges: vec![(t!("plugin-backup-source"), false)],
                        description: t!("plugin-removed-note").into(),
                        footer: None,
                        toggle: None,
                        trailing: vec![ButtonSpec {
                            part: Plugin(Restore(i)),
                            label: t!("plugin-restore"),
                            kind: ExtButtonKind::Normal,
                        }],
                        preview_part: None,
                        controls: vec![],
                        error: false,
                    },
                );
            }
            self.end_group(btop);
        }
        list_start
    }

    fn store_view(
        &mut self,
        app: &App,
        installed: &HashMap<&str, &ExtensionEntry>,
        query: &str,
        show_categories: bool,
    ) -> f32 {
        use CatalogView::*;
        use PluginAction::*;
        use SettingsPart::Plugin;

        let browser = app.extension_browser();
        if show_categories {
            let choices: Vec<(CatalogView, bool)> = CatalogView::GROUPS
                .into_iter()
                .filter(|&view| {
                    view == browser.view
                        || view == All
                        || browser.releases.iter().any(|r| view.includes(r))
                })
                .map(|view| (view, view == browser.view))
                .collect();
            self.category_strip(choices, Browse);
        }

        let list_start = self.begin_scroll(app.settings.scroll);
        self.heading(t!("catalog-store").into());
        let top = self.y;
        let mut already_installed = false;
        for (i, r) in browser.releases.iter().enumerate() {
            let local = installed.get(r.id.as_str());
            let update = local.is_some_and(|e| e.managed && r.newer_than(&e.version));
            if !browser.matches(r, update, query) {
                continue;
            }
            if local.is_some() && browser.view != Updates {
                already_installed = true;
                continue;
            }
            let badges: Vec<(&'static str, bool)> = CatalogView::categories(r)
                .map(|c| (c.label(), false))
                .collect();
            let mut footer = if r.official {
                t!("catalog-official").to_owned()
            } else {
                let owner = r.repository.split('/').next().unwrap_or_default();
                if owner.is_empty() {
                    t!("catalog-community").to_owned()
                } else {
                    format!("{} · {owner}", t!("catalog-community"))
                }
            };
            if let Some(local_entry) = local {
                footer.push_str(&format!(
                    " · {}",
                    t!("catalog-active", version = local_entry.version.as_str())
                ));
            }
            let mut description = r.description().to_owned();
            if r.needs_process() {
                description.push_str(&format!("\n{}", plinth_i18n::trusted!("plugin-process")));
            }
            if !r.compatible() {
                description.push_str(&format!(
                    "\n{}",
                    t!("catalog-requires", version = r.min_plinth.as_str())
                ));
            }

            let trailing = r
                .compatible()
                .then(|| ButtonSpec {
                    part: Plugin(Download(i)),
                    label: if update {
                        t!("plugin-update")
                    } else {
                        t!("plugin-install")
                    },
                    kind: ExtButtonKind::Primary,
                })
                .into_iter()
                .collect();

            self.row(
                top,
                Row {
                    title: r.name.clone(),
                    meta: r.version.clone(),
                    badges,
                    description,
                    footer: Some(footer),
                    toggle: None,
                    trailing,
                    preview_part: Some(Plugin(Preview(i))),
                    controls: vec![],
                    error: false,
                },
            );
        }

        if self.y == top {
            let message = if self.layout.busy {
                t!("plugin-processing")
            } else if already_installed {
                t!("catalog-all-installed")
            } else if !query.is_empty() {
                t!("catalog-no-match")
            } else if browser.view == Updates {
                t!("catalog-current")
            } else {
                t!("catalog-empty")
            };
            self.caption(message.into(), (self.width - 4.).max(0.));
            self.y += 6.;
        } else {
            self.end_group(top);
        }

        // Source attribution footer (subtle, bottom of Discover/Updates).
        let source_lines = self.wrap(t!("catalog-source"), (self.width - 4.).max(0.));
        for line in source_lines {
            self.caption(line, (self.width - 4.).max(0.));
        }
        list_start
    }
}
