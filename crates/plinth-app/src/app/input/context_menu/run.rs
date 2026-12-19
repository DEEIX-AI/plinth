//! 执行菜单里选中的命令，以及几个命令共用的动作（复制路径、改名、删除、在目录中查找）。

use plinth_editor::panes::Axis;
use plinth_i18n::t;

use super::*;

/// 后台删除或移入废纸篓完成后的结果。
#[derive(Debug)]
pub(crate) struct TrashOutcome {
    targets: Vec<(PathBuf, PathBuf)>,
    results: Vec<std::io::Result<()>>,
    permanent: bool,
}

impl App {
    /// 处理菜单中选中的命令 `command`：作用于弹出菜单时记录的目标。
    pub(in crate::app) fn run_menu_command(&mut self, command: MenuCommand) {
        let Some(menu) = self.overlays.context_menu.take() else {
            return;
        };
        // 弹出菜单的按钮在菜单关掉以后放开。
        self.overlays.menu_button = None;

        // 菜单中灰显的项本来点不到，这里再校验一次（例如菜单打开期间按了它的快捷键）。
        if !MenuEntry::offers(&menu.entries, command) {
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        if let MenuCommand::MoreExtensions(view) = command {
            self.open_catalog_category(view);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let MenuCommand::Plugin(i) = command {
            self.invoke_plugin_menu(i, &menu.target);
            return;
        }
        match menu.target {
            MenuTarget::AppMenu => match command {
                MenuCommand::DesktopAction(action) => self.run_desktop_menu_action(action),
                MenuCommand::CheckForUpdates => {
                    if self.can_check_updates() {
                        self.settings_check_updates();
                    } else {
                        self.open_settings_page(Some(crate::layout::SettingsPage::General));
                    }
                }
                MenuCommand::OpenLink(_, url) => {
                    if let Err(error) = crate::system::open_url(url) {
                        self.flash(error.to_string());
                    }
                }
                MenuCommand::ToggleFullscreen => self.toggle_fullscreen(),
                _ => {}
            },
            MenuTarget::DocumentMore => match command {
                MenuCommand::DesktopAction(action) => self.run_desktop_menu_action(action),
                MenuCommand::LayoutPreset(preset) => self.apply_layout_preset(preset),
                MenuCommand::TextWidth(width) => self.set_markdown_text_width(width),
                MenuCommand::ContentWidth(None) => self.set_markdown_content_width(None),
                MenuCommand::ContentWidth(Some(i)) => {
                    if let Some(&v) = crate::layout::CONTENT_WIDTH_OPTIONS.get(i) {
                        self.set_markdown_content_width(Some(v));
                    }
                }
                MenuCommand::ContentWidthFull => self.set_markdown_content_width_full(),
                MenuCommand::OpenInStandaloneWindow => {
                    if let Some(path) = self.editor.active().and_then(|d| d.path.clone()) {
                        self.link
                            .shared
                            .request(crate::plinth::Request::OpenStandaloneFile(path));
                    }
                }
                MenuCommand::CopyPath => {
                    if let Some(path) = self.editor.active().and_then(|d| d.path.clone()) {
                        self.copy_path(&path, false);
                    }
                }
                MenuCommand::PropertyType(_) => {
                    if let Some(doc) = self.editor.active() {
                        self.run_property_menu(doc.id, doc.revision, None, command);
                    }
                }
                MenuCommand::PropertyAddKind(kind) => self.start_add_property_kind(kind),
                MenuCommand::PropertyImportYaml => self.paste_property_yaml(),
                _ => {}
            },
            MenuTarget::Tree(path) => self.run_tree_command(command, path),
            MenuTarget::Picture(path) => match command {
                MenuCommand::CopyImagePixels => self.copy_image_pixels(path),
                MenuCommand::Reveal => self.reveal_in_file_manager(&path),
                MenuCommand::OpenDefaultApp => {
                    if let Err(error) = crate::system::open_with_default_app(&path) {
                        self.notify(
                            NoticeKind::Error,
                            t!(
                                "workspace-open-default-app-failed",
                                error = error.to_string()
                            ),
                        );
                    }
                }
                _ => {}
            },
            MenuTarget::NotebookWorkspaces { roots } => match command {
                MenuCommand::AddNotebookWorkspace => self.pick(Pick::OpenFolder),
                MenuCommand::NewManagedWorkspace => self.create_managed_workspace(),
                MenuCommand::ManageWorkspaces => {
                    self.open_settings_page(Some(crate::layout::SettingsPage::Workspaces));
                }
                MenuCommand::SwitchNotebookWorkspace(i) => {
                    if let Some(path) = roots.get(i) {
                        if self.editor.root() == Some(path.as_path()) {
                            self.return_to_new_tab();
                        } else if plinth_backend::fs::is_dir(path) {
                            self.switch_folder(path);
                        } else {
                            self.flash(t!(
                                "workspace-folder-missing",
                                path = path.display().to_string()
                            ));
                        }
                    }
                }
                MenuCommand::Reveal if self.editor.root().is_some() => {
                    self.run_tree_command(command, None);
                }
                _ => {}
            },
            MenuTarget::NotebookWorkspaceItem(path) => match command {
                MenuCommand::WorkspacePinToggle => {
                    self.update_state(|state| {
                        state.toggle_pinned_folder(&path);
                    });
                }
                MenuCommand::OpenInNewWindow => {
                    if plinth_backend::fs::is_dir(&path) {
                        self.open_in_new_window(&path);
                    } else {
                        self.flash(t!(
                            "workspace-folder-missing",
                            path = path.display().to_string()
                        ));
                    }
                }
                MenuCommand::Reveal => self.reveal_in_file_manager(&path),
                MenuCommand::CopyPath => self.copy_path(&path, false),
                MenuCommand::WorkspaceHideFromList
                    if self.editor.root() != Some(path.as_path()) =>
                {
                    let name = self
                        .workspaces
                        .find_by_path(&path)
                        .map(|w| w.name.clone())
                        .unwrap_or_else(|| plinth_editor::display_name(&path).into_owned());
                    if self.workspaces.remove_by_path(&path) {
                        self.save_workspaces();
                    }
                    self.update_state(|state| {
                        state.remove_sync_folder(&path);
                        state.notebook_workspaces.retain(|p| p != &path);
                    });
                    self.flash(t!("workspace-hidden-toast", name = name));
                }
                _ => {}
            },
            MenuTarget::Tab(id) => self.run_tab_command(command, id),
            MenuTarget::SearchResult(path, m) => self.run_search_result_command(command, path, m),
            MenuTarget::Editor(id) => self.run_editor_command(command, id),
            MenuTarget::Markdown => match command {
                MenuCommand::SpellReplace(i) => {
                    if let Some(spell) = self.preview.markdown.menu_spell.take()
                        && let Some(word) = spell.suggestions.get(i)
                    {
                        self.replace_misspelled_word(spell.range, word);
                    }
                }
                MenuCommand::SpellAddToDictionary => {
                    if let Some(spell) = self.preview.markdown.menu_spell.take() {
                        self.add_spell_dictionary_word(&spell.word);
                    }
                }
                MenuCommand::Cut => self.copy(true),
                MenuCommand::Copy => self.copy(false),
                MenuCommand::Paste => self.paste(),
                MenuCommand::SelectAll if self.markdown_live() => {
                    if !self.live_select_all() {
                        self.run(plinth_editor::Command::SelectAll);
                    }
                }
                MenuCommand::SelectAll => self.markdown_select_all(),
                MenuCommand::TextWidth(width) => self.set_markdown_text_width(width),
                MenuCommand::ContentWidth(None) => self.set_markdown_content_width(None),
                MenuCommand::ContentWidth(Some(i)) => {
                    if let Some(&v) = crate::layout::CONTENT_WIDTH_OPTIONS.get(i) {
                        self.set_markdown_content_width(Some(v));
                    }
                }
                MenuCommand::ContentWidthFull => self.set_markdown_content_width_full(),
                MenuCommand::MarkdownLineNumbers => {
                    self.settings_toggle(crate::layout::Setting::MarkdownLineNumbers);
                }
                MenuCommand::MarkdownCodeLineNumbers => {
                    self.settings_toggle(crate::layout::Setting::MarkdownCodeLineNumbers);
                }
                MenuCommand::Table(op) => {
                    self.live_table_tool(op);
                }
                MenuCommand::ImageWidth(percent) => self.resize_image_to(percent),
                MenuCommand::PastePlain => self.paste_plain(),
                MenuCommand::PropertyType(_) => {
                    if let Some(doc) = self.editor.active() {
                        self.run_property_menu(doc.id, doc.revision, None, command);
                    }
                }
                MenuCommand::PropertyAddKind(kind) => self.start_add_property_kind(kind),
                MenuCommand::PropertyImportYaml => self.paste_property_yaml(),
                MenuCommand::CopyMarkdown => {
                    self.copy_note_selection(true);
                }
                MenuCommand::CopyRichText => self.copy_as_rich_text(),
                MenuCommand::CopyPlainText => self.copy_as_plain_text(),
                MenuCommand::CopyHtml => self.copy_as_html(),
                MenuCommand::CopyLinkText | MenuCommand::CopyLinkAddress => {
                    if let Some((target, label)) = self.preview.markdown.menu_link.take() {
                        let text = if command == MenuCommand::CopyLinkText {
                            label
                        } else {
                            target
                                .strip_prefix(plinth_preview::note_links::WIKI_TARGET)
                                .unwrap_or(&target)
                                .to_owned()
                        };
                        if !text.is_empty() {
                            self.set_clipboard(text, false);
                        }
                    }
                }
                MenuCommand::CopyImagePixels => {
                    if let Some(path) = self.preview.markdown.menu_picture.take() {
                        self.copy_image_pixels(path);
                    }
                }
                MenuCommand::OpenImage => {
                    if let Some(path) = self.preview.markdown.menu_picture.take() {
                        self.open_path(&path);
                    }
                }
                MenuCommand::RevealInTree => {
                    if let Some(path) = self.editor.active().and_then(|d| d.path.clone()) {
                        self.show_files();
                        self.reveal_path(&path);
                    }
                }
                _ => {}
            },
            MenuTarget::NoteProperty(menu) => self.select_property_menu(menu, command),
            MenuTarget::TableHandle {
                version,
                block,
                range,
                kind,
            } => {
                if let MenuCommand::Table(op) = command
                    && self.markdown_version_matches(Some(version))
                {
                    if op == "source-table" {
                        use crate::app::hits::{SourceButtonHit, SourceButtonKind};
                        if matches!(kind, TableMenuKind::Table)
                            && self.markdown_live()
                            && !self.markdown_hide_syntax()
                            && let Some(target) = self
                                .hits
                                .markdown_source_targets
                                .iter()
                                .find(|t| {
                                    t.version == Some(version)
                                        && t.kind == plinth_typeset::SourceBlockKind::Table
                                        && !t.drawer_open
                                        && t.block == block
                                        && t.range == range
                                })
                                .cloned()
                        {
                            self.run_source_button(SourceButtonHit {
                                rect: target.rect,
                                button: SourceButtonKind::ToggleSource,
                                target,
                            });
                        }
                    } else if op == "reset-widths" {
                        self.reset_table_col_widths(block);
                    } else {
                        let (row, col) = match kind {
                            TableMenuKind::Table => (0, 0),
                            TableMenuKind::Row { row, .. } => (row, 0),
                            TableMenuKind::Column { col, .. } => (0, col),
                        };
                        self.run_table_handle_op(range, row, col, op);
                    }
                }
            }
            MenuTarget::Terminal(block) => self.run_terminal_command(command, block),
            MenuTarget::TerminalTab(id) => {
                let Some(index) = self.terminal.tabs.iter().position(|t| t.id == id) else {
                    return;
                };
                match command {
                    MenuCommand::RenameTerminal => self.open_terminal_rename(index),
                    MenuCommand::SplitTerminal => {
                        self.activate_terminal_tab(index);
                        self.split_terminal();
                    }
                    MenuCommand::CloseTerminal => self.close_terminal_tab(index),
                    MenuCommand::CloseOtherTerminals => self.close_other_terminal_tabs(id),
                    _ => {}
                }
            }
            // 和快捷键走同一条路：光标在右侧时由右侧的文档执行，只读的一侧有选区时复制这一侧。
            MenuTarget::Diff(id, _) => {
                if self.editor.active().map(|d| d.id) == Some(id)
                    && let Some(action) = command.action()
                {
                    self.run_action(action);
                }
            }
            MenuTarget::Project => match command {
                MenuCommand::OpenRecent(i) => self.run_start_action(StartAction::Recent(i)),
                MenuCommand::OpenRecentInNewWindow(i) => self.open_recent_in_new_window(i),
                MenuCommand::NewWindow => self.new_window(None),
                MenuCommand::OpenFolder => self.pick(Pick::OpenFolder),
                MenuCommand::AddFolder => self.ask_add_folder(),
                MenuCommand::RenameGroup => self.ask_rename_group(),
                MenuCommand::OpenGroup(i) => self.open_group(i),
                MenuCommand::GroupFolder(i, j) => self.open_group_folder(i, j),
                MenuCommand::CloseFolder => self.close_folder(),
                _ => {}
            },
            MenuTarget::StartupBehavior => {
                if let MenuCommand::StartupBehavior(i) = command
                    && let Some(&choice) = plinth_config::StartupBehavior::ALL.get(i)
                {
                    self.set_startup_behavior(choice);
                }
            }
            MenuTarget::DefaultFileLocation => match command {
                MenuCommand::DefaultFileLocationNone => self.set_default_file_location(None),
                MenuCommand::DefaultFileLocationPreset(i) => {
                    if let Some((_, path)) = self.default_file_location_options().into_iter().nth(i)
                    {
                        self.set_default_file_location(Some(path));
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                MenuCommand::DefaultFileLocationChoose => {
                    self.pick(crate::app::Pick::DefaultFileLocation);
                }
                _ => {}
            },
            MenuTarget::MarkdownDropFileAction => {
                if let MenuCommand::MarkdownDropFileAction(i) = command
                    && let Some(&choice) = plinth_config::DropFileAction::ALL.get(i)
                {
                    self.config.markdown_drop_file_action = Some(choice);
                    self.save_config();
                    self.request_redraw();
                }
            }
            MenuTarget::FileIconThemes => {
                if let MenuCommand::FileIconTheme(i) = command {
                    self.choose_file_icons(i);
                }
            }
            MenuTarget::FileTreeSortOrder => {
                if let MenuCommand::FileTreeSortOrder(i) = command
                    && let Some(&choice) = plinth_config::FileTreeSortOrder::ALL.get(i)
                {
                    self.set_file_tree_sort_order(choice);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            MenuTarget::FontTags(family, _) => match command {
                MenuCommand::FontTag(tag, checked) => {
                    self.font_edit_tags(&family, Some((tag, !checked)))
                }
                MenuCommand::ResetFontTags => self.font_edit_tags(&family, None),
                _ => {}
            },
            MenuTarget::SettingsLanguage => match command {
                MenuCommand::SettingsLanguage(choice) => self.set_settings_language(choice),
                MenuCommand::SettingsExternalLocale(i) => self.set_external_locale(i),
                #[cfg(not(target_arch = "wasm32"))]
                MenuCommand::InstallLanguage(i) => self.install_language(i),
                _ => {}
            },
            MenuTarget::OpenFolderMode => {
                if let MenuCommand::OpenFolderMode(choice) = command {
                    self.config.open_folder_in_new_window = choice;
                    self.save_config();
                    self.request_redraw();
                }
            }
            MenuTarget::DropFolder => {
                if let MenuCommand::DropFolder(i) = command
                    && let Some(&choice) = plinth_config::FolderDrop::ALL.get(i)
                {
                    self.config.drop_folder = Some(choice);
                    self.save_config();
                    self.request_redraw();
                }
            }
            MenuTarget::ExternalFileOpen => {
                if let MenuCommand::ExternalFileOpen(i) = command
                    && let Some(&choice) = plinth_config::ExternalFileOpen::ALL.get(i)
                {
                    self.config.external_file_open = Some(choice);
                    self.save_config();
                    self.request_redraw();
                }
            }
            MenuTarget::NetworkProxy => match command {
                MenuCommand::NetworkProxySystem => {
                    self.config.network_proxy = None;
                    self.config.system_proxy = Some(true);
                    plinth_editor::proxy::set_proxy_mode(plinth_editor::proxy::ProxyMode::System);
                    self.save_config();
                    self.request_redraw();
                }
                MenuCommand::NetworkProxyDirect => {
                    self.config.network_proxy = None;
                    self.config.system_proxy = Some(false);
                    plinth_editor::proxy::set_proxy_mode(plinth_editor::proxy::ProxyMode::Direct);
                    self.save_config();
                    self.request_redraw();
                }
                MenuCommand::NetworkProxyCustom => {
                    self.settings_start_editing(Setting::NetworkProxy);
                }
                _ => {}
            },
            MenuTarget::ExportPreset => {
                if let MenuCommand::ExportPreset(i) = command {
                    self.select_export_preset(i);
                }
            }
            MenuTarget::ExportSubpagePreset => {
                if let MenuCommand::ExportSubpagePreset(i) = command {
                    self.export_subpage_select_preset(i);
                }
            }
            MenuTarget::DefaultShell => match command {
                MenuCommand::DefaultShell(None) => self.set_terminal_shell(None),
                MenuCommand::DefaultShell(Some(i)) => {
                    if let Some(shell) = self.terminal.shells.get(i) {
                        self.set_terminal_shell(Some(shell.command.clone()));
                    }
                }
                MenuCommand::DefaultShellCustom => {
                    self.settings_start_editing(Setting::TerminalShell)
                }
                _ => {}
            },
            MenuTarget::OptionAsMeta => {
                if let MenuCommand::OptionAsMeta(i) = command
                    && let Some(&choice) = plinth_config::OptionAsMeta::ALL.get(i)
                {
                    self.set_option_as_meta(choice);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            MenuTarget::CustomTheme(index) => match command {
                MenuCommand::RevealTheme => self.reveal_custom_theme(index),
                MenuCommand::RemoveTheme => self.confirm_remove_theme(index),
                _ => {}
            },
            MenuTarget::LightTheme | MenuTarget::DarkTheme => {
                let dark = matches!(menu.target, MenuTarget::DarkTheme);
                match command {
                    MenuCommand::ThemeBuiltin(i) => self.select_builtin_theme(dark, i),
                    MenuCommand::ThemeCustom(index) => self.select_custom_theme(dark, index),
                    _ => {}
                }
            }
            MenuTarget::ThemeOption(kind, rev) => {
                if let MenuCommand::ThemeOption(_, index) = command {
                    self.select_theme_option(kind, index, rev);
                }
            }
            MenuTarget::WordCountUnit => {
                if let MenuCommand::WordCountUnit(i) = command
                    && let Some(&unit) = plinth_config::WordCountUnit::ALL.get(i)
                {
                    self.set_word_count_unit(unit);
                }
            }
            MenuTarget::Zoom => {
                if let MenuCommand::ZoomPercent(pct) = command {
                    self.set_zoom(pct);
                }
            }
            MenuTarget::MarkdownFontSize => match command {
                MenuCommand::MarkdownFontSize(None) => self.set_markdown_font_size(None),
                MenuCommand::MarkdownFontSize(Some(i)) => {
                    if let Some(&v) = crate::layout::FONT_SIZE_OPTIONS.get(i) {
                        self.set_markdown_font_size(Some(v));
                    }
                }
                MenuCommand::MarkdownFontSizeCustom => {
                    self.settings_start_editing(Setting::MarkdownFontSize);
                }
                _ => {}
            },
            MenuTarget::LineHeight => match command {
                MenuCommand::LineHeight(None) => self.set_markdown_line_height(None),
                MenuCommand::LineHeight(Some(i)) => {
                    if let Some(&v) = crate::layout::LINE_HEIGHT_OPTIONS.get(i) {
                        self.set_markdown_line_height(Some(v));
                    }
                }
                MenuCommand::LineHeightCustom => {
                    self.settings_start_editing(Setting::LineHeight);
                }
                _ => {}
            },
            MenuTarget::LetterSpacing => match command {
                MenuCommand::LetterSpacing(None) => self.set_markdown_letter_spacing(None),
                MenuCommand::LetterSpacing(Some(i)) => {
                    if let Some(&value) = crate::layout::LETTER_SPACING_OPTIONS.get(i) {
                        self.set_markdown_letter_spacing(Some(value));
                    }
                }
                MenuCommand::LetterSpacingCustom => {
                    self.settings_start_editing(Setting::LetterSpacing);
                }
                _ => {}
            },
            MenuTarget::ContentWidth => match command {
                MenuCommand::ContentWidth(None) => self.set_markdown_content_width(None),
                MenuCommand::ContentWidth(Some(i)) => {
                    if let Some(&v) = crate::layout::CONTENT_WIDTH_OPTIONS.get(i) {
                        self.set_markdown_content_width(Some(v));
                    }
                }
                MenuCommand::ContentWidthFull => self.set_markdown_content_width_full(),
                MenuCommand::ContentWidthCustom => {
                    self.settings_start_editing(Setting::ContentWidth);
                }
                _ => {}
            },
            MenuTarget::ParagraphSpacing => match command {
                MenuCommand::ParagraphSpacing(None) => self.set_markdown_paragraph_spacing(None),
                MenuCommand::ParagraphSpacing(Some(i)) => {
                    if let Some(&v) = crate::layout::PARAGRAPH_SPACING_OPTIONS.get(i) {
                        self.set_markdown_paragraph_spacing(Some(v));
                    }
                }
                MenuCommand::ParagraphSpacingCustom => {
                    self.settings_start_editing(Setting::ParagraphSpacing);
                }
                _ => {}
            },
            MenuTarget::FirstLineIndent => {
                if let MenuCommand::FirstLineIndent(i) = command
                    && let Some(&chars) = crate::layout::FIRST_LINE_INDENT_OPTIONS.get(i)
                {
                    self.set_markdown_first_line_indent(chars);
                }
            }
            MenuTarget::Font(setting) => match command {
                MenuCommand::FontDefault => self.settings_choose_font(setting, None),
                MenuCommand::Font(i) => {
                    if let Some(family) = plinth_render::installed_fonts().get(i) {
                        self.settings_choose_primary_font(setting, &family.name);
                    }
                }
                MenuCommand::FallbackFont(i) => {
                    if let Some(family) = plinth_render::installed_fonts().get(i) {
                        self.settings_toggle_fallback_font(setting, &family.name);
                    }
                }
                _ => {}
            },
            MenuTarget::Shortcut(action) => match command {
                MenuCommand::ShortcutChange => self.start_key_edit(action),
                MenuCommand::ShortcutRemove => self.remove_shortcuts(action),
                MenuCommand::ShortcutReset => self.reset_shortcuts(action),
                _ => {}
            },
            MenuTarget::Indent(id)
            | MenuTarget::LineEnding(id)
            | MenuTarget::Encoding(id)
            | MenuTarget::StatusEncodingEol(id)
            | MenuTarget::ReopenEncoding(id)
            | MenuTarget::SaveEncoding(id)
            | MenuTarget::ReadOnly(id)
            | MenuTarget::Language(id) => self.run_status_command(command, id),
            MenuTarget::StatusWords => {
                if let MenuCommand::WordCountUnit(i) = command
                    && let Some(&unit) = plinth_config::WordCountUnit::ALL.get(i)
                {
                    self.set_word_count_unit(unit);
                }
            }
            MenuTarget::StatusHeadingOutline
            | MenuTarget::StatusSaveState(_)
            | MenuTarget::StatusSpellCheck
            | MenuTarget::StatusTextDirection => {
                let _ = self.run_status_popover_command(command);
            }
            MenuTarget::RecentFolder(_) => match command {
                MenuCommand::OpenRecent(i) => self.run_start_action(StartAction::Recent(i)),
                MenuCommand::OpenRecentInNewWindow(i) => self.open_recent_in_new_window(i),
                _ => {}
            },
            MenuTarget::SyncFolder(index) => match command {
                MenuCommand::OpenFiles => self.open_sync_folder(index),
                MenuCommand::OpenInNewWindow => self.open_sync_folder_in_new_window(index),
                _ => {}
            },
            MenuTarget::TabList => match command {
                MenuCommand::ShowTab(i) => self.activate_tab(i),
                MenuCommand::CloseOthers
                | MenuCommand::CloseRight
                | MenuCommand::CloseSaved
                | MenuCommand::CloseAll => {
                    if let Some(active) = self.editor.active {
                        self.run_tab_batch_close(active, command);
                    }
                }
                _ => {}
            },
            MenuTarget::TerminalShells => {
                if let MenuCommand::NewTerminalShell(i) = command {
                    self.new_terminal_with_shell(i);
                }
            }
            MenuTarget::SidebarNew => match command {
                MenuCommand::DesktopAction(action) => self.run_desktop_menu_action(action),
                MenuCommand::NewFolder => self.start_new_entry(true),
                MenuCommand::NewManagedWorkspace => self.create_managed_workspace(),
                _ => {}
            },
            MenuTarget::TreeTools => match command {
                MenuCommand::NotebookOutline => self.show_outline(),
                MenuCommand::NotebookShowHidden => {
                    self.settings_toggle(crate::layout::Setting::ShowHiddenFiles);
                }
                MenuCommand::NotebookNameOrder(_)
                | MenuCommand::TreeModifiedOrder
                | MenuCommand::TreeCreatedOrder => {
                    match command {
                        MenuCommand::NotebookNameOrder(reverse) => {
                            self.panels.sidebar.reverse_name_order = reverse;
                            self.panels.sidebar.sort_by_modified = false;
                            self.panels.sidebar.sort_by_created = false;
                            self.panels.sidebar.manual_sort = false;
                        }
                        MenuCommand::TreeModifiedOrder => {
                            self.panels.sidebar.sort_by_modified = true;
                            self.panels.sidebar.sort_by_created = false;
                            self.panels.sidebar.manual_sort = false;
                            self.panels.sidebar.file_mode =
                                crate::app::workspace::SidebarFileMode::Tree;
                        }
                        _ => {
                            self.panels.sidebar.sort_by_created = true;
                            self.panels.sidebar.sort_by_modified = false;
                            self.panels.sidebar.manual_sort = false;
                            self.panels.sidebar.file_mode =
                                crate::app::workspace::SidebarFileMode::Tree;
                        }
                    }
                    self.refresh_sidebar_entries();
                }
                _ => {
                    if let Some(tool) = tree_tool_of(command) {
                        self.run_tree_tool(tool);
                    }
                }
            },
            // 目录菜单没有命令，选中的文件直接打开（`PopupRow::Entry`）。
            MenuTarget::Folder => {}
            MenuTarget::Base(menu) => self.run_base_menu(menu, command),
        }

        self.request_redraw();
    }

    fn run_terminal_command(&mut self, command: MenuCommand, block: Option<u32>) {
        match (command, block) {
            (MenuCommand::CopyCommand, Some(id)) => return self.copy_terminal_command(id),
            (MenuCommand::CopyOutput, Some(id)) => return self.copy_terminal_output(id),
            (MenuCommand::Rerun, Some(id)) => return self.rerun_terminal_command(id),
            _ => {}
        }
        match command {
            MenuCommand::Copy => self.terminal_copy(false),
            MenuCommand::Paste => self.terminal_paste(),
            MenuCommand::SelectAll => self.terminal_select_all(),
            MenuCommand::TerminalFind => self.open_terminal_find(),
            MenuCommand::TerminalClear => self.clear_terminal(),
            MenuCommand::TerminalMaximize => self.toggle_terminal_maximized(),
            MenuCommand::TerminalDock => self.toggle_terminal_position(),
            MenuCommand::NewTerminal => self.new_terminal_tab(),
            MenuCommand::SplitTerminal => self.split_terminal(),
            MenuCommand::CloseTerminal => self.close_terminal_pane(),
            _ => {}
        }
    }

    fn run_editor_command(&mut self, command: MenuCommand, id: DocumentId) {
        if self.editor.active().map(|d| d.id) != Some(id) {
            return;
        }
        match command {
            MenuCommand::SpellReplace(i) => {
                if let Some(spell) = self.preview.markdown.menu_spell.take()
                    && let Some(word) = spell.suggestions.get(i)
                {
                    self.replace_misspelled_word(spell.range, word);
                }
            }
            MenuCommand::SpellAddToDictionary => {
                if let Some(spell) = self.preview.markdown.menu_spell.take() {
                    self.add_spell_dictionary_word(&spell.word);
                }
            }
            MenuCommand::Cut => self.copy(true),
            MenuCommand::Copy => self.copy(false),
            MenuCommand::Paste => self.paste(),
            MenuCommand::AddBookmark => self.set_bookmark(true),
            MenuCommand::RemoveBookmark => self.set_bookmark(false),
            MenuCommand::ListBookmarks => self.list_bookmarks(),
            MenuCommand::CopyReference => self.copy_reference(false),
            MenuCommand::CopyRichText => self.copy_as_rich_text(),
            MenuCommand::CopyPlainText => self.copy_as_plain_text(),
            MenuCommand::CopyHtml => self.copy_as_html(),
            _ => {}
        }
    }

    fn run_tab_batch_close(&mut self, index: usize, command: MenuCommand) {
        let docs = self.editor.tabs();
        let Some(doc) = docs.get(index) else {
            return;
        };
        let ids = tab_batch_close_ids(docs, index, index, doc.id, command);
        self.close_tabs(ids);
    }

    fn run_tab_command(&mut self, command: MenuCommand, id: DocumentId) {
        let Some(index) = self
            .editor
            .index_of(id)
            .filter(|&i| i < self.editor.tab_count())
        else {
            return;
        };
        let docs = self.editor.tabs();
        let path = docs[index].path.clone();

        // 右键点在多选的标签上：关闭、关闭其他作用于选中的各个标签，关闭左侧、右侧以选中的
        // 最左、最右一个为界。
        let selection = self.tab_selection();
        let (first, last) = self.tab_span(id, index);
        if selection.len() > 1 && selection.contains(&id) {
            match command {
                MenuCommand::Close => {
                    let closable = selection
                        .into_iter()
                        .filter(|tab_id| {
                            self.editor
                                .document(*tab_id)
                                .is_some_and(|d| !d.is_pinned())
                        })
                        .collect();
                    return self.close_tabs(closable);
                }
                MenuCommand::CloseOthers => {
                    let ids = docs
                        .iter()
                        .filter(|d| !d.is_pinned())
                        .map(|d| d.id)
                        .filter(|d| !selection.contains(d))
                        .collect();
                    return self.close_tabs(ids);
                }
                _ => {}
            }
        }

        match command {
            MenuCommand::PinTab(pin) => self.set_tab_pinned(id, pin),
            MenuCommand::Close => {
                if !docs[index].is_pinned() {
                    self.close_tab(index);
                }
            }
            MenuCommand::SplitRight | MenuCommand::SplitDown => {
                self.activate_tab(index);
                let down = command == MenuCommand::SplitDown;
                self.split_editor(if down { Axis::Column } else { Axis::Row });
            }
            MenuCommand::MoveToSplitRight | MenuCommand::MoveToSplitDown => {
                self.activate_tab(index);
                let down = command == MenuCommand::MoveToSplitDown;
                self.move_to_split(if down { Axis::Column } else { Axis::Row });
            }
            MenuCommand::MoveTabToWindow => {
                self.activate_tab(index);
                self.move_active_to_new_window();
            }
            MenuCommand::ReadOnly(on) => self.set_read_only(id, on),
            MenuCommand::CloseOthers
            | MenuCommand::CloseRight
            | MenuCommand::CloseLeft
            | MenuCommand::CloseSaved
            | MenuCommand::CloseAll => {
                self.close_tabs(tab_batch_close_ids(docs, first, last, id, command));
            }
            MenuCommand::CopyPath | MenuCommand::CopyRelativePath => {
                if let Some(path) = path {
                    self.copy_path(&path, command == MenuCommand::CopyRelativePath);
                }
            }
            MenuCommand::Reveal => {
                if let Some(path) = path {
                    self.reveal_in_file_manager(&path);
                }
            }
            MenuCommand::RevealInTree => {
                if let Some(path) = path {
                    self.show_files();
                    self.reveal_path(&path);
                }
            }
            _ => {}
        }
    }

    /// 右键点在第 `index` 个标签（文档 `id`）上时，菜单作用的标签范围：它在多选的选区里时是
    /// 选中的最左、最右一个的下标，否则只是它自己。
    pub(super) fn tab_span(&self, id: DocumentId, index: usize) -> (usize, usize) {
        let selection = self.tab_selection();
        if selection.len() < 2 || !selection.contains(&id) {
            return (index, index);
        }
        let indices = selection.iter().filter_map(|&id| self.editor.index_of(id));
        let (first, last) = indices.fold((index, index), |(a, b), i| (a.min(i), b.max(i)));
        (first, last)
    }

    /// 文件树里选中的文件（不含目录），按显示顺序。
    pub(in crate::app) fn tree_selected_files(&self) -> Vec<PathBuf> {
        let Some(ws) = self.editor.workspace.as_ref() else {
            return Vec::new();
        };
        ws.rows()
            .iter()
            .enumerate()
            .filter(|&(i, e)| e.kind == EntryKind::File && ws.is_selected(i))
            .map(|(_, e)| e.path.clone())
            .collect()
    }

    /// 在编辑区打开文件树里选中的各个文件（目录跳过），最后一个成为当前标签；焦点留在文件树。
    pub(in crate::app) fn open_tree_selection(&mut self) {
        let selection = self.editor.workspace.as_ref().map(|w| w.selection());
        let files = self.tree_selected_files();
        for path in &files {
            self.open_path(path);
        }
        if files.is_empty() {
            return;
        }
        // 打开时文件树会跟着定位到当前文件，选区随之收成一行；打开完再选回去。
        if let (Some(ws), Some(selection)) = (&mut self.editor.workspace, selection) {
            ws.select_paths(&selection);
        }
        self.focus = Focus::Tree;
    }

    /// 返回 `path` 相对于它所在的目录（打开的目录或附加的目录）的路径；不在这些目录内或就是
    /// 目录本身时返回 `None`。
    pub(in crate::app) fn relative_path(&self, path: &Path) -> Option<String> {
        let folder = self.editor.workspace.as_ref()?.folder_of(path)?;
        let relative = path
            .strip_prefix(folder)
            .ok()?
            .to_string_lossy()
            .into_owned();
        (!relative.is_empty()).then_some(relative)
    }

    /// 把 `path` 复制到剪贴板；`relative` 为 `true` 时复制相对于已打开目录的路径。
    pub(in crate::app) fn copy_path(&mut self, path: &Path, relative: bool) {
        self.copy_paths(&[path.to_path_buf()], relative);
    }

    /// 复制 `paths` 里的各个路径，一行一个；`relative` 为 `true` 时用相对于已打开目录的
    /// 路径。
    ///
    /// 相对路径时不在已打开目录里的跳过，一个都不剩时不复制。
    pub(in crate::app) fn copy_paths(&mut self, paths: &[PathBuf], relative: bool) {
        let lines: Vec<String> = if relative {
            paths.iter().filter_map(|p| self.relative_path(p)).collect()
        } else {
            paths.iter().map(|p| path_to_copy(p)).collect()
        };
        if lines.is_empty() {
            return;
        }

        self.set_clipboard(lines.join("\n"), false);
        self.flash(if relative {
            t!("menu-copied-relative-path")
        } else {
            t!("menu-copied-path")
        });
    }

    /// 复制代码引用：路径加行号，如 `src/app.rs:12`；选了几行时是 `src/app.rs:12-18`，选区停在
    /// 下一行行首时不算那一行。
    ///
    /// `absolute` 为 `true`（`⌘L`）时用完整路径，否则用相对于已打开目录的路径，文件不在目录里时
    /// 仍用完整路径。
    pub(in crate::app) fn copy_reference(&mut self, absolute: bool) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(path) = doc.path.clone() else {
            self.flash(t!("menu-copy-reference-unsaved"));
            return;
        };
        let text = doc.text();
        let s = doc.selection;
        let (start, end) = (s.anchor.min(s.head), s.anchor.max(s.head));
        let first = text.line_of(start);
        let mut last = text.line_of(end);
        if last > first && text.line_start(last) == end {
            last -= 1;
        }
        let path = (!absolute)
            .then(|| self.relative_path(&path))
            .flatten()
            .unwrap_or_else(|| path_to_copy(&path));
        let reference = if last > first {
            format!("{path}:{}-{}", first + 1, last + 1)
        } else {
            format!("{path}:{}", first + 1)
        };
        self.flash(t!("menu-copied-reference", reference = reference.as_str()));
        self.set_clipboard(reference, false);
    }

    /// 让全局搜索只搜索 `path` 所在的目录（`path` 是文件时取该文件所在的目录）。
    ///
    /// 把「包含」填成 `./相对路径`，并展开过滤条件。
    pub(in crate::app) fn find_in_folder(&mut self, path: &Path) {
        let dir = self.folder_of(path);
        let include = self
            .relative_path(&dir)
            .map(|relative| format!("./{relative}"))
            .unwrap_or_default();

        if include != self.panels.global.include.text() {
            self.panels.global.include.set_text(&include);
        }
        self.panels.global.details_open |= !include.is_empty();
        self.open_global_search(false);

        if !self.panels.global.query.text().is_empty() {
            self.global_changed(true);
        }
    }

    /// 打开改名对话框：填入原来的名字，文件默认选中扩展名之前的部分；`↩` 确认，`Esc` 放弃。
    pub(in crate::app) fn start_rename(&mut self, path: &Path) {
        if self.panels.name_input.is_some() {
            self.finish_name_input();
        }
        let return_focus = if self.focus == Focus::Editor {
            Focus::Editor
        } else {
            Focus::Tree
        };
        self.bars.goto_input = None;
        let Some(ws) = &mut self.editor.workspace else {
            return;
        };
        // 目录自己的一行不能改名。
        if ws.is_folder_row(path) {
            return;
        }
        let (kind, row_index) = if let Some(index) = ws.row_of(path) {
            let kind = ws.rows()[index].kind;
            ws.select_segment(index, Some(path));
            (kind, Some(index))
        } else {
            if !ws.folder_of(path).is_some_and(|folder| folder != path) {
                return;
            }
            let Ok(meta) = plinth_backend::fs::symlink_metadata(path) else {
                return;
            };
            (
                if meta.is_dir() {
                    EntryKind::Dir
                } else {
                    EntryKind::File
                },
                None,
            )
        };

        let name = plinth_editor::segment_name(path).into_owned();
        let mut field = TextField::default();
        field.set_text(&name);
        let stem = match name.rfind('.') {
            Some(dot) if dot > 0 && kind == EntryKind::File => dot,
            _ => name.len(),
        };
        field.set_caret(0, false);
        field.set_caret(stem, true);

        let docs_collapsed = self.notebook_sidebar()
            && self.panels.sidebar.collapsed_sections
                [crate::app::workspace::notebook::SidebarSection::Docs.index()];
        if self.panels.sidebar.visible
            && self.panels.sidebar.view == crate::layout::SidebarView::Files
            && !self.sidebar_flat_list()
            && !docs_collapsed
            && let Some((index, depth)) = row_index.and_then(|i| {
                self.editor
                    .workspace
                    .as_ref()
                    .and_then(|ws| ws.rows().get(i))
                    .filter(|e| e.path == path)
                    .map(|e| (i, e.depth))
            })
        {
            self.panels.tree.motion = None;
            self.panels.tree.scroll_x = 0.0;
            self.panels.name_input = Some(crate::app::workspace::tree::NameInput {
                dir: path.parent().unwrap_or(path).to_path_buf(),
                kind,
                index,
                depth,
                field,
                error: None,
                contents: None,
                renaming: Some(path.to_path_buf()),
                return_focus,
            });
            self.focus = Focus::Prompt;
            self.ime.field_preedit.clear();
            self.scroll_tree_to(index, false);
            self.relayout();
            self.reset_blink();
            self.request_redraw();
            return;
        }

        if let Some(index) = row_index {
            self.scroll_tree_to(index, false);
        }
        let form = crate::app::dialog::FormKind::RenameEntry {
            path: path.to_path_buf(),
            kind,
        };
        self.show_form_dialog(form, field, crate::layout::DialogPart::Branch);
    }

    /// 提交改名：文件树同步更新，已打开文档换成新路径（内容和修改状态不变）。
    ///
    /// 失败时对话框保持打开，并在底部显示原因。
    pub(in crate::app) fn submit_rename(&mut self, path: &Path, input: &str) {
        // 先等待后台保存完成：保存的最后一步把临时文件改名为原路径，
        // 在此之前改名会使旧路径上重新出现该文件。
        self.wait_for_saves();

        let Some(root) = self.folder_root(path) else {
            self.close_form_dialog();
            return;
        };
        let renamed = plinth_editor::rename_at(&root, path, input);
        self.entry_renamed(path, renamed);
    }

    /// 改名完成：成功时关闭对话框并更新文件树与已打开文档的路径，失败时在对话框中显示原因。
    fn entry_renamed(&mut self, path: &Path, renamed: std::io::Result<PathBuf>) {
        match renamed {
            Ok(target) => {
                self.close_form_dialog();
                if target != path
                    && let Some(ws) = &mut self.editor.workspace
                {
                    ws.relocated(path, &target);
                }
                self.paths_moved(path, &target);
                if let Some(index) = self.editor.workspace.as_ref().and_then(|w| w.selected) {
                    self.scroll_tree_to(index, false);
                }
                self.relayout();
            }
            Err(e) => {
                if let Some(dialog) = &mut self.overlays.form_dialog {
                    dialog.error = Some(e.to_string());
                    dialog.focus = crate::layout::DialogPart::Branch;
                }
                self.focus = Focus::Dialog;
            }
        }

        self.request_redraw();
    }

    /// 删除前先确认（[`App::show_confirm`]），确认后移到废纸篓。
    pub(in crate::app) fn ask_delete(&mut self, path: &Path) {
        self.ask_delete_all(vec![path.to_path_buf()], false);
    }

    /// 一次删除 `paths` 里的各项（文件树里多选时）；`permanent` 时不经废纸篓，确认时说明无法恢复。
    ///
    /// 打开的目录、附加的目录本身和它们以外的路径不删；一项都不剩时什么也不做。
    pub(in crate::app) fn ask_delete_all(&mut self, mut paths: Vec<PathBuf>, permanent: bool) {
        let Some(workspace) = &self.editor.workspace else {
            return;
        };
        paths.retain(|path| (workspace.folder_of(path)).is_some_and(|folder| folder != path));
        if paths.is_empty() {
            return;
        }

        let permanent =
            permanent || self.trash_destination() == plinth_config::TrashDestination::Permanent;
        if self.window.handle.is_some() && self.confirm_delete_on() {
            let (message, detail, button) = self.delete_prompt(&paths, permanent);
            // 移入废纸篓或工作区 `.trash/` 可恢复，允许勾选「不再询问」；永久删除始终保持确认。
            self.show_confirm_optional_remember(
                &message,
                &detail,
                &button,
                !permanent,
                move |ok, never| ok.then(|| UserEvent::Delete(paths.clone(), permanent, never)),
            );
            return;
        }

        // 没有窗口（测试中）或关闭「删除前确认」时直接执行删除。
        self.delete_entries(&paths, permanent);
    }

    /// 处理删除确认框的确认结果；移入废纸篓且勾选「不再询问」时关闭删除前确认设置。
    pub(in crate::app) fn confirm_delete(
        &mut self,
        paths: &[PathBuf],
        permanent: bool,
        never_ask: bool,
    ) {
        if !permanent && never_ask {
            self.config.confirm_delete = Some(false);
            self.save_config();
        }
        self.delete_entries(paths, permanent);
    }

    /// 返回删除 `paths` 前确认框的问题、说明和按钮；`permanent` 时说明无法恢复。
    pub(in crate::app) fn delete_prompt(
        &self,
        paths: &[PathBuf],
        permanent: bool,
    ) -> (String, String, String) {
        let workspace_trash = !permanent
            && self.trash_destination() == plinth_config::TrashDestination::WorkspaceTrash;
        let message = match paths {
            [path] => {
                let name = plinth_editor::display_name(path);
                // 类别取自文件树：远端的路径不能在界面线程上查询。
                let folder = self.is_folder(path);
                match (folder, permanent, workspace_trash) {
                    (true, true, _) => {
                        plinth_i18n::trusted!("common-delete-confirm-folder", name = name)
                    }
                    (false, true, _) => {
                        plinth_i18n::trusted!("common-delete-confirm-item", name = name)
                    }
                    (true, false, true) => {
                        plinth_i18n::trusted!("common-trash-workspace-confirm-folder", name = name)
                    }
                    (false, false, true) => {
                        plinth_i18n::trusted!("common-trash-workspace-confirm-item", name = name)
                    }
                    (true, false, false) => {
                        plinth_i18n::trusted!("common-trash-confirm-folder", name = name)
                    }
                    (false, false, false) => {
                        plinth_i18n::trusted!("common-trash-confirm-item", name = name)
                    }
                }
            }
            many if permanent => {
                plinth_i18n::trusted!("common-delete-confirm-items", count = many.len())
            }
            many if workspace_trash => {
                plinth_i18n::trusted!("common-trash-workspace-confirm-items", count = many.len())
            }
            many => plinth_i18n::trusted!("common-trash-confirm-items", count = many.len()),
        };
        let (detail, button) = if permanent {
            (
                plinth_i18n::trusted!("common-delete-confirm-detail"),
                plinth_i18n::trusted!("common-delete-button"),
            )
        } else if workspace_trash {
            (
                plinth_i18n::trusted!("common-trash-workspace-confirm-detail"),
                plinth_i18n::trusted!("common-trash-workspace-move"),
            )
        } else {
            (
                plinth_i18n::trusted!("common-trash-confirm-detail"),
                plinth_i18n::trusted!("common-trash-move"),
            )
        };
        (message, detail.to_string(), button.to_string())
    }

    /// 把 `paths` 里的各项删除：`permanent` 时直接删除，否则移到废纸篓。
    ///
    /// 其中文件对应的标签：没有修改的关闭，有修改的保留，内容仍在，保存时会重新创建文件。
    /// 某一项删除失败时提示原因，其余各项仍然删除。
    pub(in crate::app) fn delete_entries(&mut self, paths: &[PathBuf], permanent: bool) {
        self.delete_entries_checked(paths, permanent, |_| Ok(()));
    }

    /// Recheck a previewed file in the worker immediately before moving it.
    pub(in crate::app) fn delete_entries_checked(
        &mut self,
        paths: &[PathBuf],
        permanent: bool,
        check: impl Fn(&Path) -> std::io::Result<()> + Send + 'static,
    ) {
        if self.tasks.deleting {
            self.flash(t!("common-trash-in-progress"));
            return;
        }
        // 先等待后台保存完成，否则已删除的文件会被保存重新写出。
        self.wait_for_saves();
        if paths.is_empty() {
            return;
        }
        // 删除前解析规范路径：删除符号链接本身之后磁盘条目已不在，无法再解析其原目标。
        let targets: Vec<(PathBuf, PathBuf)> = paths
            .iter()
            .map(|p| (p.clone(), plinth_editor::canonical_path(p)))
            .collect();
        let trash = self.trash;
        let workspace_trash_root = (!permanent
            && self.trash_destination() == plinth_config::TrashDestination::WorkspaceTrash)
            .then(|| self.editor.workspace.as_ref().map(|w| w.root.to_path_buf()))
            .flatten();
        let run = move || {
            let results: Vec<std::io::Result<()>> = targets
                .iter()
                .map(|(path, _)| {
                    check(path)?;
                    if permanent {
                        plinth_backend::fs::remove_all(path)
                    } else if let Some(root) = workspace_trash_root.as_deref()
                        && path.strip_prefix(root).is_ok()
                    {
                        crate::app::workspace::link_rewrite::move_to_workspace_trash(root, path)
                    } else {
                        trash(path)
                    }
                })
                .collect();
            TrashOutcome {
                targets,
                results,
                permanent,
            }
        };
        if let Some(proxy) = self.link.proxy.clone() {
            self.tasks.deleting = true;
            plinth_editor::background::spawn_blocking(move || {
                let outcome = run();
                let _ = proxy.send_event(crate::app::UserEvent::TrashDone(Box::new(outcome)));
            });
        } else {
            let outcome = run();
            self.finish_delete_entries(outcome);
        }
    }

    pub(in crate::app) fn finish_delete_entries(&mut self, outcome: TrashOutcome) {
        self.tasks.deleting = false;
        self.entries_deleted(outcome.targets, outcome.results, outcome.permanent);
    }

    /// 删除完成：关闭对应的标签，更新文件树并提示；`results` 是 `paths` 中各项的结果，
    /// `permanent` 表示没有经过废纸篓。
    fn entries_deleted(
        &mut self,
        paths: Vec<(PathBuf, PathBuf)>,
        results: Vec<std::io::Result<()>>,
        permanent: bool,
    ) {
        let mut deleted = Vec::new();
        let mut deleted_orig = Vec::new();
        for ((path, canonical), result) in paths.into_iter().zip(results) {
            match result {
                Ok(()) => {
                    deleted_orig.push(path.clone());
                    deleted.push((path, canonical));
                }
                Err(e) => {
                    let name = plinth_editor::display_name(&path);
                    let error = e.to_string();
                    self.notify(
                        NoticeKind::Error,
                        t!("common-trash-delete-failed", name = name, error = error),
                    );
                }
            }
        }
        if deleted.is_empty() {
            return;
        }

        let reopen_home = self.writing_workspace()
            && self.editor.root().is_some()
            && self.editor.documents.iter().any(|d| {
                !d.is_dirty()
                    && d.path.as_ref().is_some_and(|p| {
                        deleted
                            .iter()
                            .any(|(q, c)| p.starts_with(q) || p.starts_with(c))
                    })
            });
        let ids: Vec<DocumentId> = self
            .editor
            .documents
            .iter()
            .filter(|d| {
                !d.is_dirty()
                    && d.path.as_ref().is_some_and(|p| {
                        deleted
                            .iter()
                            .any(|(q, c)| p.starts_with(q) || p.starts_with(c))
                    })
            })
            .map(|d| d.id)
            .collect();
        self.close_documents(&ids);
        if reopen_home && self.editor.documents.is_empty() {
            self.ensure_default_home_tab();
        }

        // 选中原位置上的下一行，便于继续用 `⌘⌫` 连续删除。
        let mut pruned_pins = false;
        if let Some(ws) = &mut self.editor.workspace {
            pruned_pins = ws.prune_pinned_notes(|pin| {
                deleted
                    .iter()
                    .any(|(orig, canon)| pin.starts_with(orig) || pin.starts_with(canon))
            });
            let was = ws.rows().iter().position(|e| {
                deleted_orig.contains(&e.path) || e.chain().iter().any(|p| deleted_orig.contains(p))
            });
            ws.refresh();
            let count = ws.rows().len();
            ws.select(was.filter(|_| count > 0).map(|i| i.min(count - 1)));
            self.panels.tree.motion = None;
            self.clamp_tree_scroll();
        }
        if pruned_pins {
            self.invalidate_flat_notes();
            self.remember_session();
        }

        let message = match deleted_orig.as_slice() {
            [path] if permanent => t!(
                "common-deleted-item",
                name = plinth_editor::display_name(path)
            ),
            [path] => {
                let name = plinth_editor::display_name(path);
                t!("common-trash-moved-item", name = name)
            }
            many if permanent => t!("common-deleted-items", count = many.len()),
            many => t!("common-trash-moved-items", count = many.len()),
        };
        self.picker_touched(deleted_orig);
        self.files_changed_under_results();
        self.flash(message);
        self.relayout();
        self.request_redraw();
    }

    /// 返回文件树里选中的各项（去掉上级目录也选中了的，见 `Workspace::selection_roots`）；没有
    /// 打开目录或没有选中时为空。
    pub(in crate::app) fn tree_targets(&self) -> Vec<PathBuf> {
        self.editor
            .workspace
            .as_ref()
            .map(|ws| ws.selection_roots())
            .unwrap_or_default()
    }

    /// 返回快捷键作用的目标路径：焦点在文件树时为选中的条目，否则为当前文档的文件。
    ///
    /// 没有目标时返回 `None`。
    pub(in crate::app) fn shortcut_target(&self) -> Option<PathBuf> {
        if self.focus == Focus::Results {
            return self
                .panels
                .global
                .selected
                .as_ref()
                .map(|(path, _)| path.clone());
        }
        if self.focus == Focus::Tree {
            return self
                .editor
                .workspace
                .as_ref()?
                .current_path()
                .map(Path::to_path_buf);
        }
        self.editor.active().and_then(|d| d.path.clone())
    }
}

/// 文件树工具栏「⋯」菜单里的命令对应的工具。
fn tree_tool_of(command: MenuCommand) -> Option<TreeTool> {
    Some(match command {
        MenuCommand::NewFile => TreeTool::NewFile,
        MenuCommand::NewFolder => TreeTool::NewFolder,
        MenuCommand::TreeRefresh => TreeTool::Refresh,
        MenuCommand::TreeCollapseAll => TreeTool::CollapseAll,
        MenuCommand::TreeLocate => TreeTool::Locate,
        _ => return None,
    })
}

/// 返回复制路径时给出的文字。
fn path_to_copy(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn tab_batch_close_ids(
    docs: &[plinth_editor::Document],
    first: usize,
    last: usize,
    id: DocumentId,
    command: MenuCommand,
) -> Vec<DocumentId> {
    match command {
        MenuCommand::CloseOthers => docs
            .iter()
            .filter(|d| !d.is_pinned() && d.id != id)
            .map(|d| d.id)
            .collect(),
        MenuCommand::CloseRight => docs
            .get(last + 1..)
            .unwrap_or(&[])
            .iter()
            .filter(|d| !d.is_pinned())
            .map(|d| d.id)
            .collect(),
        MenuCommand::CloseLeft => docs
            .get(..first)
            .unwrap_or(&[])
            .iter()
            .filter(|d| !d.is_pinned())
            .map(|d| d.id)
            .collect(),
        MenuCommand::CloseSaved => docs
            .iter()
            .filter(|d| !d.is_pinned() && !d.is_dirty())
            .map(|d| d.id)
            .collect(),
        MenuCommand::CloseAll => docs
            .iter()
            .filter(|d| !d.is_pinned())
            .map(|d| d.id)
            .collect(),
        _ => Vec::new(),
    }
}
