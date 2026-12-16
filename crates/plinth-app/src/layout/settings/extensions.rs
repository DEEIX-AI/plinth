//! Shared geometry for the settings search field, installed rows and store.
use super::agent::{CARD_GAP, CARD_PAD_X};
#[cfg(not(target_arch = "wasm32"))]
use super::{PluginAction, SETTINGS_CONTROL_H};
use super::{
    SETTINGS_BOTTOM, SETTINGS_DESC_LINE, SETTINGS_PAD, SETTINGS_SWITCH_H, SETTINGS_SWITCH_W,
    Setting, SettingsPart, wrap_text,
};
use crate::app::App;
#[cfg(not(target_arch = "wasm32"))]
use crate::{app::CatalogView, extensions::Tier};
use plinth_i18n::t;
use plinth_render::{FontKind, Rect};

#[cfg(not(target_arch = "wasm32"))]
const ACTION_BTN_H: f32 = SETTINGS_CONTROL_H;
#[cfg(not(target_arch = "wasm32"))]
const BTN_GAP: f32 = 6.;

pub(crate) struct ExtActionButton {
    pub(crate) part: SettingsPart,
    pub(crate) enabled: bool,
    pub(crate) rect: Rect,
    pub(crate) label: &'static str,
}

pub(crate) struct ExtItemCard {
    pub(crate) rect: Rect,
    pub(crate) title: String,
    pub(crate) meta: String,
    pub(crate) lines: Vec<String>,
    pub(crate) right: f32,
    pub(crate) toggle: Option<(Rect, bool)>,
    pub(crate) error: bool,
    pub(crate) divider: bool,
    pub(crate) expanded: Option<bool>,
}

pub(crate) struct ExtensionsLayout {
    pub(crate) items: Vec<ExtItemCard>,
    pub(crate) buttons: Vec<ExtActionButton>,
    pub(crate) groups: Vec<Rect>,
    pub(crate) headings: Vec<(Rect, &'static str)>,
    pub(crate) search: Option<Rect>,
    pub(crate) clear: Option<Rect>,
    pub(crate) content_h: f32,
    pub(crate) body: Rect,
    pub(crate) parts: Vec<(Rect, SettingsPart)>,
}

impl ExtensionsLayout {
    pub(crate) fn max_scroll(&self) -> f32 {
        (self.content_h - self.body.h).max(0.)
    }
    pub(crate) fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        self.body
            .contains(x, y)
            .then(|| {
                self.parts
                    .iter()
                    .find(|(r, _)| r.contains(x, y))
                    .map(|&(_, part)| part)
            })
            .flatten()
    }
}

struct Page<'a> {
    layout: ExtensionsLayout,
    measure: &'a mut dyn FnMut(FontKind, f32, &str) -> f32,
    x: f32,
    y: f32,
    width: f32,
    size: f32,
    #[cfg(not(target_arch = "wasm32"))]
    busy: bool,
}

struct Row {
    title: String,
    meta: String,
    description: String,
    toggle: Option<(SettingsPart, bool)>,
    action: Option<(SettingsPart, &'static str)>,
    details: Option<(SettingsPart, bool)>,
    controls: Vec<(SettingsPart, &'static str)>,
    error: bool,
}

impl Page<'_> {
    fn heading(&mut self, text: &'static str) {
        self.layout.headings.push((
            Rect::new(self.x + CARD_PAD_X, self.y, self.width, 24.),
            text,
        ));
        self.y += 28.;
    }

    fn end_group(&mut self, top: f32) {
        if self.y > top {
            self.layout
                .groups
                .push(Rect::new(self.x, top, self.width, self.y - top));
            self.y += CARD_GAP;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn toolbar(&mut self, actions: &[(SettingsPart, &'static str)]) {
        let above = Rect::new(self.x, self.y - 12., self.width, 0.);
        let row = action_row(
            actions,
            above,
            self.size,
            self.busy,
            &mut self.layout.parts,
            self.measure,
        );
        if let Some(b) = row.last() {
            self.y = b.rect.bottom() + 8.;
        }
        self.layout.buttons.extend(row);
    }

    fn row(&mut self, top: f32, row: Row) {
        let x = self.x + CARD_PAD_X;
        let y = self.y;
        let width = (self.width - CARD_PAD_X * 2.).max(0.);
        let mut right = x + width;
        let mut toggle = None;
        #[cfg(not(target_arch = "wasm32"))]
        let controls = &row.controls;
        #[cfg(target_arch = "wasm32")]
        let _ = (&row.action, &row.controls);
        if let Some((part, on)) = row.toggle {
            right -= SETTINGS_SWITCH_W;
            let track = Rect::new(
                right,
                y + 10. + (22. - SETTINGS_SWITCH_H) * 0.5,
                SETTINGS_SWITCH_W,
                SETTINGS_SWITCH_H,
            );
            toggle = Some((track, on));
            self.layout.parts.push((track, part));
            right -= 10.;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((part, label)) = row.action {
            let w = ((self.measure)(FontKind::Ui, self.size, label) + 22.).min(width);
            let rect = Rect::new(right - w, y + 10., w, SETTINGS_CONTROL_H);
            right = rect.x - 10.;
            if !self.busy {
                self.layout.parts.push((rect, part));
            }
            self.layout.buttons.push(ExtActionButton {
                rect,
                part,
                label,
                enabled: !self.busy,
            });
        }
        let mut lines = Vec::new();
        for para in row.description.lines() {
            lines.extend(
                wrap_text(para, (right - x).max(1.), |s| {
                    (self.measure)(FontKind::Ui, self.size, s)
                })
                .into_iter()
                .map(str::to_owned),
            );
        }
        let bottom = y + 32. + lines.len() as f32 * SETTINGS_DESC_LINE;
        #[cfg(not(target_arch = "wasm32"))]
        if !self.busy
            && let Some((part, _)) = row.details
        {
            let available = (right - self.x).max(0.);
            self.layout.parts.push((
                Rect::new(self.x, y, available, 32. + SETTINGS_DESC_LINE),
                part,
            ));
        }
        self.y = bottom + 10.;
        #[cfg(not(target_arch = "wasm32"))]
        if !controls.is_empty() {
            let buttons = action_row(
                controls,
                Rect::new(x, bottom - 4., width, 0.),
                self.size,
                self.busy,
                &mut self.layout.parts,
                self.measure,
            );
            if let Some(b) = buttons.last() {
                self.y = b.rect.bottom() + 10.;
            }
            self.layout.buttons.extend(buttons);
        }
        self.layout.items.push(ExtItemCard {
            rect: Rect::new(self.x, y, self.width, self.y - y),
            title: row.title,
            meta: row.meta,
            lines,
            right,
            toggle,
            error: row.error,
            divider: y > top,
            expanded: row.details.map(|(_, v)| v),
        });
    }
}

pub(crate) fn compute(
    app: &App,
    body: Rect,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> ExtensionsLayout {
    let start = body.y + 4. - crate::layout::drawn_scroll(app.settings.scroll).max(0.);
    let mut p = Page {
        layout: ExtensionsLayout {
            items: vec![],
            buttons: vec![],
            groups: vec![],
            headings: vec![],
            search: None,
            clear: None,
            content_h: 0.,
            body,
            parts: vec![],
        },
        x: body.x + SETTINGS_PAD,
        y: start,
        width: (body.w - SETTINGS_PAD * 2.).max(0.),
        size: app.fonts.ui_small,
        measure,
        #[cfg(not(target_arch = "wasm32"))]
        busy: app.plugin_transfer_active(),
    };
    p.heading(t!("plugin-manager"));
    let options_top = p.y;
    p.row(
        options_top,
        Row {
            title: t!("settings-extensions-enable").into(),
            meta: String::new(),
            description: if app.extensions_enabled() {
                t!("settings-extensions-beta-notice")
            } else {
                t!("plugin-off-detail")
            }
            .into(),
            toggle: Some((
                SettingsPart::Switch(Setting::ExperimentalExtensions),
                app.extensions_enabled(),
            )),
            details: None,
            action: None,
            controls: vec![],
            error: false,
        },
    );
    p.end_group(options_top);
    #[cfg(not(target_arch = "wasm32"))]
    if app.extensions_enabled() {
        p.browser(app);
    }
    p.layout.content_h = p.y - start + SETTINGS_BOTTOM;
    p.layout
}

#[cfg(not(target_arch = "wasm32"))]
impl Page<'_> {
    fn browser(&mut self, app: &App) {
        use CatalogView::*;
        use PluginAction::*;
        use SettingsPart::Plugin;
        let browser = app.extension_browser();
        let query = app.settings.extension_query.text().trim().to_lowercase();
        let search = Rect::new(self.x, self.y, self.width, SETTINGS_CONTROL_H + 6.);
        self.layout.search = Some(search);
        if !app.settings.extension_query.text().is_empty() {
            let clear = Rect::new(
                search.right() - 26.,
                search.y + (search.h - 20.) * 0.5,
                20.,
                20.,
            );
            self.layout.clear = Some(clear);
            if !self.busy {
                self.layout.parts.push((clear, Plugin(ClearSearch)));
            }
        }
        if !self.busy {
            self.layout.parts.push((search, Plugin(Search)));
        }
        self.y = search.bottom() + 10.;
        let releases: std::collections::HashMap<_, _> = browser
            .releases
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.as_str(), (i, r)))
            .collect();
        let installed: std::collections::HashMap<_, _> = app
            .extensions
            .entries
            .iter()
            .map(|e| (e.id.as_str(), e))
            .collect();
        let backups = &app.extensions.backups;

        if matches!(browser.view, Installed | All) {
            self.heading(t!("catalog-installed"));
            self.toolbar(&[
                (
                    SettingsPart::Action(Setting::ExtensionsDirectory),
                    t!("settings-extensions-open-dir"),
                ),
                (
                    SettingsPart::Action(Setting::ExtensionsReload),
                    t!("settings-extensions-reload"),
                ),
                (Plugin(Install), t!("plugin-choose-install")),
            ]);
            let top = self.y;
            for (i, e) in app.extensions.entries.iter().enumerate() {
                let release = releases.get(e.id.as_str());
                let summary = if e.description.is_empty() {
                    release.map_or(e.id.as_str(), |(_, r)| r.description())
                } else {
                    &e.description
                };
                if !query.is_empty()
                    && ![&e.name, &e.id, &e.author, summary]
                        .into_iter()
                        .any(|s: &str| s.to_lowercase().contains(&query))
                {
                    continue;
                }
                let expanded = browser.expanded.contains(&e.id);
                let callable = app.extensions.supports_process(&e.id);
                let toggle =
                    (e.is_valid() && (e.tier == Tier::L0 || callable) && e.platform_supported)
                        .then_some((SettingsPart::ExtensionToggle(i), e.enabled));
                let mut description = summary.to_owned();
                if !e.is_valid() {
                    description = e.errors.join(" · ");
                } else if !e.platform_supported {
                    description
                        .push_str(&format!("\n{}", t!("settings-extensions-unsupported-os")));
                } else if !callable && e.tier == Tier::L1 {
                    description.push_str(&format!("\n{}", t!("settings-extensions-l1-pending")));
                }
                let mut controls = vec![];
                if expanded {
                    let access = if e.permissions.is_empty() {
                        t!("plugin-resources")
                    } else {
                        t!("plugin-local-manual")
                    };
                    description.push_str(&format!("\n{} · {}", e.id, access));
                    if !e.author.is_empty() {
                        description.push_str(&format!(" · {}", e.author));
                    }
                    if e.managed {
                        if e.enabled
                            && app
                                .extensions
                                .commands
                                .iter()
                                .any(|c| c.id == e.id && !c.schema.settings.is_empty())
                        {
                            controls.push((Plugin(Options(i)), t!("catalog-options")));
                        }
                        if !e.permissions.is_empty() {
                            controls.push((Plugin(Permissions(i)), t!("plugin-permissions")));
                        }
                        controls.push((Plugin(Update(i)), t!("plugin-choose-update")));
                        if let Some(j) = backups.iter().position(|b| b.id == e.id) {
                            controls.push((Plugin(Restore(j)), t!("plugin-restore")));
                        }
                    }
                    controls.push((Plugin(Reveal(i)), t!("catalog-reveal")));
                    if e.managed {
                        controls.push((Plugin(Remove(i)), t!("plugin-remove")));
                    }
                }
                let action = release
                    .filter(|(_, r)| e.managed && r.compatible() && r.newer_than(&e.version))
                    .map(|(j, _)| (Plugin(Download(*j)), t!("plugin-update")));
                self.row(
                    top,
                    Row {
                        title: if e.name.is_empty() {
                            e.id.clone()
                        } else {
                            e.name.clone()
                        },
                        meta: e.version.clone(),
                        description,
                        toggle,
                        action,
                        controls,
                        details: Some((Plugin(Details(i)), expanded)),
                        error: !e.is_valid(),
                    },
                );
            }
            for (i, b) in backups.iter().enumerate() {
                if installed.contains_key(b.id.as_str()) || !b.id.to_lowercase().contains(&query) {
                    continue;
                }
                self.row(
                    top,
                    Row {
                        title: b.id.clone(),
                        meta: t!("plugin-backup-source").into(),
                        description: t!("plugin-removed-note").into(),
                        action: Some((Plugin(Restore(i)), t!("plugin-restore"))),
                        toggle: None,
                        details: None,
                        error: false,
                        controls: vec![],
                    },
                );
            }
            if self.y == top {
                self.heading(if query.is_empty() {
                    t!("settings-extensions-empty-title")
                } else {
                    t!("catalog-no-match")
                });
            } else {
                self.end_group(top);
            }
        }
        self.heading(t!("catalog-store"));
        if browser.view == Installed {
            self.toolbar(&[
                (Plugin(Browse(All)), t!("catalog-discover")),
                (Plugin(Browse(Updates)), Updates.label()),
            ]);
            return;
        }
        let mut filters = CatalogView::GROUPS
            .into_iter()
            .chain([Updates])
            .map(|v| (Plugin(Browse(v)), v.label()))
            .collect::<Vec<_>>();
        filters.push((
            Plugin(Refresh),
            if self.busy {
                t!("plugin-processing")
            } else {
                t!("catalog-refresh")
            },
        ));
        self.toolbar(&filters);
        let top = self.y;
        for (i, r) in browser.releases.iter().enumerate() {
            let local = installed.get(r.id.as_str());
            let update = local.is_some_and(|e| e.managed && r.newer_than(&e.version));
            if !browser.matches(r, update, &query) || (browser.view == All && local.is_some()) {
                continue;
            }
            let publisher = if r.official {
                t!("catalog-official")
            } else {
                t!("catalog-community")
            };
            let access = if r.needs_process() {
                t!("plugin-process")
            } else {
                t!("plugin-resources")
            };
            let mut description = format!("{}\n{}", r.description(), access);
            if !r.compatible() {
                description.push_str(&format!(
                    " · {}",
                    t!("catalog-requires", version = r.min_plinth.as_str())
                ));
            } else if let Some(e) = local {
                description.push_str(&format!(
                    " · {}",
                    t!("catalog-active", version = e.version.as_str())
                ));
            }
            let action = (r.compatible() && (local.is_none() || update)).then(|| {
                (
                    Plugin(Download(i)),
                    if update {
                        t!("plugin-update")
                    } else {
                        t!("plugin-install")
                    },
                )
            });
            self.row(
                top,
                Row {
                    title: r.name.clone(),
                    meta: format!(
                        "{}   {} · {}",
                        r.version,
                        publisher,
                        r.repository.split('/').next().unwrap_or_default()
                    ),
                    description,
                    action,
                    toggle: None,
                    details: None,
                    controls: vec![],
                    error: false,
                },
            );
        }
        if self.y == top {
            self.heading(if self.busy {
                t!("plugin-processing")
            } else if browser.view == Updates {
                t!("catalog-current")
            } else {
                t!("catalog-no-match")
            });
        } else {
            self.end_group(top);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn action_row(
    actions: &[(SettingsPart, &'static str)],
    above: Rect,
    size: f32,
    busy: bool,
    parts: &mut Vec<(Rect, SettingsPart)>,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> Vec<ExtActionButton> {
    let mut x = above.x;
    let mut y = above.bottom() + 12.;
    let mut buttons = Vec::new();
    for &(part, label) in actions {
        let width = (measure(FontKind::Ui, size, label) + 24.).min(above.w);
        if x > above.x && x + width > above.right() {
            x = above.x;
            y += ACTION_BTN_H + BTN_GAP;
        }
        let rect = Rect::new(x, y, width, ACTION_BTN_H);
        let enabled = !busy;
        if enabled {
            parts.push((rect, part));
        }
        buttons.push(ExtActionButton {
            part,
            rect,
            label,
            enabled,
        });
        x = rect.right() + BTN_GAP;
    }
    buttons
}
