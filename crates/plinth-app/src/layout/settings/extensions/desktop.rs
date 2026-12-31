//! Desktop extension browser. Rows select a package, only the selected package owns actions.
use super::super::{PluginAction, SETTINGS_CONTROL_H, Setting, SettingsPart};
use super::{ExtActionButton, ExtButtonKind, ExtFilters, ExtItem, PAD, Page};
use crate::app::{App, CatalogView};
use PluginAction::*;
use SettingsPart::Plugin;
use plinth_i18n::t;
use plinth_render::{FontKind, Rect};
use std::collections::HashMap;

const GAP: f32 = 6.;
const ACTION_H: f32 = 28.;

impl Page<'_> {
    fn button_width(&mut self, label: &str) -> f32 {
        (self.measure)(FontKind::Ui, self.size, label).ceil() + 22.
    }
    fn button(&mut self, part: SettingsPart, label: &'static str, kind: ExtButtonKind, rect: Rect) {
        if !self.layout.busy {
            self.layout.parts.push((rect, part));
        }
        self.layout.buttons.push(ExtActionButton {
            part,
            label,
            kind,
            rect,
            enabled: !self.layout.busy,
        });
    }

    fn toolbar(&mut self, app: &App) {
        use CatalogView::*;
        let browser = app.extension_browser();
        let view = browser.view;
        let installed = matches!(view, Installed | Updates);
        let mut specs = [
            (
                All,
                t!("catalog-discover-tab").to_owned(),
                !installed && view != Preferences,
            ),
            (
                Installed,
                format!(
                    "{} ({})",
                    t!("catalog-installed"),
                    app.extensions.entries.len()
                ),
                installed,
            ),
            (
                Preferences,
                t!("settings-title").to_owned(),
                view == Preferences,
            ),
        ];
        let filter = match view {
            Installed => browser.installed_filter.unwrap_or(All),
            _ => view,
        };
        let filter_label = if filter == All {
            t!("catalog-categories")
        } else {
            filter.label()
        };
        let filter_w = self.button_width(filter_label) + 14.;
        let mut widths = specs
            .each_ref()
            .map(|(_, s, _)| self.button_width(s).max(52.));
        let right = self.x + self.width;
        if widths.iter().sum::<f32>() + filter_w + 52. > self.width {
            specs[1].1 = t!("catalog-installed").to_owned();
            widths[1] = self.button_width(&specs[1].1);
        }
        let same_line = widths.iter().sum::<f32>() + filter_w + 52. <= self.width;
        if self.layout.search.is_none() && view != Preferences {
            self.place_search(
                Rect::new(self.x, self.y, self.width, SETTINGS_CONTROL_H),
                !app.settings.extension_query.text().is_empty(),
                Search,
                ClearSearch,
            );
            self.y += SETTINGS_CONTROL_H + 8.;
        }
        self.place_tabs_clamped(self.x, self.y, self.width, &specs, &widths, Browse);
        if view != Preferences {
            if !same_line {
                self.y += SETTINGS_CONTROL_H + GAP;
            }
            let refresh = Rect::new(right - ACTION_H, self.y, ACTION_H, ACTION_H);
            let w = filter_w.min(self.width - ACTION_H - GAP);
            self.button(
                Plugin(Categories),
                filter_label,
                ExtButtonKind::Category,
                Rect::new(refresh.x - GAP - w, self.y, w, ACTION_H),
            );
            self.button(
                Plugin(Refresh),
                t!("catalog-refresh"),
                ExtButtonKind::Refresh,
                refresh,
            );
        }
        self.y += SETTINGS_CONTROL_H + 9.;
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
        specs: &[(CatalogView, String, bool)],
        widths: &[f32],
        to_action: fn(CatalogView) -> PluginAction,
    ) {
        let mut track = Rect::new(x, y, 4., SETTINGS_CONTROL_H);
        let mut segments = Vec::with_capacity(specs.len());
        let mut labels = Vec::with_capacity(specs.len());
        let mut active = None;
        for (i, ((view, label, is_active), &w)) in specs.iter().zip(widths).enumerate() {
            let rect = Rect::new(track.right() - 2., y + 2., w, track.h - 4.);
            if *is_active {
                active = Some(i);
            }
            if !self.layout.busy {
                self.layout
                    .parts
                    .push((rect, SettingsPart::Plugin(to_action(*view))));
            }
            segments.push(rect);
            labels.push(label.clone());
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
        specs: &[(CatalogView, String, bool)],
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

    pub(super) fn browser(&mut self, app: &App) {
        let browser = app.extension_browser();
        if let Some(search) = self
            .layout
            .search
            .take()
            .filter(|_| browser.view != CatalogView::Preferences)
        {
            self.place_search(
                search,
                !app.settings.extension_query.text().is_empty(),
                Search,
                ClearSearch,
            );
        }
        self.toolbar(app);
        let start = self.begin_scroll(app.settings.scroll);
        if browser.view == CatalogView::Preferences {
            self.enable_switch(app);
            self.text(t!("catalog-source"), false);
            self.y += 12.;
            self.actions(&[
                (
                    SettingsPart::Action(Setting::ExtensionsDirectory),
                    t!("settings-extensions-open-dir"),
                    ExtButtonKind::Normal,
                ),
                (
                    SettingsPart::Action(Setting::ExtensionsReload),
                    t!("settings-extensions-reload"),
                    ExtButtonKind::Normal,
                ),
            ]);
            self.layout.content_h = self.y - start + PAD;
            return;
        }
        let query = app.settings.extension_query.text().trim().to_lowercase();
        let releases = app.catalog_releases();
        let installed = app
            .extensions
            .entries
            .iter()
            .map(|e| (e.id.as_str(), e))
            .collect::<HashMap<_, _>>();
        let mut empty = t!("catalog-no-match");
        if browser.view == CatalogView::Installed {
            let catalog = releases
                .iter()
                .enumerate()
                .map(|(i, r)| (r.id.as_str(), (i, r)))
                .collect::<HashMap<_, _>>();
            for (i, e) in app.extensions.entries.iter().enumerate() {
                let release = catalog.get(e.id.as_str());
                let cats = app.entry_categories(e, release.map(|(_, r)| *r));
                if browser
                    .installed_filter
                    .is_some_and(|cat| !cats.contains(&cat))
                {
                    continue;
                }
                if !query.is_empty()
                    && ![&e.name, &e.id, &e.author, &e.description]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&query))
                    && !cats
                        .iter()
                        .any(|c| c.label().to_lowercase().contains(&query))
                    && !release.is_some_and(|(_, r)| CatalogView::matches_query(r, &query))
                {
                    continue;
                }
                let update = release.filter(|(_, r)| e.can_update_to(r));
                let mut meta = e.version.clone();
                if let Some((_, r)) = update {
                    meta.push_str(&format!(" → {}", r.version));
                }
                let theme = e.contributed_themes.first();
                let icons = e.contributed_icons.first();
                let theme_active = theme.is_some_and(|id| {
                    [false, true]
                        .iter()
                        .any(|&dark| app.configured_theme(dark) == Some(id.as_str()))
                });
                let icons_active =
                    icons.is_some_and(|id| app.config.ui_file_icon_theme.as_ref() == Some(id));
                let mut badges = cats.iter().map(|c| (c.label(), false)).collect::<Vec<_>>();
                if e.enabled && (theme_active || icons_active) {
                    badges.push((t!("plugin-active-badge"), true));
                }
                let mut description = if !e.is_valid() {
                    e.errors.join("\n")
                } else if e.description.is_empty() {
                    release.map_or("", |(_, r)| r.description()).to_owned()
                } else {
                    e.description.clone()
                };
                if !e.platform_supported {
                    description
                        .push_str(&format!("\n{}", t!("settings-extensions-unsupported-os")));
                }
                let mut actions = vec![];
                if let Some((j, _)) = update {
                    actions.push((
                        Plugin(Download(*j)),
                        t!("plugin-update"),
                        ExtButtonKind::Primary,
                    ));
                } else if e.enabled && theme.is_some() && !theme_active {
                    actions.push((
                        Plugin(ApplyTheme(i)),
                        t!("plugin-use-theme"),
                        ExtButtonKind::Primary,
                    ));
                } else if e.enabled && icons.is_some() && !icons_active {
                    actions.push((
                        Plugin(ApplyIcons(i)),
                        t!("plugin-use-icons"),
                        ExtButtonKind::Primary,
                    ));
                }
                actions.push((Plugin(ItemMenu(i)), "", ExtButtonKind::Ellipsis));
                self.layout.items.push(ExtItem {
                    target: Plugin(SelectLocal(i)),
                    id: e.id.clone(),
                    title: if e.name.is_empty() {
                        e.id.clone()
                    } else {
                        e.name.clone()
                    },
                    meta,
                    description,
                    badges,
                    source: e.author.clone(),
                    actions,
                    toggle: e
                        .toggle_value(&app.extensions.state)
                        .map(|on| (SettingsPart::ExtensionToggle(i), on)),
                    error: !e.is_valid(),
                    rect: Rect::default(),
                    preview: false,
                    official: false,
                });
            }
            if browser.installed_filter.is_none() {
                for (i, b) in app.extensions.backups.iter().enumerate() {
                    if installed.contains_key(b.id.as_str())
                        || !b.id.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    self.layout.items.push(ExtItem {
                        id: b.id.clone(),
                        title: b.id.clone(),
                        target: Plugin(SelectBackup(i)),
                        meta: t!("plugin-backup-source").into(),
                        description: t!("plugin-removed-note").into(),
                        actions: vec![(
                            Plugin(Restore(i)),
                            t!("plugin-restore"),
                            ExtButtonKind::Normal,
                        )],
                        rect: Rect::default(),
                        badges: vec![],
                        source: String::new(),
                        toggle: None,
                        error: false,
                        preview: false,
                        official: false,
                    });
                }
            }
            if query.is_empty() && app.extensions.entries.is_empty() {
                empty = t!("catalog-installed-empty");
            }
        } else {
            if app.catalog_loading() || self.layout.busy {
                empty = t!("plugin-processing");
            } else if query.is_empty() {
                empty = if browser.view == CatalogView::Updates {
                    t!("catalog-current")
                } else {
                    t!("catalog-empty")
                };
            }
            for (i, r) in releases.iter().enumerate() {
                let local = installed.get(r.id.as_str());
                let update = local.is_some_and(|e| e.can_update_to(r));
                if !browser.matches(r, update, &query) {
                    continue;
                }
                if local.is_some() && !update {
                    empty = t!("catalog-all-installed");
                    continue;
                }
                let mut actions = vec![(
                    Plugin(Preview(i)),
                    t!("catalog-preview"),
                    ExtButtonKind::Normal,
                )];
                if r.compatible() {
                    actions.push((
                        Plugin(Download(i)),
                        if update {
                            t!("plugin-update")
                        } else {
                            t!("plugin-install")
                        },
                        ExtButtonKind::Primary,
                    ));
                }
                self.layout.items.push(ExtItem {
                    target: Plugin(SelectRelease(i)),
                    id: r.id.clone(),
                    title: r.name.clone(),
                    meta: r.version.clone(),
                    description: CatalogView::summary(r, local.map(|e| e.version.as_str())),
                    source: r.repository.clone(),
                    badges: CatalogView::categories(r)
                        .map(|c| (c.label(), false))
                        .collect(),
                    preview: true,
                    official: r.official,
                    actions,
                    rect: Rect::default(),
                    error: false,
                    toggle: None,
                });
            }
        }
        if self.layout.items.is_empty() {
            self.y += PAD;
            if browser.view == CatalogView::Installed
                && app.extensions.entries.is_empty()
                && query.is_empty()
            {
                self.text(t!("settings-extensions-empty-title"), true);
                self.y += 6.;
            }
            self.text(empty, false);
            if browser.view == CatalogView::Installed
                && app.extensions.entries.is_empty()
                && query.is_empty()
            {
                self.y += 12.;
                self.actions(&[
                    (
                        Plugin(Browse(CatalogView::All)),
                        t!("catalog-discover"),
                        ExtButtonKind::Primary,
                    ),
                    (
                        Plugin(Install),
                        t!("plugin-choose-install"),
                        ExtButtonKind::Normal,
                    ),
                ]);
            }
            self.layout.content_h = self.y - start + PAD;
            return;
        }
        self.split(app);
    }

    fn split(&mut self, app: &App) {
        let browser = app.extension_browser();
        let body = self.layout.scroll_body;
        let stacked = body.w < 480.;
        let list = if stacked {
            Rect::new(body.x, body.y, body.w, (body.h * 0.43).min(210.))
        } else {
            Rect::new(body.x, body.y, (body.w * 0.36).clamp(200., 300.), body.h)
        };
        let detail = if stacked {
            Rect::new(body.x, list.bottom(), body.w, body.h - list.h)
        } else {
            Rect::new(list.right(), body.y, body.w - list.w, body.h)
        };
        self.layout.scroll_body = list;
        self.layout.detail = Some(detail);
        let selected = self
            .layout
            .items
            .iter()
            .position(|r| Some(&r.id) == browser.selected.as_ref())
            .unwrap_or(0);
        self.layout.selected = selected;
        let mut y = list.y + 10. - crate::layout::drawn_scroll(app.settings.scroll);
        for item in &mut self.layout.items {
            let h = if item.preview { 64. } else { 56. };
            let rect = Rect::new(list.x + 16., y, list.w - 26., h);
            item.rect = rect;
            if !self.layout.busy {
                if let Some((part, _)) = item.toggle {
                    self.layout.parts.push((item.switch_rect(), part));
                }
                self.layout.parts.push((rect, item.target));
            }
            y += h + 4.;
        }
        self.layout.content_h = y - list.y + 6. + crate::layout::drawn_scroll(app.settings.scroll);
        let row = &self.layout.items[selected];
        let mut meta = vec![row.meta.as_str()];
        meta.extend(row.badges.iter().map(|(s, _)| *s));
        if row.preview {
            meta.push(if row.official {
                t!("catalog-official")
            } else {
                t!("catalog-community")
            });
        }
        let meta = meta
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
        let info = [
            row.description.as_str(),
            row.source.as_str(),
            row.id.as_str(),
            t!("plugin-resources"),
        ];
        let info = info
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let actions = row.actions.clone();
        let title = row.title.clone();
        let releases = app.catalog_releases();
        let release = match row.target {
            Plugin(SelectRelease(i)) => Some(i),
            Plugin(SelectLocal(i)) if app.extensions.entries[i].managed => {
                releases.iter().position(|r| r.id == row.id)
            }
            _ => None,
        };
        let readme = release.and_then(|i| browser.readme(&releases[i].repository));
        self.x = detail.x + 18.;
        self.width = detail.w - 36.;
        self.y = detail.y + 16.;
        self.text(&title, true);
        self.text(&meta, false);
        self.y += 8.;
        self.layout.detail_start = self.layout.parts.len();
        let mut space = self.width;
        if let Some(index) = release {
            let mut tabs = ExtFilters {
                track: Rect::new(self.x, self.y, 4., ACTION_H),
                labels: vec![],
                active: Some(usize::from(readme.is_some())),
                segments: vec![],
            };
            for (part, label) in [
                (Details, t!("catalog-details")),
                (Readme(index), t!("catalog-readme")),
            ] {
                let w = self.button_width(label).min((self.width - 4.) / 2.);
                let r = Rect::new(tabs.track.right() - 2., self.y + 2., w, ACTION_H - 4.);
                tabs.track.w += w;
                tabs.segments.push(r);
                tabs.labels.push(label.to_owned());
                if !self.layout.busy {
                    self.layout.parts.push((r, Plugin(part)));
                }
            }
            space -= tabs.track.w + 10.;
            self.layout.detail_tabs = Some(tabs);
        }
        let total = actions
            .iter()
            .map(|(_, label, kind)| {
                if *kind == ExtButtonKind::Ellipsis {
                    ACTION_H
                } else {
                    self.button_width(label)
                }
            })
            .sum::<f32>()
            + GAP * actions.len().saturating_sub(1) as f32;
        if total > space && release.is_some() {
            self.y += ACTION_H + GAP;
        }
        let left = self.x;
        self.x += (self.width - total).max(0.);
        self.actions(&actions);
        self.x = left;

        self.y += 12.;
        self.layout.rule = Some(Rect::new(self.x, self.y, self.width, 1.));
        self.y += 12.;
        if let Some(content) = readme {
            let size = app.fonts.ui;
            let doc = browser.readme_layout(content, self.width, size, app.font_rev, |s| {
                (self.measure)(FontKind::Ui, size, s)
            });
            let max = (self.y + doc.height - detail.bottom() + 10.).max(0.);
            let top = detail.y - self.y + app.settings.extension_detail_scroll.min(max);
            let h = super::SETTINGS_DESC_LINE + 2.;
            let start = doc.lines.partition_point(|(y, _)| y + h < top);
            for (y, line) in doc.lines[start..]
                .iter()
                .take_while(|(y, _)| *y <= top + detail.h + 1.)
            {
                self.layout.lines.push((
                    Rect::new(self.x, self.y + y, self.width, h),
                    line.clone(),
                    true,
                ));
            }
            self.y += doc.height;
        } else {
            for (i, line) in info.iter().enumerate() {
                self.text(line, i == 0);
                self.y += 8.;
            }
        }
        self.layout.detail_max = (self.y - detail.bottom() + 10.).max(0.);
        let offset = crate::layout::drawn_scroll(
            app.settings
                .extension_detail_scroll
                .min(self.layout.detail_max),
        );
        for (rect, _, _) in &mut self.layout.lines {
            rect.y -= offset;
        }
        for button in &mut self.layout.buttons[self.layout.toolbar_buttons..] {
            button.rect.y -= offset;
        }
        if let Some(tabs) = &mut self.layout.detail_tabs {
            tabs.track.y -= offset;
            for r in &mut tabs.segments {
                r.y -= offset;
            }
        }
        if let Some(rule) = &mut self.layout.rule {
            rule.y -= offset;
        }
        for (r, _) in &mut self.layout.parts[self.layout.detail_start..] {
            r.y -= offset;
        }
    }

    fn actions(&mut self, actions: &[(SettingsPart, &'static str, ExtButtonKind)]) {
        let mut x = self.x;
        for &(part, label, kind) in actions {
            let w = if kind == ExtButtonKind::Ellipsis {
                ACTION_H
            } else {
                self.button_width(label).min(self.width)
            };
            if x > self.x && x + w > self.x + self.width {
                x = self.x;
                self.y += ACTION_H + GAP;
            }
            self.button(part, label, kind, Rect::new(x, self.y, w, ACTION_H));
            x += w + GAP;
        }
        self.y += ACTION_H;
    }
}
