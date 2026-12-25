//! 菜单项的文字：标题、标题下方的小字和悬停提示。

use plinth_i18n::t;

use super::*;

impl App {
    /// 返回命令 `command` 的菜单项文字。
    pub(crate) fn menu_label(&self, command: MenuCommand) -> MenuLabel {
        let workspace_menu = matches!(
            self.overlays.context_menu.as_ref().map(|menu| &menu.target),
            Some(MenuTarget::NotebookWorkspaces { .. } | MenuTarget::NotebookWorkspaceItem(_))
        );
        match command {
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::Desktop(DesktopMenuCommand::Plugin(i)) => MenuLabel::plain(
                &self
                    .extensions
                    .items
                    .get(i)
                    .map(|item| format!("{} · {}", item.title, item.id))
                    .unwrap_or_default(),
            ),
            MenuCommand::Reveal if workspace_menu && cfg!(target_os = "macos") => {
                MenuLabel::plain(t!("workspace-show-in-finder"))
            }
            MenuCommand::WorkspacePinToggle => {
                let pinned = matches!(
                    self.overlays.context_menu.as_ref().map(|menu| &menu.target),
                    Some(MenuTarget::NotebookWorkspaceItem(path))
                        if self.state.is_folder_pinned(path)
                );
                MenuLabel::plain(if pinned {
                    t!("workspace-unpin")
                } else {
                    t!("workspace-pin")
                })
            }
            MenuCommand::CopyPath
                if matches!(
                    self.overlays.context_menu.as_ref().map(|m| &m.target),
                    Some(MenuTarget::Tree(_))
                ) =>
            {
                MenuLabel::plain(self.tree_copy_path_label())
            }
            MenuCommand::PropertyType(target) => {
                let mut label = MenuLabel::plain(
                    crate::app::preview::markdown::properties::kind_label(target),
                );
                if let Some(MenuTarget::NoteProperty(menu)) =
                    self.overlays.context_menu.as_ref().map(|menu| &menu.target)
                    && self.property_conversion_loses_value(menu, target)
                {
                    label.subtitle = Some(t!("properties-conversion-resets").into());
                }
                label
            }
            MenuCommand::PropertyOption(i) => {
                let value = match self.overlays.context_menu.as_ref().map(|m| &m.target) {
                    Some(MenuTarget::NoteProperty(menu)) => {
                        menu.options.get(i).map_or("", String::as_str)
                    }
                    _ => "",
                };
                MenuLabel::plain(value)
            }
            MenuCommand::PropertyToggleListStyle => {
                let label = match self.overlays.context_menu.as_ref().map(|m| &m.target) {
                    Some(MenuTarget::NoteProperty(menu)) if menu.block_list => {
                        t!("properties-list-to-inline")
                    }
                    Some(MenuTarget::NoteProperty(_)) => t!("properties-list-to-block"),
                    _ => t!("properties-toggle-list-style"),
                };
                MenuLabel::plain(label)
            }
            MenuCommand::SwitchNotebookWorkspace(i) => {
                let Some(MenuTarget::NotebookWorkspaces { roots }) =
                    self.overlays.context_menu.as_ref().map(|menu| &menu.target)
                else {
                    return MenuLabel::plain("");
                };
                let Some(path) = roots.get(i) else {
                    return MenuLabel::plain("");
                };
                let full = plinth_editor::display_path(path, None);
                let title_for = |p: &Path| {
                    let raw = self
                        .registries
                        .workspaces
                        .find_by_path(p)
                        .map(|w| w.name.clone())
                        .unwrap_or_else(|| plinth_editor::display_name(p).into_owned());
                    raw.replace(['\n', '\r', '\t'], " ")
                };
                let title = title_for(path);
                let duplicate = roots.iter().filter(|p| title_for(p) == title).count() > 1;
                MenuLabel {
                    title,
                    detail: None,
                    subtitle: path
                        .parent()
                        .filter(|_| duplicate)
                        .map(|p| plinth_editor::display_path(p, None)),
                    tooltip: Some(full),
                }
            }
            MenuCommand::OpenRecent(i) => self.recent_label(i),
            MenuCommand::OpenFiles
                if matches!(
                    self.overlays.context_menu.as_ref().map(|m| &m.target),
                    Some(MenuTarget::RecentFolder(_) | MenuTarget::SyncFolder(_))
                ) =>
            {
                MenuLabel::plain(t!("cmd-open-selected"))
            }
            MenuCommand::GroupFolder(i, j) => self.group_folder_label(i, j),
            MenuCommand::ShowTab(i) => self.tab_list_label(i),
            MenuCommand::TerminalDock => {
                let title = if self.terminal_right() {
                    t!("terminal-dock-bottom")
                } else {
                    t!("terminal-dock-right")
                };
                MenuLabel {
                    title: title.to_owned(),
                    detail: None,
                    subtitle: None,
                    tooltip: None,
                }
            }
            MenuCommand::NewTerminalShell(i) => {
                let shell = self.terminal_shell_list().into_iter().nth(i);
                MenuLabel {
                    title: shell.as_ref().map(|s| s.name.clone()).unwrap_or_default(),
                    detail: None,
                    subtitle: shell.map(|s| s.command),
                    tooltip: None,
                }
            }
            MenuCommand::OpenRecentInNewWindow(_)
                if matches!(
                    self.overlays.context_menu.as_ref().map(|m| &m.target),
                    Some(MenuTarget::RecentFolder(_))
                ) =>
            {
                MenuLabel::plain(t!("menu-open-in-new-window"))
            }
            MenuCommand::OpenRecentInNewWindow(i) => {
                let label = self.recent_label(i);
                MenuLabel {
                    title: t!("menu-open-recent-in-new-window", name = &label.title),
                    ..label
                }
            }
            MenuCommand::BaseGroupProperty(i) => {
                let value = match self.overlays.context_menu.as_ref().map(|m| &m.target) {
                    Some(MenuTarget::Base(menu)) => {
                        menu.note_keys.get(i).map_or("", String::as_str)
                    }
                    _ => "",
                };
                MenuLabel::plain(value)
            }
            MenuCommand::SpellReplace(i) => MenuLabel::plain(
                self.preview
                    .markdown
                    .menu_spell
                    .as_ref()
                    .and_then(|spell| spell.suggestions.get(i))
                    .map_or("", String::as_str),
            ),
            MenuCommand::BaseFilterPickProp(i) => {
                let value = match self.overlays.context_menu.as_ref().map(|m| &m.target) {
                    Some(MenuTarget::Base(menu)) => {
                        menu.prop_choices.get(i).map_or("", String::as_str)
                    }
                    _ => "",
                };
                MenuLabel::plain(value)
            }
            _ => self
                .settings_menu_label(command)
                .or_else(|| self.status_menu_label(command))
                .unwrap_or_else(|| MenuLabel::plain(command.label())),
        }
    }

    fn settings_menu_label(&self, command: MenuCommand) -> Option<MenuLabel> {
        let label = match command {
            MenuCommand::ThemeOption(kind, index) => {
                MenuLabel::plain(self.theme_option_name(kind, index))
            }
            MenuCommand::ThemeGroup(group, index) => {
                MenuLabel::plain(self.theme_group_choice_name(group, index))
            }
            MenuCommand::ThemeBuiltin(i) => {
                let title = crate::theme::registry::ThemeRegistry::builtins()
                    .get(i)
                    .map(|t| t.meta.name.as_str())
                    .unwrap_or_default();
                MenuLabel::plain(title)
            }
            MenuCommand::ThemeCustom(index) => {
                let raw = self
                    .theme
                    .registry
                    .custom_by_index(index)
                    .map(|t| t.meta.name.as_str())
                    .unwrap_or_default();
                let title: String = raw
                    .chars()
                    .filter_map(|c| match c {
                        '\n' | '\r' | '\t' => Some(' '),
                        c if c.is_control()
                            || matches!(
                                c,
                                '\u{061C}'
                                    | '\u{200E}'
                                    | '\u{200F}'
                                    | '\u{202A}'..='\u{202E}'
                                    | '\u{2066}'..='\u{2069}'
                            ) =>
                        {
                            None
                        }
                        c => Some(c),
                    })
                    .collect();
                MenuLabel::plain(&title)
            }
            MenuCommand::ExportPreset(index) | MenuCommand::ExportSubpagePreset(index) => {
                let title = self.export_preset_label(index);
                MenuLabel::plain(title.as_ref())
            }
            MenuCommand::DefaultFileLocationPreset(index) => {
                if let Some((name, path)) = self.default_file_location_options().get(index) {
                    MenuLabel {
                        title: name.clone(),
                        detail: None,
                        subtitle: None,
                        tooltip: Some(crate::system::abbreviate_home(path)),
                    }
                } else {
                    MenuLabel::plain("")
                }
            }
            MenuCommand::FileIconTheme(index) => MenuLabel::plain(self.file_icon_label(index)),
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::Desktop(DesktopMenuCommand::MoreExtensions(view)) => {
                MenuLabel::plain(match view {
                    crate::app::CatalogView::Icons => t!("catalog-more-icons"),
                    crate::app::CatalogView::Languages => t!("catalog-more-languages"),
                    _ => t!("catalog-more-themes"),
                })
            }
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::Desktop(DesktopMenuCommand::InstallCatalogLanguage(index)) => {
                let name = self
                    .extension_browser()
                    .releases
                    .get(index)
                    .map(|r| {
                        self.extensions
                            .localizations
                            .iter()
                            .find(|loc| {
                                loc.key
                                    .strip_prefix(r.id.as_str())
                                    .is_some_and(|rest| rest.starts_with(':'))
                            })
                            .map_or(r.name.as_str(), |loc| loc.name.as_str())
                    })
                    .unwrap_or("");
                MenuLabel::plain(name)
            }
            MenuCommand::SettingsExternalLocale(index) => {
                let title = self
                    .extensions
                    .localizations
                    .get(index)
                    .map(|l| l.name.as_str())
                    .unwrap_or_default();
                MenuLabel::plain(title)
            }
            MenuCommand::WordCountUnit(i) => match plinth_config::WordCountUnit::ALL.get(i) {
                Some(&choice) => MenuLabel::plain(crate::layout::word_count_unit_label(choice)),
                None => MenuLabel::plain(""),
            },
            MenuCommand::ZoomPercent(pct) => MenuLabel::plain(&format!("{pct}%")),
            MenuCommand::MarkdownFontSize(Some(i)) => {
                match crate::layout::font_size_option_parts(i) {
                    Some((tier, value)) => MenuLabel::with_detail(tier, value),
                    None => MenuLabel::plain(""),
                }
            }
            MenuCommand::LineHeight(Some(i)) => match crate::layout::line_height_option_parts(i) {
                Some((tier, value)) => MenuLabel::with_detail(tier, value),
                None => MenuLabel::plain(""),
            },
            MenuCommand::LetterSpacing(Some(i)) => {
                match crate::layout::letter_spacing_option_parts(i) {
                    Some((tier, value)) => MenuLabel::with_detail(tier, value),
                    None => MenuLabel::plain(""),
                }
            }
            MenuCommand::ContentWidth(Some(i)) => {
                match crate::layout::content_width_option_parts(i) {
                    Some((tier, value)) => MenuLabel::with_detail(tier, value),
                    None => MenuLabel::plain(""),
                }
            }
            MenuCommand::ContentWidthFull => {
                let (tier, value) = crate::layout::content_width_full_parts();
                MenuLabel::with_detail(tier, value)
            }
            MenuCommand::ParagraphSpacing(Some(i)) => {
                match crate::layout::paragraph_spacing_option_parts(i) {
                    Some((tier, value)) => MenuLabel::with_detail(tier, value),
                    None => MenuLabel::plain(""),
                }
            }
            MenuCommand::FirstLineIndent(i) => {
                match crate::layout::FIRST_LINE_INDENT_OPTIONS.get(i) {
                    Some(&chars) => {
                        MenuLabel::plain(&crate::layout::first_line_indent_label(chars))
                    }
                    None => MenuLabel::plain(""),
                }
            }
            MenuCommand::DefaultShell(Some(i)) => {
                let shell = self.terminal.shells.get(i);
                MenuLabel {
                    title: shell.map(|s| s.name.clone()).unwrap_or_default(),
                    detail: None,
                    subtitle: shell.map(|s| s.command.clone()),
                    tooltip: None,
                }
            }
            MenuCommand::FontDefault
                if matches!(
                    &self.overlays.context_menu,
                    Some(ContextMenu {
                        target: MenuTarget::Font(Setting::TerminalFont),
                        ..
                    })
                ) =>
            {
                MenuLabel {
                    title: t!("settings-terminal-font-default").to_owned(),
                    detail: None,
                    subtitle: None,
                    tooltip: None,
                }
            }
            MenuCommand::FontDefault
                if matches!(
                    &self.overlays.context_menu,
                    Some(ContextMenu {
                        target: MenuTarget::Font(setting),
                        ..
                    }) if matches!(setting, Setting::QuickFont(_)) || setting.opens_font_subpage()
                ) =>
            {
                let title = match &self.overlays.context_menu {
                    Some(ContextMenu {
                        target: MenuTarget::Font(Setting::QuickFont(slot)),
                        ..
                    }) if self.font_value(slot.base()).is_some() => t!("settings-font-inherited"),
                    _ => t!("settings-font-follow-theme"),
                };
                MenuLabel::plain(title)
            }
            MenuCommand::QuickFont(family, kind) => {
                let (title, detail) = self.quick_font_item(family, kind);
                MenuLabel {
                    title,
                    detail,
                    subtitle: None,
                    tooltip: None,
                }
            }
            MenuCommand::Font(i) => {
                let fonts = plinth_render::installed_fonts();
                match fonts.get(i) {
                    Some(family) => MenuLabel {
                        title: family.name.clone(),
                        detail: family.localized_name.clone(),
                        subtitle: None,
                        tooltip: None,
                    },
                    None => MenuLabel::plain(""),
                }
            }
            _ => return None,
        };
        Some(label)
    }

    /// 返回标签列表第 `i` 项的菜单文字。
    ///
    /// 标题为标签上的名字；存在同名标签时，标题下方以小字显示标签栏所标的上级目录，
    /// 用于区分同名文件。完整路径显示在悬停提示中（主目录显示为 `~`）。
    fn tab_list_label(&self, i: usize) -> MenuLabel {
        let docs = &self.editor.documents;
        let Some(doc) = docs.get(i) else {
            return MenuLabel::plain("");
        };
        MenuLabel {
            title: doc.name().into_owned(),
            detail: None,
            subtitle: crate::app::workspace::tab_names::tab_folder(docs, i),
            tooltip: doc
                .path
                .as_deref()
                .map(|p| plinth_editor::display_path(p, None)),
        }
    }
}
