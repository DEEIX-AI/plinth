//! 文件操作只在示例字符串中执行。路径均为虚拟路径，不访问当前工作区。
use super::Setting;
use plinth_config::{Config, DropFileAction, ImageInsertAction, ImagePathStyle, LinkUpdatePolicy};
use plinth_editor::paste;
use plinth_i18n::t;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageSource {
    Local(ImageInsertAction),
    Remote,
}

impl ImageSource {
    pub const NOTE: &str = if cfg!(windows) {
        "C:/notes/Trip.md"
    } else {
        "/notes/Trip.md"
    };
    pub const SAVED: &str = if cfg!(windows) {
        "C:/notes/img/bay.png"
    } else {
        "/notes/img/bay.png"
    };

    pub fn path(self) -> &'static str {
        match self {
            Self::Remote => "https://a.test/bay.png",
            // “始终复制”用工作区内、附件目录外的图片，“复制外部”用工作区外的图片。
            Self::Local(ImageInsertAction::CopyAlways) => {
                if cfg!(windows) {
                    "C:/notes/day/bay.png"
                } else {
                    "/notes/day/bay.png"
                }
            }
            Self::Local(_) => {
                if cfg!(windows) {
                    "C:/Pics/bay.png"
                } else {
                    "/Pics/bay.png"
                }
            }
        }
    }

    pub fn destination(self) -> &'static str {
        if self == Self::Local(ImageInsertAction::KeepPath) {
            self.path()
        } else {
            Self::SAVED
        }
    }

    fn saved_target(style: ImagePathStyle) -> String {
        // 虚拟绝对路径不能交给文件系统做规范化。
        if style == ImagePathStyle::Absolute {
            Self::SAVED.to_owned()
        } else {
            paste::format_link_path(None, None, Path::new("img/bay.png"), style)
        }
    }
}

#[derive(Debug)]
pub(crate) enum FileSample {
    Compact(String),
    Image {
        source: ImageSource,
        target: String,
    },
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
        folder: Option<String>,
        setting: Setting,
    },
}

impl FileSample {
    pub const FOLDER: &'static str = "assets/${filename}";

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
            Self::Compact(_) | Self::Drop { .. } => &[0, 580, 1200],
            Self::Image {
                source: ImageSource::Remote,
                ..
            } => &[0, 420, 420 + super::TRAVEL_MS],
            Self::Image { .. } => &[0, 580, 1080, 1660],
            Self::Attachment {
                folder: Some(_), ..
            } => &[0, 900, 1690],
            _ => &[0, 1200],
        }
    }

    pub fn new(setting: Setting, config: &Config) -> Self {
        match setting {
            Setting::ImageInsertAction | Setting::ImageLocalizeRemote => {
                let source = if setting == Setting::ImageLocalizeRemote {
                    ImageSource::Remote
                } else {
                    ImageSource::Local(config.markdown_image_insert_action.unwrap_or_default())
                };
                let target = if source == ImageSource::Local(ImageInsertAction::KeepPath) {
                    // 工作区外的原图即使选择相对路径，也需要保留完整路径。
                    source.path().to_owned()
                } else {
                    ImageSource::saved_target(config.markdown_image_path_style.unwrap_or_default())
                };
                Self::Image { source, target }
            }
            Setting::CompactFolders => {
                Self::Compact(format!("{}.md", t!("settings-demo-tree-note")))
            }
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
                    Setting::ImageName => {
                        let template = "${filename}-${date}";
                        let name =
                            paste::image_name(doc, Some(template), || "20260501-080000".into());
                        ("Trip.md", template, name)
                    }
                    Setting::ImageRelativePath => {
                        let target = ImageSource::saved_target(
                            config.markdown_image_path_style.unwrap_or_default(),
                        );
                        (
                            ImageSource::NOTE,
                            ImageSource::SAVED,
                            format!("![bay]({target})"),
                        )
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
                    folder: (setting == Setting::ImageName).then(|| {
                        paste::image_folder(doc, Some(Self::FOLDER))
                            .to_string_lossy()
                            .into_owned()
                    }),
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
