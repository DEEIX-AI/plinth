//! Window-local navigation for the native template panel. Only its width is persisted by the shell.
use super::RightPanel;
use crate::app::{App, hits::PanelHit};
use crate::extensions::PluginPanel;
use winit::keyboard::{Key, NamedKey};

#[derive(Default)]
pub(crate) struct PluginPanelState {
    pub(crate) menu: bool,
    pub(crate) selected: usize,
    pub(crate) scroll: f32,
    pub(crate) reveal: bool,
}

impl PluginPanelState {
    /// Hidden panels keep their pending reveal until their next visible frame.
    pub(crate) fn finish_frame(&mut self, rendered_scroll: Option<f32>) {
        if let Some(scroll) = rendered_scroll {
            self.scroll = scroll;
            self.reveal = false;
        }
    }
}

impl From<&PluginPanel> for RightPanel {
    fn from(panel: &PluginPanel) -> Self {
        Self::Plugin {
            plugin_id: panel.plugin_id.clone(),
            panel_id: panel.id.clone(),
        }
    }
}

impl App {
    pub(crate) fn plugin_panels(&self) -> &[PluginPanel] {
        if self.extensions_enabled() {
            &self.extensions.panels
        } else {
            &[]
        }
    }

    pub(crate) fn active_plugin_panel(&self) -> Option<&PluginPanel> {
        let RightPanel::Plugin {
            plugin_id,
            panel_id,
        } = self.active_right_panel()?
        else {
            return None;
        };
        self.plugin_panels()
            .iter()
            .find(|p| p.plugin_id == *plugin_id && p.id == *panel_id)
    }

    pub(in crate::app) fn plugin_panel_interactive(&self) -> bool {
        (self.right_sidebar_open() || self.panels.right_sidebar.peek)
            && self.extensions_enabled()
            && matches!(self.active_right_panel(), Some(RightPanel::Plugin { .. }))
    }

    pub(in crate::app) fn can_open_plugin_panel(&self) -> bool {
        self.extensions_enabled() && self.right_sidebar_button_shown() && !self.settings.open
    }

    pub(in crate::app) fn open_plugin_panel(&mut self, plugin: &str, id: &str) {
        self.open_right_panel(RightPanel::Plugin {
            plugin_id: plugin.to_owned(),
            panel_id: id.to_owned(),
        });
    }

    pub(super) fn set_panel_menu(&mut self, menu: bool) {
        let selected = if menu {
            let active = self.active_plugin_panel();
            self.plugin_panels()
                .iter()
                .position(|p| Some(p) == active)
                .unwrap_or(0)
        } else {
            0
        };
        let state = &mut self.panels.right_sidebar.plugin;
        state.menu = menu;
        state.selected = selected;
        state.scroll = 0.;
        state.reveal = true;
        self.hits.panel.clear();
        self.request_redraw();
    }

    pub(in crate::app) fn click_plugin_panel(&mut self, hit: PanelHit) {
        if matches!(
            hit,
            PanelHit::More
                | PanelHit::Tool(_)
                | PanelHit::Item(_)
                | PanelHit::Fold(_)
                | PanelHit::FoldAll
                | PanelHit::Back
                | PanelHit::LinksFilter(_)
                | PanelHit::PropsScope(_)
                | PanelHit::Sort
                | PanelHit::Tree
        ) {
            self.click_sidebar_tool(hit);
            return;
        }
        if !self.can_open_plugin_panel()
            || !self.plugin_panel_interactive()
            || !self.ime.preedit.is_empty()
            || !self.ime.field_preedit.is_empty()
        {
            return;
        }
        let menu = self.panels.right_sidebar.plugin.menu;
        match hit {
            PanelHit::Selector if self.plugin_panels().len() > 1 => {
                self.focus_right_panel();
                self.set_panel_menu(!menu);
            }
            PanelHit::Panel(index) if menu => {
                if let Some(panel) = self.plugin_panels().get(index) {
                    self.select_right_panel(RightPanel::from(panel));
                    self.focus_right_panel();
                }
            }
            PanelHit::Action(index) if !menu => {
                let Some(panel) = self.active_plugin_panel() else {
                    return;
                };
                let Some(command) = panel.actions.get(index).cloned() else {
                    return;
                };
                let id = panel.id.clone();
                // A tab switch or selection change may arrive between painting and mouse down.
                let Some(target) = self.hits.panel.target.clone() else {
                    return;
                };
                if !self.can_insert_plugin_template() {
                    return;
                }
                self.close_right_sidebar_sheet();
                if self.plugin_template_target().as_ref() != Some(&target) {
                    self.flash(plinth_i18n::t!("plugin-template-target-changed"));
                    return;
                }
                self.apply_plugin_template(&command, Some((&id, index)));
            }
            _ => {}
        }
    }

    pub(super) fn plugin_panel_key(&mut self, key: &Key, repeat: bool) -> bool {
        let Key::Named(key) = key else {
            return false;
        };
        let state = &self.panels.right_sidebar.plugin;
        let menu = state.menu;
        let selected = state.selected;
        match key {
            NamedKey::Escape if menu => self.set_panel_menu(false),
            NamedKey::Tab | NamedKey::ArrowLeft | NamedKey::ArrowRight
                if self.plugin_panels().len() > 1 =>
            {
                self.set_panel_menu(!menu);
            }
            NamedKey::ArrowUp | NamedKey::ArrowDown | NamedKey::Home | NamedKey::End => {
                let len = if menu {
                    self.plugin_panels().len()
                } else {
                    self.active_plugin_panel().map_or(0, |p| p.actions.len())
                };
                let last = len.saturating_sub(1);
                let state = &mut self.panels.right_sidebar.plugin;
                state.selected = match key {
                    NamedKey::Home => 0,
                    NamedKey::End => last,
                    NamedKey::ArrowUp => selected.saturating_sub(1),
                    _ => (selected + 1).min(last),
                };
                state.reveal = true;
                self.request_redraw();
            }
            NamedKey::Enter | NamedKey::Space => {
                if !repeat {
                    let hit = if menu {
                        PanelHit::Panel(selected)
                    } else {
                        PanelHit::Action(selected)
                    };
                    if self.hits.panel.keyboard == Some(hit) {
                        self.click_plugin_panel(hit);
                    } else {
                        // A wheel or resize can hide the selection. Reveal it before accepting.
                        self.panels.right_sidebar.plugin.reveal = true;
                        self.request_redraw();
                    }
                }
            }
            _ => return false,
        }
        true
    }
}
