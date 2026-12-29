//! 设置面板与配置文件的持久化写回。

use std::path::PathBuf;

use plinth_config::{Config, ThemeChoice};
use plinth_i18n::t;

use super::Setting;
use super::fields::{ZOOM_STEPS, step};
use crate::app::SettingsDrag;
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
            let v = self.markdown_base_size().clamp(12.0, 24.0);
            return (format!("{v:.0} px"), v <= 12.0, v >= 24.0);
        }
        if setting == Setting::BodyFontWeight {
            let min = if self.body_supports_light() { 350 } else { 400 };
            let v = self.markdown_body_weight().unwrap_or(400);
            return (format!("{v}"), v <= min, v >= 450);
        }
        if setting == Setting::LineHeight {
            let v = self.markdown_line_height().clamp(1.35, 2.15);
            return (
                format_stepper_decimal(v, 2),
                v <= 1.35 + 1e-4,
                v >= 2.15 - 1e-4,
            );
        }
        if setting == Setting::ParagraphSpacing {
            let v = self.markdown_paragraph_gap().clamp(0.0, 2.0);
            return (
                format!("{} em", format_stepper_decimal(v, 2)),
                v <= 1e-4,
                v >= 2.0 - 1e-4,
            );
        }
        if setting == Setting::LetterSpacing {
            let v = self.markdown_letter_spacing().clamp(-0.03, 0.06);
            return (
                format!("{} em", format_stepper_decimal(v, 3)),
                v <= -0.03 + 1e-4,
                v >= 0.06 - 1e-4,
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
                let next = step(current, up, 12.0..=24.0).round();
                self.config.markdown_custom_font_size = None;
                self.config.markdown_font_size = Some(next);
            }
            Setting::BodyFontWeight => {
                let min = if self.body_supports_light() { 350 } else { 400 };
                let current = self.markdown_body_weight().unwrap_or(400);
                let next = if up {
                    (current + 50).min(450)
                } else {
                    current.saturating_sub(50).max(min)
                };
                self.config.markdown_font_weight = (next != 400).then_some(next);
            }
            Setting::LineHeight => {
                let current = self.markdown_line_height();
                let delta = if up { 0.05 } else { -0.05 };
                let next = ((current + delta) * 100.0).round() / 100.0;
                self.config.markdown_line_height = Some(next.clamp(1.35, 2.15));
            }
            Setting::ParagraphSpacing => {
                let current = self.markdown_paragraph_gap();
                let delta = if up { 0.1 } else { -0.1 };
                let next = ((current + delta) * 100.0).round() / 100.0;
                self.config.markdown_paragraph_spacing = Some(next.clamp(0.0, 2.0));
            }
            Setting::LetterSpacing => {
                let current = self.markdown_letter_spacing();
                let delta = if up { 0.005 } else { -0.005 };
                let next = ((current + delta) * 1000.0).round() / 1000.0;
                self.config.markdown_letter_spacing = Some(next.clamp(-0.03, 0.06));
            }
            Setting::FirstLineIndent => {
                self.config.markdown_first_line_indent = up.then_some(2);
            }
            Setting::ContentWidth => {
                let current = self.segmented_index(Setting::ContentWidth);
                let next = if up {
                    (current + 1).min(3)
                } else {
                    current.saturating_sub(1)
                };
                self.config.markdown_content_width = None;
                self.config.markdown_text_width = Some(plinth_config::TextWidth::ALL[next]);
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

    pub(crate) fn slider_value(&self, setting: Setting) -> f32 {
        match setting {
            Setting::MarkdownFontSize => self.markdown_base_size(),
            Setting::BodyFontWeight => self.markdown_body_weight().unwrap_or(400) as f32,
            Setting::LineHeight => self.markdown_line_height(),
            Setting::ParagraphSpacing => self.markdown_paragraph_gap(),
            Setting::FirstLineIndent => self.markdown_first_line_indent() as f32,
            Setting::LetterSpacing => self.markdown_letter_spacing(),
            Setting::ContentWidth => self.segmented_index(Setting::ContentWidth) as f32,
            _ => 0.0,
        }
    }

    pub(crate) fn slider_label(&self, setting: Setting) -> String {
        if setting == Setting::FirstLineIndent {
            crate::layout::first_line_indent_label(self.markdown_first_line_indent())
        } else if setting == Setting::ContentWidth {
            if let Some(px) = self.config.markdown_content_width {
                format!("{px} px")
            } else {
                Setting::ContentWidth
                    .segmented_labels()
                    .and_then(|labels| labels.get(self.segmented_index(Setting::ContentWidth)))
                    .map_or_else(String::new, |label| label().to_owned())
            }
        } else {
            self.setting_value(setting).0
        }
    }

    /// 拖动滑杆时仅更新内存配置并递增 `config_rev` 触发实时重排，避免拖拽中频繁落盘。
    pub(in crate::app) fn apply_slider_preview(&mut self, setting: Setting, value: f32) -> bool {
        if (value - self.slider_value(setting)).abs() < 1e-4 {
            return false;
        }
        match setting {
            Setting::MarkdownFontSize => {
                self.config.markdown_custom_font_size = None;
                self.config.markdown_font_size = Some(value.round());
            }
            Setting::BodyFontWeight => {
                let min = if self.body_supports_light() { 350 } else { 400 };
                let w = ((value / 50.0).round() * 50.0) as u16;
                let w = w.clamp(min, 450);
                self.config.markdown_font_weight = (w != 400).then_some(w);
            }
            Setting::LineHeight => self.config.markdown_line_height = Some(value),
            Setting::ParagraphSpacing => self.config.markdown_paragraph_spacing = Some(value),
            Setting::FirstLineIndent => {
                let chars = value.round().clamp(0.0, 4.0) as u8;
                self.config.markdown_first_line_indent = (chars > 0).then_some(chars);
            }
            Setting::LetterSpacing => self.config.markdown_letter_spacing = Some(value),
            Setting::ContentWidth => {
                let idx = value.round().clamp(0.0, 3.0) as usize;
                self.config.markdown_content_width = None;
                self.config.markdown_text_width = Some(plinth_config::TextWidth::ALL[idx]);
            }
            _ => return false,
        }
        self.store.config_rev += 1;
        self.settings.snapshots.invalidate_scroll();
        self.request_redraw();
        true
    }

    pub(in crate::app) fn drag_setting_slider(
        &mut self,
        setting: Setting,
        track: plinth_render::Rect,
        x: f32,
    ) {
        let Some(spec) = setting.slider_spec_for(self.body_supports_light()) else {
            return;
        };
        let fraction = ((x - track.x) / track.w).clamp(0.0, 1.0);
        let snapped = spec.snap(fraction);
        let prev_dirty = matches!(
            self.pointer.drag,
            crate::app::Drag::Settings(SettingsDrag::Slider {
                setting: s,
                dirty: true,
                ..
            }) if s == setting
        );
        let changed = self.apply_slider_preview(setting, snapped);
        self.pointer.drag = crate::app::Drag::Settings(SettingsDrag::Slider {
            setting,
            track,
            dirty: prev_dirty || changed,
        });
    }

    /// 切换主题并记住选择。
    pub(in crate::app) fn set_theme_choice(&mut self, choice: ThemeChoice) {
        if !self
            .settings
            .theme_mixer
            .recipe
            .as_ref()
            .is_some_and(|r| r.draft.is_adaptive())
        {
            self.clear_theme_preview();
        }
        if choice != self.theme.choice {
            let prev = THEME_CHOICES
                .iter()
                .position(|(c, _)| *c == self.theme.choice)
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
        self.settings.snapshots.invalidate_all();
        self.save_config();
        self.request_redraw();
    }

    pub(in crate::app) fn set_tree_menu_style(&mut self, choice: plinth_config::TreeMenuStyle) {
        self.config.ui_tree_menu_style = Some(choice);
        self.save_config();
        self.request_redraw();
    }

    pub(in crate::app) fn set_tree_double_click(&mut self, choice: plinth_config::TreeDoubleClick) {
        self.config.ui_tree_double_click = Some(choice);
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
        self.try_save_config();
    }

    pub(in crate::app) fn try_save_config(&mut self) -> bool {
        self.check_image_upload_permission();
        self.store.config_rev += 1;
        // 开关、数值等直接变更立即使设置卡片下方的背景快照失效，避免主区未跟着重绘。
        self.settings.snapshots.invalidate_scroll();
        self.write_config()
    }

    /// 把配置写入配置文件。
    fn write_config(&mut self) -> bool {
        let Some(path) = &self.store.config_path else {
            return true;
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
                true
            }
            Err(e) => {
                self.notify(
                    NoticeKind::Error,
                    t!("settings-config-write-failed", error = e.to_string()),
                );
                false
            }
        }
    }

    /// 当外部工具或用户直接修改全局 `config.json` 时，启动目录监听器以便即时热重载。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn ensure_config_watcher(&mut self) {
        if self.store.config_watcher.is_some() {
            return;
        }
        let Some(config_path) = self.store.config_path.clone() else {
            return;
        };
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let Some(parent) = config_path.parent().map(std::path::Path::to_path_buf) else {
            return;
        };
        if plinth_backend::fs::create_dir_all(&parent).is_err() {
            return;
        }
        self.store.config_watcher = watch_config_file(parent, config_path, proxy);
    }

    /// 从磁盘重新读取全局 `config.json`；若相对上次读/写确有变化，则即时采纳并同步到其他窗口。
    #[cfg(any(not(target_arch = "wasm32"), test))]
    pub(in crate::app) fn reload_external_config(&mut self) {
        let Some(path) = self.store.config_path.clone() else {
            return;
        };
        let (loaded, problems) = Config::load_from(&path);
        if loaded == self.store.saved_config && loaded == self.config {
            return;
        }
        self.store.saved_config = loaded.clone();
        self.adopt_config(loaded);
        self.store.config_rev += 1;
        if let Some(first) = problems.first() {
            self.notify(NoticeKind::Warning, first);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn watch_config_file(
    parent: PathBuf,
    config_path: PathBuf,
    proxy: crate::plinth::WindowProxy,
) -> Option<notify::RecommendedWatcher> {
    use notify::{Event, RecursiveMode, Watcher};
    use std::{sync::mpsc, time::Duration};

    let target_name = config_path.file_name().map(|n| n.to_os_string());
    let (send, receive) = mpsc::sync_channel(1);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        let matches = match event {
            Err(_) => true,
            Ok(ev) => {
                !ev.kind.is_access()
                    && (ev.paths.is_empty()
                        || ev.paths.iter().any(|p| {
                            p == &config_path
                                || (target_name.is_some()
                                    && p.file_name() == target_name.as_deref())
                        }))
            }
        };
        if matches {
            let _ = send.try_send(());
        }
    })
    .ok()?;
    watcher.watch(&parent, RecursiveMode::NonRecursive).ok()?;
    std::thread::Builder::new()
        .name("plinth-config-watch".to_owned())
        .spawn(move || {
            while receive.recv().is_ok() {
                while receive.recv_timeout(Duration::from_millis(150)).is_ok() {}
                if proxy
                    .send_event(crate::app::SettingsEvent::ConfigFileChanged.into())
                    .is_err()
                {
                    break;
                }
            }
        })
        .ok()?;
    Some(watcher)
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
    /// 全局 `config.json` 文件监视器（接收外部 Agent / 文本编辑器的热重载修改）。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) config_watcher: Option<notify::RecommendedWatcher>,
}

#[cfg(test)]
mod tests {
    #[test]
    fn reload_external_config_adopts_changes_without_self_loop() {
        let dir = std::env::temp_dir().join(format!(
            "plinth-config-reload-{}-{}",
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.json");
        std::fs::write(&cfg_path, "{}\n").unwrap();

        let mut app = crate::app::snapshot::blank_app(false);
        app.store.config_path = Some(cfg_path.clone());
        let initial_rev = app.store.config_rev;

        // No-op when file matches saved_config
        app.reload_external_config();
        assert_eq!(app.store.config_rev, initial_rev);

        // External edit sets firstLineIndent = 4
        std::fs::write(&cfg_path, r#"{"markdown": {"firstLineIndent": 4}}"#).unwrap();
        app.reload_external_config();
        assert_eq!(app.config.markdown_first_line_indent, Some(4));
        assert_eq!(app.store.saved_config.markdown_first_line_indent, Some(4));
        assert_eq!(app.store.config_rev, initial_rev + 1);

        // Calling again with same disk content is a no-op
        app.reload_external_config();
        assert_eq!(app.store.config_rev, initial_rev + 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
