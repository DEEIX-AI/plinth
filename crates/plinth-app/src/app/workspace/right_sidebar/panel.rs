//! Window-local navigation for the native template panel. Only its width is persisted by the shell.
use crate::app::{App, Focus, hits::PanelHit};
use crate::extensions::PluginPanel;
use winit::keyboard::{Key, NamedKey};

#[derive(Default)]
pub(crate) struct PanelState {
    active: Option<(String, String)>,
    previous_focus: Option<Focus>,
    pub(crate) menu: bool,
    pub(crate) selected: usize,
    pub(crate) scroll: f32,
    pub(crate) reveal: bool,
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
        let panels = self.plugin_panels();
        let Some((plugin, id)) = &self.panels.right_sidebar.panel.active else {
            return panels.first();
        };
        panels
            .iter()
            .find(|p| p.plugin_id == *plugin && p.id == *id)
    }

    pub(in crate::app) fn can_open_plugin_panel(&self) -> bool {
        self.extensions_enabled() && self.right_sidebar_button_shown() && !self.settings.open
    }

    /// Invalidate both pointer indices and the pending keyboard action before exposing new rows.
    pub(in crate::app) fn sync_plugin_panel(&mut self) {
        self.release_plugin_panel();
        self.hits.panel.clear();
        let active = self
            .active_plugin_panel()
            .or_else(|| self.plugin_panels().first())
            .map(|p| (p.plugin_id.clone(), p.id.clone()));
        self.panels.right_sidebar.panel = PanelState {
            active,
            ..Default::default()
        };
    }

    pub(in crate::app) fn open_plugin_panel(&mut self, plugin: &str, id: &str) {
        if !self.can_open_plugin_panel()
            || !self
                .plugin_panels()
                .iter()
                .any(|p| p.plugin_id == plugin && p.id == id)
        {
            self.refresh_plugin_commands();
            return;
        }
        if self.overlays.picker.open {
            self.close_picker();
        }
        self.select_plugin_panel((plugin.to_owned(), id.to_owned()));
        if self.right_sidebar_uses_sheet() {
            self.open_right_sidebar_sheet();
        } else {
            self.set_right_sidebar(true);
        }
        self.focus_plugin_panel();
    }

    fn select_plugin_panel(&mut self, active: (String, String)) {
        let state = &mut self.panels.right_sidebar.panel;
        state.active = Some(active);
        state.selected = 0;
        state.scroll = 0.;
        state.menu = false;
        state.reveal = true;
        self.hits.panel.clear();
        self.request_redraw();
    }

    pub(super) fn focus_plugin_panel(&mut self) {
        if self.active_plugin_panel().is_none()
            || self.focus.is_field()
            || !self.ime.preedit.is_empty()
            || !self.ime.field_preedit.is_empty()
        {
            return;
        }
        if self.focus != Focus::PluginPanel {
            self.panels.right_sidebar.panel.previous_focus = Some(self.focus);
            self.focus = Focus::PluginPanel;
        }
        self.panels.right_sidebar.panel.reveal = true;
        self.request_redraw();
    }

    pub(in crate::app) fn release_plugin_panel(&mut self) {
        let state = &mut self.panels.right_sidebar.panel;
        let previous = state.previous_focus.take();
        if self.focus == Focus::PluginPanel {
            self.focus = match previous {
                Some(Focus::Terminal) if self.terminal.open => Focus::Terminal,
                Some(Focus::Tree) if self.panels.sidebar.visible => Focus::Tree,
                _ => Focus::Editor,
            };
            self.request_redraw();
        }
        if self.panels.right_sidebar.panel.menu {
            self.set_panel_menu(false);
        }
    }

    fn set_panel_menu(&mut self, menu: bool) {
        let selected = if menu {
            let active = self.active_plugin_panel();
            self.plugin_panels()
                .iter()
                .position(|p| Some(p) == active)
                .unwrap_or(0)
        } else {
            0
        };
        let state = &mut self.panels.right_sidebar.panel;
        state.menu = menu;
        state.selected = selected;
        state.scroll = 0.;
        state.reveal = true;
        self.hits.panel.clear();
        self.request_redraw();
    }

    pub(in crate::app) fn click_plugin_panel(&mut self, hit: PanelHit) {
        if !self.can_open_plugin_panel()
            || !(self.right_sidebar_open() || self.panels.right_sidebar.peek)
            || !self.ime.preedit.is_empty()
            || !self.ime.field_preedit.is_empty()
        {
            return;
        }
        let menu = self.panels.right_sidebar.panel.menu;
        match hit {
            PanelHit::Selector if self.plugin_panels().len() > 1 => {
                self.focus_plugin_panel();
                self.set_panel_menu(!menu);
            }
            PanelHit::Panel(index) if menu => {
                if let Some(panel) = self.plugin_panels().get(index) {
                    self.select_plugin_panel((panel.plugin_id.clone(), panel.id.clone()));
                    self.focus_plugin_panel();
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

    pub(in crate::app) fn plugin_panel_key(&mut self, key: &Key, repeat: bool) -> bool {
        let Key::Named(key) = key else {
            return false;
        };
        let state = &self.panels.right_sidebar.panel;
        let menu = state.menu;
        let selected = state.selected;
        match key {
            NamedKey::Escape if menu => self.set_panel_menu(false),
            NamedKey::Escape => {
                self.release_plugin_panel();
                self.close_right_sidebar_sheet();
            }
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
                let state = &mut self.panels.right_sidebar.panel;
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
                        self.panels.right_sidebar.panel.reveal = true;
                        self.request_redraw();
                    }
                }
            }
            _ => return false,
        }
        true
    }
}
