//! Shared geometry for the settings search field, installed rows and store.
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
const ACTION_H: f32 = 24.;
const GAP: f32 = 6.;
const PAD: f32 = 16.;
pub(crate) const DISCLOSURE: f32 = 14.;
type Action = (SettingsPart, &'static str);

pub(crate) struct ExtHeading {
    pub(crate) rect: Rect,
    pub(crate) label: String,
    pub(crate) expanded: Option<bool>,
}

pub(crate) struct ExtFilters {
    pub(crate) track: Rect,
    pub(crate) segments: Vec<Rect>,
    pub(crate) labels: Vec<&'static str>,
    pub(crate) active: Option<usize>,
}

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
    pub(crate) title_rect: Rect,
    pub(crate) toggle: Option<(Rect, bool)>,
    pub(crate) error: bool,
    pub(crate) divider: bool,
    pub(crate) expanded: Option<bool>,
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
}

struct Row {
    title: String,
    meta: String,
    description: String,
    toggle: Option<(SettingsPart, bool)>,
    action: Option<Action>,
    options: Option<Action>,
    details: Option<(SettingsPart, Option<String>)>,
    controls: Vec<Action>,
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

    fn row(&mut self, top: f32, row: Row) {
        let left = self.x + PAD;
        let width = (self.width - 2. * PAD).max(0.);
        let y = self.y;
        let mut right = left + width;
        let text_x = left
            + if row.details.is_some() {
                DISCLOSURE
            } else {
                0.
            };
        if row.toggle.is_some() {
            right -= SETTINGS_SWITCH_W + GAP;
        }
        if row.options.is_some() {
            right -= ACTION_H + GAP;
        }
        let action_width = row.action.map(|(_, label)| {
            let w = (self.measure)(FontKind::Ui, self.size, label) + 20.;
            w.min((right - text_x - 42.).max(0.))
        });
        if let Some(w) = action_width {
            right -= w + GAP;
        }
        let title = Rect::new(text_x, y + 8., (right - text_x).max(0.), 20.);
        let mut lines = self.wrap(&row.description, title.w);
        let bottom = title.bottom() + lines.len() as f32 * SETTINGS_DESC_LINE + 8.;
        // Align trailing controls with the visible summary, even with details open.
        let center = (y + bottom) * 0.5;
        let toggle = row.toggle.map(|(part, on)| {
            let rect = Rect::new(
                left + width - SETTINGS_SWITCH_W,
                center - SETTINGS_SWITCH_H * 0.5,
                SETTINGS_SWITCH_W,
                SETTINGS_SWITCH_H,
            );
            self.layout.parts.push((rect, part));
            (rect, on)
        });
        let mut next = right + GAP;
        if let Some(((part, label), w)) = row.action.zip(action_width) {
            let rect = Rect::new(next, center - ACTION_H * 0.5, w, ACTION_H);
            self.button(part, label, rect);
            next = rect.right() + GAP;
        }
        if let Some((part, label)) = row.options {
            self.button(
                part,
                label,
                Rect::new(next, center - ACTION_H * 0.5, ACTION_H, ACTION_H),
            );
        }
        self.y = bottom;
        if let Some((part, ref detail)) = row.details {
            if !self.layout.busy {
                self.layout
                    .parts
                    .push((Rect::new(self.x, y, right - self.x, bottom - y), part));
            }
            if let Some(text) = detail {
                let extra = self.wrap(text, title.w);
                self.y += extra.len() as f32 * SETTINGS_DESC_LINE;
                lines.extend(extra);
            }
        }
        if !row.controls.is_empty() {
            self.actions(&row.controls, left, width, false);
            self.y += 10.;
        }
        self.layout.items.push(ExtItemCard {
            rect: Rect::new(self.x, y, self.width, self.y - y),
            title: row.title,
            title_rect: title,
            meta: row.meta,
            lines,
            toggle,
            error: row.error,
            divider: y > top,
            expanded: row.details.map(|(_, detail)| detail.is_some()),
        });
    }

    fn button(&mut self, part: SettingsPart, label: &'static str, rect: Rect) {
        if !self.layout.busy {
            self.layout.parts.push((rect, part));
        }
        self.layout.buttons.push(ExtActionButton {
            part,
            rect,
            label,
            enabled: !self.layout.busy,
        });
    }

    fn button_width(&mut self, label: &str) -> f32 {
        (self.measure)(FontKind::Ui, self.size, label) + 18.
    }

    fn actions(&mut self, actions: &[Action], left: f32, width: f32, align_right: bool) {
        let mut remaining = actions;
        while !remaining.is_empty() {
            let mut used = 0.;
            let mut widths = Vec::new();
            for (_, label) in remaining {
                let w = self.button_width(label).min(width);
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
            for (&(part, label), w) in row.iter().zip(widths) {
                self.button(part, label, Rect::new(x, self.y, w, ACTION_H));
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
    let start = body.y + 4. - crate::layout::drawn_scroll(app.settings.scroll).max(0.);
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
            parts: vec![],
        },
        x: body.x + SETTINGS_PAD,
        y: start,
        width: (body.w - SETTINGS_PAD * 2.).max(0.),
        size: app.fonts.ui_small,
        measure,
    };
    let options_top = p.y;
    p.row(
        options_top,
        Row {
            title: t!("settings-extensions-enable").into(),
            meta: String::new(),
            description: if !app.extensions_enabled() {
                t!("plugin-off-detail")
            } else if crate::extensions::RESOURCES_ONLY {
                plinth_i18n::trusted!("plugin-resource-mode")
            } else {
                plinth_i18n::trusted!("settings-extensions-beta-notice")
            }
            .into(),
            toggle: Some((
                SettingsPart::Switch(Setting::ExperimentalExtensions),
                app.extensions_enabled(),
            )),
            details: None,
            options: None,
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
    fn section(
        &mut self,
        label: String,
        expanded: Option<bool>,
        actions: &[Action],
        caption: &str,
    ) {
        let title_w = (self.measure)(FontKind::Ui, self.size, &label)
            + PAD
            + 8.
            + if expanded.is_some() { DISCLOSURE } else { 0. };
        let action_w = actions
            .iter()
            .map(|(_, label)| self.button_width(label) + GAP)
            .sum::<f32>();
        let inline = title_w + action_w <= self.width;
        let room = self.width - PAD - if inline { action_w } else { 0. };
        let caption_lines = self.wrap(caption, room);
        let start = self.y;
        let h = if caption_lines.is_empty() {
            ACTION_H
        } else {
            18.
        };
        let rect = Rect::new(self.x + PAD, start, room.max(0.), h);
        self.layout.headings.push(ExtHeading {
            rect,
            label,
            expanded,
        });
        self.y += h;
        for line in caption_lines {
            self.caption(line, room);
        }
        let bottom = self.y;
        if expanded.is_some() && !self.layout.busy {
            let hit = Rect::new(self.x, start, title_w.min(self.width), h);
            self.layout
                .parts
                .push((hit, SettingsPart::Plugin(PluginAction::ToggleInstalled)));
        }
        self.y = if inline {
            (start + bottom - ACTION_H) * 0.5
        } else {
            bottom + 4.
        };
        self.actions(actions, self.x, self.width, true);
        self.y = self.y.max(bottom) + 8.;
    }

    fn caption(&mut self, line: String, width: f32) {
        let rect = Rect::new(self.x + PAD, self.y, width.max(0.), SETTINGS_DESC_LINE);
        self.layout.captions.push((rect, line));
        self.y += rect.h;
    }

    fn filters(&mut self, app: &App) {
        let browser = app.extension_browser();
        let choices: Vec<_> = CatalogView::GROUPS
            .into_iter()
            .chain([CatalogView::Updates])
            .filter(|&view| {
                view == browser.view
                    || match view {
                        CatalogView::All => true,
                        CatalogView::Updates => !app.extensions.entries.is_empty(),
                        _ => browser.releases.iter().any(|r| view.includes(r)),
                    }
            })
            .map(|view| (view, self.button_width(view.label()).max(52.)))
            .collect();
        if choices.len() < 2 {
            return;
        }
        // A narrow pane (or a longer translation) may need another segment track.
        let mut remaining = choices.as_slice();
        while !remaining.is_empty() {
            let mut track = Rect::new(self.x, self.y, 4., SETTINGS_CONTROL_H);
            let mut segments = Vec::new();
            let mut labels = Vec::new();
            let mut active = None;
            for &(view, width) in remaining {
                if !segments.is_empty() && track.w + width > self.width {
                    break;
                }
                let w = width.min((self.width - 4.).max(0.));
                let rect = Rect::new(track.right() - 2., self.y + 2., w, track.h - 4.);
                if view == browser.view {
                    active = Some(segments.len());
                }
                if !self.layout.busy {
                    self.layout
                        .parts
                        .push((rect, SettingsPart::Plugin(PluginAction::Browse(view))));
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
            self.y = track.bottom() + if remaining.is_empty() { 8. } else { 4. };
        }
    }

    fn browser(&mut self, app: &App) {
        use PluginAction::{ClearSearch, Search};
        use SettingsPart::Plugin;
        let query = app.settings.extension_query.text().trim().to_lowercase();
        let search = Rect::new(self.x, self.y, self.width, SETTINGS_CONTROL_H + 4.);
        self.layout.search = Some(search);
        if !app.settings.extension_query.text().is_empty() {
            let clear = Rect::new(
                search.right() - 26.,
                search.y + (search.h - 20.) * 0.5,
                20.,
                20.,
            );
            self.layout.clear = Some(clear);
            if !self.layout.busy {
                self.layout.parts.push((clear, Plugin(ClearSearch)));
            }
        }
        if !self.layout.busy {
            self.layout.parts.push((search, Plugin(Search)));
        }
        self.y = search.bottom() + 14.;
        let installed: HashMap<_, _> = app
            .extensions
            .entries
            .iter()
            .map(|e| (e.id.as_str(), e))
            .collect();

        self.installed(app, &installed, &query);
        self.store(app, &installed, &query);
    }

    fn installed(&mut self, app: &App, installed: &HashMap<&str, &ExtensionEntry>, query: &str) {
        use PluginAction::*;
        use SettingsPart::Plugin;
        let browser = app.extension_browser();
        let releases: HashMap<_, _> = browser
            .releases
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.as_str(), (i, r)))
            .collect();
        let backups = &app.extensions.backups;

        let has_backups = backups
            .iter()
            .any(|b| !installed.contains_key(b.id.as_str()));
        let collapsible = !installed.is_empty() || has_backups;
        let collapsed = collapsible && browser.installed_collapsed && query.is_empty();
        let heading = self.layout.headings.len();
        self.section(
            if !collapsible && query.is_empty() {
                t!("settings-extensions-empty-title").into()
            } else {
                format!("{}  {}", t!("catalog-installed"), installed.len())
            },
            (collapsible && query.is_empty()).then_some(!collapsed),
            &[
                (
                    SettingsPart::Action(Setting::ExtensionsDirectory),
                    t!("settings-extensions-open-dir"),
                ),
                (
                    SettingsPart::Action(Setting::ExtensionsReload),
                    t!("settings-extensions-reload"),
                ),
                (Plugin(Install), t!("plugin-choose-install")),
            ],
            "",
        );
        let top = self.y;
        if !collapsed {
            let mut matches = 0;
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
                        .any(|s: &str| s.to_lowercase().contains(query))
                    && !release.is_some_and(|(_, r)| CatalogView::matches_query(r, query))
                {
                    continue;
                }
                matches += 1;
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
                let options = (e.managed
                    && e.enabled
                    && app
                        .extensions
                        .commands
                        .iter()
                        .any(|c| c.id == e.id && !c.schema.settings.is_empty()))
                .then(|| (Plugin(Options(i)), t!("catalog-options")));
                let mut controls = vec![];
                let detail = expanded.then(|| {
                    let access = if e.permissions.is_empty() {
                        t!("plugin-resources")
                    } else {
                        t!("plugin-local-manual")
                    };
                    let mut text = if summary == e.id {
                        access.to_owned()
                    } else {
                        format!("{} · {}", e.id, access)
                    };
                    if !e.author.is_empty() {
                        text.push_str(&format!(" · {}", e.author));
                    }
                    if e.managed {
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
                    text
                });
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
                        options,
                        controls,
                        details: Some((Plugin(Details(i)), detail)),
                        error: !e.is_valid(),
                    },
                );
            }
            if !query.is_empty() {
                self.layout.headings[heading].label =
                    format!("{}  {}", t!("catalog-installed"), matches);
            }
            for (i, b) in backups.iter().enumerate() {
                if installed.contains_key(b.id.as_str()) || !b.id.to_lowercase().contains(query) {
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
                        options: None,
                        details: None,
                        error: false,
                        controls: vec![],
                    },
                );
            }
        }
        if self.y == top {
            if !query.is_empty() && browser.view == CatalogView::Installed {
                self.caption(t!("catalog-no-match").into(), self.width - 2. * PAD);
            }
            self.y += 8.;
        } else {
            self.end_group(top);
        }
    }

    fn store(&mut self, app: &App, installed: &HashMap<&str, &ExtensionEntry>, query: &str) {
        use CatalogView::*;
        use PluginAction::*;
        use SettingsPart::Plugin;
        let browser = app.extension_browser();
        let mut actions = vec![];
        if browser.view == Installed {
            if !installed.is_empty() {
                actions.push((Plugin(Browse(Updates)), Updates.label()));
            }
            actions.push((Plugin(Browse(All)), t!("catalog-discover")));
        } else {
            actions.push((Plugin(Refresh), t!("catalog-refresh")));
        }
        self.section(
            t!("catalog-store").into(),
            None,
            &actions,
            t!("catalog-source"),
        );
        if browser.view == Installed {
            return;
        }
        self.filters(app);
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
            let mut meta = r.version.clone();
            for category in CatalogView::categories(r) {
                meta.push_str("  ·  ");
                meta.push_str(category.label());
            }
            meta.push_str("  ·  ");
            if r.official {
                meta.push_str(t!("catalog-official"));
            } else {
                meta.push_str(t!("catalog-community"));
                meta.push_str(" · ");
                meta.push_str(r.repository.split('/').next().unwrap_or_default());
            }
            let mut description = r.description().to_owned();
            if r.needs_process() {
                description.push_str(&format!("\n{}", t!("plugin-process")));
            }
            if !r.compatible() {
                description.push_str(&format!(
                    "\n{}",
                    t!("catalog-requires", version = r.min_plinth.as_str())
                ));
            } else if let Some(e) = local {
                description.push_str(&format!(
                    "\n{}",
                    t!("catalog-active", version = e.version.as_str())
                ));
            }
            self.row(
                top,
                Row {
                    title: r.name.clone(),
                    meta,
                    description,
                    action: r.compatible().then(|| {
                        (
                            Plugin(Download(i)),
                            if update {
                                t!("plugin-update")
                            } else {
                                t!("plugin-install")
                            },
                        )
                    }),
                    toggle: None,
                    options: None,
                    details: None,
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
            self.caption(message.into(), self.width - 2. * PAD);
        } else {
            self.end_group(top);
        }
    }
}
