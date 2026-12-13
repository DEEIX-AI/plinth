//! Markdown 排版设置数值的解析、回显与自定义提交。

use super::*;

fn round_thousandth(value: f32) -> f32 {
    (value * 1000.0).round() / 1000.0
}

fn format_plain_number(value: f32) -> String {
    let text = format!("{value:.3}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn parse_setting_number(text: &str, suffix: &str) -> Option<f32> {
    let trimmed = text.trim();
    let without_suffix = if !suffix.is_empty()
        && trimmed.len() >= suffix.len()
        && trimmed[trimmed.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
    {
        trimmed[..trimmed.len() - suffix.len()].trim()
    } else {
        trimmed
    };
    without_suffix.parse::<f32>().ok().filter(|v| v.is_finite())
}

impl App {
    /// 返回「外观 › 排版」分组各项配置是否全部处于默认状态（未作任何覆盖）。
    pub(crate) fn typography_is_default(&self) -> bool {
        self.config.markdown_font_size.is_none()
            && self.config.markdown_custom_font_size.is_none()
            && self.config.markdown_line_height.is_none()
            && self.config.markdown_paragraph_spacing.is_none()
            && self
                .config
                .markdown_first_line_indent
                .is_none_or(|v| v == 0)
            && self.config.markdown_letter_spacing.is_none()
            && self.config.markdown_content_width.is_none()
            && self.config.markdown_text_width.is_none()
            && self.config.markdown_text_direction.is_none()
            && self.config.markdown_line_numbers != Some(true)
    }

    /// 将「外观 › 排版」分组中的所有字号、行高、间距、首行缩进、宽度与行号设置恢复默认。
    pub(in crate::app) fn reset_typography_settings(&mut self) {
        if self.typography_is_default() {
            return;
        }
        if matches!(
            &self.settings.editing,
            Some((
                Setting::MarkdownFontSize
                    | Setting::LineHeight
                    | Setting::ParagraphSpacing
                    | Setting::LetterSpacing
                    | Setting::ContentWidth,
                _,
            ))
        ) {
            self.finish_setting_edit();
        }
        self.config.markdown_font_size = None;
        self.config.markdown_custom_font_size = None;
        self.config.markdown_line_height = None;
        self.config.markdown_paragraph_spacing = None;
        self.config.markdown_first_line_indent = None;
        self.config.markdown_letter_spacing = None;
        self.config.markdown_content_width = None;
        self.config.markdown_text_width = None;
        self.config.markdown_text_direction = None;
        self.config.markdown_line_numbers = None;
        self.save_config();
        self.request_redraw();
    }

    /// 返回排版自定义数值输入框开始编辑时显示的初始文本；非排版项返回 `None`。
    pub(super) fn typography_field_text(&self, setting: Setting) -> Option<String> {
        match setting {
            Setting::MarkdownFontSize => Some(format!("{:.0}", self.markdown_base_size())),
            Setting::LineHeight => Some(format_plain_number(self.markdown_line_height())),
            Setting::LetterSpacing => Some(format_plain_number(self.markdown_letter_spacing())),
            Setting::ContentWidth => self
                .config
                .markdown_content_width
                .map(|w| w.to_string())
                .or_else(|| {
                    (self.config.markdown_text_width != Some(plinth_config::TextWidth::Full))
                        .then(|| format!("{:.0}", self.markdown_content_width()))
                }),
            Setting::ParagraphSpacing => Some(format_plain_number(self.markdown_paragraph_gap())),
            _ => None,
        }
    }

    /// 提交正在编辑的排版自定义数值，返回是否已由排版项处理。
    pub(super) fn commit_typography_field(
        &mut self,
        setting: Setting,
        value: Option<&str>,
    ) -> bool {
        match setting {
            Setting::MarkdownFontSize => {
                if let Some(text) = value {
                    if let Some(parsed) = parse_setting_number(text, "px") {
                        let clamped = parsed
                            .clamp(
                                *Config::MARKDOWN_FONT_SIZE_RANGE.start(),
                                *Config::MARKDOWN_FONT_SIZE_RANGE.end(),
                            )
                            .round();
                        self.config.markdown_custom_font_size = None;
                        self.config.markdown_font_size = Some(clamped);
                        self.save_config();
                    }
                } else {
                    self.config.markdown_custom_font_size = None;
                    self.config.markdown_font_size = None;
                    self.save_config();
                }
            }
            Setting::LineHeight => {
                if let Some(text) = value {
                    if let Some(parsed) = parse_setting_number(text, "") {
                        let clamped = round_thousandth(parsed.clamp(
                            *Config::LINE_HEIGHT_RANGE.start(),
                            *Config::LINE_HEIGHT_RANGE.end(),
                        ));
                        self.config.markdown_line_height = Some(clamped);
                        self.save_config();
                    }
                } else {
                    self.config.markdown_line_height = None;
                    self.save_config();
                }
            }
            Setting::LetterSpacing => {
                if let Some(text) = value {
                    if let Some(parsed) = parse_setting_number(text, "em") {
                        let clamped = round_thousandth(parsed.clamp(
                            *Config::LETTER_SPACING_RANGE.start(),
                            *Config::LETTER_SPACING_RANGE.end(),
                        ));
                        self.config.markdown_letter_spacing = Some(clamped);
                        self.save_config();
                    }
                } else {
                    self.config.markdown_letter_spacing = None;
                    self.save_config();
                }
            }
            Setting::ContentWidth => {
                if let Some(text) = value {
                    if let Some(parsed) = parse_setting_number(text, "px") {
                        let clamped = parsed
                            .clamp(
                                *Config::CONTENT_WIDTH_RANGE.start(),
                                *Config::CONTENT_WIDTH_RANGE.end(),
                            )
                            .round() as u16;
                        self.config.markdown_content_width = Some(clamped);
                        self.config.markdown_text_width = None;
                        self.save_config();
                    }
                } else {
                    self.config.markdown_content_width = None;
                    self.config.markdown_text_width = None;
                    self.save_config();
                }
            }
            Setting::ParagraphSpacing => {
                if let Some(text) = value {
                    if let Some(parsed) = parse_setting_number(text, "em") {
                        let clamped = round_thousandth(parsed.clamp(
                            *Config::PARAGRAPH_SPACING_RANGE.start(),
                            *Config::PARAGRAPH_SPACING_RANGE.end(),
                        ));
                        self.config.markdown_paragraph_spacing = Some(clamped);
                        self.save_config();
                    }
                } else {
                    self.config.markdown_paragraph_spacing = None;
                    self.save_config();
                }
            }
            _ => return false,
        }
        self.finish_setting_edit();
        true
    }
}
