//! 文件操作只在示例字符串中执行。路径均为虚拟路径，不访问当前工作区。
use super::Setting;
use plinth_config::{Config, DropFileAction, ImagePathStyle, LinkUpdatePolicy};
use plinth_editor::paste;
use plinth_i18n::t;
use std::path::Path;

#[derive(Debug)]
pub(crate) enum FileSample {
    Compact,
    Extensions([String; 3]),
    Rename {
        before: String,
        after: String,
        link: String,
        updated: String,
        policy: LinkUpdatePolicy,
    },
    Drop {
        action: DropFileAction,
        link: String,
    },
    Attachment {
        context: &'static str,
        input: &'static str,
        output: String,
        setting: Setting,
    },
}

impl FileSample {
    pub fn asks(&self) -> bool {
        matches!(
            self,
            Self::Drop {
                action: DropFileAction::Ask,
                ..
            } | Self::Rename {
                policy: LinkUpdatePolicy::Ask,
                ..
            }
        )
    }

    pub fn stages(&self) -> &'static [u64] {
        match self {
            // 询问模式会自动按下主按钮，再展示确认后的结果。
            _ if self.asks() => &[0, 580, 1200, 1800, 2450, 2640],
            Self::Rename { .. } => &[0, 580, 1200, 1800],
            Self::Compact | Self::Drop { .. } => &[0, 580, 1200],
            _ => &[0, 1200],
        }
    }

    pub fn new(setting: Setting, config: &Config) -> Self {
        match setting {
            Setting::CompactFolders => Self::Compact,
            Setting::HideMarkdownExt => Self::Extensions([
                format!("{}.md", t!("settings-demo-tree-note")),
                format!("{}.md", t!("settings-demo-tree-child")),
                format!("{}.pdf", t!("settings-demo-tree-map")),
            ]),
            Setting::AutoUpdateLinksOnRename => {
                let root = Path::new("notes");
                let before = format!("{}.md", t!("settings-demo-rename"));
                let after = format!("{}.md", t!("settings-demo-rename-to"));
                let link = format!("[[{}]]", t!("settings-demo-rename"));
                let updated = plinth_preview::relocate::rewrite_relocated_note_text(
                    &link,
                    root,
                    &root.join("Trip.md"),
                    &root.join(&before),
                    &root.join(&after),
                    true,
                    false,
                )
                .map_or_else(|| link.clone(), |(text, _)| text);
                Self::Rename {
                    before,
                    after,
                    link,
                    updated,
                    policy: config.auto_update_links_on_rename.unwrap_or_default(),
                }
            }
            Setting::MarkdownDropFileAction => Self::Drop {
                action: config.markdown_drop_file_action.unwrap_or_default(),
                link: paste::markdown_links(None, None, &["list.md".into()]).text,
            },
            _ => {
                let doc = Path::new("Trip.md");
                let (context, input, output) = match setting {
                    Setting::ImageFolder => {
                        let template = "assets/${filename}";
                        let folder = paste::image_folder(doc, Some(template));
                        ("Trip.md", template, folder.to_string_lossy().into_owned())
                    }
                    Setting::ImageName => {
                        let template = "${filename}-${date}";
                        let name =
                            paste::image_name(doc, Some(template), || "20260501-080000".into());
                        ("Trip.md", template, name)
                    }
                    Setting::ImageRelativePath => {
                        // 对虚拟绝对路径直接保留前缀，避免查询系统的真实路径和符号链接。
                        let absolute = if cfg!(windows) {
                            "C:/notes/img/bay.png"
                        } else {
                            "/notes/img/bay.png"
                        };
                        let target = match config.markdown_image_path_style.unwrap_or_default() {
                            ImagePathStyle::Absolute => absolute.to_owned(),
                            style => {
                                paste::format_link_path(None, None, Path::new("img/bay.png"), style)
                            }
                        };
                        let note = if cfg!(windows) {
                            "C:/notes/Trip.md"
                        } else {
                            "/notes/Trip.md"
                        };
                        (note, absolute, format!("![bay]({target})"))
                    }
                    Setting::ImageEscapeUrl => {
                        let file = "bay 1#2.png";
                        let link = paste::markdown_links_with_options(
                            None,
                            None,
                            &[file.into()],
                            ImagePathStyle::Relative,
                            true,
                        );
                        ("Trip.md", file, link.text)
                    }
                    _ => unreachable!("unknown file preview"),
                };
                Self::Attachment {
                    context,
                    input,
                    output,
                    setting,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::preview::strip_markdown_ext;

    #[test]
    fn writing_preview_resolves_only_sample_names_and_links() {
        let mut config = Config::default();
        let FileSample::Rename { after, updated, .. } =
            FileSample::new(Setting::AutoUpdateLinksOnRename, &config)
        else {
            unreachable!()
        };
        assert_eq!(updated, format!("[[{}]]", strip_markdown_ext(&after)));
        let output = |setting, config: &Config| {
            let FileSample::Attachment { output, .. } = FileSample::new(setting, config) else {
                unreachable!()
            };
            output
        };
        assert_eq!(
            output(Setting::ImageEscapeUrl, &config),
            "![bay 1#2](bay%201%232.png)"
        );
        assert_eq!(
            output(Setting::ImageName, &config),
            "Trip-20260501-080000.png"
        );
        config.markdown_image_path_style = Some(ImagePathStyle::DotSlash);
        assert_eq!(
            output(Setting::ImageRelativePath, &config),
            "![bay](./img/bay.png)"
        );
    }
}
