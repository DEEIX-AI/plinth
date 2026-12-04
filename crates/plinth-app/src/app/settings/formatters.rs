//! 设置页弹出菜单的分发与项目上下文同步。

use super::*;

impl App {
    pub(in crate::app) fn set_settings_language(&mut self, choice: plinth_i18n::LocaleChoice) {
        if self.config.language.unwrap_or_default() == choice {
            return;
        }
        self.config.language = Some(choice);
        crate::set_locale(choice.resolve());
        let _ = self.apply_fonts();
        self.settings_search_changed();
        self.save_config();
    }

    pub(crate) fn set_settings_project(&mut self, project: (Option<PathBuf>, Option<PathBuf>)) {
        self.settings.project = project;
        self.refresh_project_attribution();
        self.request_redraw();
    }

    pub(crate) fn settings_workspace_config(&self) -> Option<PathBuf> {
        let root = self
            .settings
            .project
            .0
            .as_deref()
            .or_else(|| self.editor.root())?;
        Some(plinth_config::WorkspaceLayout::new(root).config_path())
    }

    fn open_settings_workspace_config(&mut self) {
        let Some(path) = self.settings_workspace_config() else {
            return;
        };
        if !self.may_be_file(&path) {
            self.notify(
                NoticeKind::Warning,
                t!(
                    "settings-workspace-config-missing",
                    path = path.display().to_string()
                ),
            );
        } else if self.settings.standalone {
            self.link
                .shared
                .request(crate::plinth::Request::SettingsOpenFile(path));
        } else {
            self.close_settings();
            self.open_path(&path);
        }
    }

    /// 在 `setting` 所在行的下方弹出该设置项的菜单，或执行「连接 Agent」页中的复制/安装动作。
    pub(in crate::app) fn settings_open_menu(&mut self, setting: Setting) {
        let copy_and_mark = |app: &mut App, text: &str| {
            app.settings.selected = setting;
            app.set_clipboard(text.to_owned(), false);
            app.settings.copied = Some((setting, Instant::now() + Duration::from_millis(1600)));
            app.flash_done(t!("settings-copied"));
        };
        match setting {
            #[cfg(not(target_arch = "wasm32"))]
            Setting::ThemesDirectory => {
                self.settings.selected = setting;
                let result = crate::theme::registry::ensure_directory()
                    .and_then(|path| crate::system::open_with_default_app(&path));
                if let Err(error) = result {
                    self.flash(t!("settings-link-open-failed", error = error.to_string()));
                }
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::InstallTheme => {
                self.settings.selected = setting;
                self.pick(Pick::InstallTheme);
                return;
            }
            Setting::AgentInstallSkill => {
                copy_and_mark(self, "npx skills add Loosand/plinth");
                return;
            }
            Setting::AgentSetupPrompt => {
                copy_and_mark(
                    self,
                    "Install the Plinth skill and CLI by following https://github.com/Loosand/plinth/blob/main/docs/AGENT_INSTALL.md",
                );
                return;
            }
            Setting::AgentInstallCli => {
                self.settings.selected = setting;
                match crate::shell_command::install_agent_cli() {
                    Ok(_) => self.flash_done(t!("settings-cli-installed-toast")),
                    Err(e) => self.notify(
                        NoticeKind::Error,
                        t!("settings-cli-install-failed", error = e.to_string()),
                    ),
                }
                self.request_redraw();
                return;
            }
            Setting::AgentCliExamples => {
                copy_and_mark(
                    self,
                    "plinth-cli ls\nplinth-cli outline notes/draft.md\nplinth-cli read notes/draft.md --json\nplinth-cli guide",
                );
                return;
            }
            Setting::AgentHookCommand => {
                copy_and_mark(
                    self,
                    "plinth-cli attr hook --workspace . --harness claude --event post --json",
                );
                return;
            }
            Setting::WorkspaceConfig => return self.open_settings_workspace_config(),
            Setting::DefaultMarkdownApp => {
                self.settings.selected = setting;
                #[cfg(all(target_os = "macos", not(test)))]
                match crate::macos::set_default_markdown_app() {
                    Ok(()) => {
                        self.settings.default_markdown_status =
                            crate::macos::default_markdown_status();
                        self.flash_done(t!("settings-default-markdown-app-toast"));
                    }
                    Err(e) => self.notify(
                        NoticeKind::Error,
                        t!("settings-default-markdown-app-failed", error = e),
                    ),
                }
                #[cfg(test)]
                if self.settings.default_markdown_status == DefaultMarkdownStatus::Available {
                    self.settings.default_markdown_status = DefaultMarkdownStatus::Default;
                    self.flash_done(t!("settings-default-markdown-app-toast"));
                }
                self.request_redraw();
                return;
            }
            _ => {}
        }

        let Some(row) = self.settings_layout().row(setting).copied() else {
            return;
        };
        let target = match setting {
            Setting::Language => MenuTarget::SettingsLanguage,
            Setting::OpenFolder => MenuTarget::OpenFolderMode,
            Setting::BodyFont => MenuTarget::BodyFont,
            Setting::CodeFont => MenuTarget::CodeFont,
            Setting::LineHeight => MenuTarget::LineHeight,
            Setting::LetterSpacing => MenuTarget::LetterSpacing,
            Setting::ContentWidth => MenuTarget::ContentWidth,
            Setting::ParagraphSpacing => MenuTarget::ParagraphSpacing,
            Setting::RenderWhitespace => MenuTarget::Whitespace,
            Setting::DropFolder => MenuTarget::DropFolder,
            Setting::AutoSave => MenuTarget::AutoSave,
            Setting::TerminalPosition => MenuTarget::TerminalPosition,
            Setting::TerminalTabPosition => MenuTarget::TerminalTabPosition,
            Setting::TerminalOptionAsMeta => MenuTarget::OptionAsMeta,
            Setting::EditorFont | Setting::TerminalFont => MenuTarget::Font(setting),
            Setting::TerminalShell => {
                self.settings.selected = setting;
                return self.open_context_menu(MenuTarget::DefaultShell, menu_below(row.control));
            }
            Setting::Updates => return self.settings_check_updates(),
            _ => return,
        };
        self.settings.selected = setting;
        let (_, y) = menu_below(row.control);
        self.open_context_menu(target, (row.control.right(), y));
    }
}
