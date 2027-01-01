//! Shared geometry for extension search, selection and the details pane.

#[cfg(not(target_arch = "wasm32"))]
mod desktop;

use super::{
    SETTINGS_BOTTOM, SETTINGS_DESC_LINE, SETTINGS_PAD, SETTINGS_SWITCH_H, SETTINGS_SWITCH_W,
    Setting, SettingsPart, wrap_text,
};
use crate::app::App;
use plinth_i18n::t;
use plinth_render::{FontKind, Rect};

const PAD: f32 = 16.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; not called on wasm32")
)]
pub(crate) enum ExtButtonKind {
    Normal,
    Primary,
    Ellipsis,
    Category,
    Refresh,
}

pub(crate) struct ExtFilters {
    pub(crate) track: Rect,
    pub(crate) segments: Vec<Rect>,
    pub(crate) labels: Vec<String>,
    pub(crate) active: Option<usize>,
}

pub(crate) struct ExtActionButton {
    pub(crate) part: SettingsPart,
    pub(crate) enabled: bool,
    pub(crate) rect: Rect,
    pub(crate) label: &'static str,
    pub(crate) kind: ExtButtonKind,
}

#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "only desktop builds populate extension lists")
)]
pub(crate) struct ExtItem {
    pub(crate) rect: Rect,
    pub(crate) id: String,
    pub(crate) target: SettingsPart,
    pub(crate) title: String,
    pub(crate) meta: String,
    pub(crate) description: String,
    pub(crate) source: String,
    pub(crate) badges: Vec<(&'static str, bool)>,
    pub(crate) actions: Vec<(SettingsPart, &'static str, ExtButtonKind)>,
    pub(crate) toggle: Option<(SettingsPart, bool)>,
    pub(crate) error: bool,
    pub(crate) preview: bool,
    pub(crate) official: bool,
}
impl ExtItem {
    pub(crate) fn switch_rect(&self) -> Rect {
        Rect::new(
            self.rect.right() - 10. - SETTINGS_SWITCH_W,
            self.rect.y + 7.,
            SETTINGS_SWITCH_W,
            SETTINGS_SWITCH_H,
        )
    }
}
#[derive(Default)]
pub(crate) struct ExtensionsLayout {
    pub(crate) items: Vec<ExtItem>,
    pub(crate) buttons: Vec<ExtActionButton>,
    pub(crate) filters: Vec<ExtFilters>,
    pub(crate) detail_tabs: Option<ExtFilters>,
    pub(crate) lines: Vec<(Rect, String, bool)>,
    pub(crate) enable: Option<(Rect, bool)>,
    pub(crate) rule: Option<Rect>,
    pub(crate) detail: Option<Rect>,
    pub(crate) detail_max: f32,
    pub(crate) detail_start: usize,
    pub(crate) toolbar_buttons: usize,
    pub(crate) selected: usize,
    pub(crate) busy: bool,
    pub(crate) search: Option<Rect>,
    pub(crate) clear: Option<Rect>,
    pub(crate) content_h: f32,
    pub(crate) body: Rect,
    pub(crate) scroll_body: Rect,
    /// 仅登记非组件区域。按钮和开关由绘制组件提供裁剪后的命中区域。
    pub(crate) parts: Vec<(Rect, SettingsPart)>,
    pub(crate) pinned_parts_len: usize,
}

impl ExtensionsLayout {
    pub(crate) fn max_scroll(&self) -> f32 {
        (self.content_h - self.scroll_body.h).max(0.)
    }

    /// 提供未裁剪的几何位置，供键盘滚动和布局检查使用。
    pub(crate) fn controls(&self) -> impl Iterator<Item = (Rect, SettingsPart)> + '_ {
        let enable = self
            .enable
            .map(|(rect, _)| (rect, SettingsPart::Switch(Setting::ExperimentalExtensions)));
        let buttons = self
            .buttons
            .iter()
            .filter(|b| b.enabled)
            .map(|b| (b.rect, b.part));
        let toggles = self
            .items
            .iter()
            .filter(|_| !self.busy)
            .filter_map(|item| item.toggle.map(|(part, _)| (item.switch_rect(), part)));
        self.parts
            .iter()
            .copied()
            .chain(enable)
            .chain(buttons)
            .chain(toggles)
    }

    /// 扩展页使用独立布局，键盘滚动和焦点指示应指向同一控件。
    pub(crate) fn setting_rect(&self, setting: Setting) -> Option<Rect> {
        self.controls().find_map(|(rect, part)| match part {
            SettingsPart::Switch(s) | SettingsPart::Action(s) if s == setting => Some(rect),
            _ => None,
        })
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
    fn text(&mut self, text: &str, primary: bool) {
        let first = self.layout.lines.is_empty() && self.layout.detail.is_some();
        let size = if first {
            self.size + 5.
        } else if primary {
            self.size + 1.
        } else {
            self.size
        };
        let h = if first { 24. } else { SETTINGS_DESC_LINE + 2. };
        for para in text.lines() {
            let lines = wrap_text(para, self.width.max(1.), |s| {
                (self.measure)(FontKind::Ui, size, s)
            });
            for line in lines {
                self.layout.lines.push((
                    Rect::new(self.x, self.y, self.width, h),
                    line.to_owned(),
                    primary,
                ));
                self.y += h;
            }
        }
    }

    fn begin_scroll(&mut self, scroll: f32) -> f32 {
        let top = self.y;
        self.layout.scroll_body = Rect::new(
            self.layout.body.x,
            top,
            self.layout.body.w,
            (self.layout.body.bottom() - top).max(0.),
        );
        self.layout.toolbar_buttons = self.layout.buttons.len();
        self.layout.detail_start = usize::MAX;
        self.layout.pinned_parts_len = self.layout.parts.len();
        let start = top - crate::layout::drawn_scroll(scroll).max(0.);
        self.y = start + 2.;
        start
    }

    fn enable_switch(&mut self, app: &App) {
        self.y += PAD;
        let enabled = app.extensions_enabled();
        let rect = Rect::new(
            self.x + self.width - SETTINGS_SWITCH_W,
            self.y,
            SETTINGS_SWITCH_W,
            SETTINGS_SWITCH_H,
        );
        self.layout.enable = Some((rect, enabled));
        self.width -= SETTINGS_SWITCH_W + 12.;
        self.text(t!("settings-extensions-enable"), true);
        self.width += SETTINGS_SWITCH_W + 12.;
        self.y += 6.;
        self.text(
            Setting::ExperimentalExtensions
                .description(enabled)
                .unwrap_or_default(),
            false,
        );
        self.y += PAD;
    }
}
pub(crate) fn compute(
    app: &App,
    body: Rect,
    search: Option<Rect>,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> ExtensionsLayout {
    let start = body.y + 4.;
    #[cfg(not(target_arch = "wasm32"))]
    let busy = app.plugin_transfer_active();
    #[cfg(target_arch = "wasm32")]
    let busy = false;
    let mut p = Page {
        layout: ExtensionsLayout {
            busy,
            body,
            search,
            scroll_body: body,
            ..Default::default()
        },
        x: body.x + SETTINGS_PAD,
        y: start,
        width: (body.w - SETTINGS_PAD * 2.).max(0.),
        size: app.fonts.ui_small,
        measure,
    };

    #[cfg(not(target_arch = "wasm32"))]
    if app.extensions_enabled() {
        p.browser(app);
        return p.layout;
    }

    // Disabled state: clean single enable card.
    let list_start = p.begin_scroll(app.settings.scroll);
    p.enable_switch(app);
    p.layout.content_h = (p.y - list_start + SETTINGS_BOTTOM).max(0.);
    p.layout
}
