//! 菜单、快捷键、面板和工具栏共享同一个目标与可用性检查。
use super::*;
use crate::app::{
    Focus,
    input::context_menu::{MenuCommand, MenuEntry, MenuTarget},
};
use crate::keymap::{KeyCode, Mods, Stroke, parse_spec};
use plinth_config::plugin::{MenuLocation as L, MenuPosition};
use plinth_plugin::interface::{Place, Target};
use std::borrow::Cow;

impl App {
    fn plugin_entry(&self, i: usize, path: Option<&Path>) -> Option<Cow<'_, LocalCommand>> {
        let item = self.extensions.items.get(i)?;
        let mut entry = Cow::Borrowed(self.extensions.commands.get(item.index)?);
        if let Some(path) = path {
            entry.to_mut().target_file = Some(path.to_owned())
        }
        let ctx = self.plugin_context(&entry)?;
        if let Place::Shortcut(_, Some(languages)) = &item.place
            && !languages
                .iter()
                .any(|lang| Some(lang.as_str()) == ctx.language)
        {
            return None;
        }
        if !commands::matches_when(
            &item.when,
            ctx,
            &entry
                .schema
                .values(&self.extensions.state, &entry.id, self.editor.root()),
        ) || (item.target == Target::Command && !self.plugin_available(&entry))
        {
            return None;
        }
        Some(entry)
    }

    pub(crate) fn plugin_item_available(&self, i: usize, path: Option<&Path>) -> bool {
        if let Some(item) = self.extensions.items.get(i)
            && item.target == Target::Snippet
        {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            let language = if self.active_is_markdown() {
                "markdown"
            } else {
                doc.highlighter.language().id
            };
            return self.extensions_enabled()
                && !self.diff_active()
                && !self.settings.open
                && super::snippets::editable(doc)
                && self.extensions.snippets.get(item.index).is_some_and(|s| {
                    s.scope.is_some() && s.extension_id == item.id && s.applies_to(language)
                });
        }
        self.plugin_entry(i, path).is_some()
    }

    pub(in crate::app) fn invoke_plugin_item(&mut self, i: usize, path: Option<&Path>) {
        if let Some(item) = self.extensions.items.get(i)
            && item.target == Target::Snippet
        {
            if self.plugin_item_available(i, path) {
                let body = self.extensions.snippets[item.index].body.clone();
                self.insert_code_snippet(&body, None, Vec::new());
            }
            return;
        }
        if self.plugin_runs.task.is_some() || self.plugin_runs.form.is_some() {
            self.flash(t!("plugin-running"));
            return;
        }
        let Some(entry) = self.plugin_entry(i, path).map(Cow::into_owned) else {
            self.flash(t!("plugin-stale"));
            return;
        };
        self.begin_plugin_form(entry, self.extensions.items[i].target);
    }

    pub(in crate::app) fn plugin_toolbar(&self, limit: usize) -> Vec<usize> {
        self.extensions
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                (matches!(item.place, Place::Button(..)) && self.plugin_item_available(i, None))
                    .then_some(i)
            })
            .take(limit)
            .collect()
    }

    // 菜单目标可能与当前编辑器不同。没有文件路径的后台标签不能借用活动文档。
    fn plugin_menu_path<'a>(
        &'a self,
        target: &'a MenuTarget,
        places: &[L],
    ) -> Option<Option<&'a Path>> {
        let active = self.editor.active();
        match target {
            MenuTarget::Editor(id) if active.is_none_or(|d| d.id != *id) => None,
            MenuTarget::Editor(_) | MenuTarget::Markdown => (places.contains(&L::Editor)
                || (places.contains(&L::Selection)
                    && active.is_some_and(|d| !d.selection.is_empty())))
            .then_some(None),
            MenuTarget::Project if places.contains(&L::Project) => Some(None),
            MenuTarget::Tab(id) if places.contains(&L::Tab) => {
                if active.is_some_and(|d| d.id == *id) {
                    Some(None)
                } else {
                    Some(Some(self.editor.document(*id)?.path.as_deref()?))
                }
            }
            MenuTarget::Tree(path) => {
                let path = path.as_deref().or_else(|| self.editor.root())?;
                if plinth_backend::is_remote(path) {
                    return None;
                }
                let place = if plinth_backend::fs::is_dir(path) {
                    L::Folder
                } else {
                    L::File
                };
                places.contains(&place).then_some(Some(path))
            }
            _ => None,
        }
    }

    pub(in crate::app) fn with_plugin_menu(
        &self,
        target: &MenuTarget,
        entries: Vec<MenuEntry>,
    ) -> Vec<MenuEntry> {
        let (mut start, mut end) = (Vec::new(), Vec::new());
        for (i, item) in self.extensions.items.iter().enumerate() {
            let Place::Menu(places, position) = &item.place else {
                continue;
            };
            let Some(path) = self.plugin_menu_path(target, places) else {
                continue;
            };
            if self.plugin_item_available(i, path) {
                let group = match position {
                    MenuPosition::Start => &mut start,
                    MenuPosition::End => &mut end,
                };
                group.push(MenuEntry::Item(
                    MenuCommand::Desktop(
                        crate::app::input::context_menu::DesktopMenuCommand::Plugin(i),
                    ),
                    true,
                ));
            }
        }
        if start.is_empty() && end.is_empty() {
            return entries;
        }
        if !start.is_empty() && !entries.is_empty() {
            start.push(MenuEntry::Separator)
        }
        start.extend(entries);
        if !start.is_empty() && !end.is_empty() {
            start.push(MenuEntry::Separator)
        }
        start.extend(end);
        start
    }

    pub(in crate::app) fn invoke_plugin_menu(&mut self, i: usize, target: &MenuTarget) {
        let Some(item) = self.extensions.items.get(i) else {
            return;
        };
        let Place::Menu(places, _) = &item.place else {
            return;
        };
        if let Some(path) = self.plugin_menu_path(target, places) {
            let path = path.map(Path::to_owned);
            self.invoke_plugin_item(i, path.as_deref());
        }
    }

    // 仅在宿主键位表返回 Lookup::None 时调用，不拦截普通文本输入。
    pub(in crate::app) fn try_plugin_shortcut(&mut self, stroke: Stroke) -> bool {
        if self.focus != Focus::Editor
            || !self.ime.preedit.is_empty()
            || self.overlays.picker.open
            || self.overlays.context_menu.is_some()
            || self.overlays.alert.is_some()
            || self.overlays.form_dialog.is_some()
            || !(stroke.mods.has(Mods::CTRL)
                || stroke.mods.has(Mods::META)
                || matches!(stroke.key, KeyCode::F(_)))
        {
            return false;
        }
        let mut found = None;
        for (i, item) in self.extensions.items.iter().enumerate() {
            if let Place::Shortcut(text, _) = &item.place
                && parse_spec(text) == Some((stroke, None))
                && self.plugin_item_available(i, None)
            {
                if found.is_some() {
                    self.flash(t!("plugin-shortcut-conflict"));
                    return true;
                }
                found = Some(i);
            }
        }
        if let Some(i) = found {
            self.invoke_plugin_item(i, None);
            true
        } else {
            false
        }
    }
}
