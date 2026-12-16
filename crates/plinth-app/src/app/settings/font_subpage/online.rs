//! 在线页的下标只指向内置清单。本机和已下载页始终使用渲染器的字族下标。
use super::{App, Focus, FontFilter, FontSubpageState, Setting, catalog, recommendations};
use crate::font_library::{PACKAGES, Package};
#[cfg(not(target_arch = "wasm32"))]
use plinth_i18n::t;
use plinth_render::find_installed_family;
#[cfg(not(target_arch = "wasm32"))]
use plinth_render::installed_fonts;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FontTab {
    #[default]
    Local,
    Online,
    Downloaded,
}

impl FontTab {
    pub const ALL: [Self; 3] = [Self::Local, Self::Online, Self::Downloaded];
}

impl Package {
    pub(crate) fn uses(&self) -> &'static [FontFilter] {
        recommendations::find(&[catalog::key(self.family), catalog::key(self.label)])
            .map_or(&[], |(_, tags)| tags)
    }
}

impl FontSubpageState {
    pub(super) fn online_indices(&self) -> Vec<usize> {
        let query = catalog::key(self.search.text().trim());
        let role = catalog::role(self.setting);
        let mut entries = Vec::new();
        for (i, pkg) in PACKAGES.iter().enumerate() {
            let uses = pkg.uses();
            if self.filters.matches_package(pkg.tags, uses, role)
                && (query.is_empty()
                    || catalog::key(pkg.family).contains(&query)
                    || catalog::key(pkg.label).contains(&query))
            {
                entries.push((!uses.contains(&role), i));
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
        sub.custom_error = None;
        sub.chain_return_scroll = None;
        sub.search.set_text("");
        sub.filters = Default::default();
        if tab != FontTab::Downloaded
            && matches!(sub.setting, Setting::CodeFont | Setting::TerminalFont)
            && sub.studio_slot != Some(7)
        {
            sub.filters.toggle(FontFilter::Monospace);
        }
        self.focus = Focus::Settings;
        self.settings.scroll = 0.0;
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

    pub(crate) fn font_package_action(&mut self, row_index: usize) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use crate::app::UserEvent;
            use crate::font_library::{self, Change, Status};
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
                let mut library = self.link.shared.font_library.borrow_mut();
                if matches!(library.transfers.get(&row_index), Some(Status::Progress(_))) {
                    return;
                }
                library.transfers.insert(row_index, Status::Progress(0));
                drop(library);
                font_library::download(row_index, proxy);
            } else if sub.tab == FontTab::Downloaded {
                let families = installed_fonts();
                let Some(font) = families.get(row_index) else {
                    return;
                };
                let index = self
                    .link
                    .shared
                    .font_library
                    .borrow()
                    .package_for(&font.name);
                let Some(index) = index else {
                    return;
                };
                let error = if self.font_in_use(font, index) {
                    Some(t!("settings-font-protected"))
                } else if font_library::remove(index).is_err() {
                    Some(t!("settings-font-delete-failed"))
                } else {
                    let _ = proxy.send_event(UserEvent::FontTransfer(index, Change::Removed));
                    None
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
    fn font_in_use(&self, font: &plinth_render::FontFamily, index: usize) -> bool {
        use plinth_render::FontSpec;
        let matches = |name: &str| font.matches_name(name) || PACKAGES[index].is_file(name);
        let configured = [
            Setting::UiFont,
            Setting::HeadingFont,
            Setting::BodyFont,
            Setting::EditorFont,
            Setting::TerminalFont,
        ]
        .into_iter()
        .any(|s| self.font_chain_for(s).iter().any(|n| matches(n)));
        let theme = self.font_specs().iter().flatten().any(|spec| match spec {
            FontSpec::Name(name) => matches(name),
            FontSpec::Path(path) => PACKAGES[index].is_file(&path.to_string_lossy()),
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
    pub(crate) fn font_library_changed(&mut self, changed: bool) {
        if changed {
            if let Some(renderer) = self.frame.renderer.as_mut() {
                renderer.clear_preview_fonts();
            }
            if let Some(sub) = self.settings.font_subpage_mut() {
                sub.profiles = FontSubpageState::profiles(sub.setting);
                sub.custom_error = None;
                self.settings.scroll = self.settings.scroll.min(self.settings_scroll_area().1);
            }
        }
        if self.settings.font_subpage().is_some() {
            self.request_redraw();
        }
    }
}
