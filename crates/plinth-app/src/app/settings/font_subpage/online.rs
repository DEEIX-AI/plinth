//! 在线页的下标只指向内置清单。本机和已下载页始终使用渲染器的字族下标。
#[cfg(not(target_arch = "wasm32"))]
use super::Setting;
use super::{App, Focus, FontFilter, FontSubpageState};
use crate::font_library::PACKAGES;
use plinth_i18n::t;
use plinth_render::find_installed_family;
#[cfg(not(target_arch = "wasm32"))]
use plinth_render::installed_fonts;
use plinth_theme::font_catalog::key;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FontTab {
    #[default]
    Local,
    Online,
    Downloaded,
}

impl FontTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Local => t!("settings-font-local"),
            Self::Online => t!("settings-font-online"),
            Self::Downloaded => t!("settings-font-mine"),
        }
    }
    pub const ALL: [Self; 3] = [Self::Local, Self::Online, Self::Downloaded];
}

impl FontSubpageState {
    pub(super) fn online_indices(&self) -> Vec<usize> {
        let query = key(self.search.text().trim());
        let mut entries = Vec::new();
        for (i, (pkg, profile)) in PACKAGES.iter().zip(&self.online_profiles).enumerate() {
            if self.filters.matches_tags(profile)
                && (query.is_empty()
                    || key(pkg.family).contains(&query)
                    || key(pkg.label).contains(&query))
            {
                entries.push((profile.order(), i));
            }
        }
        entries.sort_unstable();
        entries.into_iter().map(|(_, i)| i).collect()
    }
}

impl App {
    pub(crate) fn font_switch_tab(&mut self, tab: FontTab) {
        let Some(sub) = self.settings.font_subpage_mut() else {
            return;
        };
        if sub.tab == tab {
            return;
        }
        sub.tab = tab;
        sub.import_note = None;
        sub.custom_error = None;
        // 字库来源是一项筛选，切换来源时沿用能继续生效的条件。
        if tab != FontTab::Local
            && let Some(source) = sub.filters.selected(super::FontFacet::Source)
        {
            sub.filters.toggle(source);
        }
        if tab == FontTab::Online && sub.filters.active(FontFilter::Complete) {
            sub.filters.toggle(FontFilter::Complete);
        }
        self.focus = Focus::Settings;
        self.settings.scroll = 0.;
        self.request_redraw();
    }

    pub(crate) fn font_toggle_filters(&mut self) {
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.show_filters = !sub.show_filters;
            sub.panel_scroll = 0.;
            self.focus = Focus::Settings;
            self.request_redraw();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn font_import(&mut self, path: std::path::PathBuf) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        if self.link.shared.font_library.borrow().importing {
            return;
        }
        self.font_switch_tab(FontTab::Downloaded);
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.search.set_text("");
            sub.filters = Default::default();
            sub.custom_error = None;
            sub.import_note = None;
        }
        self.settings.scroll = 0.0;
        self.link.shared.font_library.borrow_mut().importing = true;
        crate::font_library::import(path, proxy);
        self.request_redraw();
    }

    pub(crate) fn font_click_catalog_row(&mut self, index: usize) {
        let Some(sub) = self.settings.font_subpage() else {
            return;
        };
        if sub.tab == FontTab::Online {
            if let Some(package) = PACKAGES.get(index)
                && let Some(installed) = find_installed_family(package.family)
            {
                self.font_subpage_toggle_family(installed);
            }
        } else {
            self.font_subpage_toggle_family(index);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app::settings) fn start_font_download(&self, index: usize) -> bool {
        use crate::font_library::{self, Status};
        let mut library = self.link.shared.font_library.borrow_mut();
        if matches!(library.transfers.get(&index), Some(Status::Progress(_))) {
            return true;
        }
        let Some(proxy) = self.link.proxy.clone() else {
            return false;
        };
        library.transfers.insert(index, Status::Progress(0));
        drop(library);
        font_library::Download::Single(index).start(proxy);
        true
    }

    pub(crate) fn font_package_action(&mut self, row_index: usize) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use crate::app::SettingsEvent;
            use crate::font_library::Change;
            let Some(sub) = self.settings.font_subpage() else {
                return;
            };
            let Some(proxy) = self.link.proxy.clone() else {
                return;
            };
            if sub.tab == FontTab::Online {
                let Some(pkg) = PACKAGES.get(row_index) else {
                    return;
                };
                if find_installed_family(pkg.family).is_some() {
                    self.font_click_catalog_row(row_index);
                    return;
                }
                self.start_font_download(row_index);
            } else if sub.tab == FontTab::Downloaded {
                let families = installed_fonts();
                let Some(font) = families.get(row_index) else {
                    return;
                };
                let error = if self.font_in_use(font) {
                    Some(t!("settings-font-protected"))
                } else {
                    match self.link.shared.font_library.borrow().remove(&font.name) {
                        Ok(key) => {
                            let _ = proxy.send_event(
                                SettingsEvent::FontTransfer(Change::Removed(key)).into(),
                            );
                            None
                        }
                        Err(_) => Some(t!("settings-font-delete-failed")),
                    }
                };
                if let Some(sub) = self.settings.font_subpage_mut() {
                    sub.custom_error = error.map(str::to_owned);
                }
            }
            self.request_redraw();
        }
        #[cfg(target_arch = "wasm32")]
        let _ = row_index;
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn font_in_use(&self, font: &plinth_render::FontFamily) -> bool {
        use plinth_render::FontSpec;
        let matches = |name: &str| {
            font.matches_name(name) || font.source_path() == std::path::Path::new(name)
        };
        let configured = [
            Setting::UiFont,
            Setting::HeadingFont,
            Setting::BodyFont,
            Setting::EditorFont,
            Setting::TerminalFont,
        ]
        .into_iter()
        .chain(crate::layout::QuickFont::ALL.map(Setting::QuickFont))
        .any(|s| self.font_chain_for(s).iter().any(|n| matches(n)));
        let theme = self.font_specs().iter().flatten().any(|spec| match spec {
            FontSpec::Name(name) => matches(name),
            FontSpec::Path(path) => font.source_path() == path,
        });
        let draft = self
            .settings
            .font_subpage()
            .and_then(|s| s.return_studio.as_ref())
            .is_some_and(|studio| {
                (0..9).any(|slot| {
                    super::super::theme_studio::font_slot_list(&studio.draft, slot)
                        .is_some_and(|names| names.iter().any(|n| matches(n)))
                })
            });
        configured || theme || draft
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn font_library_changed(
        &mut self,
        changed: bool,
        imported: Option<Result<usize, crate::font_library::Failure>>,
    ) {
        if changed {
            if let Some(renderer) = self.frame.renderer.as_mut() {
                renderer.clear_preview_fonts();
            }
            if let Some(sub) = self.settings.font_subpage_mut() {
                sub.rebuild_profiles(&self.link.shared.font_library.borrow().tag_edits);
                sub.import_note = None;
                sub.custom_error = None;
                self.settings.scroll = self.settings.scroll.min(self.settings_scroll_area().1);
            }
        }
        if let Some(sub) = self.settings.font_subpage_mut() {
            if sub.tab == FontTab::Downloaded
                && let Some(result) = imported
            {
                match result {
                    Ok(0) => sub.import_note = Some(t!("settings-font-existing").to_owned()),
                    Ok(n) => {
                        sub.import_note =
                            Some(t!("settings-font-imported-count", count = n.to_string()))
                    }
                    Err(crate::font_library::Failure::Disk) => {
                        sub.custom_error = Some(t!("settings-font-failure-disk").to_owned())
                    }
                    Err(_) => sub.custom_error = Some(t!("settings-font-import-error").to_owned()),
                }
            }
            self.request_redraw();
        }
    }
}
