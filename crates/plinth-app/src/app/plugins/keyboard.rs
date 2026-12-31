//! Keep list navigation separate from the switches on the preferences tab.
use crate::app::{
    App, CatalogView, Focus,
    input::{context_menu::DesktopMenuTarget, keyboard::KeyPress},
};
use crate::layout::{PluginAction, SettingsPage, SettingsPart};
use winit::keyboard::{Key, NamedKey};

impl App {
    pub(in crate::app) fn extension_browser_key(
        &mut self,
        event: &KeyPress,
        base: &str,
        cmd: bool,
    ) -> bool {
        if !matches!(self.focus, Focus::Settings | Focus::ExtensionSearch)
            || self.settings.selected.page() != Some(SettingsPage::Extensions)
            || self.settings_searching()
            || !self.extensions_enabled()
        {
            return false;
        }
        let preferences = self.extension_browser().view == CatalogView::Preferences;
        if cmd && base == "f" && !self.plugin_transfer_active() {
            if preferences {
                self.manage_plugin(PluginAction::Browse(CatalogView::Installed));
            }
            self.settings.scroll = 0.;
            self.focus = Focus::ExtensionSearch;
            self.settings.extension_query.select_all();
            self.reset_blink();
            self.request_redraw();
            return true;
        }
        if preferences {
            return false;
        }
        match event.logical_key {
            Key::Named(NamedKey::Tab) => {
                self.focus = if self.focus == Focus::ExtensionSearch {
                    Focus::Settings
                } else {
                    Focus::ExtensionSearch
                };
                self.reset_blink();
                self.request_redraw();
            }
            Key::Named(key @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) if !cmd => {
                self.extension_list_key(key, event.repeat);
            }
            _ if self.focus == Focus::ExtensionSearch => match &event.logical_key {
                Key::Named(NamedKey::Escape)
                    if !self.settings.extension_query.text().is_empty() =>
                {
                    self.settings.extension_query.set_text("");
                    self.settings.extension_detail_scroll = 0.;
                    self.settings.scroll = 0.;
                    self.request_redraw();
                }
                Key::Named(NamedKey::Escape | NamedKey::Enter) => {
                    self.focus = Focus::Settings;
                    self.request_redraw();
                }
                _ if cmd && base == "v" => self.paste(),
                _ => self.on_key_field(event, base, cmd),
            },
            Key::Named(key @ (NamedKey::Enter | NamedKey::Space)) if !cmd => {
                self.extension_list_key(key, event.repeat);
            }
            Key::Named(
                NamedKey::ArrowLeft
                | NamedKey::ArrowRight
                | NamedKey::ArrowUp
                | NamedKey::ArrowDown
                | NamedKey::Enter
                | NamedKey::Space,
            ) => {}
            _ => return false,
        }
        true
    }

    fn extension_list_key(&mut self, key: NamedKey, repeat: bool) {
        let activate = matches!(key, NamedKey::Enter | NamedKey::Space);
        // An empty or busy list must not activate preferences hidden behind it.
        if self.plugin_transfer_active() || activate && repeat {
            return;
        }
        let layout = self.extensions_layout_in(&self.settings_layout());
        let Some(row) = layout.items.get(layout.selected) else {
            return;
        };
        let area = layout.scroll_body;
        if activate {
            match row.target {
                SettingsPart::Plugin(PluginAction::SelectRelease(i)) => {
                    self.manage_plugin(PluginAction::Preview(i))
                }
                SettingsPart::Plugin(PluginAction::SelectLocal(i))
                    if key == NamedKey::Space && row.toggle.is_some() =>
                {
                    self.toggle_extension(i)
                }
                SettingsPart::Plugin(PluginAction::SelectLocal(i)) => {
                    let target = DesktopMenuTarget::ExtensionItem(i);
                    let anchor = row.rect.intersect(area);
                    self.open_context_menu(target.into(), (anchor.x, anchor.bottom()));
                }
                SettingsPart::Plugin(PluginAction::SelectBackup(i)) if key == NamedKey::Enter => {
                    self.manage_plugin(PluginAction::Restore(i))
                }
                _ => {}
            }
        } else {
            let next = if key == NamedKey::ArrowDown {
                (layout.selected + 1).min(layout.items.len() - 1)
            } else {
                layout.selected.saturating_sub(1)
            };
            let row = &layout.items[next];
            let shift = (row.rect.y - area.y).min(0.) + (row.rect.bottom() - area.bottom()).max(0.);
            self.settings.scroll = (self.settings.scroll + shift).clamp(0., layout.max_scroll());
            if let SettingsPart::Plugin(action) = row.target {
                self.manage_plugin(action);
            }
            self.request_redraw();
        }
    }
}
