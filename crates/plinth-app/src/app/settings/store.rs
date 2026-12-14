//! 设置面板与配置文件的持久化写回。

use std::path::PathBuf;

use plinth_config::{Config, ThemeChoice};
use plinth_i18n::t;

use super::Setting;
use super::fields::{ZOOM_STEPS, step};
use crate::app::{App, CODE_FONT, NoticeKind};
use crate::layout::THEME_CHOICES;
use crate::theme::ViewFonts;

fn format_stepper_decimal(value: f32, max_decimals: usize) -> String {
    let text = format!("{value:.max_decimals$}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

impl App {
    /// 把界面缩放设为 `zoom`（百分比）并写回配置；100% 时从配置中去掉该项。
    pub(in crate::app) fn set_zoom(&mut self, zoom: u16) {
        self.config.ui_zoom = (zoom != 100).then_some(zoom);
        self.apply_zoom();
        self.save_config();
    }

    /// 返回数值设置当前的显示值，以及是否已到范围的下限、上限（到限的一侧按钮变淡）。
    pub(crate) fn setting_value(&self, setting: Setting) -> (String, bool, bool) {
        if setting == Setting::UiZoom {
            let zoom = self.config.ui_zoom.unwrap_or(100);
            return (
                format!("{zoom}%"),
                zoom <= ZOOM_STEPS[0],
                zoom >= ZOOM_STEPS[ZOOM_STEPS.len() - 1],
            );
        }
        if setting == Setting::MarkdownFontSize {
            let v = self.markdown_base_size().clamp(
                *Config::MARKDOWN_FONT_SIZE_RANGE.start(),
                *Config::MARKDOWN_FONT_SIZE_RANGE.end(),
            );
            return (
                format!("{v:.0} px"),
                v <= *Config::MARKDOWN_FONT_SIZE_RANGE.start(),
                v >= *Config::MARKDOWN_FONT_SIZE_RANGE.end(),
            );
        }
        if setting == Setting::LineHeight {
            let v = self.markdown_line_height().clamp(
                *Config::LINE_HEIGHT_RANGE.start(),
                *Config::LINE_HEIGHT_RANGE.end(),
            );
            return (
                format_stepper_decimal(v, 2),
                v <= *Config::LINE_HEIGHT_RANGE.start() + 1e-4,
                v >= *Config::LINE_HEIGHT_RANGE.end() - 1e-4,
            );
        }
        if setting == Setting::ParagraphSpacing {
            let v = self.markdown_paragraph_gap().clamp(
                *Config::PARAGRAPH_SPACING_RANGE.start(),
                *Config::PARAGRAPH_SPACING_RANGE.end(),
            );
            return (
                format!("{} em", format_stepper_decimal(v, 2)),
                v <= *Config::PARAGRAPH_SPACING_RANGE.start() + 1e-4,
                v >= *Config::PARAGRAPH_SPACING_RANGE.end() - 1e-4,
            );
        }
        if setting == Setting::LetterSpacing {
            let v = self.markdown_letter_spacing().clamp(
                *Config::LETTER_SPACING_RANGE.start(),
                *Config::LETTER_SPACING_RANGE.end(),
            );
            return (
                format!("{} em", format_stepper_decimal(v, 2)),
                v <= *Config::LETTER_SPACING_RANGE.start() + 1e-4,
                v >= *Config::LETTER_SPACING_RANGE.end() - 1e-4,
            );
        }
        let (value, range) = match setting {
            Setting::EditorSize => (
                self.config.editor_size.unwrap_or(CODE_FONT),
                Config::EDITOR_SIZE_RANGE,
            ),
            Setting::TerminalSize => (
                ViewFonts::of(&self.config).terminal,
                Config::EDITOR_SIZE_RANGE,
            ),
            Setting::TabWidth => (
                self.config.tab_width.unwrap_or(self.editor.tab_width) as f32,
                Config::TAB_WIDTH_RANGE,
            ),
            _ => return (String::new(), true, true),
        };

        (
            format!("{value:.0}"),
            value <= *range.start(),
            value >= *range.end(),
        )
    }

    /// 对字号、Tab 宽度、正文排版这类数值设置步进加减并写回配置。
    pub(in crate::app) fn settings_adjust(&mut self, setting: Setting, up: bool) {
        match setting {
            Setting::UiZoom => return self.step_zoom(Some(up)),
            Setting::MarkdownFontSize => {
                let current = self.markdown_base_size();
                let next = step(current, up, Config::MARKDOWN_FONT_SIZE_RANGE).round();
                self.config.markdown_custom_font_size = None;
                self.config.markdown_font_size = Some(next);
            }
            Setting::LineHeight => {
                let current = self.markdown_line_height();
                let delta = if up { 0.1 } else { -0.1 };
                let next = ((current + delta) * 100.0).round() / 100.0;
                self.config.markdown_line_height = Some(next.clamp(
                    *Config::LINE_HEIGHT_RANGE.start(),
                    *Config::LINE_HEIGHT_RANGE.end(),
                ));
            }
            Setting::ParagraphSpacing => {
                let current = self.markdown_paragraph_gap();
                let delta = if up { 0.1 } else { -0.1 };
                let next = ((current + delta) * 100.0).round() / 100.0;
                self.config.markdown_paragraph_spacing = Some(next.clamp(
                    *Config::PARAGRAPH_SPACING_RANGE.start(),
                    *Config::PARAGRAPH_SPACING_RANGE.end(),
                ));
            }
            Setting::LetterSpacing => {
                let current = self.markdown_letter_spacing();
                let delta = if up { 0.01 } else { -0.01 };
                let next = ((current + delta) * 1000.0).round() / 1000.0;
                self.config.markdown_letter_spacing = Some(next.clamp(
                    *Config::LETTER_SPACING_RANGE.start(),
                    *Config::LETTER_SPACING_RANGE.end(),
                ));
            }
            Setting::EditorSize => {
                let current = self.config.editor_size.unwrap_or(CODE_FONT);
                self.config.editor_size = Some(step(current, up, Config::EDITOR_SIZE_RANGE));
                self.apply_fonts().ok();
            }
            // 只改字号，无需重新加载字体。
            Setting::TerminalSize => {
                let current = ViewFonts::of(&self.config).terminal;
                self.config.terminal_size = Some(step(current, up, Config::EDITOR_SIZE_RANGE));
                self.apply_font_sizes();
            }
            Setting::TabWidth => {
                let current = self.config.tab_width.unwrap_or(self.editor.tab_width);
                let next = step(current as f32, up, Config::TAB_WIDTH_RANGE) as usize;
                self.config.tab_width = Some(next);
                self.editor.tab_width = next;
                self.ensure_caret_visible();
            }
            _ => return,
        }

        self.save_config();
        self.request_redraw();
    }

    /// 切换主题并记住选择。
    pub(in crate::app) fn set_theme_choice(&mut self, choice: ThemeChoice) {
        self.clear_theme_preview();
        if choice != self.theme_choice {
            let prev = THEME_CHOICES
                .iter()
                .position(|(c, _)| *c == self.theme_choice)
                .unwrap_or(0);
            self.settings.segment_slide = self
                .clock(crate::app::animation::VIEW_SLIDE)
                .map(|clock| (Setting::Theme, prev, clock));
        }
        self.config.theme = Some(choice);
        self.apply_theme(choice);
        self.save_config();
        self.request_redraw();
    }

    pub(in crate::app) fn set_tab_bar_mode(&mut self, choice: plinth_config::TabBarMode) {
        self.config.ui_tab_bar_mode = Some(choice);
        self.config.ui_persistent_tabs = Some(choice == plinth_config::TabBarMode::Always);
        self.save_config();
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn set_tab_style(&mut self, choice: plinth_config::TabStyle) {
        self.config.ui_tab_style = Some(choice);
        self.save_config();
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn set_icon_style(&mut self, choice: plinth_config::IconStyle) {
        self.config.ui_icon_style = Some(choice);
        crate::icons::set_style(choice);
        self.settings.scroll_base = None;
        self.settings.cache = None;
        self.save_config();
        self.request_redraw();
    }

    pub(in crate::app) fn set_tree_menu_style(&mut self, choice: plinth_config::TreeMenuStyle) {
        self.config.ui_tree_menu_style = Some(choice);
        self.save_config();
        self.request_redraw();
    }

    pub(in crate::app) fn set_export_pdf_page_size(&mut self, choice: plinth_config::PdfPageSize) {
        self.config.export_pdf_page_size = Some(choice);
        self.save_config();
        self.request_redraw();
    }

    pub(in crate::app) fn set_export_markdown_front_matter(
        &mut self,
        choice: plinth_config::FrontMatterExport,
    ) {
        self.config.export_markdown_front_matter = Some(choice);
        self.save_config();
        self.request_redraw();
    }

    /// 把配置中修改过的项写回配置文件，再改用文件中的配置，使程序运行期间手动修改的项生效。
    ///
    /// 写入失败时提示原因，不影响继续使用，下次写回时再写入这些项。原文件无法解析或含有注释时，
    /// 先把原文件另存为一个副本再写入（写出的文件不保留注释），并提示副本的位置。版本号
    /// （`config_rev`）加一，应用层据此把新配置发给其他窗口。
    pub(crate) fn save_config(&mut self) {
        self.store.config_rev += 1;
        // 开关、数值等直接变更立即使设置卡片下方的背景快照失效，避免主区未跟着重绘。
        self.settings.scroll_base = None;
        self.write_config();
    }

    /// 把配置写入配置文件。
    fn write_config(&mut self) {
        let Some(path) = &self.store.config_path else {
            return;
        };

        match self.config.save_to(path, &self.store.saved_config) {
            Ok(saved) => {
                if let Some(backup) = saved.backup {
                    let path = backup.path.display().to_string();
                    self.notify(
                        NoticeKind::Warning,
                        if backup.comments {
                            t!("settings-config-comments-backed-up", path = path)
                        } else {
                            t!("settings-config-backed-up", path = path)
                        },
                    );
                }
                self.store.saved_config = saved.config.clone();
                if saved.config != self.config {
                    self.adopt_config(saved.config);
                }
            }
            Err(e) => self.notify(
                NoticeKind::Error,
                t!("settings-config-write-failed", error = e.to_string()),
            ),
        }
    }
}

/// 配置与状态文件的写回：文件的路径、配置文件当前的内容和配置的版本号。
pub(crate) struct Store {
    /// 配置文件当前的内容，即上次读入或写出时的配置。
    ///
    /// 写回时只写入 `config` 中与本字段不同的项，
    /// 因此运行期间在配置文件中手动修改的其他项保持不变。
    pub(crate) saved_config: Config,
    /// 配置写回的文件；`None` 时只修改内存中的配置（测试使用，避免改动用户的配置）。
    pub config_path: Option<PathBuf>,
    /// 状态写回的文件；`None` 时只记录在内存中（测试和性能测量使用，避免改动用户的历史）。
    pub state_path: Option<PathBuf>,
    /// 配置的版本号：本窗口每写入一次配置文件加 1，应用层据此把新配置发给其他窗口。
    pub(crate) config_rev: u64,
}
