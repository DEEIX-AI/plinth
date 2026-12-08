//! 设置面板与配置文件的持久化写回。

use std::path::PathBuf;

use plinth_config::{Config, ThemeChoice};
use plinth_i18n::t;

use super::{Setting, ZOOM_STEPS, step};
use crate::app::{App, CODE_FONT, NoticeKind};
use crate::theme::ViewFonts;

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
        if setting == Setting::TypingSoundVolume {
            let vol = self
                .config
                .typing_sound_volume
                .unwrap_or(Config::TYPING_SOUND_VOLUME_DEFAULT);
            return (format!("{vol}%"), vol <= 10, vol >= 100);
        }
        let (value, range) = match setting {
            Setting::MarkdownFontSize => (
                self.config
                    .markdown_font_size
                    .unwrap_or(Config::MARKDOWN_FONT_SIZE),
                Config::MARKDOWN_FONT_SIZE_RANGE,
            ),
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

    /// 对字号、Tab 宽度这类数值设置加一（`up` 为 `true`）或减一，并写回配置。
    pub(in crate::app) fn settings_adjust(&mut self, setting: Setting, up: bool) {
        match setting {
            Setting::UiZoom => return self.step_zoom(Some(up)),
            Setting::MarkdownFontSize => {
                let current = self
                    .config
                    .markdown_font_size
                    .unwrap_or(Config::MARKDOWN_FONT_SIZE);
                self.config.markdown_font_size =
                    Some(step(current, up, Config::MARKDOWN_FONT_SIZE_RANGE));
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
            Setting::TypingSoundVolume => {
                let current = self
                    .config
                    .typing_sound_volume
                    .unwrap_or(Config::TYPING_SOUND_VOLUME_DEFAULT);
                let next = if up {
                    current.saturating_add(10).min(100)
                } else {
                    current.saturating_sub(10).max(10)
                };
                self.config.typing_sound_volume = Some(next);
                self.sync_typing_sound_config();
                if self.config.typing_sound == Some(true) {
                    self.preview_typing_sound();
                }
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
            self.settings.mode_slide = self
                .clock(crate::app::animation::VIEW_SLIDE)
                .map(|clock| (self.theme_choice, clock));
        }
        self.config.theme = Some(choice);
        self.apply_theme(choice);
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

    /// 设置 Markdown 预览正文的最大宽度，并写回配置。
    pub(in crate::app) fn set_text_width(&mut self, width: plinth_config::TextWidth) {
        self.config.markdown_content_width = None;
        self.config.markdown_text_width = Some(width);
        self.save_config();
        self.request_redraw();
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
