//! Shared geometry for the refactored Extensions settings page.
//!
//! Disabled state: a single clean enable card.
//! Enabled state: sticky top toolbar (search + Installed/Discover/Updates tabs with counts),
//! sticky lightweight category chips, staggered 3-tier cards (`toggle`/`…` top-right, full-width
//! description, meta + secondary quick action on the footer row), and full-width scroll divider.
//! Header-level `Manual Install…` and `…` page menu live in `SettingsLayout`.

#[cfg(not(target_arch = "wasm32"))]
mod desktop;

use super::{
    SETTINGS_BOTTOM, SETTINGS_DESC_LINE, SETTINGS_PAD, SETTINGS_SWITCH_H, SETTINGS_SWITCH_W,
    Setting, SettingsPart, wrap_text,
};
use crate::app::App;
use plinth_i18n::t;
use plinth_render::{FontKind, Rect};

const CARD_GAP: f32 = 14.;
const TITLE_H: f32 = 24.;
const PAD: f32 = 16.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; not called on wasm32")
)]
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
    pub(crate) labels: Vec<String>,
    pub(crate) active: Option<usize>,
}

pub(crate) struct ExtChip {
    pub(crate) rect: Rect,
    pub(crate) label: &'static str,
    pub(crate) active: bool,
}

pub(crate) struct ExtActionButton {
    #[cfg_attr(
        not(all(
            test,
            unix,
            any(feature = "resource-extensions", feature = "experimental-modules")
        )),
        allow(
            dead_code,
            reason = "called only when experimental-modules or resource-extensions is enabled"
        )
    )]
    pub(crate) part: SettingsPart,
    pub(crate) enabled: bool,
    pub(crate) rect: Rect,
    pub(crate) label: &'static str,
    pub(crate) kind: ExtButtonKind,
}

pub(crate) struct ExtItemCard {
    pub(crate) rect: Rect,
    pub(crate) title: String,
    pub(crate) meta: String,
    pub(crate) badges: Vec<(&'static str, bool)>,
    pub(crate) lines: Vec<String>,
    pub(crate) footer: Option<String>,
    pub(crate) title_rect: Rect,
    pub(crate) desc_y: f32,
    pub(crate) desc_w: f32,
    pub(crate) footer_rect: Option<Rect>,
    pub(crate) toggle: Option<(Rect, bool)>,
    pub(crate) error: bool,
    pub(crate) divider: bool,
    pub(crate) preview: bool,
}

pub(crate) struct ExtensionsLayout {
    pub(crate) items: Vec<ExtItemCard>,
    pub(crate) buttons: Vec<ExtActionButton>,
    pub(crate) groups: Vec<Rect>,
    pub(crate) headings: Vec<ExtHeading>,
    pub(crate) captions: Vec<(Rect, String)>,
    pub(crate) filters: Vec<ExtFilters>,
    pub(crate) chips: Vec<ExtChip>,
    pub(crate) busy: bool,
    pub(crate) search: Option<Rect>,
    pub(crate) clear: Option<Rect>,
    pub(crate) content_h: f32,
    pub(crate) body: Rect,
    pub(crate) scroll_body: Rect,
    pub(crate) parts: Vec<(Rect, SettingsPart)>,
    pub(crate) pinned_parts_len: usize,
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

    #[cfg(all(test, unix, feature = "experimental-modules"))]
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

    fn begin_scroll(&mut self, scroll: f32) -> f32 {
        let top = self.y;
        self.layout.scroll_body = Rect::new(
            self.layout.body.x,
            top,
            self.layout.body.w,
            (self.layout.body.bottom() - top).max(0.),
        );
        self.layout.pinned_parts_len = self.layout.parts.len();
        let start = top - crate::layout::drawn_scroll(scroll).max(0.);
        self.y = start + 2.;
        start
    }

    fn disabled_enable_card(&mut self, top: f32, app: &App) {
        let left = self.x + PAD;
        let width = (self.width - 2. * PAD).max(0.);
        let y = self.y;
        let title_y = y + 12.;
        let title_cy = title_y + TITLE_H * 0.5;

        let title_right = (left + width - SETTINGS_SWITCH_W - 10.)
            .max(left + 40.)
            .min(left + width);
        let title_rect = Rect::new(left, title_y, (title_right - left).max(0.), TITLE_H);

        let enabled = app.extensions_enabled();
        let tx = (left + width - SETTINGS_SWITCH_W).max(left);
        let toggle_rect = Rect::new(
            tx,
            title_cy - SETTINGS_SWITCH_H * 0.5,
            SETTINGS_SWITCH_W,
            SETTINGS_SWITCH_H,
        );
        self.layout.parts.push((
            toggle_rect,
            SettingsPart::Switch(Setting::ExperimentalExtensions),
        ));

        let desc_y = title_rect.bottom() + 4.;
        let description: String = Setting::ExperimentalExtensions
            .description(enabled)
            .unwrap_or_default()
            .into();
        let lines = self.wrap(&description, width);
        let next_y = desc_y + lines.len() as f32 * SETTINGS_DESC_LINE;
        self.y = next_y + 12.;

        self.layout.items.push(ExtItemCard {
            rect: Rect::new(self.x, y, self.width, self.y - y),
            title: t!("settings-extensions-enable").into(),
            title_rect,
            desc_y,
            desc_w: width,
            meta: String::new(),
            badges: vec![],
            lines,
            footer: None,
            footer_rect: None,
            toggle: Some((toggle_rect, enabled)),
            error: false,
            divider: y > top,
            preview: false,
        });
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
            chips: vec![],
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
    p.disabled_enable_card(options_top, app);
    p.end_group(options_top);
    p.layout.content_h = (p.y - list_start + SETTINGS_BOTTOM).max(0.);
    p.layout
}
