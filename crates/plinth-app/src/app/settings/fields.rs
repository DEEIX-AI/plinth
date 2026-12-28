//! 设置页文本/字体输入框编辑、字体校验提交及字号/缩放步进控制。

use std::ops::RangeInclusive;

use super::*;

/// 返回字体设置值 `value` 不能用的原因；未设置或能用时返回 `None`。
pub(super) fn font_error(value: &Option<String>) -> Option<String> {
    let (spec, name, error) = unusable_font(value)?;
    let name = name.as_str();
    Some(match (error, spec) {
        (FontError::NotFound, FontSpec::Name(_)) => t!("settings-font-not-installed", name = name),
        (FontError::NotFound, FontSpec::Path(_)) => t!("settings-font-file-not-found", name = name),
        (FontError::Unsupported, _) => t!("settings-font-unsupported", name = name),
    })
}

/// 界面缩放的档位（百分比）：快捷键依次经过。
///
/// 100% 附近每档 10%，便于微调；更大的倍数每档 25%，较少几次即可放大到上限。
pub(crate) const ZOOM_STEPS: [u16; 9] = [70, 80, 90, 100, 110, 125, 150, 175, 200];

/// 快捷键或滚轮调整字号时的目标视图。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum FontSizeTarget {
    /// 源码编辑区（Markdown 源码模式、普通代码与纯文本文件）。
    Editor,
    /// Markdown 实时排版 / 预览正文。
    Markdown,
    /// 终端面板。
    Terminal,
}

/// 把 `value` 加 1（`up` 为 `true`）或减 1，结果限制在 `range` 之内。
pub(super) fn step(value: f32, up: bool, range: RangeInclusive<f32>) -> f32 {
    let next = if up { value + 1.0 } else { value - 1.0 };
    next.clamp(*range.start(), *range.end())
}

impl App {
    /// 开始编辑字体名、数字或命令：输入框中是当前的设置并全选，直接键入即替换。
    pub(in crate::app) fn settings_start_editing(&mut self, setting: Setting) {
        if matches!(&self.settings.editing, Some((s, _)) if *s == setting) {
            self.focus = Focus::Setting;
            return;
        }

        self.settings_leave_field();

        let current = match setting {
            Setting::MarkdownFontSize
            | Setting::LineHeight
            | Setting::LetterSpacing
            | Setting::ContentWidth
            | Setting::ParagraphSpacing => self.typography_field_text(setting),
            Setting::EditorSize => Some(format!(
                "{:.0}",
                self.config.editor_size.unwrap_or(CODE_FONT)
            )),
            Setting::TerminalSize => Some(format!(
                "{:.0}",
                crate::theme::ViewFonts::of(&self.config).terminal
            )),
            Setting::TabWidth => Some(format!(
                "{}",
                self.config.tab_width.unwrap_or(self.editor.tab_width)
            )),
            Setting::TerminalShell => self.config.terminal_shell.clone(),
            Setting::NetworkProxy => self.config.network_proxy.clone(),
            #[cfg(feature = "experimental-modules")]
            setting if setting.is_sync_form_input() && !self.sync_form_can_edit() => return,
            Setting::ExportSubpageName => self.export_subpage_field_raw(),
            #[cfg(feature = "experimental-modules")]
            Setting::SyncFormRemoteUrl
            | Setting::SyncFormBucketOrRepo
            | Setting::SyncFormPrefixOrBranch
            | Setting::SyncFormRegion => self.sync_subpage_field_raw(setting),
            Setting::ImageFolder => Some(self.image_folder_input().to_owned()),
            Setting::ImageHost(field) => Some(self.host_value(field)),
            s if s.is_image_upload_port() => self.host_port().map(|port| port.to_string()),
            Setting::ImageName => self.effective_image_name().map(str::to_owned),
            Setting::FilesExclude => (!self.config.files_exclude.is_empty())
                .then(|| self.config.files_exclude.join(", ")),
            Setting::FilesCustomFormats => (!self.config.files_custom_formats.is_empty())
                .then(|| self.config.files_custom_formats.join(", ")),
            Setting::TemplatesFolder => self.config.templates_folder.clone(),
            Setting::TemplateDateFormat => self.config.template_date_format.clone(),
            Setting::TemplateTimeFormat => self.config.template_time_format.clone(),
            Setting::SpellCheckDictionary => self
                .config
                .markdown_spell_check_dictionary
                .as_ref()
                .filter(|v| !v.is_empty())
                .map(|v| v.join(", ")),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::Desktop(crate::layout::DesktopSetting::ExportPandocPath) => {
                self.config.export_pandoc_path.clone()
            }
            _ => self.font_setting(setting).clone(),
        };
        let mut field = TextField::default();
        field.set_text(current.as_deref().unwrap_or(""));
        field.select_all();

        self.settings.selected = setting;
        self.settings.editing = Some((setting, field));
        self.settings.editing_original = current;
        self.settings.error = None;
        self.focus = Focus::Setting;
        self.reset_blink();
        self.request_redraw();
    }

    /// 返回 `page` 上需要校验的字体项 `(来源设置, 报错归属设置, 当前配置值)`。
    pub(super) fn page_font_entries(
        &self,
        page: SettingsPage,
    ) -> Vec<(Setting, Setting, Option<String>)> {
        use crate::layout::QuickFont;
        if page == SettingsPage::Appearance {
            return QuickFont::ALL
                .into_iter()
                .map(|slot| (Setting::QuickFont(slot), Setting::QuickFont(slot)))
                .chain([
                    (Setting::UiFont, Setting::QuickFont(QuickFont::UiLatin)),
                    (Setting::BodyFont, Setting::QuickFont(QuickFont::BodyLatin)),
                    (Setting::CodeFont, Setting::QuickFont(QuickFont::CodeLatin)),
                ])
                .map(|(source, display)| (source, display, self.font_value(source).clone()))
                .collect();
        }
        [Setting::TerminalFont]
            .into_iter()
            .filter(|setting| setting.page() == Some(page))
            .map(|setting| (setting, setting, self.font_value(setting).clone()))
            .collect()
    }

    /// 返回 `page` 上配置了但用不了的字体，以及原因；没有时返回 `None`。
    ///
    /// 这样的字体在启动时已改用默认字体，但设置中仍是原来的名字，因此在该行写明原因。
    pub(super) fn broken_font(&self, page: SettingsPage) -> Option<(Setting, String)> {
        self.page_font_entries(page)
            .into_iter()
            .find_map(|(_, display, value)| font_error(&value).map(|error| (display, error)))
    }

    /// 字体设置项 `setting` 在配置中的值：以逗号分隔的字体列表，未设置时为 `None`。
    pub(in crate::app) fn font_value(&self, setting: Setting) -> &Option<String> {
        use crate::layout::QuickFont::*;
        match setting {
            Setting::QuickFont(UiLatin) => &self.config.ui_latin_font,
            Setting::QuickFont(UiCjk) => &self.config.ui_cjk_font,
            Setting::QuickFont(BodyLatin) => &self.config.markdown_latin_font,
            Setting::QuickFont(BodyCjk) => &self.config.markdown_cjk_font,
            Setting::QuickFont(CodeLatin) => &self.config.editor_latin_font,
            Setting::QuickFont(CodeCjk) => &self.config.editor_cjk_font,
            Setting::UiFont => &self.config.ui_font,
            Setting::BodyFont => &self.config.markdown_body_font,
            Setting::HeadingFont => &self.config.markdown_heading_font,
            Setting::TerminalFont => &self.config.terminal_font,
            _ => &self.config.editor_font,
        }
    }

    pub(super) fn font_setting(&mut self, setting: Setting) -> &mut Option<String> {
        use crate::layout::QuickFont::*;
        match setting {
            Setting::QuickFont(UiLatin) => &mut self.config.ui_latin_font,
            Setting::QuickFont(UiCjk) => &mut self.config.ui_cjk_font,
            Setting::QuickFont(BodyLatin) => &mut self.config.markdown_latin_font,
            Setting::QuickFont(BodyCjk) => &mut self.config.markdown_cjk_font,
            Setting::QuickFont(CodeLatin) => &mut self.config.editor_latin_font,
            Setting::QuickFont(CodeCjk) => &mut self.config.editor_cjk_font,
            Setting::UiFont => &mut self.config.ui_font,
            Setting::BodyFont => &mut self.config.markdown_body_font,
            Setting::HeadingFont => &mut self.config.markdown_heading_font,
            Setting::TerminalFont => &mut self.config.terminal_font,
            _ => &mut self.config.editor_font,
        }
    }

    /// 离开正在编辑的输入框：先提交；字体名不对时放弃本次输入，字体设置退回开始编辑前的值，
    /// 出错原因仍显示在该行。
    ///
    /// 换页、点击其他控件、按 `Tab` 时调用，不会因为名字不对而把用户困在输入框中；只有按 `↩`
    /// 提交时，名字不对才停留在输入框里。
    pub(in crate::app) fn settings_leave_field(&mut self) {
        if self.settings.editing.is_none() {
            return;
        }
        self.settings_commit_field();
        let error = self.settings.error.take();
        self.settings_cancel_field();
        self.settings.error = error.map(|(setting, message)| {
            // A failed draft can disappear on blur when the saved location has no subfolder.
            if setting == Setting::ImageFolder && !self.image_location().has_path() {
                (Setting::ImageLocation, message)
            } else {
                (setting, message)
            }
        });
    }

    /// 键入时只更新配置中的值，不改变正在使用的字体。
    ///
    /// 键入到一半的名字（例如 `Menl`）本来就找不到，每敲一个字符就换一次字体会使界面反复变化。
    /// 回车提交时才真正换字体。
    pub(in crate::app) fn settings_live_font(&mut self) {
        let Some((setting, field)) = self.settings.editing.as_ref() else {
            return;
        };

        let setting = *setting;
        if setting.control() != SettingControl::Font {
            return;
        }
        let text = field.text().trim().to_owned();
        *self.font_setting(setting) = (!text.is_empty()).then_some(text);
        self.settings.error = None;
    }

    /// 放弃编辑：字体设置退回开始编辑前的值（键入过程中配置已被改为中间状态）。
    ///
    /// 格式化命令在键入时不改配置，因此不需要退回。
    pub(in crate::app) fn settings_cancel_field(&mut self) {
        let Some((setting, _)) = self.settings.editing.take() else {
            return;
        };

        self.settings.image_location_edit = None;
        if setting == Setting::ImageFolder && !self.show_image_folder() {
            self.settings.selected = self.image_location_row();
        }
        let original = self.settings.editing_original.take();
        if setting.control() == SettingControl::Font {
            *self.font_setting(setting) = original;
        }
        self.settings.error = None;

        if self.focus == Focus::Setting {
            self.focus = Focus::Settings;
        }

        self.request_redraw();
    }

    /// 提交正在编辑的字体名、数字或命令。
    pub(in crate::app) fn settings_commit_field(&mut self) {
        let Some((setting, field)) = self.settings.editing.as_ref() else {
            return;
        };
        // Merely focusing a field must preserve legacy spellings and the original file.
        // Changing the location mode can still require a write with identical folder text.
        if matches!(setting, Setting::ImageFolder | Setting::ImageName)
            && self.settings.image_location_edit.is_none()
            && field.text()
                == self
                    .settings
                    .editing_original
                    .as_deref()
                    .unwrap_or_default()
        {
            self.finish_setting_edit();
            return;
        }
        let (setting, text) = (*setting, field.text().trim().to_owned());
        let value = (!text.is_empty()).then_some(text);

        if self.commit_typography_field(setting, value.as_deref()) {
            return;
        }
        match setting {
            Setting::ImageHost(field) => {
                if let Err(message) =
                    self.set_host_value(field, value.as_deref().unwrap_or_default())
                {
                    self.settings.error = Some((setting, message.into()));
                    self.request_redraw();
                    return;
                }
                self.finish_setting_edit();
            }
            s if s.is_image_upload_port() => {
                let port = match value {
                    None => None,
                    Some(s) => {
                        let Some(port) = s.parse::<u16>().ok().filter(|p| *p != 0) else {
                            self.settings.error = Some((
                                setting,
                                t!("config-image-upload-port-invalid", name = setting.label()),
                            ));
                            self.request_redraw();
                            return;
                        };
                        Some(port)
                    }
                };
                if let Err(message) = self.save_host_port(port) {
                    self.settings.error = Some((setting, message.into()));
                    self.request_redraw();
                    return;
                }
                self.finish_setting_edit();
                self.save_config();
            }
            Setting::ImageFolder | Setting::ImageName => {
                if let Err(message) = self.commit_image_field(setting, value) {
                    self.settings.error = Some((setting, message));
                    self.request_redraw();
                    return;
                }
                self.finish_setting_edit();
            }
            Setting::FilesExclude => {
                self.config.files_exclude = value
                    .map(|raw| {
                        raw.split(',')
                            .map(|s| s.trim().to_owned())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                self.apply_file_filters();
                self.finish_setting_edit();
                self.save_config();
            }
            Setting::FilesCustomFormats => {
                let mut exts: Vec<String> = value
                    .map(|raw| {
                        raw.split(|c: char| c == ',' || c == '，' || c.is_whitespace())
                            .map(plinth_editor::normalize_ext)
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                exts.sort_unstable();
                exts.dedup();
                self.config.files_custom_formats = exts;
                self.apply_file_filters();
                self.finish_setting_edit();
                self.save_config();
            }
            Setting::TemplatesFolder => {
                let normalized = match value.as_deref() {
                    Some(raw) => {
                        match crate::app::workspace::templates::validate_templates_folder(raw) {
                            Ok(opt) => opt.map(|p| p.to_string_lossy().replace('\\', "/")),
                            Err(err) => {
                                self.settings.error = Some((setting, err.message().to_owned()));
                                self.request_redraw();
                                return;
                            }
                        }
                    }
                    None => None,
                };
                self.config.templates_folder = normalized;
                self.finish_setting_edit();
                self.save_config();
            }
            Setting::TemplateDateFormat => {
                self.config.template_date_format = value;
                self.finish_setting_edit();
                self.save_config();
            }
            Setting::TemplateTimeFormat => {
                self.config.template_time_format = value;
                self.finish_setting_edit();
                self.save_config();
            }
            Setting::SpellCheckDictionary => {
                let mut seen = std::collections::HashSet::new();
                let words: Vec<String> = value
                    .as_deref()
                    .unwrap_or("")
                    .split(|c: char| c == ',' || c == '，' || c.is_whitespace())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .filter(|s| seen.insert(s.to_ascii_lowercase()))
                    .map(str::to_owned)
                    .collect();
                let previous = std::mem::replace(
                    &mut self.config.markdown_spell_check_dictionary,
                    (!words.is_empty()).then_some(words),
                );
                self.finish_setting_edit();
                if self.try_save_config() {
                    self.invalidate_spelling();
                } else {
                    self.config.markdown_spell_check_dictionary = previous;
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::Desktop(crate::layout::DesktopSetting::ExportPandocPath) => {
                self.config.export_pandoc_path = value;
                self.finish_setting_edit();
                self.save_config();
            }
            Setting::ExportSubpageName => {
                self.commit_export_subpage_name(value);
            }
            #[cfg(feature = "experimental-modules")]
            Setting::SyncFormRemoteUrl
            | Setting::SyncFormBucketOrRepo
            | Setting::SyncFormPrefixOrBranch
            | Setting::SyncFormRegion => {
                self.commit_sync_subpage_field(setting, value);
            }
            Setting::EditorSize => {
                if let Some(raw) = value
                    && let Ok(parsed) = raw.trim().trim_end_matches("px").trim().parse::<f32>()
                    && parsed.is_finite()
                {
                    self.config.editor_size = Some(
                        parsed
                            .clamp(
                                *Config::EDITOR_SIZE_RANGE.start(),
                                *Config::EDITOR_SIZE_RANGE.end(),
                            )
                            .round(),
                    );
                    self.apply_fonts().ok();
                    self.save_config();
                }
                self.finish_setting_edit();
            }
            Setting::TerminalSize => {
                if let Some(raw) = value
                    && let Ok(parsed) = raw.trim().trim_end_matches("px").trim().parse::<f32>()
                    && parsed.is_finite()
                {
                    self.config.terminal_size = Some(
                        parsed
                            .clamp(
                                *Config::EDITOR_SIZE_RANGE.start(),
                                *Config::EDITOR_SIZE_RANGE.end(),
                            )
                            .round(),
                    );
                    self.apply_font_sizes();
                    self.save_config();
                }
                self.finish_setting_edit();
            }
            Setting::TabWidth => {
                if let Some(raw) = value
                    && let Ok(parsed) = raw.trim().parse::<f32>()
                    && parsed.is_finite()
                {
                    let next = parsed
                        .clamp(
                            *Config::TAB_WIDTH_RANGE.start(),
                            *Config::TAB_WIDTH_RANGE.end(),
                        )
                        .round() as usize;
                    self.config.tab_width = Some(next);
                    self.editor.tab_width = next;
                    self.ensure_caret_visible();
                    self.save_config();
                }
                self.finish_setting_edit();
            }
            Setting::TerminalShell => {
                self.finish_setting_edit();
                self.set_terminal_shell(value);
            }
            Setting::NetworkProxy => match value {
                None => {
                    self.config.network_proxy = None;
                    self.config.system_proxy = None;
                    plinth_editor::proxy::set_proxy_mode(plinth_editor::proxy::ProxyMode::System);
                    self.finish_setting_edit();
                    self.save_config();
                }
                Some(raw) => {
                    if plinth_editor::proxy::validate_custom_proxy(&raw).is_none() {
                        self.settings.error =
                            Some((setting, t!("settings-network-proxy-invalid").to_owned()));
                        self.request_redraw();
                        return;
                    }
                    self.config.network_proxy = Some(raw.clone());
                    plinth_editor::proxy::set_proxy_mode(plinth_editor::proxy::ProxyMode::Custom(
                        raw,
                    ));
                    self.finish_setting_edit();
                    self.save_config();
                }
            },
            _ => self.settings_commit_font(setting, value),
        }
    }

    pub(in crate::app) fn finish_setting_edit(&mut self) {
        self.settings.image_location_edit = None;
        self.settings.editing = None;
        if self.settings.selected == Setting::ImageFolder && !self.show_image_folder() {
            self.settings.selected = self.image_location_row();
        }
        self.settings.editing_original = None;
        self.settings.error = None;
        self.focus = Focus::Settings;
        self.request_redraw();
    }

    /// 提交字体名：立刻换字体并写回配置。
    ///
    /// 名字认不出来就留在输入框里，配置退回原值。
    ///
    /// 清空表示使用平台默认字体，这是允许的：配置中留空即默认，输入框中显示「系统默认」。
    fn settings_commit_font(&mut self, setting: Setting, value: Option<String>) {
        self.bump_font_probe();
        // 无法识别的字体名要在这里拦截：渲染层找不到字体时会静默回退到默认字体，
        // 用户会以为设置已生效，但画面没有变化。
        if let Some(message) = font_error(&value) {
            self.settings.error = Some((setting, message));
            self.request_redraw();
            return;
        }

        let original = self.settings.editing_original.clone();
        *self.font_setting(setting) = value;

        match self.apply_fonts() {
            Ok(()) => {
                self.settings.editing = None;
                self.settings.editing_original = None;
                self.settings.error = None;
                self.focus = Focus::Settings;
                self.save_config();
            }
            Err(message) => {
                // 无法应用时退回原值，配置中不保留无法使用的字体。
                *self.font_setting(setting) = original;
                self.settings.error = Some((setting, message));
            }
        }

        self.request_redraw();
    }

    /// 应用字体菜单中选中的字体；`None` 表示系统默认。
    ///
    /// 字体不能使用时配置保持原值，原因显示在该行。
    pub(in crate::app) fn settings_choose_font(&mut self, setting: Setting, value: Option<String>) {
        self.settings.editing_original = self.font_setting(setting).clone();
        self.settings_commit_font(setting, value);
        self.settings.editing_original = None;
    }

    /// 字体菜单中选中字体 `name`：换掉列表中的第一个字体，其后的后备字体保留（`name` 原在其中
    /// 时从中移去）。
    pub(in crate::app) fn settings_choose_primary_font(&mut self, setting: Setting, name: &str) {
        let current = self.font_value(setting).clone();
        let list = plinth_config::font_list(current.as_deref());
        let rest = list.into_iter().skip(1).filter(|&n| n != name);
        let list: Vec<&str> = std::iter::once(name).chain(rest).collect();
        self.settings_choose_font(setting, Some(list.join(", ")));
    }

    /// 放大或缩小字号（`⌘+` `⌘−` / `Ctrl+` `Ctrl−`），`⌘0` / `Ctrl+0` 还原（`up` 为 `None`）。
    ///
    /// 按当前活跃视图路由：焦点在终端时调整终端字号，在 PDF / 图片 / 仅预览 JSON 时缩放对应
    /// 预览，在 Markdown 实时排版 / 预览（或分栏聚焦右侧预览）时调整正文字号，其余情况调整
    /// 源码字号；互不影响，界面缩放不变。
    pub(in crate::app) fn step_font_size(&mut self, up: Option<bool>) {
        if self.focus.in_terminal() {
            self.step_font_size_in(FontSizeTarget::Terminal, up);
            return;
        }
        // 当前标签是 PDF、图片或仅预览的 JSON 时缩放预览。
        if self.zoom_pdf(up, None) || self.zoom_picture(up, None) || self.step_json_zoom(up) {
            return;
        }
        let target = if self.markdown_live() || self.markdown_focused() {
            FontSizeTarget::Markdown
        } else {
            FontSizeTarget::Editor
        };
        self.step_font_size_in(target, up);
    }

    /// 同 [`Self::step_font_size`]，由 `target` 指定调整源码、Markdown 正文还是终端的字号。
    pub(in crate::app) fn step_font_size_in(&mut self, target: FontSizeTarget, up: Option<bool>) {
        if target == FontSizeTarget::Markdown {
            match up {
                Some(up) => {
                    let current = self.markdown_base_size().round();
                    let next = step(current, up, Config::MARKDOWN_FONT_SIZE_RANGE).round();
                    if next == current {
                        self.flash(t!(
                            "settings-body-font-size-limit",
                            size = format!("{current:.0}")
                        ));
                        return;
                    }
                    self.set_markdown_font_size(Some(next));
                    self.flash(t!("settings-body-font-size", size = format!("{next:.0}")));
                }
                None => {
                    self.set_markdown_font_size(None);
                    let size = format!("{:.0}", self.markdown_base_size().round());
                    self.flash(t!("settings-body-font-size", size = size));
                }
            }
            return;
        }

        let terminal = target == FontSizeTarget::Terminal;
        let pick = |fonts: ViewFonts| if terminal { fonts.terminal } else { fonts.code };
        let current = pick(ViewFonts::of(&self.config));
        let next = up.map(|up| step(current, up, Config::EDITOR_SIZE_RANGE));
        if next == Some(current) {
            let size = format!("{current:.0}");
            self.flash(if terminal {
                t!("settings-terminal-font-size-limit", size = size)
            } else {
                t!("settings-font-size-limit", size = size)
            });
            return;
        }
        if terminal {
            self.config.terminal_size = next;
        } else {
            self.config.editor_size = next;
        }

        let size = format!("{:.0}", pick(ViewFonts::of(&self.config)));
        self.apply_font_sizes();
        self.save_config();
        self.flash(if terminal {
            t!("settings-terminal-font-size", size = size)
        } else {
            t!("settings-font-size", size = size)
        });
    }

    /// 按档位（[`ZOOM_STEPS`]）放大或缩小界面（`up` 为 `true` 时放大），`up` 为 `None` 时还原为
    /// 100%。
    ///
    /// 配置文件中写了档位以外的值时，移到该方向上最近的档位。改动写回配置。
    pub(in crate::app) fn step_zoom(&mut self, up: Option<bool>) {
        let current = self.config.ui_zoom.unwrap_or(100);
        let next = match up {
            Some(true) => ZOOM_STEPS.into_iter().find(|&zoom| zoom > current),
            Some(false) => ZOOM_STEPS.into_iter().rev().find(|&zoom| zoom < current),
            None => Some(100),
        };
        let Some(next) = next else {
            self.flash(t!("settings-zoom-limit", zoom = current.to_string()));
            return;
        };
        self.set_zoom(next);
        self.flash(t!("settings-zoom", zoom = next.to_string()));
    }
}
